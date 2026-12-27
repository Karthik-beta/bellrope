//! The list of open alerts, and the check each minute that wakes the ones that are late (KEEP-2, ENG-10).
//!
//! It holds keys and times only. An entry that is out of date wakes its alert too early, and that changes
//! nothing except the entry.

use crate::engine_object::{number, post};
use worker::{
    console_log, durable_object, event, wasm_bindgen, Date, DurableObject, Env, ListOptions, Method, Request, Response,
    Result, ScheduleContext, ScheduledEvent, State, Stub,
};

/// How late an alert's own timer may be before the check wakes it.
const GRACE_MS: u64 = if cfg!(feature = "test-faults") { 1_000 } else { 60_000 };
/// Most alerts woken in one run. The free plan allows 50 requests to other objects and services in each.
const BATCH: usize = 40;

/// The one list.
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

    /// `PUT /KEY/TIME` adds or moves an alert, `DELETE /KEY` removes it, and `POST /` returns the late ones.
    async fn fetch(&self, request: Request) -> Result<Response> {
        let storage = self.state.storage();
        let path = request.path();
        let (key, due_ms) = path.trim_start_matches('/').split_once('/').unwrap_or_default();
        match (request.method(), due_ms.parse::<u64>()) {
            (Method::Put, Ok(due_ms)) => storage.put(&format!("open:{key}"), due_ms).await?,
            (Method::Delete, _) => {
                storage.delete(&format!("open:{key}")).await?;
            }
            (Method::Post, _) => return self.late().await,
            _ => return Response::error("bad request", 400),
        }
        storage.sync().await?;
        Response::ok("")
    }
}

impl OpenAlerts {
    async fn late(&self) -> Result<Response> {
        let storage = self.state.storage();
        let now_ms = Date::now().as_millis();
        let found = storage.list_with_options(ListOptions::new().prefix("open:")).await?;
        let mut late = Vec::new();
        for entry in found.entries() {
            let entry = worker::js_sys::Array::from(&entry?);
            let key = entry.get(0).as_string().unwrap_or_default();
            // A time that can't be read counts as late, so that its alert is looked at.
            let due_ms = number(&entry.get(1)).unwrap_or(0);
            if due_ms.saturating_add(GRACE_MS) <= now_ms {
                late.push((due_ms, key));
            }
        }
        late.sort();
        late.truncate(BATCH);
        for (_, key) in &late {
            // To the back of the queue, so that alerts which can't be woken never hold up the others (KEEP-3).
            storage.put(key, now_ms).await?;
        }
        let keys: Vec<_> = late.iter().filter_map(|(_, key)| key.strip_prefix("open:")).collect();
        Response::ok(keys.join("\n"))
    }
}

/// Runs each minute.
#[event(scheduled)]
async fn check(_event: ScheduledEvent, env: Env, context: ScheduleContext) {
    let late = match late(&env).await {
        Ok(late) => late,
        Err(error) => return log("", "check failed", &error.to_string()),
    };
    for key in late.lines().map(str::to_owned) {
        let env = env.clone();
        // Side by side, so that an alert with a slow channel doesn't delay the next one.
        context.wait_until(async move {
            match wake(&env, &key).await {
                Ok(200) => log(&key, "woken late", ""),
                Ok(status) => log(&key, "not woken", &format!("status {status}")),
                Err(error) => log(&key, "not woken", &error.to_string()),
            }
        });
    }
}

async fn late(env: &Env) -> Result<String> {
    post(&list(env)?, "/").await?.text().await
}

async fn wake(env: &Env, key: &str) -> Result<u16> {
    let alert = env.durable_object("PAGER")?.get_by_name(key)?;
    Ok(post(&alert, &format!("/pager/{key}/wake")).await?.status_code())
}

fn log(key: &str, step: &str, error: &str) {
    let version = env!("CARGO_PKG_VERSION");
    console_log!(r#"{{"alert_id":"{key}","event":"check","step":"{step}","error":{error:?},"version":"{version}"}}"#);
}
