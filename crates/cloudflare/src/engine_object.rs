//! One engine alert in its own Durable Object, with its storage, its alarm and its channel.

use crate::pager::{handle, wake, Host};
use crate::saved::{read_timer_key, status_name, timer_key, Line, Saved};
use bellrope_core::engine::{Alert, Answer, Entry, Event, Place, Plan, Status, Timer};
use std::collections::BTreeMap;
use std::time::Duration;
use worker::{
    console_log, durable_object, wasm_bindgen, web_sys, AbortSignal, Date, DurableObject, Env, Error, Fetch,
    ListOptions, Method, Request, RequestInit, Response, Result, State, Storage,
};

/// How long to wait before a run that failed is repeated.
const RETRY_MS: u64 = 30_000;
/// No answer from the channel within this time counts as a refusal (TEL-4).
const CHANNEL_TIMEOUT_MS: u32 = 10_000;

/// The alert's key and what the sender wants, from `/pager/KEY` or `/pager/KEY/resolve`.
pub fn route(path: &str) -> Option<(&str, bool)> {
    let rest = path.strip_prefix("/pager/")?;
    let (key, resolve) = rest.strip_suffix("/resolve").map_or((rest, false), |key| (key, true));
    crate::cloudflare::good_id(key).then_some((key, resolve))
}

/// One alert. Its name is the alert's key.
#[durable_object]
pub struct Pager {
    state: State,
    env: Env,
}

impl Pager {
    fn host(&self) -> CloudflareHost<'_> {
        CloudflareHost {
            storage: self.state.storage(),
            env: &self.env,
            key: self.state.id().name().unwrap_or_default(),
        }
    }
}

impl DurableObject for Pager {
    fn new(state: State, env: Env) -> Self {
        Self { state, env }
    }

    async fn fetch(&self, request: Request) -> Result<Response> {
        let path = request.path();
        let Some((_, resolve)) = route(&path) else {
            return Response::error("not found", 404);
        };
        let host = self.host();
        match (request.method(), resolve) {
            (Method::Get, false) => {}
            (Method::Post, false) => {
                let plan = plan(&self.env)?;
                let now_ms = host.now_ms();
                handle(&host, Some(&plan), Event::Received { now_ms }).await?;
            }
            (Method::Post, true) => {
                if let Some((alert, _)) = host.load().await? {
                    let round = alert.place.round;
                    let now_ms = host.now_ms();
                    let answer = Answer::Resolve;
                    handle(&host, None, Event::Answered { round, answer, now_ms }).await?;
                }
            }
            _ => return Response::error("method not allowed", 405),
        }
        host.describe().await
    }

    async fn alarm(&self) -> Result<Response> {
        let host = self.host();
        // Cloudflare gives up on an alarm that fails six times, so this never leaves it to Cloudflare.
        let next = wake(&host).await.unwrap_or_else(|error| {
            host.log("failed", &error.to_string());
            Some(host.now_ms().saturating_add(RETRY_MS))
        });
        if let Some(due_ms) = next {
            host.wake_by(due_ms).await?;
        }
        Response::ok("done")
    }
}

/// The waits of the plan. shortcut: the same for every alert and without people, until plans are files (PLAN-1).
fn plan(env: &Env) -> Result<Plan> {
    let waits = env.var("PLAN_WAITS_MS")?.to_string();
    let waits_ms = waits.split(',').map(|wait| wait.trim().parse::<u32>().map(u64::from));
    let waits_ms = waits_ms.collect::<std::result::Result<Vec<_>, _>>();
    Ok(Plan {
        waits_ms: waits_ms.map_err(|error| Error::RustError(format!("PLAN_WAITS_MS: {error}")))?,
        return_after_ms: None,
    })
}

/// A stored number, if it is a whole one that JavaScript keeps exactly.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the range is checked first"
)]
fn whole(value: &wasm_bindgen::JsValue) -> Option<u64> {
    let number = value.as_f64()?;
    let exact = (0.0..=worker::js_sys::Number::MAX_SAFE_INTEGER).contains(&number) && number.fract() == 0.0;
    exact.then_some(number as u64)
}

struct CloudflareHost<'a> {
    storage: Storage,
    env: &'a Env,
    key: String,
}

impl CloudflareHost<'_> {
    async fn saved(&self) -> Result<Option<Saved>> {
        let Some(numbers) = self.storage.get::<Vec<u64>>("alert").await? else {
            return Ok(None);
        };
        let damaged = || Error::RustError("the saved alert is unreadable".into());
        Saved::read(&numbers).map(Some).ok_or_else(damaged)
    }

    /// The alert and its history, as the sender sees them (SEND-3).
    async fn describe(&self) -> Result<Response> {
        let Some(Saved { alert, .. }) = self.saved().await? else {
            return Response::error("not found", 404);
        };
        let found = self
            .storage
            .list_with_options(ListOptions::new().prefix("line:"))
            .await?;
        let mut history = Vec::new();
        for value in found.values() {
            let numbers: Option<Vec<u64>> = worker::js_sys::Array::from(&value?)
                .iter()
                .map(|number| whole(&number))
                .collect();
            // A damaged line must not hide the rest of the alert.
            let line = numbers.and_then(|numbers| Line::read(&numbers));
            history.push(line.map_or_else(|| "null".into(), |line| line.json()));
        }
        let status = status_name(alert.status);
        let Place { round, step } = alert.place;
        let history = history.join(",");
        Response::ok(format!(
            r#"{{"status":"{status}","round":{round},"step":{step},"history":[{history}]}}"#
        ))
    }

    /// Gives the channel a message, and says whether it took it.
    async fn send(&self, message: String) -> Result<bool> {
        let url = self.env.var("CHANNEL_URL")?.to_string();
        let mut init = RequestInit::new();
        init.with_method(Method::Post).with_body(Some(message.into()));
        let request = Request::new_with_init(&url, &init)?;
        let timeout = AbortSignal::from(web_sys::AbortSignal::timeout_with_u32(CHANNEL_TIMEOUT_MS));
        let reply = Fetch::Request(request).send_with_signal(&timeout).await?;
        Ok((200..300).contains(&reply.status_code()))
    }

    async fn try_to_send(&self, message: String) -> bool {
        self.send(message).await.unwrap_or_else(|error| {
            self.log("not sent", &error.to_string());
            false
        })
    }

    fn log(&self, step: &str, error: &str) {
        let (key, version) = (&self.key, env!("CARGO_PKG_VERSION"));
        console_log!(
            r#"{{"alert_id":"{key}","event":"pager","step":"{step}","error":{error:?},"version":"{version}"}}"#
        );
    }
}

impl Host for CloudflareHost<'_> {
    type Error = Error;

    fn now_ms(&self) -> u64 {
        Date::now().as_millis()
    }

    async fn load(&self) -> Result<Option<(Alert, Plan)>> {
        Ok(self.saved().await?.map(|saved| (saved.alert, saved.plan)))
    }

    async fn save(&self, alert: Alert, plan: &Plan, entry: Entry, at: Place) -> Result<()> {
        let before = self.saved().await?;
        let (due, lines) = before.map_or((false, 0), |saved| (saved.last_message_due, saved.lines));
        let saved = Saved {
            alert,
            plan: plan.clone(),
            last_message_due: due || alert.status == Status::Unanswered,
            lines: lines.saturating_add(1),
        };
        let at_ms = self.now_ms();
        let line = Line { at_ms, entry, at };
        // Fixed-width numbers, so that storage order is the order of the history.
        let changes = BTreeMap::from([
            ("alert".to_owned(), saved.write()),
            (format!("line:{lines:020}"), line.write()),
        ]);
        // One call, so both are stored or neither is.
        self.storage.put_multiple(changes).await?;
        self.storage.sync().await
    }

    async fn set_timer(&self, timer: Timer, due_ms: u64) -> Result<()> {
        self.storage.put(&timer_key(timer), due_ms).await?;
        self.storage.sync().await
    }

    async fn remove_timer(&self, timer: Timer) -> Result<()> {
        self.storage.delete(&timer_key(timer)).await.map(|_| ())
    }

    async fn timers(&self) -> Result<Vec<(u64, Timer)>> {
        let found = self
            .storage
            .list_with_options(ListOptions::new().prefix("timer:"))
            .await?;
        let mut timers = Vec::new();
        for entry in found.entries() {
            let entry = worker::js_sys::Array::from(&entry?);
            let key = entry.get(0).as_string().unwrap_or_default();
            // A timer that can't be read is an error, because skipping it would lose its alert without a word.
            let unreadable = || Error::RustError(format!("unreadable timer {key}"));
            let due_ms = whole(&entry.get(1)).ok_or_else(unreadable)?;
            timers.push((due_ms, read_timer_key(&key).ok_or_else(unreadable)?));
        }
        timers.sort_by_key(|(due_ms, _)| *due_ms);
        Ok(timers)
    }

    async fn wake_by(&self, at_ms: u64) -> Result<()> {
        let set = self.storage.get_alarm().await?.and_then(|set| u64::try_from(set).ok());
        if set.is_none_or(|set| at_ms < set) {
            let wait = Duration::from_millis(at_ms.saturating_sub(self.now_ms()));
            self.storage.set_alarm(wait).await?;
        }
        Ok(())
    }

    async fn contact(&self, place: Place) -> bool {
        let (key, Place { round, step }) = (&self.key, place);
        self.try_to_send(format!(r#"{{"alert":"{key}","round":{round},"step":{step}}}"#))
            .await
    }

    async fn last_message_due(&self) -> Result<bool> {
        Ok(self.saved().await?.is_some_and(|saved| saved.last_message_due))
    }

    async fn send_last_message(&self) {
        let key = &self.key;
        self.try_to_send(format!(r#"{{"alert":"{key}","unanswered":true}}"#))
            .await;
    }

    async fn last_message_done(&self) -> Result<()> {
        if let Some(mut saved) = self.saved().await? {
            saved.last_message_due = false;
            self.storage.put("alert", saved.write()).await?;
        }
        Ok(())
    }
}
