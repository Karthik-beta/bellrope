//! One engine alert in its own Durable Object, with its storage, its alarm and its messages.

use crate::log;
use crate::open_alerts;
use crate::pager::{
    alarm_at, busy, first_alarm_at, handle, report, retry_at, wake, Host, KEEP_MS, LAST_MESSAGE_FOR_MS, RETRY_MS,
};
use crate::plan_file::{self, name_at, PlanFile};
use crate::saved::{message_key, message_prefix, read_timer_key, status_name, timer_key, version, Line, Saved};
use crate::senders::NOT_SAVED;
use crate::telegram::{self, read_update, taken, Button, Outcome, Update};
use crate::telegram_object::{self, stored, tell};
use bellrope_core::engine::{Alert, Answer, Entry, Event, Place, Plan, Status, Timer};
use std::cell::{Cell, OnceCell};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;
use worker::js_sys::{Array, Number, Object, Reflect, JSON};
use worker::wasm_bindgen::JsValue;
use worker::{
    console_log, durable_object, wasm_bindgen, Date, Delay, DurableObject, Env, Error, ListOptions, Method, Request,
    RequestInit, Response, Result, State, Storage, Stub,
};

/// The most lines of history in one answer. The longest plan writes fewer in one round. Without a limit, a key that is
/// used all day would cost more to read each time.
const MOST_LINES: usize = if cfg!(feature = "test-faults") { 20 } else { 400 };

/// The alert's key and what to do, from `/pager/KEY`, `/pager/KEY/resolve` or `/pager/KEY/wake`.
pub fn route(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix("/pager/")?;
    let (key, wish) = rest.split_once('/').unwrap_or((rest, ""));
    crate::senders::good_id(key).then_some((key, wish))
}

/// Sends a request without a body to another object.
pub async fn post(object: &Stub, path: &str) -> Result<Response> {
    post_text(object, path, "").await // others
}

/// Sends a text to another object.
pub async fn post_text(object: &Stub, path: &str, text: &str) -> Result<Response> {
    let mut init = RequestInit::new();
    init.with_method(Method::Post).with_body(Some(text.into()));
    let request = Request::new_with_init(&format!("https://object{path}"), &init)?;
    object.fetch_with_request(request).await // others
}

/// Fails while a store pretends to refuse every change: from the first to the second time in a key such as
/// `full-1000-2000`. Only for tests (KEEP-8).
pub fn refusing(key: &str) -> Result<()> {
    if cfg!(feature = "test-faults") {
        let times = key.split_once("full-").map_or("", |(_, times)| times);
        let mut times = times.split('-').map_while(|time| time.parse::<u64>().ok());
        if let (Some(from), Some(until)) = (times.next(), times.next()) {
            if (from..until).contains(&Date::now().as_millis()) {
                return Err(Error::JsError("database or disk is full: SQLITE_FULL".into()));
            }
        }
    }
    Ok(())
}

/// One alert. Its name is the alert's key.
#[durable_object]
pub struct Pager {
    state: State,
    env: Env,
    /// The last sign of life of the run that sends messages, or zero. A stop forgets it, and the run too.
    alive_ms: Cell<u64>,
}

impl Pager {
    /// `key` comes from the request or from storage, and not from the object. An object that a button wakes by its ID
    /// doesn't know its name, and nothing tells it later.
    fn host(&self, key: String) -> CloudflareHost<'_> {
        CloudflareHost {
            storage: self.state.storage(),
            env: &self.env,
            alive_ms: &self.alive_ms,
            key,
            object_id: self.state.id().to_string(),
            opening: None,
            who: "the sender".into(),
            chats: OnceCell::new(),
            changed: Cell::new(false),
        }
    }

    /// Does what the alert needs, and returns when to wake again. The alarm and the check each minute can both ask for
    /// it, and a slow channel makes a run longer than a minute. So the second one only looks again later.
    async fn run(&self, host: &CloudflareHost<'_>) -> Result<Option<u64>> {
        let now_ms = host.now_ms();
        if busy(self.alive_ms.get(), now_ms) {
            return Ok(Some(now_ms.saturating_add(RETRY_MS)));
        }
        self.alive_ms.set(now_ms);
        let next = wake(host).await; // others
        self.alive_ms.set(0);
        next
    }

    async fn answer(&self, mut request: Request) -> Result<Response> {
        let path = request.path();
        // Whoever has only the object's ID, from a button, asks for the key first.
        if path == "/key" {
            // storage
            return match self.state.storage().get::<String>("key").await? {
                Some(key) => Response::ok(key),
                None => Response::error("not found", 404),
            };
        }
        let Some((key, wish)) = route(&path) else {
            return Response::error("not found", 404);
        };
        let mut host = self.host(key.to_owned());
        match (request.method(), wish) {
            // storage
            (Method::Get, "") => return host.describe().await,
            (Method::Post, "") => {
                let text = request.text().await?; // others
                let plan = match plan(&self.env) {
                    Ok(PlanFile { plan, names }) => {
                        host.opening = Some((text, names));
                        Some(plan)
                    }
                    // An open alert goes on with the plan it started with (PLAN-2), so its key still joins it (SEND-2).
                    // storage
                    Err(_) if matches!(host.load().await?, Some((alert, _)) if alert.status == Status::Open) => None,
                    Err(error) => {
                        host.log("bad plan", &error);
                        return Response::error(format!("the plan is wrong, so nothing was accepted: {error}"), 500);
                    }
                };
                // others
                if host.reaches_nobody().await? {
                    host.log("nobody is connected", "");
                    return Response::error("nobody in the plan is connected, so nothing was accepted", 500);
                }
                let now_ms = host.now_ms();
                // others
                handle(&host, plan.as_ref(), Event::Received { now_ms }).await?;
            }
            (Method::Post, "resolve") => {
                // storage
                if let Some((alert, _)) = host.load().await? {
                    let round = alert.place.round;
                    let now_ms = host.now_ms();
                    let answer = Answer::Resolve;
                    // others
                    handle(&host, None, Event::Answered { round, answer, now_ms }).await?;
                }
            }
            // others
            (Method::Post, "press") => return host.press(&request.text().await?).await,
            // The check each minute found this alert late. This doesn't rely on the alarm, which may be what failed.
            (Method::Post, "wake") => {
                // others
                if let Some(due_ms) = self.run(&host).await? {
                    host.wake_by(due_ms).await?; // storage
                }
                return Response::ok("");
            }
            (_, "" | "resolve" | "press" | "wake") => return Response::error("method not allowed", 405),
            _ => return Response::error("not found", 404),
        }
        // Before the answer, so that nothing is accepted that only one mechanism knows (KEEP-2).
        report(&host).await?; // others
        host.describe().await // storage
    }
}

impl DurableObject for Pager {
    fn new(state: State, env: Env) -> Self {
        Self {
            state,
            env,
            alive_ms: Cell::new(0),
        }
    }

    /// Every failure is logged and answered, so that the sender knows the alert wasn't accepted.
    async fn fetch(&self, request: Request) -> Result<Response> {
        let path = request.path();
        // others
        match self.answer(request).await {
            Ok(response) => Ok(response),
            Err(error) => {
                let key = route(&path).map_or("", |(key, _)| key);
                self.host(key.to_owned()).log("request failed", &error.to_string());
                Response::error(NOT_SAVED, 500)
            }
        }
    }

    async fn alarm(&self) -> Result<Response> {
        // Without a saved key there is no saved alert either. The name then only helps to read the log.
        let saved = self.state.storage().get("key").await.ok().flatten(); // storage
        let host = self.host(saved.or_else(|| self.state.id().name()).unwrap_or_default());
        // Cloudflare gives up on an alarm that fails six times, so this never leaves it to Cloudflare.
        // others
        let next = match self.run(&host).await {
            Ok(next) => next,
            Err(error) => {
                host.log("alarm failed", &error.to_string());
                Some(retry_at(&host).await) // storage
            }
        };
        if let Some(due_ms) = next {
            host.wake_by(due_ms).await?; // storage
        }
        Response::ok("done")
    }
}

/// The plan that was deployed with this version. The error lists every problem, without any names (PLAN-1).
pub fn plan(env: &Env) -> std::result::Result<PlanFile, String> {
    let text = env.var("PLAN").map_err(|error| error.to_string())?.to_string();
    plan_file::read(&text).map_err(|problems| {
        let problems: Vec<_> = problems.iter().map(ToString::to_string).collect();
        problems.join("; ")
    })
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

/// The storage key of a line of the history. Fixed-width numbers, so that storage order is the order of the history.
fn line_key(line: u64) -> String {
    format!("line:{line:020}")
}

/// Several values that are stored in one change.
fn changes(values: [(String, Vec<u64>); 2]) -> Result<Object> {
    let changes = Object::new();
    for (name, numbers) in values {
        let numbers = numbers.into_iter().map(to_store).collect::<Result<Array>>()?;
        Reflect::set(&changes, &name.into(), &numbers)?;
    }
    Ok(changes)
}

struct CloudflareHost<'a> {
    storage: Storage,
    env: &'a Env,
    alive_ms: &'a Cell<u64>,
    key: String,
    object_id: String,
    /// The text of the request that is handled, and who the current plan contacts. Private, so neither goes into a log.
    opening: Option<(String, Vec<String>)>,
    /// Who answers in this request, as the earlier messages will show it.
    who: String,
    chats: OnceCell<BTreeMap<String, i64>>,
    /// Whether this event has changed the storage already.
    changed: Cell<bool>,
}

impl CloudflareHost<'_> {
    /// The storage, to change something in it.
    fn changing(&self) -> Result<&Storage> {
        refusing(&self.key)?;
        self.changed.set(true);
        Ok(&self.storage)
    }

    async fn saved(&self) -> Result<Option<Saved>> {
        // storage
        let Some(numbers) = self.storage.get::<Vec<u64>>("alert").await? else {
            return Ok(None);
        };
        let damaged = || Error::RustError("the saved alert is unreadable".into());
        Saved::read(&numbers).map(Some).ok_or_else(damaged)
    }

    /// Whether this request would start an alert that no one can get. If the list of people can't be read, the alert is
    /// accepted, because it is read again for each message.
    async fn reaches_nobody(&self) -> Result<bool> {
        let Some((_, names)) = &self.opening else {
            return Ok(false);
        };
        // storage
        if matches!(self.load().await?, Some((alert, _)) if alert.status == Status::Open) {
            return Ok(false);
        }
        Ok(self.chats(names).await.is_ok_and(BTreeMap::is_empty)) // others
    }

    /// The alert and its latest history, as the sender sees them (SEND-3).
    async fn describe(&self) -> Result<Response> {
        // storage
        let Some(Saved { alert, .. }) = self.saved().await? else {
            return Response::error("not found", 404);
        };
        let found = self
            .storage
            .list_with_options(ListOptions::new().prefix("line:").reverse(true).limit(MOST_LINES))
            .await?; // storage
        let mut history = Vec::new();
        for value in found.values() {
            let numbers: Option<Vec<u64>> = Array::from(&value?).iter().map(|value| number(&value)).collect();
            // A damaged line must not hide the rest of the alert.
            let line = numbers.and_then(|numbers| Line::read(&numbers));
            history.push(line.map_or_else(|| "null".into(), |line| line.json()));
        }
        history.reverse();
        let status = status_name(alert.status);
        let Place { round, step } = alert.place;
        let history = history.join(",");
        // Only a damaged alert has none. As JSON, so that no text can break the answer.
        let text = self.storage.get::<String>("text").await?; // storage
        let text = text.map_or(Ok("null".into()), |text| JSON::stringify(&text.into()))?;
        Response::ok(format!(
            r#"{{"status":"{status}","round":{round},"step":{step},"text":{text},"history":[{history}]}}"#
        ))
    }

    /// The chat numbers of everyone in the alert's plan who has connected. Asked once in each run.
    async fn chats(&self, names: &[String]) -> Result<&BTreeMap<String, i64>> {
        if self.chats.get().is_none() {
            if cfg!(feature = "test-faults") && self.key.starts_with("slow-people-") && self.opening.is_none() {
                // As if the list of people were slow, so that something else can happen during a run (SIM-2).
                self.log("held back", "");
                Delay::from(Duration::from_secs(3)).await; // others
            }
            // others
            let found = telegram_object::chats(self.env, names).await?;
            // Nothing else can have set it to something different.
            let _ = self.chats.set(found);
        }
        Ok(self.chats.get_or_init(BTreeMap::new))
    }

    async fn names(&self) -> Result<Vec<String>> {
        Ok(stored(&self.storage, "names").await?.unwrap_or_default()) // storage
    }

    async fn text(&self) -> Result<String> {
        Ok(self.storage.get("text").await?.unwrap_or_default()) // storage
    }

    /// Sends the message of a step, saves where it went, and says whether Telegram took it. `None` means that the
    /// alert moved on, so nothing was sent.
    async fn contact_step(&self, place: Place) -> Result<Option<bool>> {
        // storage
        let names = self.names().await?;
        // others
        let chats = self.chats(&names).await?;
        // Read again, because someone can have answered while this waited for the list of people (ENG-4).
        let saved = self.load().await?; // storage
        if !saved.is_some_and(|(alert, _)| alert.status == Status::Open && alert.place == place) {
            return Ok(None);
        }
        let Some(&chat) = name_at(&names, place.step).and_then(|name| chats.get(name)) else {
            // Without the name, because it is private. The plan says who the step is for (TEL-6).
            self.log("not connected", &format!("step {}", place.step));
            return Ok(Some(false));
        };
        let call = telegram::alert(
            chat,
            &self.key,
            &self.text().await?, // storage
            self.button(place, Answer::Resolve)?,
        );
        // others
        let Some(answer) = self.send(call).await else {
            return Ok(Some(false));
        };
        let Some(message_id) = taken(200, &answer) else {
            self.log("not sent", "the answer isn't clear");
            return Ok(Some(false));
        };
        let message = [chat, message_id, place.step.into()];
        let saved = match self.changing() {
            Ok(storage) => storage.put(&message_key(place), message).await, // storage
            Err(error) => Err(error),
        };
        if saved.is_err() {
            // It was sent, and trying again would send it twice. It only won't show who answered.
            self.log("message not saved", "");
        }
        Ok(Some(true))
    }

    /// Sends the last message to everyone who hasn't taken it, and says whether all of them have it now, or it isn't
    /// due any more (PLAN-5).
    async fn tell_everyone(&self) -> Result<bool> {
        let names = self.names().await?; // storage
        let chats = self.chats(&names).await?; // others
        let mut told: Vec<String> = stored(&self.storage, "told").await?.unwrap_or_default(); // storage
        let text = self.text().await?; // storage
        for name in names.iter().collect::<BTreeSet<_>>() {
            let Some(&chat) = chats.get(name).filter(|_| !told.contains(name)) else {
                continue;
            };
            // Read again each time, because the same key can have started a new round while this waited (PLAN-5).
            // storage
            if self.last_message_until().await?.is_none() {
                return Ok(true);
            }
            let call = telegram::unanswered(chat, &self.key, &text);
            let answer = self.send(call).await; // others
            if answer.is_some_and(|answer| taken(200, &answer).is_some()) {
                told.push(name.clone());
                // After each one, so that a stop doesn't repeat it for those who have it.
                let told = serde_json::to_string(&told)?;
                self.changing()?.put("told", told).await?; // storage
            }
        }
        let missing = names.iter().filter(|name| !chats.contains_key(*name)).count();
        if missing > 0 {
            self.log("not connected", "someone in the plan can't get the last message");
        }
        Ok(names.iter().all(|name| told.contains(name)))
    }

    /// Changes the next earlier messages, and returns how many it tried.
    ///
    /// shortcut: each one is tried once, so a message that Telegram refuses to change keeps its buttons, and they
    /// say that the alert is over. Try again if that confuses people.
    async fn show_answers(&self, most: u32) -> Result<u32> {
        // storage
        let Some((who, data)) = stored::<(String, String)>(&self.storage, "answer").await? else {
            return Ok(0);
        };
        // The answer that counted, and the step whose message comes next.
        let next = Button::read(&data).ok_or_else(|| Error::RustError("the saved answer can't be read".into()))?;
        let round = next.place.round;
        let (prefix, start) = (message_prefix(round), message_key(next.place));
        let options = ListOptions::new().prefix(&prefix).start(&start).limit(most as usize);
        let found = self.storage.list_with_options(options).await?; // storage
        let mut messages = Vec::new();
        for value in found.values() {
            let numbers: Vec<_> = Array::from(&value?).iter().filter_map(|value| number(&value)).collect();
            if let [chat, message_id, step] = numbers[..] {
                let place = Place {
                    round,
                    step: u32::try_from(step).unwrap_or_default(),
                };
                messages.push((
                    chat.cast_signed(),
                    message_id.cast_signed(),
                    self.button(place, next.answer)?,
                ));
            }
        }
        // Before they are sent, so that a second answer that comes meanwhile starts from the first message again.
        match messages.last() {
            Some((.., last)) if found.size() == most => {
                let step = last.place.step.saturating_add(1);
                let next = self.button(Place { round, step }, next.answer)?;
                let answer = serde_json::to_string(&(&who, next.write()))?;
                self.changing()?.put("answer", answer).await?; // storage
            }
            _ => {
                self.storage.delete("answer").await?; // storage
            }
        }
        let text = self.text().await?; // storage
        for (chat, message_id, button) in messages {
            let call = telegram::answered(chat, message_id, &self.key, &text, &who, button);
            self.send(call).await; // others
        }
        Ok(found.size())
    }

    /// Handles a button that someone pressed (TEL-2, TEL-3). `body` is what Telegram sent.
    async fn press(&mut self, body: &str) -> Result<Response> {
        let Some(Update::Press {
            query,
            person,
            button: Some(button),
        }) = read_update(body)
        else {
            return Response::error("not a button", 400);
        };
        // storage
        let names = self.names().await?;
        // First, because another event can change the alert while this waits.
        let chats = self.chats(&names).await?.clone(); // others
        let saved = self.load().await?; // storage
        let saved = saved.as_ref().map(|(alert, plan)| (*alert, plan));
        let people: Vec<_> = chats.values().copied().collect();
        let outcome = telegram::press(saved, &people, person, button);
        if let Outcome::Counts(answer) = outcome {
            let who = chats.into_iter().find(|(_, chat)| *chat == person);
            self.who = who.map_or_default(|(name, _)| name);
            let now_ms = self.now_ms();
            let round = button.place.round;
            handle(self, None, Event::Answered { round, answer, now_ms }).await?; // others
            report(self).await?; // others
        }
        // The answer is saved, so nothing that goes wrong here may undo it.
        tell(self.env, &self.key, telegram::reply(&query, outcome)).await; // others
        Response::ok("")
    }

    /// Sends something to Telegram during a run, and shows that the run is alive. It can take ten seconds each time.
    async fn send(&self, call: telegram::Call) -> Option<String> {
        self.alive_ms.set(self.now_ms());
        tell(self.env, &self.key, call).await // others
    }

    fn button(&self, place: Place, answer: Answer) -> Result<Button> {
        let unreadable = || Error::RustError("the object's ID isn't 64 hexadecimal digits".into());
        Button::new(&self.object_id, place, answer).ok_or_else(unreadable)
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
        Ok(self.saved().await?.map(|saved| (saved.alert, saved.plan))) // storage
    }

    async fn save(&self, alert: Alert, plan: &Plan, entry: Entry, at: Place) -> Result<()> {
        let before = self.saved().await?; // storage
        let lines = before.map_or(0, |saved| saved.lines);
        let at_ms = self.now_ms();
        let ended = alert.status == Status::Unanswered;
        let saved = Saved {
            alert,
            plan: plan.clone(),
            // A new round drops the last message of the one before, which would say that nobody is contacted.
            last_message_until_ms: ended.then(|| at_ms.saturating_add(LAST_MESSAGE_FOR_MS)),
            lines: lines.saturating_add(1),
            changed_ms: if cfg!(feature = "test-faults") && self.key.starts_with("old-") {
                // Two seconds are left of the 30 days.
                at_ms.saturating_sub(KEEP_MS - 2_000)
            } else {
                at_ms
            },
        };
        let line = Line { at_ms, entry, at };
        let changes = changes([("alert".to_owned(), saved.write()), (line_key(lines), line.write())])?;
        let keep = |name: &str, text: &str| Reflect::set(&changes, &name.into(), &text.into());
        match (entry, &self.opening) {
            // Only a request brings a text and a plan. A round that comes back by itself keeps those it had (PLAN-2).
            (Entry::Opened, Some((text, names))) => {
                keep("key", &self.key)?;
                keep("text", text)?;
                keep("names", &serde_json::to_string(names)?)?;
            }
            (Entry::Acknowledged | Entry::Resolved, _) => {
                let answer = if entry == Entry::Resolved {
                    Answer::Resolve
                } else {
                    Answer::Acknowledge
                };
                let first = Place { step: 0, ..alert.place };
                let shown = (&self.who, self.button(first, answer)?.write());
                keep("answer", &serde_json::to_string(&shown)?)?;
            }
            _ => {}
        }
        if ended {
            // Nobody has the last message of this round yet.
            keep("told", "[]")?;
        }
        // One call, so all of it is stored or nothing is (SEND-5).
        self.changing()?.put_multiple_raw(changes).await?; // storage
        if cfg!(feature = "test-faults") && self.key.starts_with("damaged-") && saved.alert.sent {
            self.storage.put("alert", [0]).await?; // storage
        }
        self.storage.sync().await?; // others
        if cfg!(feature = "test-faults") && self.key.starts_with("repeat-") && entry == Entry::TimedOut && at.step == 0
        {
            // A plain message, because Wrangler 4.177.0 crashes on Windows when it prints an error
            // whose stack has a WebAssembly frame.
            return Err(Error::JsError("deliberate failure after saving".into()));
        }
        Ok(())
    }

    async fn note(&self, entry: Entry, at: Place) -> Result<()> {
        // storage
        let Some(mut saved) = self.saved().await? else {
            return Ok(());
        };
        let line = Line {
            at_ms: self.now_ms(),
            entry,
            at,
        };
        let name = line_key(saved.lines);
        saved.lines = saved.lines.saturating_add(1);
        self.changing()?
            .put_multiple_raw(changes([("alert".to_owned(), saved.write()), (name, line.write())])?)
            .await // storage
    }

    async fn set_timer(&self, timer: Timer, due_ms: u64) -> Result<()> {
        // Not synced: another request could run during that wait, before the alert is saved. Cloudflare keeps
        // the order of changes, and holds back every answer and message until they are stored.
        self.changing()?.put(&timer_key(timer), due_ms).await // storage
    }

    async fn remove_timer(&self, timer: Timer) -> Result<()> {
        self.storage.delete(&timer_key(timer)).await.map(|_| ()) // storage
    }

    async fn timers(&self) -> Result<Vec<(u64, Timer)>> {
        let found = self
            .storage
            .list_with_options(ListOptions::new().prefix("timer:"))
            .await?; // storage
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
            return refusing(&self.key);
        }
        let set = self.storage.get_alarm().await?.and_then(|set| u64::try_from(set).ok()); // storage
        let now_ms = self.now_ms();
        let choose = if self.changed.get() { alarm_at } else { first_alarm_at };
        if let Some(at_ms) = choose(set, at_ms, now_ms) {
            let wait = Duration::from_millis(at_ms.saturating_sub(now_ms));
            self.changing()?.set_alarm(wait).await?; // storage
        }
        Ok(())
    }

    async fn list_open(&self, due_ms: Option<u64>) -> Result<()> {
        let key = &self.key;
        // No other event can run between this and the read that `due_ms` comes from, so they belong together.
        let saved = self.saved().await?; // storage
        let lines = saved.as_ref().map_or(0, |saved| saved.lines);
        let version = version(saved.map(|saved| saved.alert), lines, self.now_ms());
        // After a question mark, because a list that still runs the release before reads only the path (FAIL-6).
        let (method, path) = due_ms.map_or((Method::Delete, format!("/{key}/?{version}")), |due_ms| {
            (Method::Put, format!("/{key}/{due_ms}?{version}"))
        });
        let request = Request::new(&format!("https://object{path}"), method)?;
        let reply = open_alerts::list(self.env)?.fetch_with_request(request).await?; // others
        match reply.status_code() {
            200 => Ok(()),
            status => Err(Error::RustError(format!("the list of open alerts answered {status}"))),
        }
    }

    async fn contact(&self, place: Place) -> Option<bool> {
        self.contact_step(place)
            .await // others
            .unwrap_or_else(|error| {
                self.log("not sent", &error.to_string());
                Some(false)
            })
    }

    async fn show_answer(&self, most: u32) -> u32 {
        // others
        self.show_answers(most).await.unwrap_or_else(|error| {
            self.log("answer not shown", &error.to_string());
            0
        })
    }

    async fn last_message_until(&self) -> Result<Option<u64>> {
        Ok(self.saved().await?.and_then(|saved| saved.last_message_until_ms)) // storage
    }

    async fn send_last_message(&self) -> bool {
        // others
        self.tell_everyone().await.unwrap_or_else(|error| {
            self.log("last message not sent", &error.to_string());
            false
        })
    }

    async fn last_message_done(&self) -> Result<()> {
        // storage
        if let Some(mut saved) = self.saved().await? {
            saved.last_message_until_ms = None;
            self.changing()?.put("alert", saved.write()).await?; // storage
        }
        Ok(())
    }

    async fn changed_ms(&self) -> Result<Option<u64>> {
        Ok(self.saved().await?.map(|saved| saved.changed_ms)) // storage
    }

    async fn delete(&self) -> Result<()> {
        // Everything, and not a list of names, so that private text never stays because someone forgot its name.
        self.storage.delete_all().await?; // storage
        if cfg!(feature = "test-faults") {
            let left = self.storage.list().await?.size(); // storage
            self.log("deleted", &format!("{left} left"));
        }
        Ok(())
    }
}
