//! Replays steps from the Quint model in `spec/alert.qnt` against the Rust code (PRF-7).

mod memory;

use bellrope_cloudflare::journey::{fire_timers, handle};
use bellrope_core::{Alert, Event, TIMER_MS};
use memory::{now, Memory};
use quint_connect::{quint_run, quint_test, switch, Driver, Result, State, Step};
use serde::Deserialize;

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
        switch!(step {
            init => *self = Self::default(),
            receive => self.receive(None),
            receiveThenCrash => self.receive(Some(1)),
            fire => self.fire(false),
            fireThenCrash => self.fire(true),
        })
    }
}

#[cfg_attr(
    windows,
    ignore = "Quint's Windows launcher drops the ^ that Quint Connect passes. CI runs this on Linux"
)]
#[quint_test(spec = "../../spec/alert.qnt", test = "everyActionTest")]
fn every_action_matches_the_model() -> impl Driver {
    Journey::default()
}

#[quint_run(spec = "../../spec/alert.qnt", max_samples = 100)]
fn random_steps_match_the_model() -> impl Driver {
    Journey::default()
}
