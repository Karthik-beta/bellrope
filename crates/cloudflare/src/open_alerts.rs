//! The list of open alerts, and the check each minute that wakes the ones that are late (KEEP-2, ENG-10).
//! After it, an optional heartbeat tells a service outside Bellrope that the check still works (KEEP-7).
//!
//! It holds keys and times only. An entry that is out of date wakes its alert too early, and that changes
//! nothing except the entry.

use crate::engine_object::{number, post, refusing};
use crate::log;
use crate::saved::Listed;
use std::time::Duration;
use worker::js_sys::Array;
use worker::wasm_bindgen::JsValue;
use worker::{
    console_log, durable_object, event, wasm_bindgen, web_sys, AbortSignal, Date, Delay, DurableObject, Env, Error,
    Fetch, ListOptions, Method, Request, Response, Result, ScheduleContext, ScheduledEvent, State, Stub,
};

/// How late an alert's own timer may be before the check wakes it.
const GRACE_MS: u64 = if cfg!(feature = "test-faults") { 1_000 } else { 60_000 };
/// Most alerts woken in one run. The free plan allows 50 requests to other objects and services in each.
const BATCH: usize = 40;
/// How long the service that gets the heartbeat may take to answer.
const HEARTBEAT_TIMEOUT_MS: u32 = 10_000;

/// The one list. Each call gets a stub of its own, and Cloudflare keeps no order between those. So each update carries
/// a version, and [`Listed::updated`] lets an older one neither remove nor delay an entry.
pub fn list(env: &Env) -> Result<Stub> {
    env.durable_object("OPEN_ALERTS")?.get_by_name("all")
}

/// The keys of alerts that are open, and when each has something to do.
///
/// shortcut: each run reads the whole list. With more than about 3,000 alerts open all day, the free plan's
/// 5 million rows read a day run out. Then store them in the order of time.
#[durable_object]
pub struct OpenAlerts {
    state: State,
}

impl DurableObject for OpenAlerts {
    fn new(state: State, _env: Env) -> Self {
        Self { state }
    }

    /// `PUT /KEY/TIME?VERSION` adds or moves an alert, `DELETE /KEY/?VERSION` removes it, and `POST /` returns the late
    /// ones. `POST /heartbeat` does too, and fails unless something can be written.
    /// An alert that still runs the release before sends no `?VERSION`.
    async fn fetch(&self, request: Request) -> Result<Response> {
        let storage = self.state.storage();
        let path = request.path();
        let (key, due_ms) = path.trim_start_matches('/').split_once('/').unwrap_or_default();
        if cfg!(feature = "test-faults") && key.starts_with("lost-slow-") && request.method() == Method::Delete {
            // As if this call had been overtaken on its way (SIM-1).
            write_log(key, "held back", "");
            Delay::from(Duration::from_secs(3)).await;
        }
        let due_ms = match (request.method(), due_ms.parse::<u64>()) {
            (Method::Put, Ok(due_ms)) => Some(due_ms),
            (Method::Delete, _) => None,
            (Method::Post, _) => return self.late(path == "/heartbeat").await,
            _ => return Response::error("bad request", 400),
        };
        let version = request.url()?.query().and_then(|query| query.parse().ok());
        let name = format!("open:{key}");
        let before = storage.get_multiple(vec![name.as_str()]).await?;
        match read(&before.get(&name.as_str().into())).updated(due_ms, version.unwrap_or(0)) {
            Some(listed) => storage.put(&name, listed.write()).await?,
            None => {
                storage.delete(&name).await?;
            }
        }
        storage.sync().await?;
        Response::ok("")
    }
}

impl OpenAlerts {
    async fn late(&self, heartbeat: bool) -> Result<Response> {
        let storage = self.state.storage();
        let now_ms = Date::now().as_millis();
        let found = storage.list_with_options(ListOptions::new().prefix("open:")).await?;
        let mut late = Vec::new();
        for entry in found.entries() {
            let entry = Array::from(&entry?);
            let key = entry.get(0).as_string().unwrap_or_default();
            let listed = read(&entry.get(1));
            let due_ms = listed.due_ms;
            // Only while it is open. Once it has ended, it is listed for the day it is deleted.
            let open = due_ms < now_ms.saturating_add(60_000);
            if cfg!(feature = "test-faults") && open && key.starts_with("open:unchecked-") {
                return Err(Error::JsError("deliberate failure of the check".into()));
            }
            refusing(&key)?;
            if due_ms.saturating_add(GRACE_MS) <= now_ms {
                late.push((due_ms, key, listed.version));
            }
        }
        late.sort();
        late.truncate(BATCH);
        for (_, key, version) in &late {
            // To the back of the queue, so that alerts which can't be woken never hold up the others (KEEP-3).
            let listed = Listed {
                due_ms: now_ms,
                version: *version,
            };
            storage.put(key, listed.write()).await?;
        }
        if heartbeat {
            // Reading can still work when nothing can be written, and then no alert can go on (FAIL-10).
            storage.put("checked", now_ms).await?;
            storage.sync().await?;
        }
        let keys: Vec<_> = late
            .iter()
            .filter_map(|(_, key, _)| key.strip_prefix("open:"))
            .collect();
        Response::ok(keys.join("\n"))
    }
}

/// Reads an entry: two numbers, or one from before there were versions. One that is missing or can't be read counts as
/// late, so that its alert is looked at.
fn read(value: &JsValue) -> Listed {
    let numbers: Option<Vec<u64>> = if Array::is_array(value) {
        Array::from(value).iter().map(|value| number(&value)).collect()
    } else {
        number(value).map(|due_ms| vec![due_ms])
    };
    numbers.and_then(|numbers| Listed::read(&numbers)).unwrap_or_default()
}

/// Runs each minute.
#[event(scheduled)]
async fn check(_event: ScheduledEvent, env: Env, context: ScheduleContext) {
    let heartbeat = heartbeat_url(&env);
    let late = match late(&env, heartbeat.is_some()).await {
        Ok(late) => late,
        Err(error) => return write_log("", "check failed", &error.to_string()),
    };
    for key in late.lines().map(str::to_owned) {
        let env = env.clone();
        // Side by side, so that an alert with a slow channel doesn't delay the next one.
        context.wait_until(async move {
            match wake(&env, &key).await {
                Ok(200) => write_log(&key, "woken late", ""),
                Ok(status) => write_log(&key, "not woken", &format!("status {status}")),
                Err(error) => write_log(&key, "not woken", &error.to_string()),
            }
        });
    }
    if let Some(url) = heartbeat {
        context.wait_until(async move {
            match call(&url).await {
                Ok(200..=299) => {}
                Ok(status) => write_log("", "no heartbeat", &format!("status {status}")),
                // The error itself could hold the address, which is a secret.
                Err(_) => write_log("", "no heartbeat", "no answer"),
            }
        });
    }
}

/// Where the heartbeat goes, or nothing if it is off. "off" is a value of its own, because a deployment keeps old secrets.
fn heartbeat_url(env: &Env) -> Option<String> {
    let url = env.secret("HEARTBEAT_URL").ok()?.to_string();
    (url != "off").then_some(url)
}

async fn call(url: &str) -> Result<u16> {
    let timeout = AbortSignal::from(web_sys::AbortSignal::timeout_with_u32(HEARTBEAT_TIMEOUT_MS));
    let request = Request::new(url, Method::Get)?;
    Ok(Fetch::Request(request).send_with_signal(&timeout).await?.status_code())
}

async fn late(env: &Env, heartbeat: bool) -> Result<String> {
    let path = if heartbeat { "/heartbeat" } else { "/" };
    post(&list(env)?, path).await?.text().await
}

async fn wake(env: &Env, key: &str) -> Result<u16> {
    let alert = env.durable_object("PAGER")?.get_by_name(key)?;
    Ok(post(&alert, &format!("/pager/{key}/wake")).await?.status_code())
}

fn write_log(key: &str, step: &str, error: &str) {
    console_log!("{}", log::entry(key, "check", step, error));
}
