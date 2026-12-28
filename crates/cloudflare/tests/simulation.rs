//! Many alerts, with random plans, delays, refusals, answers, crashes, lost alarms and repeated timers (TST-4).
//! Each history is one alert, because each alert has an object of its own. A seed decides everything, so a
//! failure can be repeated exactly.

mod pocket;

use bellrope_cloudflare::pager::{handle, report, retry_at, wake};
use bellrope_core::engine::{Alert, Answer, Entry, Event, Place, Plan, Status};
use pocket::{now, Pocket};
use std::collections::BTreeMap;

/// How late an alert is when the check each minute wakes it.
const CHECK_MS: u64 = 60_000;

/// A small random number generator (`SplitMix64`), so the same seed gives the same run everywhere.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % limit
    }

    fn small(&mut self, limit: u32) -> u32 {
        u32::try_from(self.below(limit.into())).unwrap_or(0)
    }

    fn plan(&mut self) -> Plan {
        Plan {
            waits_ms: (0..=self.below(5)).map(|_| 1_000 + self.below(60_000)).collect(),
            steps_per_pass: self.small(4),
            return_after_ms: (self.below(2) == 0).then(|| 1_000 + self.below(60_000)),
        }
    }
}

/// One alert, and what the program itself can't see.
struct World {
    seed: u64,
    host: Pocket,
    /// Whether the sender was told that this round is safe.
    accepted: bool,
    crashes: usize,
    /// How many steps each round has. A new round can take a new plan.
    steps: BTreeMap<u64, u32>,
    /// The round that ended last, and how many messages were sent until then.
    ended: Option<(u64, usize)>,
}

impl World {
    /// The program runs. It can stop after a few changes, and then nothing of it is left but what was stored.
    fn run<T>(&mut self, changes: Option<u32>, work: impl Fn(&Pocket) -> Option<T>) -> Option<T> {
        self.host.changes_left.set(changes);
        let done = work(&self.host);
        self.host.changes_left.set(None);
        self.crashes += usize::from(done.is_none());
        self.look();
        done
    }

    /// What must hold after each run, wherever it stopped.
    fn look(&mut self) {
        let seed = self.seed;
        let messages = self.host.messages.borrow();
        if let Some((round, until)) = self.ended {
            let late = messages[until..].iter().any(|place| place.round <= round);
            assert!(!late, "seed {seed}: a message after round {round} ended (ENG-4)");
        }
        let Some((alert, plan)) = self.host.saved.borrow().clone() else {
            assert!(!self.accepted, "seed {seed}: an accepted alert was lost (ENG-1)");
            return;
        };
        self.steps
            .insert(alert.place.round, u32::try_from(plan.waits_ms.len()).unwrap());
        if alert.status != Status::Open && self.ended.is_none_or(|(round, _)| round < alert.place.round) {
            self.ended = Some((alert.place.round, messages.len()));
        }
    }

    fn receive(&mut self, plan: &Plan, changes: Option<u32>) {
        let round = |host: &Pocket| host.alert().map(|alert| alert.place.round);
        let before = round(&self.host);
        let now_ms = self.host.now_ms.get();
        let accepted = self.run(changes, |host| {
            now(handle(host, Some(plan), Event::Received { now_ms })).ok()?;
            now(report(host)).ok()
        });
        // A request that failed says nothing about a round that it started, and changes nothing about an older one.
        self.accepted = accepted.is_some() || (self.accepted && before == round(&self.host));
    }

    /// Someone presses a button, of this round or of the one before.
    fn answer(&mut self, answer: Answer, old: bool, changes: Option<u32>) {
        let Some(before) = self.host.alert() else { return };
        let round = before.place.round.saturating_sub(u64::from(old));
        let now_ms = self.host.now_ms.get();
        self.run(changes, |host| {
            now(handle(host, None, Event::Answered { round, answer, now_ms })).ok()?;
            now(report(host)).ok()
        });
        if round != before.place.round {
            assert_eq!(
                self.host.alert(),
                Some(before),
                "seed {}: an old button counted",
                self.seed
            );
        }
    }

    /// The alarm, or the check each minute. After a failure the alarm is set again, as the adapter does.
    fn wake(&mut self, changes: Option<u32>) {
        self.host.alarm_ms.set(None);
        let next = self.run(changes, |host| now(wake(host)).ok());
        let next = next.unwrap_or_else(|| Some(now(retry_at(&self.host))));
        let next = next.into_iter().chain(self.host.alarm_ms.get()).min();
        self.host.alarm_ms.set(next);
    }

    /// When the program runs again: by its alarm, or because the check each minute finds the alert late.
    fn next(&self) -> Option<u64> {
        let late_ms = self.host.listed_ms.get().map(|due_ms| due_ms + CHECK_MS);
        self.host.alarm_ms.get().into_iter().chain(late_ms).min()
    }

    fn is_over(&self) -> bool {
        self.host.timers.borrow().is_empty() && self.host.listed_ms.get().is_none()
    }

    /// What the whole history must say, once nothing is left to do.
    fn judge(&self) {
        let seed = self.seed;
        let history = self.host.history.borrow();
        for (round, steps) in &self.steps {
            let finished: Vec<u32> = history
                .iter()
                .filter(|(entry, at)| {
                    at.round == *round && matches!(entry, Entry::TimedOut | Entry::Missed | Entry::Refused)
                })
                .map(|(_, at)| at.step)
                .collect();
            let mut each = finished.clone();
            // A refused step that waited has two lines: that it was refused, and that it then ran out of time.
            each.dedup();
            let count = u32::try_from(each.len()).unwrap();
            assert_eq!(
                each,
                (0..count).collect::<Vec<_>>(),
                "seed {seed}: a step was skipped (ENG-3)"
            );
            assert!(count <= *steps);
        }
        let alert = self.host.alert().unwrap();
        assert_ne!(alert.status, Status::Open, "seed {seed}: it never ended (ENG-2)");
        if alert.status == Status::Unanswered {
            let last = history.iter().rfind(|(_, at)| at.round == alert.place.round);
            let end = self.steps[&alert.place.round] - 1;
            assert_eq!(
                last.map(|(_, at)| at.step),
                Some(end),
                "seed {seed}: someone was missed"
            );
            assert!(
                self.host.last_messages.get() >= 1,
                "seed {seed}: no last message (PLAN-5)"
            );
        }
        let mut sent = BTreeMap::new();
        for place in self.host.taken.borrow().iter() {
            *sent.entry((place.round, place.step)).or_insert(0) += 1;
        }
        // Only a crash repeats a message that a person has (ENG-5). A refused one reached nobody.
        let repeats: usize = sent.values().map(|count| count - 1).sum();
        assert!(repeats <= self.crashes, "seed {seed}: {repeats} repeated messages");
    }
}

type Outcome = (Option<Alert>, Vec<(Entry, Place)>, Vec<Place>);

/// Runs one simulated history and checks it. Returns everything that can be seen from outside.
fn simulate(seed: u64) -> Outcome {
    let mut random = Random(seed);
    let mut world = World {
        seed,
        host: Pocket::default(),
        accepted: false,
        crashes: 0,
        steps: BTreeMap::new(),
        ended: None,
    };
    for _ in 0..200 {
        // About one in three runs crashes within its first few changes.
        let changes = (random.below(3) == 0).then(|| random.small(8));
        world.host.now_ms.set(world.host.now_ms.get() + random.below(10_000));
        let refuses = (0..5).filter(|_| random.below(4) == 0).collect();
        world.host.refuses.replace(refuses);
        match random.below(20) {
            0..3 => world.receive(&random.plan(), changes),
            3 => world.answer(Answer::Acknowledge, random.below(3) == 0, changes),
            4 => world.answer(Answer::Resolve, random.below(3) == 0, changes),
            // Cloudflare loses the alarm, so only the check each minute is left (ENG-10).
            5 => world.host.alarm_ms.set(None),
            // An alarm that comes although nothing asked for it, such as one that is repeated.
            6 => world.wake(changes),
            _ => {
                if world.next().is_some_and(|at_ms| at_ms <= world.host.now_ms.get()) {
                    world.wake(changes);
                }
            }
        }
    }
    // The sender sends until it is told that the alert is safe, and nothing crashes any more.
    world.receive(&random.plan(), None);
    assert!(world.accepted);
    for _ in 0..200 {
        if world.is_over() {
            break;
        }
        let next = world.next();
        let at_ms = next.unwrap_or_else(|| panic!("seed {seed}: it waits, and nothing wakes it"));
        world.host.now_ms.set(world.host.now_ms.get().max(at_ms));
        world.wake(None);
    }
    assert!(world.is_over(), "seed {seed}: the timers never end");
    world.judge();
    (
        world.host.alert(),
        world.host.history.take(),
        world.host.messages.take(),
    )
}

#[test]
fn no_accepted_alert_is_lost_and_nobody_is_skipped() {
    // The nightly check asks for more (CHK-3).
    let seeds: u64 = std::env::var("BELLROPE_SEEDS")
        .map_or(500, |text| text.parse().expect("BELLROPE_SEEDS must be a whole number"));
    for seed in 0..seeds {
        simulate(seed);
    }
}

#[test]
fn the_same_seed_gives_the_same_result() {
    assert_eq!(simulate(42), simulate(42));
    assert_ne!(simulate(42), simulate(43));
}
