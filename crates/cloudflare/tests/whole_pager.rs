//! Runs the whole pager in one process, and lets one seed decide what happens and what goes wrong (SIM-3, SIM-4).
//!
//! For half an hour or less, things go wrong. Then the faults stop, and every open alert must go on in time. The checks
//! compare only what senders and people saw. They don't use the engine's own state, except `describe`, which senders read.

mod cloud;

use bellrope_cloudflare::outside::{Failure, Value};
use bellrope_cloudflare::plan_file::{self, PlanFile};
use bellrope_core::engine::Answer;
use cloud::{Cloud, Faults, Message, Seen, Wish};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::rc::Rc;

/// How many seeds run in CI. Fewer would not reach every overlap.
const SEEDS: u64 = 1200;
const MINUTE: u64 = 60_000;
/// When every run starts.
const START_MS: u64 = 1_800_000_000_000;
/// Everyone who connected. `lee` is in some plans, but never connected.
const PEOPLE: [(&str, i64); 3] = [("alex", 101), ("sam", 102), ("kim", 103)];

/// What a message says after its alert has started again.
const EARLIER: &str = "This was an earlier alert.";

/// Every place where other events of an alert can run while a task waits (SIM-2).
const OVERLAPS: [(&str, &str); 15] = [
    ("receive", "people"),
    ("receive", "sync"),
    ("receive", "list"),
    ("resolve", "sync"),
    ("resolve", "list"),
    ("press", "people"),
    ("press", "sync"),
    ("press", "list"),
    ("press", "reply"),
    ("run", "people"),
    ("run", "sync"),
    ("run", "list"),
    ("run", "message"),
    ("run", "last message"),
    ("run", "change"),
];

fn plan(cloud: &Cloud) -> String {
    let mut text = String::new();
    let steps = 1 + cloud.below(4);
    // Someone who is connected comes first, so that the alert is accepted.
    for step in 0..steps {
        let who = if step > 0 && cloud.below(6) == 0 {
            "lee"
        } else {
            PEOPLE[usize::try_from(cloud.below(3)).unwrap()].0
        };
        let wait_s = [10, 20, 60, 300][usize::try_from(cloud.below(4)).unwrap()];
        writeln!(text, "step {who} {wait_s}s").unwrap();
    }
    // At most eight steps in all, so that the most alerts a sender may start is known.
    writeln!(text, "repeat {}", 1 + cloud.below((8 / steps).min(3))).unwrap();
    if cloud.below(3) == 0 {
        writeln!(text, "return after {}m", 2 + cloud.below(20)).unwrap();
    }
    text
}

/// Everyone connects with a code, as they would.
fn connect(cloud: &Rc<Cloud>) {
    for (at, (name, chat)) in (1..).zip(PEOPLE) {
        let (status, code) = cloud.people("/invite", name.into(), [at; 16]);
        assert_eq!((status, code.is_empty()), (200, false));
        let text = |code: &str| {
            format!(
                r#"{{"message":{{"chat":{{"id":{chat},"type":"private"}},"from":{{"id":{chat}}},"text":"/start {code}"}}}}"#
            )
        };
        assert_eq!(cloud.people("/connect", text("wrong"), [0; 16]).0, 404);
        assert_eq!(cloud.people("/connect", text(&code), [0; 16]).0, 200);
        assert_eq!(
            cloud.people("/connect", text(&code), [0; 16]).0,
            404,
            "a code works once"
        );
    }
    assert_eq!(cloud.people("/connect", "{}".into(), [0; 16]).0, 404);
    assert_eq!(cloud.people("/nothing", String::new(), [0; 16]).0, 404);
}

/// A sender sends something, and notes what it is told.
fn ask(cloud: &Rc<Cloud>, sender: &'static str, key: &str, text: Option<String>) {
    let (cloud, key) = (cloud.clone(), key.to_owned());
    cloud.clone().spawn(None, async move {
        let opens = text.is_some();
        cloud.see(Seen::Asked {
            key: key.clone(),
            text: text.clone(),
        });
        let wish = text.map_or(Wish::Resolve, Wish::Receive);
        let answer = cloud.request(sender, &key, wish).await;
        told(&cloud, &key, opens, answer);
    });
}

fn told(cloud: &Cloud, key: &str, sent: bool, answer: Result<(u16, String), Failure>) {
    let key = key.to_owned();
    let Ok((code, body)) = answer else {
        return;
    };
    if code == 429 {
        return cloud.see(Seen::Limited { key });
    }
    if code != 200 {
        return cloud.see(Seen::State {
            key,
            accepted: false,
            status: code.to_string(),
            round: 0,
            step: 0,
            taken: vec![],
        });
    }
    let read: serde_json::Value = serde_json::from_str(&body).unwrap();
    let history = read["history"].as_array().unwrap();
    let taken = history
        .iter()
        .filter(|line| line["what"] == "taken")
        .map(|line| line["round"].as_u64().unwrap());
    cloud.see(Seen::State {
        key,
        accepted: sent,
        status: read["status"].as_str().unwrap().to_owned(),
        round: read["round"].as_u64().unwrap(),
        step: u32::try_from(read["step"].as_u64().unwrap()).unwrap(),
        taken: taken.collect(),
    });
}

type State = (String, u64, u32);

/// Reads every alert, as a sender would, when nothing goes wrong. Returns the status, round and step of each.
fn look(cloud: &Rc<Cloud>, keys: &BTreeSet<String>) -> BTreeMap<String, State> {
    let from = cloud.seen.borrow().len();
    for key in keys {
        let (cloud, key) = (cloud.clone(), key.clone());
        cloud.clone().spawn(None, async move {
            let answer = cloud.request("reader", &key, Wish::Read).await;
            told(&cloud, &key, false, answer);
        });
    }
    cloud.run_until(cloud.now_ms.get() + 200);
    let seen = cloud.seen.borrow();
    let states = seen[from..].iter().filter_map(|(_, seen)| match seen {
        Seen::State {
            key,
            status,
            round,
            step,
            ..
        } => Some((key.clone(), (status.clone(), *round, *step))),
        _ => None,
    });
    states.collect()
}

struct Run {
    cloud: Rc<Cloud>,
    /// Alerts whose record was damaged on purpose. Nothing is expected of them, except that they hurt no other (ENG-9).
    damaged: BTreeSet<String>,
    /// Every plan that was deployed.
    plans: Vec<String>,
    /// How far the clock went back in all, which makes waits longer.
    back_ms: u64,
    /// How far it went forward in all, which gives senders more room.
    ahead_ms: u64,
    /// When the faults stopped.
    calm_ms: u64,
    alarms_kept: bool,
    jumped: bool,
}

/// Sends every alert, at times that the seed chooses.
fn send(cloud: &Rc<Cloud>, count: u64, for_ms: u64) {
    for number in 0..count {
        let key = format!("key-{number}");
        let mut at_ms = cloud.below(for_ms / 2);
        // The sender repeats itself, or sends news about the same key, or says that it is over.
        for turn in 0..=cloud.below(5) {
            let text = (cloud.below(5) > 0 || turn == 0).then(|| format!("text {turn} of {key}"));
            let sender = if number % 2 == 0 { "website" } else { "backup" };
            let key = key.clone();
            if at_ms < for_ms {
                cloud.after(at_ms, move |cloud| ask(cloud, sender, &key, text));
            }
            at_ms += if cloud.below(3) == 0 {
                cloud.below(500)
            } else {
                cloud.below(for_ms / 2)
            };
        }
    }
}

/// What can happen once a minute, besides the faults of single calls.
fn mishap(run: &mut Run, count: u64) {
    let cloud = run.cloud.clone();
    match cloud.below(40) {
        0 => {
            let jump = cloud.below(10 * MINUTE).cast_signed() - (3 * MINUTE).cast_signed();
            cloud.clock_ahead_ms.set(cloud.clock_ahead_ms.get() + jump);
            run.jumped = true;
            run.back_ms += (-jump).max(0).cast_unsigned();
            run.ahead_ms += jump.max(0).cast_unsigned();
            cloud.note(|| format!("the clock jumps by {jump} ms"));
            for object in cloud.objects.borrow().values() {
                // A run then looks as if it was silent for long.
                object.excuses.set(object.excuses.get() + 1);
            }
        }
        1 => {
            // A new version starts, with another plan. Everything that runs stops.
            let plan = plan(&cloud);
            cloud.plan.replace(plan.clone());
            run.plans.push(plan);
            let objects: Vec<_> = cloud.objects.borrow().values().cloned().collect();
            for object in &objects {
                cloud.stop(object);
            }
        }
        2 => {
            let key = format!("key-{}", cloud.below(count));
            let object = cloud.object(&key);
            if let Some(alert) = object.storage.borrow_mut().get_mut("alert") {
                *alert = Value::Unreadable;
                cloud.note(|| format!("the record of {key} is damaged"));
                run.damaged.insert(key);
            };
        }
        3 => {
            let list = cloud.object("the list");
            let mut list = list.storage.borrow_mut();
            if let Some((name, entry)) = list.iter_mut().find(|(name, _)| name.starts_with("open:")) {
                *entry = Value::Unreadable;
                cloud.note(|| format!("the entry {name} is damaged"));
            }
        }
        _ => {}
    }
}

/// Things go wrong for a while. All of it is decided here, by the seed.
fn trouble(seed: u64, watch: bool) -> Run {
    trouble_in(&Cloud::new(seed), watch)
}

fn trouble_in(cloud: &Rc<Cloud>, watch: bool) -> Run {
    let cloud = cloud.clone();
    cloud.timeline.replace(watch.then(Vec::new));
    connect(&cloud);
    let plan = plan(&cloud);
    cloud.plan.replace(plan.clone());
    cloud.checks.set(true);
    cloud.after(cloud.below(MINUTE), Cloud::check);
    // Each kind of fault happens in half of the runs, so that one doesn't always hide another.
    let some = |most: u64| if cloud.below(2) == 0 { 0 } else { 1 + cloud.below(most) };
    let faults = Faults {
        stop: some(40),
        lose_alarm: some(500),
        repeat_alarm: some(300),
        lose_call: some(100),
        lose_answer: some(100),
        delay_call: some(500),
        hang_call: some(100),
        refuse_message: some(500),
        hide_message: some(200),
        refuse_change: 0,
    };
    let refuse_change = some(200);
    let quiet = cloud.quiet.get();
    let faults = if quiet { Faults::default() } else { faults };
    cloud.presses.set(cloud.below(400));
    let many = match cloud.below(20) {
        0 => 90,
        1..5 => 20,
        _ => 5,
    };
    let count = 1 + cloud.below(many);
    let start_ms = cloud.now_ms.get();
    let for_ms = (3 + cloud.below(27)) * MINUTE;
    let mut run = Run {
        cloud: cloud.clone(),
        damaged: BTreeSet::new(),
        plans: vec![plan],
        back_ms: 0,
        ahead_ms: 0,
        calm_ms: 0,
        alarms_kept: faults.lose_alarm == 0,
        jumped: false,
    };
    send(&cloud, count, for_ms);
    // Every minute, the faults can change, and other things happen.
    cloud.faults.set(faults);
    for minute in 1..=for_ms / MINUTE {
        cloud.run_until(start_ms + minute * MINUTE);
        // A time in which nothing can be written, as when the store is full or the day's limit is used up.
        let refuse_change = match cloud.below(10) {
            _ if quiet => 0,
            0 => 1000,
            1..4 => refuse_change,
            // An outage often lasts longer than a minute.
            4..8 if cloud.outage.get() > 0 => 1000,
            _ => 0,
        };
        cloud.refuse(refuse_change == 1000, minute);
        cloud.faults.set(Faults {
            refuse_change,
            ..faults
        });
        if !quiet {
            mishap(&mut run, count);
        }
    }
    cloud.note(|| "the faults stop".into());
    cloud.refuse(false, 0);
    cloud.faults.set(Faults::default());
    cloud.presses.set(0);
    run.calm_ms = cloud.now_ms.get();
    run
}

/// What was seen of one alert so far.
#[derive(Default)]
struct Story {
    /// What the sender sent, and whether it ever said that the problem is over.
    texts: BTreeSet<String>,
    resolves: bool,
    /// The rounds that someone was told are over, and those that somebody ended.
    ended: BTreeSet<u64>,
    answered: BTreeSet<u64>,
    newest: u64,
    /// The newest round that was known after each event.
    rounds: Vec<(usize, u64)>,
    /// How often Telegram took the message of each step. Zero means that it was only tried.
    steps: BTreeMap<(u64, u32), usize>,
    /// The plans that fit the messages of a round, and the text they had.
    plans: BTreeMap<u64, Vec<PlanFile>>,
    round_texts: BTreeMap<u64, String>,
    /// How many last messages each chat took, and for which round the newest was.
    last_messages: BTreeMap<i64, (usize, u64)>,
    /// The rounds that went on after the faults had stopped.
    calm_rounds: BTreeSet<u64>,
    accepted: bool,
    /// The status, the round and the rounds of the taken messages, as last read.
    end: Option<(String, u64, Vec<u64>)>,
}

impl Story {
    /// Whether every step of a round up to this one had a message, for the people who are connected (ENG-7).
    fn reached(&self, round: u64, before: Option<u32>) -> bool {
        self.plans.get(&round).is_some_and(|plans| {
            plans.iter().any(|file| {
                (0..before.unwrap_or(steps(file)))
                    .all(|step| chat(file, step).is_none() || self.steps.contains_key(&(round, step)))
            })
        })
    }

    /// The pager says how the alert is. If it is over, somebody must have ended it, or everybody was asked.
    fn state(&mut self, run: &Run, key: &str, status: &str, round: u64) -> Result<(), String> {
        self.newest = self.newest.max(round);
        let pressed = run.cloud.pressed.borrow();
        let by_person = |answer: Answer| {
            pressed.iter().any(|(of, button, person)| {
                let known = PEOPLE.iter().any(|(_, chat)| chat == person);
                of == key && known && button.place.round == round && button.answer == answer
            })
        };
        let true_answer = match status {
            "acknowledged" => by_person(Answer::Acknowledge),
            "resolved" => self.resolves || by_person(Answer::Resolve),
            _ => true,
        };
        that(true_answer, || {
            format!("round {round} is {status}, but nobody did that (TEL-1)")
        })?;
        if ["acknowledged", "resolved"].contains(&status) {
            self.answered.insert(round);
        }
        if ["acknowledged", "resolved", "unanswered"].contains(&status) {
            self.ended.insert(round);
        }
        Ok(())
    }

    /// A message leaves. It must be true at that moment, and go to the right person.
    fn message(&mut self, run: &Run, at_ms: u64, message: &Message, blind: bool) -> Result<(), String> {
        let text = self.texts.iter().find(|text| message.text.starts_with(*text)).cloned();
        let text = text.ok_or_else(|| format!("nobody sent this text: {:?}", message.text))?;
        let later = [text.as_str(), EARLIER]
            .iter()
            .any(|text| message.now_says.starts_with(text));
        that(later && message.text.contains(&message.key), || {
            format!("a message says something else later: {:?}", message.now_says)
        })?;
        let Some((round, step)) = message.place else {
            return self.last_message(message, &text, blind);
        };
        that(self.ended.range(round..).next().is_none(), || {
            format!("round {round}, step {step}: a message leaves after someone saw that it is over (ENG-4)")
        })?;
        self.newest = self.newest.max(round);
        let first = self.round_texts.entry(round).or_insert_with(|| text.clone());
        that(*first == text, || format!("round {round} has two texts"))?;
        let plans = self.plans.entry(round).or_insert_with(|| run.files());
        plans.retain(|file| step < steps(file) && chat(file, step) == Some(message.chat));
        that(!plans.is_empty(), || {
            format!("round {round}, step {step}: a message to the wrong person")
        })?;
        *self.steps.entry((round, step)).or_default() += usize::from(message.taken);
        that(blind || self.reached(round, Some(step)), || {
            format!("round {round}: someone before step {step} is skipped (ENG-7)")
        })?;
        if at_ms > run.calm_ms {
            self.calm_rounds.insert(round);
        }
        Ok(())
    }

    fn last_message(&mut self, message: &Message, text: &str, blind: bool) -> Result<(), String> {
        let round = self.newest;
        // If the list of people can't be read, a newer round can pass without anyone seeing it.
        that(blind || !self.answered.contains(&round), || {
            format!("round {round}: the last message says that nobody answered, but somebody did (PLAN-5)")
        })?;
        that(blind || self.reached(round, None), || {
            format!("round {round}: the last message leaves before every step had its message (PLAN-5)")
        })?;
        // The text says which alert is meant.
        let mut meant = self.round_texts.iter().filter(|(_, of)| *of == text);
        that(blind || meant.any(|(round, _)| self.reached(*round, None)), || {
            format!("the last message is about {text:?}, which didn't have every message yet (PLAN-5)")
        })?;
        if message.taken {
            let told = self.last_messages.entry(message.chat).or_default();
            *told = (told.0 + 1, round);
        }
        Ok(())
    }

    /// Whether the whole story is right, after everything ended. A message can come twice if something went wrong
    /// (ENG-5), but never more often than that.
    fn over(&self, run: &Run, key: &str, excuses: usize, blind: usize) -> Result<(), String> {
        for ((round, step), taken) in &self.steps {
            that(*taken <= 1 + excuses, || {
                format!("round {round}, step {step}: the message came {taken} times, and {excuses} things went wrong (ENG-5)")
            })?;
        }
        // A round whose people could never be looked up has no other message, and maybe nobody saw it.
        let known: BTreeSet<_> = self
            .rounds
            .iter()
            .map(|(_, round)| *round)
            .filter(|round| *round > 0)
            .collect();
        let rounds = known.len() + blind;
        for (chat, (count, _)) in &self.last_messages {
            that(*count <= rounds + excuses, || {
                format!("{chat} got {count} last messages for {rounds} rounds, and {excuses} things went wrong (ENG-5)")
            })?;
        }
        if !self.accepted {
            return Ok(());
        }
        let (status, round, taken) = self.end.as_ref().ok_or("nobody can read it at the end")?;
        that(status != "404" && *round >= self.newest, || {
            format!(
                "it was accepted, and round {} was seen, but it ends as {status} in round {round}",
                self.newest
            )
        })?;
        that(status != "open" || !run.accepted(key, *round), || {
            "it never ended".into()
        })?;
        // It is tried for an hour, which is longer than the trouble lasts, unless the clock jumps.
        if status == "unanswered" && (self.calm_rounds.contains(round) || !run.jumped) {
            let has = |chat: i64| self.last_messages.get(&chat).is_some_and(|told| told.1 == *round);
            let everyone = |file: &PlanFile| (0..steps(file)).filter_map(|step| chat(file, step)).all(has);
            that(
                self.plans.get(round).is_none_or(|plans| plans.iter().any(everyone)),
                || format!("round {round}: someone never got the last message (PLAN-5)"),
            )?;
        }
        for round in self.plans.keys().filter(|_| excuses == 0) {
            let took: usize = self
                .steps
                .range((*round, 0)..=(*round, u32::MAX))
                .map(|(_, taken)| taken)
                .sum();
            let noted = taken.iter().filter(|of| *of == round).count();
            that(took == noted, || {
                format!("round {round}: {took} messages were taken, and the history has {noted} (ENG-8)")
            })?;
        }
        Ok(())
    }
}

fn steps(file: &PlanFile) -> u32 {
    u32::try_from(file.plan.waits_ms.len()).unwrap()
}

/// Whom a plan names for a step, if they are connected.
fn chat(file: &PlanFile, step: u32) -> Option<i64> {
    let name = &file.names[step as usize % file.names.len()];
    PEOPLE.iter().find(|(known, _)| known == name).map(|(_, chat)| *chat)
}

fn that(rule: bool, why: impl FnOnce() -> String) -> Result<(), String> {
    if rule {
        Ok(())
    } else {
        Err(why())
    }
}

impl Run {
    fn files(&self) -> Vec<PlanFile> {
        self.plans.iter().map(|plan| plan_file::read(plan).unwrap()).collect()
    }

    /// Whether a sender was told that this round is safe. A round whose sender got no answer may be saved, but nothing is
    /// promised about it. Rounds that come back by themselves count, if no request for the key failed.
    fn accepted(&self, key: &str, round: u64) -> bool {
        let accepted = self.cloud.accepted.borrow();
        accepted
            .get(key)
            .is_some_and(|(sent, rounds)| rounds.contains(&round) || (!rounds.is_empty() && rounds.len() == *sent))
    }

    fn keys(&self) -> BTreeSet<String> {
        let seen = self.cloud.seen.borrow();
        let keys = seen.iter().filter_map(|(_, seen)| match seen {
            Seen::Asked { key, .. } => Some(key.clone()),
            _ => None,
        });
        keys.filter(|key| !self.damaged.contains(key)).collect()
    }

    /// Every open alert must end or go on within two minutes, and one more for every 40 late alerts (SIM-4). An
    /// acknowledged alert must come back in time, if every plan says so.
    fn calm(&self, keys: &BTreeSet<String>) -> Result<(), String> {
        let cloud = &self.cloud;
        let slack_ms = (2 + (keys.len() as u64).div_ceil(40)) * MINUTE + self.back_ms;
        let files = self.files();
        let longest_ms = files.iter().flat_map(|file| file.plan.waits_ms.clone()).max().unwrap();
        let returns: Option<Vec<_>> = files.iter().map(|file| file.plan.return_after_ms).collect();
        let return_ms = returns.and_then(|all| all.into_iter().max());
        let mut last: BTreeMap<String, ((usize, State), u64)> = BTreeMap::new();
        let mut waits = true;
        // Everything ends within a day, even three rounds of the longest plan.
        let end_ms = cloud.now_ms.get() + 24 * 60 * MINUTE;
        while waits {
            that(cloud.now_ms.get() < end_ms, || {
                "the pager: it never comes to rest".into()
            })?;
            waits = false;
            for (key, state) in look(cloud, keys) {
                let now_ms = cloud.now_ms.get();
                let sent = cloud
                    .messages
                    .borrow()
                    .iter()
                    .filter(|message| message.key == key)
                    .count();
                let most_ms = match state.0.as_str() {
                    _ if !self.accepted(&key, state.1) => None,
                    "open" => Some(longest_ms),
                    "acknowledged" => return_ms,
                    _ => None,
                };
                let now = (sent, state);
                let entry = last.entry(key.clone()).or_insert_with(|| (now.clone(), self.calm_ms));
                if entry.0 != now {
                    *entry = (now, now_ms);
                }
                if let Some(most_ms) = most_ms {
                    waits = true;
                    let since_ms = now_ms - entry.1;
                    that(since_ms <= most_ms + slack_ms, || {
                        format!(
                            "{key}: nothing happened for {} s, and it is still {}",
                            since_ms / 1000,
                            entry.0 .1 .0
                        )
                    })?;
                }
            }
            cloud.run_until(cloud.now_ms.get() + MINUTE / 2);
            if !waits {
                // The last message to everyone is tried again for a while. Meanwhile an alert can come back.
                cloud.run_until(cloud.now_ms.get() + 15 * MINUTE);
                let now = look(cloud, keys);
                waits = now
                    .iter()
                    .any(|(key, state)| state.0 == "open" && self.accepted(key, state.1));
            }
        }
        Ok(())
    }

    /// Goes through what senders and people saw of one alert, in order.
    fn check(&self, key: &str) -> Result<(), String> {
        let object = self.cloud.object(key);
        // A step whose person can't be looked up counts as refused, without a message.
        let blind = object.blind.get() > 0;
        let messages = self.cloud.messages.borrow();
        let mut story = Story::default();
        for (at, (at_ms, event)) in self.cloud.seen.borrow().iter().enumerate() {
            match event {
                Seen::Asked {
                    key: of,
                    text: Some(text),
                } if of == key => {
                    story.texts.insert(format!("{text}\n\n"));
                }
                Seen::Asked { key: of, text: None } if of == key => story.resolves = true,
                Seen::Pressed { key: of, round, made } if of == key => {
                    let newer = story.rounds.iter().any(|(at, newer)| at < made && newer > round);
                    that(!newer, || {
                        format!("round {round}: someone reads that they ended it, but it was over (TEL-2)")
                    })?;
                    story.ended.insert(*round);
                    story.answered.insert(*round);
                    story.newest = story.newest.max(*round);
                }
                Seen::State {
                    key: of,
                    accepted,
                    status,
                    round,
                    taken,
                    ..
                } if of == key => {
                    story.accepted |= accepted;
                    story.end = Some((status.clone(), *round, taken.clone()));
                    story.state(self, key, status, *round)?;
                }
                Seen::Message(at) if messages[*at].key == key => {
                    story.message(self, *at_ms, &messages[*at], blind)?;
                }
                _ => {}
            }
            story.rounds.push((at, story.newest));
        }
        story.over(self, key, object.excuses.get(), object.blind.get())
    }

    /// Nobody may start more alerts than allowed, and nobody is stopped before that (SEND-6). At most eight steps in all
    /// allow 600 starts a day, and 25 at once.
    fn check_limit(&self) -> Result<(), String> {
        let seen = self.cloud.seen.borrow();
        for even in [true, false] {
            let of = |key: &str| (key.trim_start_matches("key-").parse::<u64>().unwrap() % 2 == 0) == even;
            let (mut asked, mut started) = (0, 0);
            for (at_ms, event) in seen.iter().filter(|(at_ms, _)| *at_ms < self.calm_ms) {
                match event {
                    Seen::Asked { key, text: Some(_) } if of(key) => asked += 1,
                    Seen::State {
                        key, accepted: true, ..
                    } if of(key) => started += 1,
                    Seen::Limited { key } if of(key) => {
                        that(asked > 25, || format!("a sender is stopped after {asked} alerts"))?;
                    }
                    _ => {}
                }
                let most = 25 + (at_ms - START_MS + self.ahead_ms).div_ceil(144_000);
                that(started <= most, || format!("a sender started {started} alerts"))?;
            }
        }
        Ok(())
    }

    /// Thirty days later, everything that ended is deleted (KEEP-4), and an old button never answers a new alert (TEL-2).
    fn later(&self, keys: &BTreeSet<String>) -> Result<(), String> {
        let cloud = &self.cloud;
        // It would run 44,000 times. The alarm alone has to delete.
        cloud.checks.set(false);
        for key in &self.damaged {
            cloud.rest(key);
        }
        cloud.run_until(cloud.now_ms.get() + 31 * 24 * 60 * MINUTE + self.back_ms);
        let mut gone = BTreeSet::new();
        for (key, (status, round, _)) in look(cloud, keys) {
            // It was saved, but its sender was never told so, and its alarm failed until Cloudflare gave up.
            if status == "open" && !self.accepted(&key, round) {
                continue;
            }
            gone.insert(key.clone());
            that(status == "404", || format!("{key}: it is still {status} after 31 days"))?;
            ask(cloud, "website", &key, Some("much later".into()));
        }
        cloud.run_until(cloud.now_ms.get() + 5_000);
        let old: Vec<_> = cloud
            .messages
            .borrow()
            .iter()
            .filter(|old| gone.contains(&old.key) && !old.text.starts_with("much later"))
            .cloned()
            .collect();
        for message in old {
            for button in &message.buttons {
                cloud.press(message.chat, button);
            }
        }
        cloud.run_until(cloud.now_ms.get() + 5_000);
        for (key, (status, ..)) in look(cloud, &gone) {
            that(status == "open" || status == "404", || {
                format!("{key}: an old button made it {status}")
            })?;
        }
        Ok(())
    }
}

/// Runs one seed. Returns the pretend cloud, and which rule was broken.
fn simulate(seed: u64, watch: bool) -> (Rc<Cloud>, Result<(), String>) {
    let run = trouble(seed, watch);
    let keys = run.keys();
    let result = (|| {
        run.calm(&keys)?;
        for key in &keys {
            run.check(key).map_err(|why| format!("{key}: {why}"))?;
        }
        run.check_limit()?;
        that(run.cloud.wrong.borrow().is_empty(), || {
            run.cloud.wrong.borrow()[0].clone()
        })?;
        // Only where no alarm was lost. The check each minute doesn't look at alerts that ended (KEEP-4).
        if run.alarms_kept && (seed / 4).is_multiple_of(4) {
            run.later(&keys)
        } else {
            Ok(())
        }
    })();
    run.cloud.close();
    (run.cloud, result)
}

/// Says what broke, on which commit, what happened before, and how to see it again (SIM-5).
fn explain(seed: u64, why: &str) -> String {
    let (cloud, _) = simulate(seed, true);
    let timeline = cloud.timeline.take().unwrap();
    let key = why.split(':').next().unwrap_or_default();
    let about: Vec<_> = timeline
        .iter()
        .filter(|line| line.contains(key) || !line.contains("key-"))
        .cloned()
        .collect();
    let commit = std::process::Command::new("git").args(["rev-parse", "HEAD"]).output();
    let commit = commit.map_or_else(
        |_| "unknown".into(),
        |commit| String::from_utf8_lossy(&commit.stdout).trim().to_owned(),
    );
    format!(
        "seed {seed}, commit {commit}\n{why}\n\n{}\n\nSee it again: BELLROPE_SEED={seed} cargo test -p bellrope-cloudflare --test whole_pager one_seed",
        about[about.len().saturating_sub(60)..].join("\n")
    )
}

/// Runs every fourth seed, and stops at the first that breaks a rule. Four tests share the work, so they can run at once.
fn part(first: u64) {
    let wanted = std::env::var("BELLROPE_PAGER_SEEDS").ok();
    let seeds = wanted.map_or(SEEDS, |text| {
        text.parse().expect("BELLROPE_PAGER_SEEDS must be a whole number")
    });
    let (mut overlaps, mut limited) = (BTreeSet::new(), false);
    for seed in (first..seeds).step_by(4) {
        let (cloud, result) = simulate(seed, false);
        if let Err(why) = result {
            panic!("{}", explain(seed, &why));
        }
        overlaps.append(&mut cloud.overlaps.borrow_mut());
        limited |= cloud
            .seen
            .borrow()
            .iter()
            .any(|(_, seen)| matches!(seen, Seen::Limited { .. }));
    }
    // A smaller number is for a quick look, and can't reach everything.
    if seeds < SEEDS {
        return;
    }
    let missing: Vec<_> = OVERLAPS.iter().filter(|place| !overlaps.contains(*place)).collect();
    assert!(missing.is_empty(), "no other event ran during these waits: {missing:?}");
    assert!(limited, "no sender reached its limit");
}

#[test]
fn the_whole_pager_keeps_its_promises_1() {
    part(0);
}

#[test]
fn the_whole_pager_keeps_its_promises_2() {
    part(1);
}

#[test]
fn the_whole_pager_keeps_its_promises_3() {
    part(2);
}

#[test]
fn the_whole_pager_keeps_its_promises_4() {
    part(3);
}

/// The owner lists and removes people (TEL-7). A code that waits for a removed person stops working.
#[test]
fn the_owner_lists_and_removes_people() {
    let cloud = Cloud::new(1);
    connect(&cloud);
    let ask = |path, body: &str| cloud.people(path, body.into(), [9; 16]);
    let chats = || ask("/chats", r#"["alex","sam","lee"]"#);
    assert_eq!(ask("/people", ""), (200, r#"["alex","kim","sam"]"#.into()));
    assert_eq!(chats(), (200, r#"{"alex":101,"sam":102}"#.into()));
    let (_, code) = ask("/invite", "sam");
    assert_eq!(ask("/remove", "sam"), (200, "removed".into()));
    assert_eq!(ask("/remove", "sam").0, 404);
    assert_eq!(ask("/people", ""), (200, r#"["alex","kim"]"#.into()));
    assert_eq!(chats(), (200, r#"{"alex":101}"#.into()));
    let text = format!(r#"{{"message":{{"chat":{{"id":102,"type":"private"}},"from":{{"id":102}},"text":"{code}"}}}}"#);
    assert_eq!(ask("/connect", &text).0, 404);
}

/// Nobody can be contacted while the list of people is damaged, so senders must hear that (FAIL-12). The owner starts a
/// new list with the first code.
#[test]
fn a_damaged_list_of_people_refuses_alerts_until_the_owner_starts_a_new_one() {
    for damage in [Value::Text("{broken".into()), Value::Unreadable] {
        let cloud = Cloud::new(1);
        connect(&cloud);
        cloud.plan.replace("step alex 10m\n".into());
        let list = cloud.object("the people");
        assert!(!list.storage.borrow().contains_key("people-damaged"));
        list.storage.borrow_mut().insert("people".into(), damage.clone());
        let send = |key: &str| {
            ask(&cloud, "website", key, Some("The disk is full".into()));
            cloud.run_until(cloud.now_ms.get() + 5_000);
            let seen = cloud.seen.borrow();
            let told = seen.iter().rev().find_map(|(_, seen)| match seen {
                Seen::State { accepted, status, .. } => Some((*accepted, status.clone())),
                _ => None,
            });
            told.unwrap()
        };
        assert_eq!(send("key-0"), (false, "500".into()));
        for path in ["/people", "/remove", "/connect"] {
            let (status, why) = cloud.people(path, "alex".into(), [9; 16]);
            assert_eq!(status, 500);
            assert!(why.contains("damaged"), "{why}");
        }
        assert_eq!(
            list.storage.borrow().get("people"),
            Some(&damage),
            "only a code starts a new list"
        );

        connect(&cloud);
        let aside = matches!(damage, Value::Text(_)).then_some(&damage);
        assert_eq!(list.storage.borrow().get("people-damaged"), aside);
        assert_eq!(send("key-0"), (true, "open".into()));
        assert_eq!(cloud.messages.borrow().len(), 1);
        cloud.close();
    }
}

/// Shows what happens with one seed, from `BELLROPE_SEED`.
#[test]
fn one_seed_gives_one_result() {
    let seed = std::env::var("BELLROPE_SEED").map_or(42, |text| text.parse().expect("a whole number"));
    let (first, result) = simulate(seed, true);
    let (again, _) = simulate(seed, true);
    assert_eq!(first.timeline, again.timeline, "the same seed must give the same run");
    if let Err(why) = result {
        panic!("{}", explain(seed, &why));
    }
}

/// The simulator found this. The earlier message took over the text of the new alert, and said that it was resolved.
#[test]
fn an_earlier_message_never_takes_a_new_text() {
    let cloud = Cloud::new(1);
    connect(&cloud);
    cloud.plan.replace("step alex 10m\n".into());
    cloud.checks.set(true);
    Cloud::check(&cloud);
    ask(&cloud, "website", "key-0", Some("The disk is full".into()));
    cloud.run_until(cloud.now_ms.get() + 5_000);
    // The alarm that changes the message is lost, so the check each minute does it, after the next alert started.
    cloud.faults.set(Faults {
        lose_alarm: 1000,
        ..Faults::default()
    });
    ask(&cloud, "website", "key-0", None);
    cloud.run_until(cloud.now_ms.get() + 5_000);
    ask(&cloud, "website", "key-0", Some("The door is open".into()));
    cloud.run_until(cloud.now_ms.get() + 3 * MINUTE);
    let says: Vec<_> = cloud
        .messages
        .borrow()
        .iter()
        .map(|message| message.now_says.clone())
        .collect();
    cloud.close();
    assert_eq!(
        says,
        [
            "This was an earlier alert.\n\nAlert key-0: resolved by the sender",
            "The door is open\n\nAlert key-0"
        ]
    );
}

/// Writes what happens in each seed to the file in `BELLROPE_HISTORY`, for `tools/behaviour.mjs` (SIM-7).
#[test]
fn history_of_every_seed() {
    cloud::history::export();
}
