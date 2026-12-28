//! Replays random histories of the Quint model in `spec/engine.qnt` against the adapter's steps and the core (KEEP-1, PRF-7).

mod pocket;

use bellrope_cloudflare::pager::handle;
use bellrope_core::engine::{decide, Answer, Entry, Event, Place, Plan, Status, Timer};
use pocket::{now, Pocket, Stop};
use quint_connect::{quint_run, switch, Driver, Result, State, Step};
use serde::Deserialize;
use std::collections::BTreeSet;

/// The size of the model: `large` has three contacts.
const LAST: u32 = 2;

/// A place in the model. The timer that brings an alert back has the step after the last one.
type Spot = (u64, u32);

fn place((round, step): Spot) -> Place {
    Place { round, step }
}

fn timer(spot: Spot) -> Timer {
    if spot.1 > LAST {
        Timer::Return { round: spot.0 }
    } else {
        Timer::Step(place(spot))
    }
}

fn spot(timer: Timer) -> Spot {
    match timer {
        Timer::Step(place) => (place.round, place.step),
        Timer::Return { round } => (round, LAST + 1),
    }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
struct ModelAlert {
    status: String,
    round: u64,
    step: u32,
    sent: bool,
    refused: bool,
    returns: bool,
}

/// What the model says is saved, waiting and on its way.
#[derive(Debug, PartialEq, Eq, Deserialize)]
struct Model {
    #[serde(rename = "large::engine::alert")]
    alert: ModelAlert,
    #[serde(rename = "large::engine::timers")]
    timers: BTreeSet<Spot>,
    #[serde(rename = "large::engine::sending")]
    sending: BTreeSet<Spot>,
    #[serde(rename = "large::engine::seen")]
    seen: Seen,
}

/// The engine can't see these, so the test keeps them itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
struct Seen {
    accepted: bool,
    failed: BTreeSet<Spot>,
}

/// The program, and what the engine can't see.
#[derive(Default)]
struct Host {
    pocket: Pocket,
    sending: BTreeSet<Spot>,
    accepted: bool,
    covered: Covered,
}

/// What was replayed. When the test ends, nothing may be missing.
#[derive(Default)]
struct Covered(BTreeSet<String>);

impl Drop for Covered {
    fn drop(&mut self) {
        let all = [
            "answer",
            "crash",
            "delivered",
            "fire",
            "init",
            "receive",
            "refused",
            "startSending",
            "stop:afterSaving",
            "stop:beforeSaving",
            "stop:never",
        ];
        assert!(
            std::thread::panicking() || self.0.iter().eq(all.iter()),
            "only these were replayed: {:?}",
            self.0
        );
    }
}

impl Host {
    /// Handles an event. `stop` says where the program stops, as in the model.
    fn handle(&mut self, event: Event, stop: &str) {
        self.covered.0.insert(format!("stop:{stop}"));
        self.pocket.stop.set(match stop {
            "beforeSaving" => Some(Stop::Before),
            "afterSaving" => Some(Stop::After),
            _ => None,
        });
        let plan = Plan {
            waits_ms: vec![1_000; 3],
            steps_per_pass: 2,
            return_after_ms: None,
        };
        let crashed = now(handle(&self.pocket, Some(&plan), event)).is_err();
        assert_eq!(
            crashed,
            stop != "never",
            "the program stops exactly where the model does"
        );
        if crashed {
            self.sending.clear();
        }
    }

    fn receive(&mut self, stop: &str) {
        self.handle(Event::Received { now_ms: 0 }, stop);
        self.accepted |= stop == "never";
    }

    /// The core must want exactly the message that the model starts to send.
    fn start_sending(&mut self) {
        let (alert, plan) = self.pocket.saved.borrow().clone().expect("an alert");
        let wanted = decide(&plan, Some(alert), Event::Restarted).contact.expect("a message");
        self.sending.insert((wanted.round, wanted.step));
    }

    fn answer(&mut self, round: u64, status: &str, returns: bool, stop: &str) {
        let answer = if status == "resolved" {
            Answer::Resolve
        } else {
            Answer::Acknowledge
        };
        // The model chooses at the answer whether the alert comes back. Here the plan says so.
        if let Some((_, plan)) = self.pocket.saved.borrow_mut().as_mut() {
            plan.return_after_ms = returns.then_some(5_000);
        }
        let event = Event::Answered {
            round,
            answer,
            now_ms: 0,
        };
        self.handle(event, stop);
    }

    fn failed(&self) -> BTreeSet<Spot> {
        let history = self.pocket.history.borrow();
        let failures = history
            .iter()
            .filter(|(entry, _)| matches!(entry, Entry::Refused | Entry::Missed));
        failures.map(|(_, at)| (at.round, at.step)).collect()
    }
}

impl State<Host> for Model {
    fn from_driver(host: &Host) -> Result<Self> {
        let alert = host.pocket.alert();
        let status = match alert.map(|alert| alert.status) {
            None => "none",
            Some(Status::Open) => "open",
            Some(Status::Acknowledged) => "acknowledged",
            Some(Status::Resolved) => "resolved",
            Some(Status::Unanswered) => "unanswered",
        };
        Ok(Self {
            alert: ModelAlert {
                status: status.to_owned(),
                round: alert.map_or(0, |alert| alert.place.round),
                step: alert.map_or(0, |alert| alert.place.step),
                sent: alert.is_some_and(|alert| alert.sent),
                refused: alert.is_some_and(|alert| alert.refused),
                returns: alert.is_some_and(|alert| alert.returns),
            },
            timers: host
                .pocket
                .timers
                .borrow()
                .iter()
                .map(|(_, timer)| spot(*timer))
                .collect(),
            sending: host.sending.clone(),
            seen: Seen {
                accepted: host.accepted,
                failed: host.failed(),
            },
        })
    }
}

impl Driver for Host {
    type State = Model;

    fn step(&mut self, taken: &Step) -> Result {
        self.covered.0.insert(taken.action_taken.clone());
        switch!(taken {
            init => {
                self.pocket = Pocket::default();
                self.accepted = false;
                self.sending.clear();
            },
            receive(stop: String) => self.receive(&stop),
            startSending => self.start_sending(),
            delivered(place: Spot) => {
                self.sending.remove(&place);
                self.handle(Event::Taken(self::place(place)), "never");
            },
            refused(place: Spot, stop: String) => {
                self.sending.remove(&place);
                self.handle(Event::Refused { place: self::place(place), now_ms: 0 }, &stop);
            },
            crash => self.sending.clear(),
            fire(place: Spot, stop: String) => {
                self.handle(Event::Fired { timer: timer(place), now_ms: 0 }, &stop);
            },
            answer(round: u64, status: String, returns: bool, stop: String) => {
                self.answer(round, &status, returns, &stop);
            },
        })
    }
}

#[quint_run(spec = "../../spec/engine.qnt", main = "large", max_samples = 300, max_steps = 25)]
fn random_histories_match_the_engine_model() -> impl Driver {
    Host::default()
}
