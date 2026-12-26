//! Replays steps from the Quint model in `spec/alert.qnt` against the Rust code (PRF-7).

mod memory;

use bellrope_cloudflare::journey::{fire_timers, handle};
use bellrope_core::{Alert, Event, TIMER_MS};
use memory::{now, Memory};
use quint_connect::{quint_run, switch, Driver, Result, State, Step};
use serde::Deserialize;
use std::collections::BTreeSet;

/// The variables of the model.
#[expect(
    clippy::struct_excessive_bools,
    reason = "it mirrors the variables of the Quint model"
)]
#[derive(Debug, PartialEq, Eq, Deserialize)]
struct Model {
    accepted: bool,
    saved: bool,
    count: u32,
    counted: bool,
    timer: bool,
}

#[derive(Default)]
struct Journey {
    host: Memory,
    accepted: bool,
    covered: Covered,
}

/// The model's actions that were replayed. When the test ends, none may be missing.
#[derive(Default)]
struct Covered(BTreeSet<String>);

impl Drop for Covered {
    fn drop(&mut self) {
        let all = ["fire", "fireThenCrash", "init", "receive", "receiveThenCrash"];
        assert!(
            std::thread::panicking() || self.0.iter().eq(all.iter()),
            "only these were replayed: {:?}",
            self.0
        );
    }
}

impl Journey {
    fn alert(&self) -> Option<Alert> {
        self.host.alerts.borrow().get("a").copied()
    }

    /// Handles the arrival. `changes` is how many changes succeed before a crash.
    fn receive(&mut self, changes: Option<u32>) {
        self.host.changes_left.set(changes);
        let event = Event::Received {
            now_ms: self.host.now_ms.get(),
        };
        self.accepted |= now(handle(&self.host, "a", event)).is_ok();
    }

    /// Lets the timer fire. A crash comes just before the timer is removed.
    fn fire(&mut self, crash: bool) {
        let saves = u32::from(self.alert().is_some_and(|alert| !alert.counted));
        self.host.changes_left.set(crash.then_some(saves));
        self.host.now_ms.set(self.host.now_ms.get() + TIMER_MS);
        assert_eq!(now(fire_timers(&self.host)).is_err(), crash);
    }
}

impl State<Journey> for Model {
    fn from_driver(journey: &Journey) -> Result<Self> {
        let alert = journey.alert();
        Ok(Self {
            accepted: journey.accepted,
            saved: alert.is_some(),
            count: alert.map_or(0, |alert| alert.count),
            counted: alert.is_some_and(|alert| alert.counted),
            timer: !journey.host.timers.borrow().is_empty(),
        })
    }
}

impl Driver for Journey {
    type State = Model;

    fn step(&mut self, step: &Step) -> Result {
        self.covered.0.insert(step.action_taken.clone());
        switch!(step {
            init => (self.host, self.accepted) = (Memory::default(), false),
            receive => self.receive(None),
            receiveThenCrash => self.receive(Some(1)),
            fire => self.fire(false),
            fireThenCrash => self.fire(true),
        })
    }
}

// Quint Connect 0.1.2 can't replay a scripted run from Quint 0.35, so random steps cover the actions.
#[quint_run(spec = "../../spec/alert.qnt", max_samples = 100)]
fn random_steps_match_the_model() -> impl Driver {
    Journey::default()
}
