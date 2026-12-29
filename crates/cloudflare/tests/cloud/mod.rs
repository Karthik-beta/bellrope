//! A pretend Cloudflare and Telegram, in one process. One seed decides everything that happens (SIM-3).
//!
//! It follows the rules that `spec/overlap.qnt` cites. An object runs one task at a time and never waits for its storage,
//! so nothing else runs meanwhile. At every other wait, the task stops until its answer comes, and other tasks run. A
//! stopped object keeps the changes made so far and forgets everything else.

pub mod history;

use bellrope_cloudflare::alert::{OneAlert, Reply};
use bellrope_cloudflare::outside::{stored_text, Failure, Listing, Others, Storage, Value};
use bellrope_cloudflare::telegram::{answer_people, reply, Button, Call, Outcome};
use bellrope_cloudflare::{list, plan_file, senders};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::future::{pending, Future};
use std::panic::Location;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

/// Telegram's limit for one call (TEL-4).
const TELEGRAM_MS: u64 = 10_000;
/// A run that is silent for this long counts as stopped, so another one may repeat its messages (ENG-5).
const SILENT_MS: u64 = 30_000;

/// A small random number generator (`SplitMix64`), so the same seed gives the same run everywhere.
pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % limit
    }
}

/// How often each thing goes wrong, in a thousand.
#[derive(Clone, Copy, Debug, Default)]
pub struct Faults {
    /// An object stops right before it changes something, or while it waits.
    pub stop: u64,
    pub lose_alarm: u64,
    pub repeat_alarm: u64,
    /// A call to another object never arrives, or arrives and its answer doesn't.
    pub lose_call: u64,
    pub lose_answer: u64,
    /// A call to another object takes up to five seconds each way, or up to two minutes.
    pub delay_call: u64,
    pub hang_call: u64,
    pub refuse_message: u64,
    /// Telegram takes a message, but its answer comes too late or never.
    pub hide_message: u64,
    /// An object's storage refuses a change, as when it is full or the day's limit is used up.
    pub refuse_change: u64,
}

/// What a sender or a person sees, or could count.
#[derive(Clone, Debug)]
pub enum Seen {
    /// A sender sends a key with a text, or says that its problem is over.
    Asked { key: String, text: Option<String> },
    /// The pager answers about an alert. `accepted` means that it answers whoever sent the key.
    State {
        key: String,
        accepted: bool,
        status: String,
        round: u64,
        step: u32,
        taken: Vec<u64>,
    },
    /// The sender of this key sends too much.
    Limited { key: String },
    /// A message leaves for Telegram: the message of a step, or the last one. Its place is that in `Cloud::messages`.
    Message(usize),
    /// A person reads that their press ended this round. `made` is how much had been seen when they pressed.
    Pressed { key: String, round: u64, made: usize },
}

/// A message that Telegram was given.
#[derive(Clone, Debug)]
pub struct Message {
    pub key: String,
    pub chat: i64,
    pub text: String,
    /// Which round and step its buttons name. The last message has none.
    pub place: Option<(u64, u32)>,
    pub buttons: Vec<String>,
    pub taken: bool,
    /// What it says after its last change.
    pub now_says: String,
}

/// A Durable Object: what survives a stop, and what doesn't.
#[derive(Default)]
pub struct Object {
    pub name: String,
    pub id: String,
    pub storage: RefCell<BTreeMap<String, Value>>,
    alarm_ms: Cell<Option<u64>>,
    /// Whether the alarm that was set last is lost.
    pub alarm_lost: Cell<bool>,
    /// Goes up whenever the alarm is set, moved or deleted, so that an old one doesn't ring.
    alarm_set: Cell<u64>,
    ringing: Cell<bool>,
    /// Whether its alarm failed until Cloudflare gave up, and it has set no other since.
    pub given_up: Cell<bool>,
    alive_ms: Cell<u64>,
    stopped: Cell<bool>,
    /// How often one of its tasks ran.
    turns: Cell<u64>,
    /// How many waits lasted so long that a second run can have started meanwhile (ENG-5).
    pub slow: Cell<usize>,
    /// The last outage in which one of its changes was refused.
    outage: Cell<u64>,
    /// How many things went wrong that may repeat a message (ENG-5).
    pub excuses: Cell<usize>,
    /// How many times it couldn't read the list of people. A step can then pass without a message.
    pub blind: Cell<usize>,
}

/// Every request, minute and so on has a list of its own, so that leaving one out doesn't change the others.
pub type Choices = BTreeMap<Rc<str>, Vec<u64>>;

struct Task {
    list: Rc<str>,
    object: Option<Rc<Object>>,
    work: Pin<Box<dyn Future<Output = ()>>>,
}

type Job = Box<dyn FnOnce(&Rc<Cloud>)>;

/// Everything outside the code that is tested.
#[derive(Default)]
pub struct Cloud {
    pub now_ms: Cell<u64>,
    /// How far the clock that the code reads is ahead of the real one, or behind.
    pub clock_ahead_ms: Cell<i64>,
    /// `None` while an earlier run is replayed.
    random: RefCell<Option<Random>>,
    /// Every choice so far, or those of the run that is replayed. Zero means that nothing goes wrong (SIM-5).
    pub choices: RefCell<Choices>,
    /// How many choices of each list are used up.
    chosen: RefCell<BTreeMap<Rc<str>, usize>>,
    /// Which list the choices belong to now. Whatever follows from something keeps its list.
    list: RefCell<Rc<str>>,
    /// Set to the seed to compare versions (SIM-7). Then every choice has a stream of its own, named after whom it is
    /// about and the line that asks, so that one more call or write doesn't change the other choices.
    apart: Cell<Option<u64>>,
    streams: RefCell<BTreeMap<String, Random>>,
    about: RefCell<String>,
    /// Nothing goes wrong, also not for a while.
    pub quiet: Cell<bool>,
    /// How many rows were written.
    pub rows: Cell<u64>,
    queue: RefCell<BTreeMap<(u64, u64), Job>>,
    count: Cell<u64>,
    tasks: RefCell<BTreeMap<u64, Task>>,
    running: Cell<u64>,
    pub objects: RefCell<BTreeMap<String, Rc<Object>>>,
    pub faults: Cell<Faults>,
    /// The number of the outage that lasts now, in which every change is refused (KEEP-8). Zero if there is none.
    pub outage: Cell<u64>,
    /// What left during it: the alert, the chat, and the round and step.
    left: RefCell<BTreeMap<String, usize>>,
    /// The text of the plan that is deployed.
    pub plan: RefCell<String>,
    pub messages: RefCell<Vec<Message>>,
    pub seen: RefCell<Vec<(u64, Seen)>>,
    /// How often each key was sent, and the rounds that a sender was told are safe.
    pub accepted: RefCell<BTreeMap<String, (usize, Vec<u64>)>>,
    /// How often in a thousand a person presses a button of a message, and how often a stranger does.
    pub presses: Cell<u64>,
    /// Who presses, their query and the button, until they read the reply.
    queries: RefCell<BTreeMap<String, (Button, usize)>>,
    /// At which waits another event of the same alert ran.
    pub overlaps: RefCell<BTreeSet<(&'static str, &'static str)>>,
    /// The buttons that people pressed: whose alert, which one, and by whom.
    pub pressed: RefCell<Vec<(String, Button, i64)>>,
    /// Whether the check each minute runs.
    pub checks: Cell<bool>,
    /// What broke a rule at the moment it happened.
    pub wrong: RefCell<Vec<String>>,
    /// Every event, only when a run is replayed.
    pub timeline: RefCell<Option<Vec<String>>>,
}

/// A wait for something that someone else fills in.
struct Slot<T>(Rc<RefCell<Option<T>>>);

impl<T> Future for Slot<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<T> {
        self.0.borrow_mut().take().map_or(Poll::Pending, Poll::Ready)
    }
}

/// Whoever waits for a call. If the called object stops, the caller gets an error.
struct Caller<T: 'static> {
    /// `None` after the answer.
    cloud: Option<Rc<Cloud>>,
    task: u64,
    slot: Rc<RefCell<Option<Result<T, Failure>>>>,
    after_ms: u64,
}

impl<T: 'static> Caller<T> {
    fn answer(&mut self, answer: Result<T, Failure>) {
        let Some(cloud) = self.cloud.take() else { return };
        let (slot, task) = (self.slot.clone(), self.task);
        cloud.after(self.after_ms, move |cloud| {
            if slot.borrow_mut().replace(answer).is_none() {
                cloud.poll(task);
            }
        });
    }
}

impl<T: 'static> Drop for Caller<T> {
    fn drop(&mut self) {
        self.answer(Err(Failure("the other object stopped".into())));
    }
}

impl Cloud {
    pub fn new(seed: u64) -> Rc<Self> {
        let cloud = Self::default();
        cloud.random.replace(Some(Random(seed)));
        cloud.list.replace("the start".into());
        cloud.now_ms.set(1_800_000_000_000);
        Rc::new(cloud)
    }

    /// Makes the choices of an earlier run again, or what is left of them. Where one is missing, nothing goes wrong.
    pub fn replay(choices: Choices) -> Rc<Self> {
        let cloud = Self::new(0);
        cloud.random.replace(None);
        cloud.choices.replace(choices);
        cloud
    }

    fn choose(&self, choose: impl FnOnce(&mut Random) -> u64) -> u64 {
        if let Some(random) = self.random.borrow_mut().as_mut() {
            let choice = choose(random);
            let about = self.list.borrow().clone();
            self.choices.borrow_mut().entry(about).or_default().push(choice);
            return choice;
        }
        let (choices, about) = (self.choices.borrow(), self.list.borrow());
        let mut chosen = self.chosen.borrow_mut();
        let at = chosen.entry(about.clone()).or_default();
        *at += 1;
        choices
            .get(&*about)
            .and_then(|list| list.get(*at - 1))
            .copied()
            .unwrap_or(0)
    }

    /// Does something whose choices go in a list of their own.
    pub fn within<T>(&self, about: &str, work: impl FnOnce() -> T) -> T {
        let before = self.list.replace(about.into());
        let done = work();
        self.list.replace(before);
        done
    }

    /// Whether a run that was cut down goes without this.
    pub fn left_out(&self, about: &str) -> bool {
        self.random.borrow().is_none() && !self.choices.borrow().contains_key(about)
    }

    /// Like `new`, with a stream for each choice.
    pub fn apart(seed: u64) -> Rc<Self> {
        let cloud = Self::new(seed);
        cloud.apart.set(Some(seed));
        cloud
    }

    #[track_caller]
    pub fn below(&self, limit: u64) -> u64 {
        let Some(seed) = self.apart.get() else {
            return self.choose(|random| random.below(limit)) % limit;
        };
        let at = Location::caller();
        let name = format!("{}:{}:{}", self.about.borrow(), at.line(), at.column());
        // FNV-1a over the name, so that the streams start far from each other.
        let start = name.bytes().fold(0xcbf2_9ce4_8422_2325 ^ seed, |hash: u64, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        let mut streams = self.streams.borrow_mut();
        streams.entry(name).or_insert(Random(start)).below(limit)
    }

    /// Makes choices that are about this, on top of whom they are about already.
    fn of<T>(&self, what: &str, choose: impl FnOnce() -> T) -> T {
        if self.apart.get().is_none() {
            return choose();
        }
        let before = self.about.borrow().clone();
        self.about.replace(format!("{before}>{what}"));
        let chosen = choose();
        self.about.replace(before);
        chosen
    }

    /// From now on every change is refused, or no longer.
    pub fn refuse(&self, everything: bool, outage: u64) {
        if everything != (self.outage.get() > 0) {
            self.outage.set(if everything { outage } else { 0 });
            self.left.borrow_mut().clear();
        }
    }

    #[track_caller]
    pub fn chance(&self, in_a_thousand: u64) -> bool {
        if self.apart.get().is_some() {
            return in_a_thousand > 0 && self.below(1000) < in_a_thousand;
        }
        in_a_thousand > 0 && self.choose(|random| u64::from(random.below(1000) < in_a_thousand)) > 0
    }

    pub fn note(&self, what: impl FnOnce() -> String) {
        if let Some(timeline) = self.timeline.borrow_mut().as_mut() {
            timeline.push(format!("{:>9} ms  {}", self.now_ms.get() - 1_800_000_000_000, what()));
        }
    }

    pub fn see(&self, what: Seen) {
        if !matches!(what, Seen::Message(_)) {
            self.note(|| format!("{what:?}"));
        }
        match &what {
            Seen::Asked { key, text: Some(_) } => self.accepted.borrow_mut().entry(key.clone()).or_default().0 += 1,
            Seen::State {
                key,
                accepted: true,
                round,
                ..
            } => {
                self.accepted
                    .borrow_mut()
                    .entry(key.clone())
                    .or_default()
                    .1
                    .push(*round);
            }
            _ => {}
        }
        self.seen.borrow_mut().push((self.now_ms.get(), what));
    }

    /// Does something later.
    pub fn after(&self, wait_ms: u64, job: impl FnOnce(&Rc<Self>) + 'static) {
        self.count.set(self.count.get() + 1);
        let at = (self.now_ms.get() + wait_ms, self.count.get());
        let list = self.list.borrow().clone();
        let job = move |cloud: &Rc<Self>| cloud.within(&list, || job(cloud));
        self.queue.borrow_mut().insert(at, Box::new(job));
    }

    /// Runs everything that happens until then.
    pub fn run_until(self: &Rc<Self>, end_ms: u64) {
        loop {
            let next = self.queue.borrow().first_key_value().map(|(at, _)| *at);
            let Some(at) = next.filter(|(at_ms, _)| *at_ms <= end_ms) else {
                break;
            };
            let job = self.queue.borrow_mut().remove(&at).unwrap();
            self.now_ms.set(self.now_ms.get().max(at.0));
            job(self);
        }
        self.now_ms.set(self.now_ms.get().max(end_ms));
    }

    /// Starts a task, in an object or outside of all of them.
    pub fn spawn(self: &Rc<Self>, object: Option<Rc<Object>>, work: impl Future<Output = ()> + 'static) {
        self.count.set(self.count.get() + 1);
        let (id, work) = (self.count.get(), Box::pin(work));
        let list = self.list.borrow().clone();
        self.tasks.borrow_mut().insert(id, Task { list, object, work });
        self.poll(id);
    }

    fn poll(self: &Rc<Self>, id: u64) {
        // It isn't there if its object stopped.
        let Some(mut task) = self.tasks.borrow_mut().remove(&id) else {
            return;
        };
        if let Some(object) = &task.object {
            object.turns.set(object.turns.get() + 1);
        }
        let before = self.running.replace(id);
        let name = task
            .object
            .as_ref()
            .map_or_else(String::new, |object| object.name.clone());
        let about = self.about.replace(name);
        let list = task.list.clone();
        let mut poll = || task.work.as_mut().poll(&mut Context::from_waker(Waker::noop()));
        let done = self.within(&list, || poll().is_ready());
        self.running.set(before);
        self.about.replace(about);
        let object = task.object.clone();
        if !done {
            self.tasks.borrow_mut().insert(id, task);
        }
        if let Some(object) = object.filter(|object| object.stopped.take()) {
            self.stop(&object);
        }
    }

    /// An object stops, with everything that runs in it.
    pub fn stop(self: &Rc<Self>, object: &Rc<Object>) {
        self.note(|| format!("{} stops", object.name));
        object.excuses.set(object.excuses.get() + 1);
        object.alive_ms.set(0);
        let here = |task: &Task| task.object.as_ref().is_some_and(|at| Rc::ptr_eq(at, object));
        let ids: Vec<_> = self
            .tasks
            .borrow()
            .iter()
            .filter(|(_, task)| here(task))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let task = self.tasks.borrow_mut().remove(&id);
            drop(task);
        }
        if object.ringing.take() && object.alarm_ms.get().is_none() {
            // Cloudflare repeats an alarm that didn't finish.
            self.of(&object.name, || self.ring_later(object, 2_000, 1));
        }
    }

    pub fn object(&self, name: &str) -> Rc<Object> {
        let mut objects = self.objects.borrow_mut();
        let id = format!("{:064x}", objects.len() + 1);
        let new = || Object {
            name: name.into(),
            id,
            ..Object::default()
        };
        objects.entry(name.into()).or_insert_with(|| Rc::new(new())).clone()
    }

    /// The alert whose button this is.
    fn named(&self, button: Button) -> Rc<Object> {
        let objects = self.objects.borrow();
        objects
            .values()
            .find(|object| object.id == button.object_id())
            .expect("every button names an alert")
            .clone()
    }

    /// Lets an object rest for good. An alert that can't be read tries again every 30 seconds, for ever.
    pub fn rest(&self, name: &str) {
        let object = self.object(name);
        object.alarm_set.set(object.alarm_set.get() + 1);
        object.alarm_ms.set(None);
    }

    /// Forgets everything that still waits. Otherwise the parts hold on to each other, and nothing is ever freed.
    pub fn close(&self) {
        let jobs = self.queue.take();
        let tasks = self.tasks.take();
        drop((jobs, tasks));
        self.queue.take();
    }

    pub async fn sleep(self: &Rc<Self>, wait_ms: u64) {
        let (slot, task) = (Rc::new(RefCell::new(None)), self.running.get());
        let filled = slot.clone();
        self.after(wait_ms, move |cloud| {
            filled.replace(Some(()));
            cloud.poll(task);
        });
        Slot(slot).await;
    }

    /// Calls another object. The call and its answer travel on their own, so either can be late or lost.
    pub async fn call<T: 'static, W: Future<Output = Result<T, Failure>> + 'static>(
        self: &Rc<Self>,
        to: &Rc<Object>,
        what: &'static str,
        work: impl FnOnce(Part) -> W + 'static,
    ) -> Result<T, Failure> {
        let faults = self.faults.get();
        let travel = || {
            if self.chance(faults.hang_call) {
                20_000 + self.below(100_000)
            } else if self.chance(faults.delay_call) {
                self.below(5_000)
            } else {
                1 + self.below(40)
            }
        };
        let (there_ms, back_ms, lost, hidden) = self.of(&to.name, || {
            let (there_ms, back_ms) = (travel(), travel());
            let lost = self.chance(faults.lose_call);
            (there_ms, back_ms, lost, !lost && self.chance(faults.lose_answer))
        });
        if lost {
            self.sleep(there_ms + back_ms).await;
            return Err(Failure("the call got lost".into()));
        }
        let slot = Rc::new(RefCell::new(None));
        let mut caller = Caller {
            cloud: Some(self.clone()),
            task: self.running.get(),
            slot: slot.clone(),
            after_ms: back_ms,
        };
        let part = Part {
            cloud: self.clone(),
            object: to.clone(),
            what,
        };
        self.after(there_ms, move |cloud| {
            let object = part.object.clone();
            cloud.spawn(Some(object), async move {
                let answer = work(part).await;
                caller.answer(if hidden {
                    Err(Failure("the answer got lost".into()))
                } else {
                    answer
                });
            });
        });
        Slot(slot).await
    }

    fn ring_later(self: &Rc<Self>, object: &Rc<Object>, wait_ms: u64, tries: u32) {
        let (object, set) = (object.clone(), object.alarm_set.get());
        self.after(wait_ms, move |cloud| cloud.ring(&object, set, tries));
    }

    fn ring(self: &Rc<Self>, object: &Rc<Object>, set: u64, tries: u32) {
        if object.alarm_set.get() != set {
            return;
        }
        if tries > 7 {
            object.given_up.set(true);
            return self.note(|| format!("Cloudflare gives up on the alarm of {}", object.name));
        }
        // Only one alarm of an object runs at a time.
        if object.ringing.get() {
            return self.ring_later(object, 500, tries);
        }
        object.ringing.set(true);
        if tries == 0 {
            object.alarm_ms.set(None);
        }
        let part = Part {
            cloud: self.clone(),
            object: object.clone(),
            what: "run",
        };
        self.spawn(Some(object.clone()), async move {
            let done = part.alert(Wish::Alarm).await;
            let Part { cloud, object, .. } = part;
            object.ringing.set(false);
            // An object has one alarm, so a new one takes the place of a repeated one.
            let failed = done.is_err() && object.alarm_ms.get().is_none();
            if failed || cloud.chance(cloud.faults.get().repeat_alarm) {
                cloud.ring_later(&object, 2_000 << tries, tries + 1);
            }
        });
    }

    /// The check each minute: asks the list who is late, and wakes them side by side, as `open_alerts.rs` does.
    pub fn check(self: &Rc<Self>) {
        if !self.checks.get() {
            return;
        }
        let cloud = self.clone();
        self.spawn(None, async move {
            let all = cloud.object("the list");
            let late = cloud
                .call(&all, "list", |part| async move { list::late(&part, true).await })
                .await;
            for key in late.unwrap_or_default() {
                let about = key.clone();
                let part = cloud.clone();
                let wake = async move {
                    let alert = part.object(&key);
                    let _ = part
                        .call(&alert, "run", |part| async move { part.alert(Wish::Wake).await })
                        .await;
                };
                cloud.within(&format!("{about} is woken"), || cloud.spawn(None, wake));
            }
        });
        self.after(60_000, Self::check);
    }

    /// A sender's request, as `sender_object.rs` handles it.
    pub async fn request(self: &Rc<Self>, sender: &str, key: &str, wish: Wish) -> Result<Reply, Failure> {
        if let Wish::Receive(_) = wish {
            let count = self.object(&format!("the count of {sender}"));
            let steps = plan_file::read(&self.plan.borrow()).map_or(0, |file| file.plan.waits_ms.len());
            let counted = self.call(&count, "count", move |part| async move {
                senders::count(&part, steps).await
            });
            if counted.await?.is_err() {
                return Ok((429, String::new()));
            }
        }
        let what = match wish {
            Wish::Receive(_) => "receive",
            Wish::Resolve => "resolve",
            _ => "read",
        };
        self.call(&self.object(key), what, |part| async move { part.alert(wish).await })
            .await
    }

    /// Asks the list of people something, as the owner and the bot do.
    pub fn people(self: &Rc<Self>, path: &'static str, body: String, random: [u8; 16]) -> Reply {
        let part = Part {
            cloud: self.clone(),
            object: self.object("the people"),
            what: "people",
        };
        let mut asked = Box::pin(async move { answer_people(&part, path, &body, random).await });
        match asked.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(answer) => answer.unwrap(),
            Poll::Pending => panic!("the list of people waits only for its storage"),
        }
    }

    /// Telegram gives a press to the alert that the button names, as `telegram_object.rs` does. It tries again after a
    /// failure.
    pub fn press(self: &Rc<Self>, person: i64, data: &str) {
        let Some(button) = Button::read(data) else { return };
        self.count.set(self.count.get() + 1);
        let query = self.count.get().to_string();
        let made = self.seen.borrow().len();
        self.queries.borrow_mut().insert(query.clone(), (button, made));
        let named = self.named(button);
        self.pressed.borrow_mut().push((named.name.clone(), button, person));
        self.note(|| {
            format!(
                "{} is pressed by {person}: {:?} of {:?}",
                named.name, button.answer, button.place
            )
        });
        let body = format!(r#"{{"callback_query":{{"id":"{query}","from":{{"id":{person}}},"data":"{data}"}}}}"#);
        let cloud = self.clone();
        self.spawn(None, async move {
            for tries in 0..8 {
                let key = cloud
                    .call(&named, "read", |part| async move { stored_text(&part, "key").await })
                    .await;
                match key {
                    Ok(None) => {
                        cloud.telegram(&reply(&query, Outcome::Old));
                        return;
                    }
                    Ok(Some(key)) => {
                        let (alert, body) = (cloud.object(&key), body.clone());
                        let pressed = cloud.call(
                            &alert,
                            "press",
                            |part| async move { part.alert(Wish::Press(body)).await },
                        );
                        if pressed.await.is_ok_and(|(status, _)| status == 200) {
                            return;
                        }
                    }
                    Err(_) => {}
                }
                cloud.sleep(1_000 << tries).await;
            }
        });
    }

    /// Telegram gets a call, and says whether it takes it.
    fn telegram(self: &Rc<Self>, call: &Call) -> Option<String> {
        let body: serde_json::Value = serde_json::from_str(&call.body).unwrap();
        let text = body["text"].as_str().unwrap_or_default().to_owned();
        if call.method == "answerCallbackQuery" {
            let (button, made) = self
                .queries
                .borrow_mut()
                .remove(body["callback_query_id"].as_str().unwrap())?;
            self.note(|| format!("the person reads: {text}"));
            if text.starts_with("You resolved") || text.starts_with("You acknowledged") {
                let (key, round) = (self.named(button).name.clone(), button.place.round);
                self.see(Seen::Pressed { key, round, made });
            }
            return Some(String::new());
        }
        let about = format!("{} {text}", body["chat_id"]);
        if self.of(&about, || self.chance(self.faults.get().refuse_message)) {
            return None;
        }
        let id = body["message_id"].as_u64();
        if let Some(id) = id {
            let mut messages = self.messages.borrow_mut();
            let message = &mut messages[usize::try_from(id).unwrap() - 1];
            if message.chat != body["chat_id"].as_i64().unwrap() {
                self.wrong
                    .borrow_mut()
                    .push(format!("{}: a message is changed in another chat", message.key));
            }
            message.now_says = text;
            return Some(r#"{"ok":true}"#.into());
        }
        let id = body["bellrope"].as_u64().unwrap();
        let message = {
            let mut messages = self.messages.borrow_mut();
            let message = &mut messages[usize::try_from(id).unwrap() - 1];
            message.taken = true;
            message.clone()
        };
        self.of(&about, || self.answers(&message));
        Some(format!(r#"{{"ok":true,"result":{{"message_id":{id}}}}}"#))
    }

    /// Whether someone presses a button of this message, and when.
    fn answers(self: &Rc<Self>, message: &Message) {
        for (person, chance) in [(message.chat, self.presses.get()), (900, self.presses.get() / 10)] {
            if !message.buttons.is_empty() && self.chance(chance) {
                let which = usize::try_from(self.below(message.buttons.len() as u64)).unwrap();
                let data = message.buttons[which].clone();
                let wait_ms = if self.below(3) == 0 {
                    self.below(300)
                } else {
                    self.below(90_000)
                };
                let about = self.about.borrow().clone();
                self.after(wait_ms, move |cloud| {
                    cloud.press(person, &data);
                    // Some people press twice.
                    if cloud.of(&about, || cloud.below(4)) == 0 {
                        cloud.press(person, &data);
                    }
                });
            }
        }
    }

    /// Something leaves for Telegram. New messages are written down at this moment, because ENG-4 is about it.
    fn leaves(&self, key: &str, call: &mut Call) {
        if call.method != "sendMessage" {
            return;
        }
        let mut body: serde_json::Value = serde_json::from_str(&call.body).unwrap();
        let buttons = body["reply_markup"]["inline_keyboard"][0]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let buttons: Vec<_> = buttons
            .iter()
            .map(|button| button["callback_data"].as_str().unwrap().to_owned())
            .collect();
        let place = buttons.first().map(|data| {
            let button = Button::read(data).expect("a button that can be read");
            assert_eq!(button.object_id(), self.object(key).id, "a button of another alert");
            (button.place.round, button.place.step)
        });
        let text = body["text"].as_str().unwrap().to_owned();
        let chat = body["chat_id"].as_i64().unwrap();
        let mut left = self.left.borrow_mut();
        let left = left.entry(format!("{key} {chat} {place:?}")).or_default();
        *left += usize::from(self.outage.get() > 0);
        // A run that waited since before the outage can still send once.
        if *left > 1 + self.object(key).slow.get() {
            let why = format!("{key}: a message to {chat} leaves twice while storage refuses every change (KEEP-8)");
            self.wrong.borrow_mut().push(why);
        }
        self.messages.borrow_mut().push(Message {
            key: key.into(),
            chat,
            now_says: text.clone(),
            text,
            place,
            buttons,
            taken: false,
        });
        let count = self.messages.borrow().len();
        self.note(|| {
            format!(
                "to {chat}, about {key} {place:?}: {:?}",
                self.messages.borrow()[count - 1].text
            )
        });
        body["bellrope"] = count.into();
        call.body = body.to_string();
        self.see(Seen::Message(count - 1));
    }
}

/// What someone wants from an alert.
pub enum Wish {
    Receive(String),
    Resolve,
    Read,
    Press(String),
    Wake,
    Alarm,
}

/// One task inside an object. The code that is tested reaches the storage and the other objects through this.
pub struct Part {
    cloud: Rc<Cloud>,
    object: Rc<Object>,
    what: &'static str,
}

impl Part {
    /// What `engine_object.rs` does with each request, and with the alarm.
    async fn alert(&self, wish: Wish) -> Result<Reply, Failure> {
        let Object { alive_ms, id, name, .. } = &*self.object;
        let mut alert = OneAlert::new(self, self, alive_ms, name.clone(), id.clone());
        match wish {
            Wish::Receive(text) => {
                let plan = plan_file::read(&self.cloud.plan.borrow()).map_err(|_| "it is wrong".into());
                alert.receive(text, plan).await
            }
            Wish::Resolve => alert.resolve().await,
            Wish::Read => alert.describe().await,
            Wish::Press(body) => alert.press(&body).await,
            Wish::Wake => alert.woken().await.map(|()| (200, String::new())),
            Wish::Alarm => alert.alarm().await.map(|()| (200, String::new())),
        }
    }

    /// Before each change. The object may stop here, or its storage refuse.
    async fn change(&self, what: &str) -> Result<(), Failure> {
        let faults = self.cloud.faults.get();
        let (stops, refuses) = self.cloud.of(what, || {
            let stops = self.cloud.chance(faults.stop);
            (stops, !stops && self.cloud.chance(faults.refuse_change))
        });
        if stops {
            self.object.stopped.set(true);
            pending::<()>().await;
        }
        if refuses {
            // A whole outage explains one repeated message, however often it refuses.
            let outage = self.cloud.outage.get();
            if outage == 0 || self.object.outage.replace(outage) != outage {
                self.object.excuses.set(self.object.excuses.get() + 1);
            }
            self.cloud
                .note(|| format!("the storage of {} refuses a change", self.object.name));
            return Err(Failure("the storage refuses".into()));
        }
        Ok(())
    }

    /// Waits for something, and notes whether another event of the same object ran meanwhile.
    async fn outside<T>(&self, wait: &'static str, work: impl Future<Output = T>) -> T {
        self.cloud.of(wait, || {
            if self.cloud.chance(self.cloud.faults.get().stop) {
                let object = self.object.clone();
                self.cloud
                    .after(self.cloud.below(1_000), move |cloud| cloud.stop(&object));
            }
        });
        let (turns, began_ms) = (self.object.turns.get(), self.cloud.now_ms.get());
        let answer = work.await;
        // One turn is the one in which this goes on.
        if self.object.turns.get() > turns + 1 {
            self.cloud.overlaps.borrow_mut().insert((self.what, wait));
        }
        if self.cloud.now_ms.get() - began_ms >= SILENT_MS - 5_000 {
            self.object.slow.set(self.object.slow.get() + 1);
            self.object.excuses.set(self.object.excuses.get() + 1);
        }
        answer
    }
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "the real storage waits, and here it never does"
)]
impl Storage for Part {
    fn now_ms(&self) -> u64 {
        self.cloud
            .now_ms
            .get()
            .saturating_add_signed(self.cloud.clock_ahead_ms.get())
    }

    async fn get(&self, name: &str) -> Result<Option<Value>, Failure> {
        Ok(self.object.storage.borrow().get(name).cloned())
    }

    async fn put(&self, changes: Vec<(String, Value)>) -> Result<(), Failure> {
        self.change(changes.first().map_or("", |(name, _)| name)).await?;
        self.cloud.rows.set(self.cloud.rows.get() + changes.len() as u64);
        self.object.storage.borrow_mut().extend(changes);
        Ok(())
    }

    async fn delete(&self, name: &str) -> Result<(), Failure> {
        self.change(name).await?;
        if self.object.storage.borrow_mut().remove(name).is_some() {
            self.cloud.rows.set(self.cloud.rows.get() + 1);
        }
        Ok(())
    }

    async fn delete_all(&self) -> Result<(), Failure> {
        self.change("all").await?;
        let rows = self.object.storage.borrow().len() as u64;
        self.cloud.rows.set(self.cloud.rows.get() + rows);
        self.cloud.note(|| format!("{} is deleted", self.object.name));
        self.object.storage.borrow_mut().clear();
        self.object.alarm_ms.set(None);
        self.object.alarm_set.set(self.object.alarm_set.get() + 1);
        Ok(())
    }

    async fn list(&self, what: Listing<'_>) -> Result<Vec<(String, Value)>, Failure> {
        let storage = self.object.storage.borrow();
        let from = what.start.unwrap_or(what.prefix).to_owned();
        let found = storage
            .range(from..)
            .take_while(|(name, _)| name.starts_with(what.prefix));
        let mut found: Vec<_> = found.map(|(name, value)| (name.clone(), value.clone())).collect();
        if what.reverse {
            found.reverse();
        }
        found.truncate(what.limit.unwrap_or(usize::MAX));
        Ok(found)
    }

    async fn sync(&self) -> Result<(), Failure> {
        let wait_ms = self.cloud.below(20);
        self.outside("sync", self.cloud.sleep(wait_ms)).await;
        Ok(())
    }

    async fn get_alarm(&self) -> Result<Option<u64>, Failure> {
        Ok(self.object.alarm_ms.get())
    }

    async fn set_alarm(&self, wait_ms: u64) -> Result<(), Failure> {
        self.change("alarm").await?;
        // Cloudflare counts setting an alarm as a row written.
        self.cloud.rows.set(self.cloud.rows.get() + 1);
        let object = &self.object;
        object.alarm_ms.set(Some(self.now_ms() + wait_ms));
        object.given_up.set(false);
        object.alarm_set.set(object.alarm_set.get() + 1);
        object
            .alarm_lost
            .set(self.cloud.chance(self.cloud.faults.get().lose_alarm));
        if object.alarm_lost.get() {
            self.cloud.note(|| format!("the alarm of {} is lost", object.name));
        } else {
            self.cloud.ring_later(object, wait_ms + self.cloud.below(30), 0);
        }
        Ok(())
    }
}

impl Others for Part {
    async fn people(&self, names: &[String]) -> Result<BTreeMap<String, i64>, Failure> {
        let names = serde_json::to_string(names).unwrap();
        let people = self.cloud.object("the people");
        let asked = |part| async move { answer_people(&part, "/chats", &names, [0; 16]).await };
        let found = self.outside("people", self.cloud.call(&people, "people", asked)).await;
        if found.is_err() {
            self.object.blind.set(self.object.blind.get() + 1);
        }
        let (status, body) = found?;
        if status == 500 {
            // Like `read_chats`, which older versions don't have, and this has to run with them too (SIM-7).
            return Err(Failure("the list of people is damaged".into()));
        }
        Ok(serde_json::from_str(&body).unwrap())
    }

    async fn tell(&self, mut call: Call) -> Option<String> {
        let what = match call.method {
            "sendMessage" if call.body.contains("Nobody answered") => "last message",
            "sendMessage" => "message",
            "editMessageText" => "change",
            _ => "reply",
        };
        self.cloud.leaves(&self.object.name, &mut call);
        let faults = self.cloud.faults.get();
        let (there_ms, mut back_ms) = (1 + self.cloud.below(400), 1 + self.cloud.below(400));
        if self.cloud.chance(faults.hide_message) {
            back_ms = TELEGRAM_MS;
            self.object.excuses.set(self.object.excuses.get() + 1);
        } else if self.cloud.chance(faults.delay_call) {
            back_ms = self.cloud.below(TELEGRAM_MS - there_ms);
        }
        let (slot, task) = (Rc::new(RefCell::new(None)), self.cloud.running.get());
        let answer = slot.clone();
        self.cloud.after(there_ms, move |cloud| {
            let taken = cloud.telegram(&call).filter(|_| back_ms < TELEGRAM_MS);
            cloud.after(back_ms.min(TELEGRAM_MS - there_ms), move |cloud| {
                answer.replace(Some(taken));
                cloud.poll(task);
            });
        });
        self.outside(what, Slot(slot)).await
    }

    async fn tell_list(&self, due_ms: Option<u64>, version: u64) -> Result<(), Failure> {
        let (all, key) = (self.cloud.object("the list"), self.object.name.clone());
        let told = move |part| async move { list::update(&part, &key, due_ms, version).await };
        self.outside("list", self.cloud.call(&all, "list", told)).await
    }

    fn log(&self, step: &str, error: &str) {
        self.cloud.note(|| format!("{} logs: {step} {error}", self.object.name));
    }
}
