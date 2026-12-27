//! The Worker: one endpoint protected by a secret, and one Durable Object shared by all alerts.

use crate::engine_object;
use crate::journey::{fire_timers, handle, Due, Host};
use bellrope_core::{Alert, Entry, Event, TIMER_MS};
use std::time::Duration;
use worker::{
    console_log, durable_object, event, wasm_bindgen, Context, Date, DurableObject, Env, Error, ListOptions, Method,
    Request, Response, Result, State, Storage,
};

fn alert_id(path: &str) -> Option<&str> {
    path.strip_prefix("/alerts/").filter(|id| good_id(id))
}

pub fn good_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// Compares every byte, so the time taken does not show how much of the secret matched.
fn same_secret(left: &str, right: &str) -> bool {
    left.len() == right.len() && left.bytes().zip(right.bytes()).fold(0, |all, (x, y)| all | (x ^ y)) == 0
}

#[event(fetch)]
async fn fetch(request: Request, env: Env, _context: Context) -> Result<Response> {
    let secret = env.secret("ALERT_SECRET")?.to_string();
    let given = request.headers().get("Authorization")?.unwrap_or_default();
    if secret.is_empty() || !same_secret(&given, &format!("Bearer {secret}")) {
        return Response::error("unauthorized", 401);
    }
    let path = request.path();
    if let Some((key, _)) = engine_object::route(&path) {
        return env
            .durable_object("PAGER")?
            .get_by_name(key)?
            .fetch_with_request(request)
            .await;
    }
    if alert_id(&path).is_none() {
        return Response::error("not found", 404);
    }
    env.durable_object("ALERTS")?
        .get_by_name("all")?
        .fetch_with_request(request)
        .await
}

/// Storage for every alert. Sharing one object avoids the cost of starting one for each alert.
#[durable_object]
pub struct Alerts {
    state: State,
}

impl DurableObject for Alerts {
    fn new(state: State, _env: Env) -> Self {
        Self { state }
    }

    async fn fetch(&self, request: Request) -> Result<Response> {
        let path = request.path();
        let Some(id) = alert_id(&path) else {
            return Response::error("not found", 404);
        };
        let host = CloudflareHost(self.state.storage());
        if let Err(error) = host.wake().await {
            log_failure("", &error);
        }
        let alert = match request.method() {
            Method::Get => host.load(id).await?,
            Method::Post => handle(&host, id, Event::Received { now_ms: host.now_ms() }).await?,
            _ => return Response::error("method not allowed", 405),
        };
        match alert {
            Some(Alert { count, counted }) => Response::ok(format!(r#"{{"count":{count},"counted":{counted}}}"#)),
            None => Response::error("not found", 404),
        }
    }

    async fn alarm(&self) -> Result<Response> {
        let host = CloudflareHost(self.state.storage());
        // Cloudflare gives up on an alarm that fails six times, so this never leaves it to Cloudflare.
        let next = fire_timers(&host).await.unwrap_or_else(|error| {
            log_failure("", &error);
            Some(host.now_ms().saturating_add(TIMER_MS))
        });
        if let Some(due_ms) = next {
            host.set_alarm(due_ms).await?;
        }
        Response::ok("done")
    }
}

struct CloudflareHost(Storage);

impl CloudflareHost {
    /// Sets the alarm if timers are waiting without one, such as after a version that crashed.
    async fn wake(&self) -> Result<()> {
        if self.0.get_alarm().await?.is_none() {
            if let Some(due) = self.timers(1).await?.first() {
                self.set_alarm(due.due_ms).await?;
            }
        }
        Ok(())
    }

    async fn set_alarm(&self, due_ms: u64) -> Result<()> {
        self.0
            .set_alarm(Duration::from_millis(due_ms.saturating_sub(self.now_ms())))
            .await
    }
}

fn log_failure(id: &str, error: &Error) {
    let version = env!("CARGO_PKG_VERSION");
    let error = error.to_string();
    console_log!(
        r#"{{"alert_id":"{id}","event":"timer_fired","step":"failed","error":{error:?},"version":"{version}"}}"#
    );
}

/// Fixed-width time, so that storage order is time order.
fn timer_key(due: &Due) -> String {
    format!("due:{:020}:{}", due.due_ms, due.id)
}

fn parse_timer_key(key: &str) -> Option<Due> {
    let (due_ms, id) = key.strip_prefix("due:")?.split_once(':')?;
    Some(Due {
        due_ms: due_ms.parse().ok()?,
        id: id.to_owned(),
    })
}

impl Host for CloudflareHost {
    type Error = Error;

    fn now_ms(&self) -> u64 {
        Date::now().as_millis()
    }

    async fn load(&self, id: &str) -> Result<Option<Alert>> {
        let saved: Option<(u32, bool)> = self.0.get(&format!("alert:{id}")).await?;
        Ok(saved.map(|(count, counted)| Alert { count, counted }))
    }

    async fn save(&self, id: &str, alert: Alert) -> Result<()> {
        if cfg!(feature = "test-faults") && alert.counted && id.starts_with("broken-") {
            return Err(Error::JsError("deliberate failure before saving".into()));
        }
        // One value, so the count and the mark are saved together or not at all.
        self.0.put(&format!("alert:{id}"), (alert.count, alert.counted)).await?;
        self.0.sync().await?;
        if cfg!(feature = "test-faults") && alert.counted && id.starts_with("repeat-") {
            // A plain message, because Wrangler 4.177.0 crashes on Windows when it prints an error
            // whose stack has a WebAssembly frame.
            return Err(Error::JsError("deliberate failure after saving".into()));
        }
        Ok(())
    }

    async fn add_timer(&self, due: &Due) -> Result<()> {
        // An alarm that is already set is always earlier, because every timer waits equally long.
        if self.0.get_alarm().await?.is_none() {
            self.set_alarm(due.due_ms).await?;
        }
        self.0.put(&timer_key(due), true).await
    }

    async fn remove_timer(&self, due: &Due) -> Result<()> {
        self.0.delete(&timer_key(due)).await.map(|_| ())
    }

    async fn timers(&self, limit: usize) -> Result<Vec<Due>> {
        let found = self
            .0
            .list_with_options(ListOptions::new().prefix("due:").limit(limit))
            .await?;
        // A key that can't be read is an error, because skipping it would lose its alert without a word.
        found
            .keys()
            .into_iter()
            .map(|key| {
                let key = key?.as_string().unwrap_or_default();
                parse_timer_key(&key).ok_or_else(|| Error::RustError(format!("unreadable timer {key}")))
            })
            .collect()
    }

    fn record(&self, id: &str, entry: Entry, alert: Option<Alert>) {
        let step = match entry {
            Entry::Saved => "saved",
            Entry::Counted => "counted",
            Entry::Repeated => "repeated",
            Entry::Unknown => "unknown",
        };
        let event = if entry == Entry::Saved {
            "received"
        } else {
            "timer_fired"
        };
        let count = alert.map_or(0, |alert| alert.count);
        let version = env!("CARGO_PKG_VERSION");
        console_log!(
            r#"{{"alert_id":"{id}","event":"{event}","step":"{step}","count":{count},"version":"{version}"}}"#
        );
    }

    fn failed(&self, id: &str, error: &Error) {
        log_failure(id, error);
    }
}
