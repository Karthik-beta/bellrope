//! Replays random histories of the Quint model in `spec/engine.qnt` against the core (KEEP-1).

use bellrope_core::engine::{decide, Action, Alert, Answer, Entry, Event, Place, Plan, Status, Timer};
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

/// A host in memory. It carries out actions one at a time, and can stop between any two.
#[derive(Default)]
struct Host {
    alert: Option<Alert>,
    timers: BTreeSet<Spot>,
    sending: BTreeSet<Spot>,
    seen: Seen,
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
    fn handle(&mut self, returns: bool, event: Event, stop: &str) {
        self.covered.0.insert(format!("stop:{stop}"));
        let plan = Plan {
            waits_ms: vec![1_000; 3],
            return_after_ms: returns.then_some(5_000),
        };
        for action in decide(&plan, self.alert, event).actions() {
            match action {
                Action::SetTimer { timer, .. } => {
                    self.timers.insert(spot(timer));
                }
                Action::Save { .. } if stop == "beforeSaving" => return self.sending.clear(),
                Action::Save { alert, entry, at } => {
                    self.alert = Some(alert);
                    if matches!(entry, Entry::Refused | Entry::Missed) {
                        self.seen.failed.insert((at.round, at.step));
                    }
                    if stop == "afterSaving" {
                        return self.sending.clear();
                    }
                }
                Action::RemoveTimer(timer) => {
                    self.timers.remove(&spot(timer));
                }
                // The model starts to send in a step of its own.
                Action::Contact(_) => {}
            }
        }
    }

    fn receive(&mut self, stop: &str) {
        self.handle(false, Event::Received { now_ms: 0 }, stop);
        self.seen.accepted |= stop == "never";
    }

    /// The core must want exactly the message that the model starts to send.
    fn start_sending(&mut self) {
        let plan = Plan {
            waits_ms: vec![1_000; 3],
            return_after_ms: None,
        };
        let wanted = decide(&plan, self.alert, Event::Restarted).contact.expect("a message");
        self.sending.insert((wanted.round, wanted.step));
    }

    fn answer(&mut self, round: u64, status: &str, returns: bool, stop: &str) {
        let answer = if status == "resolved" {
            Answer::Resolve
        } else {
            Answer::Acknowledge
        };
        self.handle(
            returns,
            Event::Answered {
                round,
                answer,
                now_ms: 0,
            },
            stop,
        );
    }
}

impl State<Host> for Model {
    fn from_driver(host: &Host) -> Result<Self> {
        let status = match host.alert.map(|alert| alert.status) {
            None => "none",
            Some(Status::Open) => "open",
            Some(Status::Acknowledged) => "acknowledged",
            Some(Status::Resolved) => "resolved",
            Some(Status::Unanswered) => "unanswered",
        };
        Ok(Self {
            alert: ModelAlert {
                status: status.to_owned(),
                round: host.alert.map_or(0, |alert| alert.place.round),
                step: host.alert.map_or(0, |alert| alert.place.step),
                sent: host.alert.is_some_and(|alert| alert.sent),
                returns: host.alert.is_some_and(|alert| alert.returns),
            },
            timers: host.timers.clone(),
            sending: host.sending.clone(),
            seen: host.seen.clone(),
        })
    }
}

impl Driver for Host {
    type State = Model;

    fn step(&mut self, taken: &Step) -> Result {
        self.covered.0.insert(taken.action_taken.clone());
        switch!(taken {
            init => {
                (self.alert, self.seen) = (None, Seen::default());
                self.timers.clear();
                self.sending.clear();
            },
            receive(stop: String) => self.receive(&stop),
            startSending => self.start_sending(),
            delivered(place: Spot) => {
                self.sending.remove(&place);
                self.handle(false, Event::Taken(self::place(place)), "never");
            },
            refused(place: Spot, stop: String) => {
                self.sending.remove(&place);
                self.handle(false, Event::Refused { place: self::place(place), now_ms: 0 }, &stop);
            },
            crash => self.sending.clear(),
            fire(place: Spot, stop: String) => {
                self.handle(false, Event::Fired { timer: timer(place), now_ms: 0 }, &stop);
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
