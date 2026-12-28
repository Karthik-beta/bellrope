//! Everything that one alert's object does, whoever asks for it. `engine_object.rs` connects it to Cloudflare.

use crate::outside::{
    failed, json, refusing, stored, stored_text, unreadable, Failure, Listing, Others, Storage, Value,
};
use crate::pager::{
    alarm_at, busy, first_alarm_at, handle, report, retry_at, wake, Host, KEEP_MS, LAST_MESSAGE_FOR_MS, RETRY_MS,
};
use crate::plan_file::{name_at, PlanFile};
use crate::saved::{
    message_key, message_prefix, read_message, read_timer_key, status_name, timer_key, version, write_message, Line,
    Saved,
};
use crate::telegram::{self, read_update, taken, Button, Outcome, Update, DAMAGED};
use bellrope_core::engine::{Alert, Answer, Entry, Event, Place, Plan, Status, Timer};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

/// The most lines of history in one answer. The longest plan writes fewer in one round. Without a limit, a key that is
/// used all day would cost more to read each time.
const MOST_LINES: usize = if cfg!(feature = "test-faults") { 20 } else { 400 };

/// What a message says when its own text is no longer stored.
const EARLIER: &str = "This was an earlier alert.";

/// How long the alarm of a damaged alert waits. Trying again can't repair it, and each try costs a stored row. The check
/// each minute still wakes it while it is open, so it goes on soon after a version that can read it (FAIL-8).
const DAMAGED_MS: u64 = 60 * 60_000;

/// An answer to a request: the HTTP status and the body.
pub type Reply = (u16, String);

/// The saved alert, unless it is damaged.
fn read_alert(value: &Value) -> Option<Saved> {
    match value {
        Value::Numbers(numbers) => Saved::read(numbers),
        _ => None,
    }
}

/// One alert, while it handles one event.
pub struct OneAlert<'a, S, O> {
    /// The alert's own storage.
    pub storage: &'a S,
    /// The other parts that it calls.
    pub others: &'a O,
    /// The last sign of life of the run that sends messages, or zero. A stop forgets it, and the run too.
    pub alive_ms: &'a Cell<u64>,
    /// The alert's key. It comes from the request or from storage, and not from the object. An object that a button wakes
    /// by its ID doesn't know its name, and nothing tells it later.
    pub key: String,
    /// The ID of the alert's object, for its buttons.
    pub object_id: String,
    /// The text of the request that is handled, and who the current plan contacts. Private, so neither goes into a log.
    opening: Option<(String, Vec<String>)>,
    /// Who answers in this request, as the earlier messages will show it.
    who: String,
    /// The people that were looked up, and who of them has connected in which chat.
    chats: RefCell<(Vec<String>, BTreeMap<String, i64>)>,
    /// Whether this event has changed the storage already.
    changed: Cell<bool>,
}

impl<'a, S: Storage, O: Others> OneAlert<'a, S, O> {
    /// The alert with this key.
    pub fn new(storage: &'a S, others: &'a O, alive_ms: &'a Cell<u64>, key: String, object_id: String) -> Self {
        Self {
            storage,
            others,
            alive_ms,
            key,
            object_id,
            opening: None,
            who: "the sender".into(),
            chats: RefCell::default(),
            changed: Cell::new(false),
        }
    }

    /// A sender sent the key with a text. `plan` is the one that is deployed now, or what is wrong with it.
    ///
    /// # Errors
    ///
    /// If anything fails before the alert is safe. Nothing is accepted then.
    pub async fn receive(&mut self, text: String, plan: Result<PlanFile, String>) -> Result<Reply, Failure> {
        let plan = match plan {
            Ok(PlanFile { plan, names }) => {
                self.opening = Some((text, names));
                Some(plan)
            }
            // An open alert goes on with the plan it started with (PLAN-2), so its key still joins it (SEND-2).
            // storage
            Err(_) if matches!(self.load().await?, Some((alert, _)) if alert.status == Status::Open) => None,
            Err(error) => {
                self.others.log("bad plan", &error);
                return Ok((500, format!("the plan is wrong, so nothing was accepted: {error}")));
            }
        };
        // others
        if let Some(why) = self.reaches_nobody().await? {
            self.others.log("not accepted", why);
            return Ok((500, format!("{why}, so nothing was accepted")));
        }
        let now_ms = self.now_ms();
        handle(self, plan.as_ref(), Event::Received { now_ms }).await?; // others
        self.reported().await // others
    }

    /// A sender says that the problem is over.
    ///
    /// # Errors
    ///
    /// If the answer can't be saved.
    pub async fn resolve(&self) -> Result<Reply, Failure> {
        // storage
        if let Some((alert, _)) = self.load().await? {
            let round = alert.place.round;
            let now_ms = self.now_ms();
            let answer = Answer::Resolve;
            // others
            handle(self, None, Event::Answered { round, answer, now_ms }).await?;
        }
        self.reported().await // others
    }

    /// Before the answer, so that nothing is accepted that only one mechanism knows (KEEP-2).
    async fn reported(&self) -> Result<Reply, Failure> {
        loop {
            let told = self.round().await?; // storage
            report(self).await?; // others

            // Another request can have started a new round meanwhile, and its own call to the list can have failed.
            // storage
            if self.round().await? == told {
                return self.describe().await; // storage
            }
        }
    }

    async fn round(&self) -> Result<Option<u64>, Failure> {
        Ok(self.load().await?.map(|(alert, _)| alert.place.round)) // storage
    }

    /// The alarm went off.
    ///
    /// # Errors
    ///
    /// Only if the alarm can't be set again.
    pub async fn alarm(&self) -> Result<(), Failure> {
        // Cloudflare gives up on an alarm that fails six times, so this never leaves it to Cloudflare.
        // others
        let next = match self.run().await {
            Ok(next) => next,
            Err(error) => {
                self.others.log("alarm failed", &error.to_string());
                // storage
                Some(match self.storage.get("alert").await {
                    Ok(Some(alert)) if read_alert(&alert).is_none() => self.now_ms().saturating_add(DAMAGED_MS),
                    _ => retry_at(self).await, // storage
                })
            }
        };
        if let Some(due_ms) = next {
            self.wake_by(due_ms).await?; // storage
        }
        Ok(())
    }

    /// The check each minute found this alert late. This doesn't rely on the alarm, which may be what failed.
    ///
    /// # Errors
    ///
    /// If the run fails. The next check repeats it.
    pub async fn woken(&self) -> Result<(), Failure> {
        // others
        if let Some(due_ms) = self.run().await? {
            self.wake_by(due_ms).await?; // storage
        }
        Ok(())
    }

    /// Does what the alert needs, and returns when to wake again. The alarm and the check each minute can both ask for
    /// it, and a slow channel makes a run longer than a minute. So the second one only looks again later.
    async fn run(&self) -> Result<Option<u64>, Failure> {
        let now_ms = self.now_ms();
        if busy(self.alive_ms.get(), now_ms) {
            return Ok(Some(now_ms.saturating_add(RETRY_MS)));
        }
        self.alive_ms.set(now_ms);
        let next = wake(self).await; // others
        self.alive_ms.set(0);
        next
    }

    /// The storage, to change something in it.
    fn changing(&self) -> Result<&S, Failure> {
        refusing(&self.key, self.now_ms())?;
        self.changed.set(true);
        Ok(self.storage)
    }

    async fn saved(&self) -> Result<Option<Saved>, Failure> {
        // storage
        let Some(alert) = self.storage.get("alert").await? else {
            return Ok(None);
        };
        read_alert(&alert).map_or_else(|| failed("the saved alert is unreadable"), |saved| Ok(Some(saved)))
    }

    /// Why no one can get the alert that this request would start. If the list of people only gave no answer, the alert
    /// is accepted, because the list is asked again for each message. A damaged one stays damaged (FAIL-12).
    async fn reaches_nobody(&self) -> Result<Option<&'static str>, Failure> {
        let Some((_, names)) = &self.opening else {
            return Ok(None);
        };
        // storage
        if matches!(self.load().await?, Some((alert, _)) if alert.status == Status::Open) {
            return Ok(None);
        }
        // others
        Ok(match self.chats(names).await {
            Ok(chats) => chats.is_empty().then_some("nobody in the plan is connected"),
            Err(Failure(why)) => (why == DAMAGED).then_some(DAMAGED),
        })
    }

    /// What a sender reads about the alert.
    ///
    /// # Errors
    ///
    /// If it can't be read.
    pub async fn describe(&self) -> Result<Reply, Failure> {
        // storage
        let Some((alert, _)) = self.load().await? else {
            return Ok((404, "not found".into()));
        };
        let found = self
            .storage
            .list(Listing {
                prefix: "line:",
                limit: Some(MOST_LINES),
                reverse: true,
                ..Listing::default()
            })
            .await?; // storage
        let line = |(_, value)| match value {
            Value::Numbers(numbers) => Line::read(&numbers),
            _ => None,
        };
        // A damaged line must not hide the rest of the alert.
        let history = found.into_iter().rev().map(line);
        let history: Vec<_> = history
            .map(|line| line.map_or_else(|| "null".into(), |line| line.json()))
            .collect();
        let history = history.join(",");
        let status = status_name(alert.status);
        let Place { round, step } = alert.place;
        // Only a damaged alert has none. As JSON, so that no text can break the answer.
        let text = json(&stored_text(self.storage, "text").await?)?; // storage
        Ok((
            200,
            format!(r#"{{"status":"{status}","round":{round},"step":{step},"text":{text},"history":[{history}]}}"#),
        ))
    }

    /// The chat numbers of these people, if they have connected. Asked once in each run, and again if the alert starts
    /// over with another plan meanwhile.
    async fn chats(&self, names: &[String]) -> Result<BTreeMap<String, i64>, Failure> {
        if self.chats.borrow().0 == names {
            return Ok(self.chats.borrow().1.clone());
        }
        let found = self.others.people(names).await?; // others
        self.chats.replace((names.to_vec(), found.clone()));
        Ok(found)
    }

    async fn names(&self) -> Result<Vec<String>, Failure> {
        Ok(stored(self.storage, "names").await?.unwrap_or_default()) // storage
    }

    async fn text(&self) -> Result<String, Failure> {
        Ok(stored_text(self.storage, "text").await?.unwrap_or_default()) // storage
    }

    /// Sends the message of a step, saves where it went, and says whether Telegram took it. `None` means that the
    /// alert moved on, so nothing was sent.
    async fn contact_step(&self, place: Place) -> Result<Option<bool>, Failure> {
        let names = self.names().await?; // storage
        let chats = self.chats(&names).await?; // others

        // Read again, because someone can have answered while this waited for the list of people (ENG-4).
        let saved = self.load().await?; // storage
        if !saved.is_some_and(|(alert, _)| alert.status == Status::Open && alert.place == place) {
            return Ok(None);
        }
        let Some(&chat) = name_at(&names, place.step).and_then(|name| chats.get(name)) else {
            // Without the name, because it is private. The plan says who the step is for (TEL-6).
            self.others.log("not connected", &format!("step {}", place.step));
            return Ok(Some(false));
        };
        let text = self.text().await?; // storage
        let call = telegram::alert(chat, &self.key, &text, self.button(place, Answer::Resolve)?);
        // others
        let Some(answer) = self.send(call).await else {
            return Ok(Some(false));
        };
        let Some(message_id) = taken(200, &answer) else {
            self.others.log("not sent", "the answer isn't clear");
            return Ok(Some(false));
        };
        let message = write_message(chat, message_id, place.step).map(i64::cast_unsigned);
        let message = vec![(message_key(place), Value::Numbers(message.to_vec()))];
        let saved = match self.changing() {
            Ok(storage) => storage.put(message).await, // storage
            Err(error) => Err(error),
        };
        if saved.is_err() {
            // It was sent, and trying again would send it twice. It only won't show who answered.
            self.others.log("message not saved", "");
        }
        Ok(Some(true))
    }

    /// Sends the last message to everyone who hasn't taken it, and says whether all of them have it now, or it isn't
    /// due any more (PLAN-5).
    async fn tell_everyone(&self) -> Result<bool, Failure> {
        let names = self.names().await?; // storage
        let chats = self.chats(&names).await?; // others
        let mut told: Vec<String> = stored(self.storage, "told").await?.unwrap_or_default(); // storage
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
                let told = Value::Text(json(&told)?);
                self.changing()?.put(vec![("told".into(), told)]).await?; // storage
            }
        }
        let missing = names.iter().filter(|name| !chats.contains_key(*name)).count();
        if missing > 0 {
            self.others
                .log("not connected", "someone in the plan can't get the last message");
        }
        Ok(names.iter().all(|name| told.contains(name)))
    }

    /// Changes the next earlier messages, and returns how many it tried.
    ///
    /// shortcut: each one is tried once, so a message that Telegram refuses to change keeps its buttons, and they
    /// say that the alert is over. Try again if that confuses people.
    async fn show_answers(&self, most: u32) -> Result<u32, Failure> {
        // storage
        let Some((who, data)) = stored::<(String, String)>(self.storage, "answer").await? else {
            return Ok(0);
        };
        // The answer that counted, and the step whose message comes next.
        let next = Button::read(&data).map_or_else(|| unreadable("answer"), Ok)?;
        let round = next.place.round;
        let found = self
            .storage
            .list(Listing {
                prefix: &message_prefix(round),
                start: Some(&message_key(next.place)),
                limit: Some(most as usize),
                reverse: false,
            })
            .await?; // storage
        let mut messages = Vec::new();
        for (_, value) in &found {
            let Value::Numbers(numbers) = value else { continue };
            if let Some((chat, message_id, step)) = read_message(numbers) {
                let place = Place {
                    round,
                    step: u32::try_from(step).unwrap_or_default(),
                };
                messages.push((chat, message_id, self.button(place, next.answer)?));
            }
        }
        // Before they are sent, so that a second answer that comes meanwhile starts from the first message again.
        match messages.last() {
            Some((.., last)) if found.len() == most as usize => {
                let step = last.place.step.saturating_add(1);
                let next = self.button(Place { round, step }, next.answer)?;
                let answer = Value::Text(json(&(&who, next.write()))?);
                self.changing()?.put(vec![("answer".into(), answer)]).await?; // storage
            }
            _ => self.storage.delete("answer").await?, // storage
        }
        // A new round can have brought a new text. With that one, the message would say that the new alert is over.
        let now = self.load().await?.map(|(alert, _)| alert.place.round); // storage
        let text = if now == Some(round) {
            self.text().await? // storage
        } else {
            EARLIER.to_owned()
        };
        for (chat, message_id, button) in messages {
            let call = telegram::answered(chat, message_id, &self.key, &text, &who, button);
            self.send(call).await; // others
        }
        Ok(u32::try_from(found.len()).unwrap_or(most))
    }

    /// Handles a button that someone pressed (TEL-2, TEL-3). `body` is what Telegram sent.
    ///
    /// # Errors
    ///
    /// If the answer can't be saved. Telegram then sends the press again.
    pub async fn press(&mut self, body: &str) -> Result<Reply, Failure> {
        let Some(Update::Press {
            query,
            person,
            button: Some(button),
        }) = read_update(body)
        else {
            return Ok((400, "not a button".into()));
        };
        let names = self.names().await?; // storage

        // First, because another event can change the alert while this waits.
        let chats = self.chats(&names).await?; // others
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
        self.others.tell(telegram::reply(&query, outcome)).await; // others
        Ok((200, String::new()))
    }

    /// Sends something to Telegram during a run, and shows that the run is alive. It can take ten seconds each time.
    async fn send(&self, call: telegram::Call) -> Option<String> {
        self.alive_ms.set(self.now_ms());
        self.others.tell(call).await // others
    }

    fn button(&self, place: Place, answer: Answer) -> Result<Button, Failure> {
        Button::new(&self.object_id, place, answer)
            .map_or_else(|| failed("the object's ID isn't 64 hexadecimal digits"), Ok)
    }
}

/// The storage key of a line of the history. Fixed-width numbers, so that storage order is the order of the history.
fn line_key(line: u64) -> String {
    format!("line:{line:020}")
}

impl<S: Storage, O: Others> Host for OneAlert<'_, S, O> {
    type Error = Failure;

    fn now_ms(&self) -> u64 {
        self.storage.now_ms()
    }

    async fn load(&self) -> Result<Option<(Alert, Plan)>, Failure> {
        Ok(self.saved().await?.map(|saved| (saved.alert, saved.plan))) // storage
    }

    async fn save(&self, alert: Alert, plan: &Plan, entry: Entry, at: Place) -> Result<(), Failure> {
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
        let mut changes = vec![
            ("alert".to_owned(), Value::Numbers(saved.write())),
            (line_key(lines), Value::Numbers(line.write())),
        ];
        let mut keep = |name: &str, text: String| changes.push((name.to_owned(), Value::Text(text)));
        match (entry, &self.opening) {
            // Only a request brings a text and a plan. A round that comes back by itself keeps those it had (PLAN-2).
            (Entry::Opened, Some((text, names))) => {
                keep("key", self.key.clone());
                keep("text", text.clone());
                keep("names", json(names)?);
            }
            (Entry::Acknowledged | Entry::Resolved, _) => {
                let answer = if entry == Entry::Resolved {
                    Answer::Resolve
                } else {
                    Answer::Acknowledge
                };
                let first = Place { step: 0, ..alert.place };
                let shown = (&self.who, self.button(first, answer)?.write());
                keep("answer", json(&shown)?);
            }
            _ => {}
        }
        if ended {
            // Nobody has the last message of this round yet.
            keep("told", "[]".into());
        }
        // One call, so all of it is stored or nothing is (SEND-5).
        self.changing()?.put(changes).await?; // storage
        if cfg!(feature = "test-faults") && self.key.starts_with("damaged-") && saved.alert.sent {
            self.storage
                .put(vec![("alert".into(), Value::Numbers(vec![0]))])
                .await?; // storage
        }
        self.storage.sync().await?; // others
        if cfg!(feature = "test-faults") && self.key.starts_with("repeat-") && entry == Entry::TimedOut && at.step == 0
        {
            return failed("deliberate failure after saving");
        }
        Ok(())
    }

    async fn note(&self, entry: Entry, at: Place) -> Result<(), Failure> {
        // storage
        let Some(mut saved) = self.saved().await? else {
            return Ok(());
        };
        let line = Line {
            at_ms: self.now_ms(),
            entry,
            at,
        };
        let line = (line_key(saved.lines), Value::Numbers(line.write()));
        saved.lines = saved.lines.saturating_add(1);
        let alert = ("alert".to_owned(), Value::Numbers(saved.write()));
        self.changing()?.put(vec![alert, line]).await // storage
    }

    async fn set_timer(&self, timer: Timer, due_ms: u64) -> Result<(), Failure> {
        // Not synced: another request could run during that wait, before the alert is saved. Cloudflare keeps
        // the order of changes, and holds back every answer and message until they are stored.
        self.changing()?
            .put(vec![(timer_key(timer), Value::Number(due_ms))])
            .await // storage
    }

    async fn remove_timer(&self, timer: Timer) -> Result<(), Failure> {
        self.storage.delete(&timer_key(timer)).await // storage
    }

    async fn timers(&self) -> Result<Vec<(u64, Timer)>, Failure> {
        let prefix = "timer:";
        let what = Listing {
            prefix,
            ..Listing::default()
        };
        let mut timers = Vec::new();
        // storage
        for (key, value) in self.storage.list(what).await? {
            // A timer that can't be read is an error, because skipping it would lose its alert without a word.
            let (Value::Number(due_ms), Some(timer)) = (value, read_timer_key(&key)) else {
                return failed(format!("unreadable timer {key}"));
            };
            timers.push((due_ms, timer));
        }
        timers.sort_by_key(|(due_ms, _)| *due_ms);
        Ok(timers)
    }

    async fn wake_by(&self, at_ms: u64) -> Result<(), Failure> {
        if cfg!(feature = "test-faults") && self.key.starts_with("lost-") {
            return refusing(&self.key, self.now_ms());
        }
        let set = self.storage.get_alarm().await?; // storage
        let now_ms = self.now_ms();
        let choose = if self.changed.get() { alarm_at } else { first_alarm_at };
        if let Some(at_ms) = choose(set, at_ms, now_ms) {
            self.changing()?.set_alarm(at_ms.saturating_sub(now_ms)).await?; // storage
        }
        Ok(())
    }

    async fn list_open(&self, due_ms: Option<u64>) -> Result<(), Failure> {
        // No other event can run between this and the read that `due_ms` comes from, so they belong together.
        let saved = self.saved().await?; // storage
        let lines = saved.as_ref().map_or(0, |saved| saved.lines);
        let version = version(saved.map(|saved| saved.alert), lines, self.now_ms());
        self.others.tell_list(due_ms, version).await // others
    }

    async fn contact(&self, place: Place) -> Option<bool> {
        self.contact_step(place)
            .await // others
            .unwrap_or_else(|error| {
                self.others.log("not sent", &error.to_string());
                Some(false)
            })
    }

    async fn show_answer(&self, most: u32) -> u32 {
        // others
        self.show_answers(most).await.unwrap_or_else(|error| {
            self.others.log("answer not shown", &error.to_string());
            0
        })
    }

    async fn last_message_until(&self) -> Result<Option<u64>, Failure> {
        Ok(self.saved().await?.and_then(|saved| saved.last_message_until_ms)) // storage
    }

    async fn send_last_message(&self) -> bool {
        // others
        self.tell_everyone().await.unwrap_or_else(|error| {
            self.others.log("last message not sent", &error.to_string());
            false
        })
    }

    async fn last_message_done(&self) -> Result<(), Failure> {
        // storage
        if let Some(mut saved) = self.saved().await? {
            saved.last_message_until_ms = None;
            let saved = Value::Numbers(saved.write());
            self.changing()?.put(vec![("alert".into(), saved)]).await?; // storage
        }
        Ok(())
    }

    async fn changed_ms(&self) -> Result<Option<u64>, Failure> {
        Ok(self.saved().await?.map(|saved| saved.changed_ms)) // storage
    }

    async fn delete(&self) -> Result<(), Failure> {
        // Everything, and not a list of names, so that private text never stays because someone forgot its name.
        self.storage.delete_all().await?; // storage
        if cfg!(feature = "test-faults") {
            let left = self.storage.list(Listing::default()).await?.len(); // storage
            self.others.log("deleted", &format!("{left} left"));
        }
        Ok(())
    }
}
