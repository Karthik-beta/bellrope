//! The verified core of Bellrope: events in, new state and a list of actions out.
//!
//! This is a throwaway example for Phase 0, and Phase 1 deletes it. One fake alert is saved,
//! waits for a timer, and is counted once even if the timer repeats.
//!
//! The crate has no standard library, so it can't reach a clock, network, file or environment.
#![no_std]
// Verus generates methods without documentation. The ordinary build still requires it.
#![cfg_attr(verus_only, allow(missing_docs))]
#![forbid(
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::string_slice,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable,
    clippy::unwrap_used
)]

extern crate alloc;

pub mod engine;

use alloc::vec::Vec;
use vstd::prelude::*;

verus! {

/// The highest value a count can reach.
pub const COUNT_LIMIT: u32 = 3;

/// How long an alert waits before it is counted, in milliseconds.
pub const TIMER_MS: u64 = 10_000;

/// What is saved for one alert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alert {
    /// How often the alert was counted, never above [`COUNT_LIMIT`].
    pub count: u32,
    /// Whether the timer has already been handled.
    pub counted: bool,
}

/// Something that happened. The time is part of the event, so the core needs no clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// An alert arrived.
    Received {
        /// The time of arrival, in milliseconds.
        now_ms: u64,
    },
    /// The alert's timer fired. Cloudflare may repeat this.
    TimerFired,
}

/// What a log entry says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// A new alert was saved.
    Saved,
    /// The timer was handled and the alert was counted.
    Counted,
    /// The timer had already been handled, so nothing changed.
    Repeated,
    /// The timer fired for an alert that was never saved.
    Unknown,
}

/// Something the adapter must do. Actions are carried out in order, and each finishes before the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Set the alert's timer.
    SetTimer {
        /// When the timer fires, in milliseconds.
        due_ms: u64,
    },
    /// Save the alert, so that it survives a restart.
    Save {
        /// The new state.
        alert: Alert,
    },
    /// Write a log entry.
    Record {
        /// What to write.
        entry: Entry,
    },
}

/// The answer to one event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    /// The state after the event.
    pub alert: Option<Alert>,
    /// What to do, in order.
    pub actions: Vec<Action>,
}

/// Returns the next count, never above `limit`.
/// There is no precondition: the caller is not verified, so none could be relied on.
#[must_use]
pub fn next_count(count: u32, limit: u32) -> (next: u32)
    ensures
        next <= limit,
        count < limit ==> next == count + 1,
        count >= limit ==> next == limit,
{
    if count < limit {
        count.saturating_add(1)
    } else {
        limit
    }
}

/// When the timer of an alert fires: after the wait, or at the end of time.
pub open spec fn due(now_ms: u64) -> u64 {
    if now_ms + TIMER_MS > u64::MAX { u64::MAX } else { (now_ms + TIMER_MS) as u64 }
}

/// Decides what follows from an event. It never performs an action itself.
#[must_use]
pub fn decide(saved: Option<Alert>, event: Event) -> (decision: Decision)
    ensures
        // A saved alert is never lost.
        saved is Some ==> decision.alert is Some,
        // An alert that arrives is always kept.
        event is Received ==> decision.alert is Some,
        // An alert that was saved before is not changed by arriving again.
        event is Received && saved is Some ==> decision.alert == saved && decision.actions@.len() == 0,
        // For a new alert, the timer is set before the alert is saved. A crash in between leaves a
        // timer with nothing to do, never a saved alert without a timer.
        event is Received && saved is None ==> {
            &&& decision.alert == Some(Alert { count: 0, counted: false })
            &&& decision.actions@ == seq![
                Action::SetTimer { due_ms: due(event->now_ms) },
                Action::Save { alert: decision.alert->0 },
                Action::Record { entry: Entry::Saved },
            ]
        },
        // A timer marks its alert as counted, and saves that.
        event is TimerFired && saved is Some && !saved->0.counted ==> {
            &&& decision.alert->0.counted
            &&& decision.alert->0.count <= COUNT_LIMIT
            &&& saved->0.count < COUNT_LIMIT ==> decision.alert->0.count == saved->0.count + 1
            &&& decision.actions@ == seq![
                Action::Save { alert: decision.alert->0 },
                Action::Record { entry: Entry::Counted },
            ]
        },
        // A repeated timer changes nothing, and saves nothing.
        event is TimerFired && saved is Some && saved->0.counted ==> decision.alert == saved
            && decision.actions@ == seq![Action::Record { entry: Entry::Repeated }],
        // A timer without an alert does not create one.
        event is TimerFired && saved is None ==> decision.alert is None
            && decision.actions@ == seq![Action::Record { entry: Entry::Unknown }],
{
    let mut actions = Vec::new();
    let alert = match (event, saved) {
        (Event::Received { .. }, Some(alert)) => Some(alert),
        (Event::Received { now_ms }, None) => {
            let alert = Alert { count: 0, counted: false };
            actions.push(Action::SetTimer { due_ms: now_ms.saturating_add(TIMER_MS) });
            actions.push(Action::Save { alert });
            actions.push(Action::Record { entry: Entry::Saved });
            Some(alert)
        },
        (Event::TimerFired, Some(alert)) if alert.counted => {
            actions.push(Action::Record { entry: Entry::Repeated });
            Some(alert)
        },
        (Event::TimerFired, Some(alert)) => {
            let alert = Alert { count: next_count(alert.count, COUNT_LIMIT), counted: true };
            actions.push(Action::Save { alert });
            actions.push(Action::Record { entry: Entry::Counted });
            Some(alert)
        },
        (Event::TimerFired, None) => {
            actions.push(Action::Record { entry: Entry::Unknown });
            None
        },
    };
    Decision { alert, actions }
}

} // verus!
#[cfg(test)]
mod tests {
    use super::{decide, next_count, Action, Alert, Entry, Event, TIMER_MS};
    use alloc::vec;

    #[test]
    fn counts_up_and_stops_at_the_limit() {
        assert_eq!(next_count(0, 3), 1);
        assert_eq!(next_count(2, 3), 3);
        assert_eq!(next_count(3, 3), 3);
        assert_eq!(next_count(9, 3), 3);
        assert_eq!(next_count(0, 0), 0);
        assert_eq!(next_count(u32::MAX, u32::MAX), u32::MAX);
    }

    #[test]
    fn a_new_alert_gets_its_timer_before_it_is_saved() {
        let alert = Alert {
            count: 0,
            counted: false,
        };
        let decision = decide(None, Event::Received { now_ms: 5 });
        assert_eq!(decision.alert, Some(alert));
        assert_eq!(
            decision.actions,
            vec![
                Action::SetTimer { due_ms: 5 + TIMER_MS },
                Action::Save { alert },
                Action::Record { entry: Entry::Saved },
            ]
        );
    }

    #[test]
    fn a_repeated_timer_changes_nothing() {
        let first = decide(
            Some(Alert {
                count: 0,
                counted: false,
            }),
            Event::TimerFired,
        );
        assert_eq!(
            first.alert,
            Some(Alert {
                count: 1,
                counted: true
            })
        );
        let again = decide(first.alert, Event::TimerFired);
        assert_eq!(again.alert, first.alert);
        assert_eq!(again.actions, vec![Action::Record { entry: Entry::Repeated }]);
    }

    #[test]
    fn a_timer_without_an_alert_creates_nothing() {
        let decision = decide(None, Event::TimerFired);
        assert_eq!(decision.alert, None);
        assert_eq!(decision.actions, vec![Action::Record { entry: Entry::Unknown }]);
    }
}
