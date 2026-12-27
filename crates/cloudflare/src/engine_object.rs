//! One engine alert in its own Durable Object, with its storage, its alarm and its channel.

use crate::log;
use crate::open_alerts;
use crate::pager::{alarm_at, handle, report, retry_at, wake, Host, KEEP_MS, LAST_MESSAGE_FOR_MS};
use crate::plan_file;
use crate::saved::{read_timer_key, status_name, timer_key, Line, Saved};
use bellrope_core::engine::{Alert, Answer, Entry, Event, Place, Plan, Status, Timer};
use std::time::Duration;
use worker::js_sys::{Array, Number, Object, Reflect, JSON};
use worker::wasm_bindgen::JsValue;
use worker::{
    console_log, durable_object, wasm_bindgen, web_sys, AbortSignal, Date, DurableObject, Env, Error, Fetch,
    ListOptions, Method, Request, RequestInit, Response, Result, State, Storage, Stub,
};

/// No answer from the channel within this time counts as a refusal (TEL-4).
const CHANNEL_TIMEOUT_MS: u32 = 10_000;

/// The alert's key and what to do, from `/pager/KEY`, `/pager/KEY/resolve` or `/pager/KEY/wake`.
pub fn route(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix("/pager/")?;
    let (key, wish) = rest.split_once('/').unwrap_or((rest, ""));
    crate::senders::good_id(key).then_some((key, wish))
}

/// Sends a request without a body to another object.
pub async fn post(object: &Stub, path: &str) -> Result<Response> {
    let request = Request::new(&format!("https://object{path}"), Method::Post)?;
    object.fetch_with_request(request).await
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
            text: None,
        }
    }

    async fn answer(&self, mut request: Request) -> Result<Response> {
        let path = request.path();
        let Some((_, wish)) = route(&path) else {
            return Response::error("not found", 404);
        };
        let mut host = self.host();
        match (request.method(), wish) {
            (Method::Get, "") => return host.describe().await,
            (Method::Post, "") => {
                host.text = Some(request.text().await?);
                let plan = match plan(&self.env) {
                    Ok(plan) => Some(plan),
                    // An open alert goes on with the plan it started with (PLAN-2), so its key still joins it (SEND-2).
                    Err(_) if matches!(host.load().await?, Some((alert, _)) if alert.status == Status::Open) => None,
                    Err(error) => {
                        host.log("bad plan", &error);
                        return Response::error(format!("the plan is wrong, so nothing was accepted: {error}"), 500);
                    }
                };
                let now_ms = host.now_ms();
                handle(&host, plan.as_ref(), Event::Received { now_ms }).await?;
            }
            (Method::Post, "resolve") => {
                if let Some((alert, _)) = host.load().await? {
                    let round = alert.place.round;
                    let now_ms = host.now_ms();
                    let answer = Answer::Resolve;
                    handle(&host, None, Event::Answered { round, answer, now_ms }).await?;
                }
            }
            // The check each minute found this alert late. This doesn't rely on the alarm, which may be what failed.
            (Method::Post, "wake") => {
                if let Some(due_ms) = wake(&host).await? {
                    self.state.storage().delete_alarm().await?;
                    host.wake_by(due_ms).await?;
                }
                return Response::ok("");
            }
            (_, "" | "resolve" | "wake") => return Response::error("method not allowed", 405),
            _ => return Response::error("not found", 404),
        }
        // Before the answer, so that nothing is accepted that only one mechanism knows (KEEP-2).
        report(&host).await?;
        host.describe().await
    }
}

impl DurableObject for Pager {
    fn new(state: State, env: Env) -> Self {
        Self { state, env }
    }

    /// Every failure is logged and answered, so that the sender knows the alert wasn't accepted.
    async fn fetch(&self, request: Request) -> Result<Response> {
        match self.answer(request).await {
            Ok(response) => Ok(response),
            Err(error) => {
                self.host().log("request failed", &error.to_string());
                Response::error("this alert can't be read or saved, so nothing was accepted", 500)
            }
        }
    }

    async fn alarm(&self) -> Result<Response> {
        let host = self.host();
        // Cloudflare gives up on an alarm that fails six times, so this never leaves it to Cloudflare.
        let next = match wake(&host).await {
            Ok(next) => next,
            Err(error) => {
                host.log("alarm failed", &error.to_string());
                Some(retry_at(&host).await)
            }
        };
        if let Some(due_ms) = next {
            host.wake_by(due_ms).await?;
        }
        Response::ok("done")
    }
}

/// The plan that was deployed with this version. The error lists every problem, without any names (PLAN-1).
fn plan(env: &Env) -> std::result::Result<Plan, String> {
    let text = env.var("PLAN").map_err(|error| error.to_string())?.to_string();
    let file = plan_file::read(&text).map_err(|problems| {
        let problems: Vec<_> = problems.iter().map(ToString::to_string).collect();
        problems.join("; ")
    })?;
    Ok(file.plan)
}

/// A stored number, if it is a whole one that JavaScript keeps exactly.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the range is checked first"
)]
pub fn number(value: &JsValue) -> Option<u64> {
    let value = value.as_f64()?;
    let exact = (0.0..=Number::MAX_SAFE_INTEGER).contains(&value) && value.fract() == 0.0;
    exact.then_some(value as u64)
}

/// The other way round. A number that JavaScript can't keep exactly is an error, so nothing is saved wrongly.
#[expect(clippy::cast_precision_loss, reason = "the range is checked")]
pub fn to_store(number: u64) -> Result<JsValue> {
    let value = number as f64;
    if value > Number::MAX_SAFE_INTEGER {
        return Err(Error::RustError(format!("{number} is too big to save")));
    }
    Ok(value.into())
}

struct CloudflareHost<'a> {
    storage: Storage,
    env: &'a Env,
    key: String,
    /// The text of the request that is handled. Private, so it never goes into a log.
    text: Option<String>,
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
            let numbers: Option<Vec<u64>> = Array::from(&value?).iter().map(|value| number(&value)).collect();
            // A damaged line must not hide the rest of the alert.
            let line = numbers.and_then(|numbers| Line::read(&numbers));
            history.push(line.map_or_else(|| "null".into(), |line| line.json()));
        }
        let status = status_name(alert.status);
        let Place { round, step } = alert.place;
        let history = history.join(",");
        // Only a damaged alert has none. As JSON, so that no text can break the answer.
        let text = self.storage.get::<String>("text").await?;
        let text = text.map_or(Ok("null".into()), |text| JSON::stringify(&text.into()))?;
        Response::ok(format!(
            r#"{{"status":"{status}","round":{round},"step":{step},"text":{text},"history":[{history}]}}"#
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
        console_log!("{}", log::entry(&self.key, "pager", step, error));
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
        let (until_ms, lines) = before.map_or((None, 0), |saved| (saved.last_message_until_ms, saved.lines));
        let at_ms = self.now_ms();
        let ended = alert.status == Status::Unanswered;
        let saved = Saved {
            alert,
            plan: plan.clone(),
            last_message_until_ms: ended.then(|| at_ms.saturating_add(LAST_MESSAGE_FOR_MS)).or(until_ms),
            lines: lines.saturating_add(1),
            changed_ms: if cfg!(feature = "test-faults") && self.key.starts_with("old-") {
                // Two seconds are left of the 30 days.
                at_ms.saturating_sub(KEEP_MS - 2_000)
            } else {
                at_ms
            },
        };
        let line = Line { at_ms, entry, at };
        // Fixed-width numbers, so that storage order is the order of the history.
        let changes = Object::new();
        for (name, numbers) in [
            ("alert".to_owned(), saved.write()),
            (format!("line:{lines:020}"), line.write()),
        ] {
            let numbers = numbers.into_iter().map(to_store).collect::<Result<Array>>()?;
            Reflect::set(&changes, &name.into(), &numbers)?;
        }
        // Only a request brings a text. A round that comes back by itself keeps the one it had.
        if let (Entry::Opened, Some(text)) = (entry, &self.text) {
            Reflect::set(&changes, &"text".into(), &text.into())?;
        }
        // One call, so all of it is stored or nothing is (SEND-5).
        self.storage.put_multiple_raw(changes).await?;
        if cfg!(feature = "test-faults") && self.key.starts_with("damaged-") && saved.alert.sent {
            self.storage.put("alert", [0]).await?;
        }
        self.storage.sync().await
    }

    async fn set_timer(&self, timer: Timer, due_ms: u64) -> Result<()> {
        // Not synced: another request could run during that wait, before the alert is saved. Cloudflare keeps
        // the order of changes, and holds back every answer and message until they are stored.
        self.storage.put(&timer_key(timer), due_ms).await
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
            let entry = Array::from(&entry?);
            let key = entry.get(0).as_string().unwrap_or_default();
            // A timer that can't be read is an error, because skipping it would lose its alert without a word.
            let unreadable = || Error::RustError(format!("unreadable timer {key}"));
            let due_ms = number(&entry.get(1)).ok_or_else(unreadable)?;
            timers.push((due_ms, read_timer_key(&key).ok_or_else(unreadable)?));
        }
        timers.sort_by_key(|(due_ms, _)| *due_ms);
        Ok(timers)
    }

    async fn wake_by(&self, at_ms: u64) -> Result<()> {
        if cfg!(feature = "test-faults") && self.key.starts_with("lost-") {
            return Ok(());
        }
        let set = self.storage.get_alarm().await?.and_then(|set| u64::try_from(set).ok());
        let now_ms = self.now_ms();
        if let Some(at_ms) = alarm_at(set, at_ms, now_ms) {
            let wait = Duration::from_millis(at_ms.saturating_sub(now_ms));
            self.storage.set_alarm(wait).await?;
        }
        Ok(())
    }

    async fn list_open(&self, due_ms: Option<u64>) -> Result<()> {
        let key = &self.key;
        let (method, path) = due_ms.map_or((Method::Delete, format!("/{key}/")), |due_ms| {
            (Method::Put, format!("/{key}/{due_ms}"))
        });
        let request = Request::new(&format!("https://object{path}"), method)?;
        let reply = open_alerts::list(self.env)?.fetch_with_request(request).await?;
        match reply.status_code() {
            200 => Ok(()),
            status => Err(Error::RustError(format!("the list of open alerts answered {status}"))),
        }
    }

    async fn contact(&self, place: Place) -> bool {
        let (key, Place { round, step }) = (&self.key, place);
        self.try_to_send(format!(r#"{{"alert":"{key}","round":{round},"step":{step}}}"#))
            .await
    }

    async fn last_message_until(&self) -> Result<Option<u64>> {
        Ok(self.saved().await?.and_then(|saved| saved.last_message_until_ms))
    }

    async fn send_last_message(&self) -> bool {
        let key = &self.key;
        self.try_to_send(format!(r#"{{"alert":"{key}","unanswered":true}}"#))
            .await
    }

    async fn last_message_done(&self) -> Result<()> {
        if let Some(mut saved) = self.saved().await? {
            saved.last_message_until_ms = None;
            self.storage.put("alert", saved.write()).await?;
        }
        Ok(())
    }

    async fn changed_ms(&self) -> Result<Option<u64>> {
        Ok(self.saved().await?.map(|saved| saved.changed_ms))
    }

    async fn delete(&self) -> Result<()> {
        // Everything, and not a list of names, so that private text never stays because someone forgot its name.
        self.storage.delete_all().await?;
        if cfg!(feature = "test-faults") {
            let left = self.storage.list().await?.size();
            self.log("deleted", &format!("{left} left"));
        }
        Ok(())
    }
}
