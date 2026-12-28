//! The list of open alerts, and the check each minute that wakes the ones that are late (KEEP-2, ENG-10).
//! After it, an optional heartbeat tells a service outside Bellrope that the check still works (KEEP-7).
//!
//! `list.rs` holds the rules of the list. An entry that is out of date wakes its alert too early, and that changes nothing
//! except the entry.

use crate::engine_object::post;
use crate::list::{late as late_ones, update};
use crate::log;
use std::time::Duration;
use worker::{
    console_log, durable_object, event, wasm_bindgen, web_sys, AbortSignal, Delay, DurableObject, Env, Fetch, Method,
    Request, Response, Result, ScheduleContext, ScheduledEvent, State, Stub,
};

/// How long the service that gets the heartbeat may take to answer.
const HEARTBEAT_TIMEOUT_MS: u32 = 10_000;

/// The one list. Each call gets a stub of its own, and Cloudflare keeps no order between those. So each update carries
/// a version, and `Listed::updated` lets an older one neither remove nor delay an entry.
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
            (Method::Post, _) => {
                let keys = late_ones(&storage, path == "/heartbeat").await?;
                return Response::ok(keys.join("\n"));
            }
            _ => return Response::error("bad request", 400),
        };
        let version = request.url()?.query().and_then(|query| query.parse().ok());
        update(&storage, key, due_ms, version.unwrap_or(0)).await?;
        Response::ok("")
    }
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
