//! The journey of one fake alert, in memory and without real waiting (ARC-2, ARC-5, ARC-6).

mod memory;

use bellrope_cloudflare::journey::{fire_timers, handle};
use bellrope_core::{decide, Alert, Decision, Entry, Event, TIMER_MS};
use memory::{now, Crash, Memory};

fn receive(host: &Memory, id: &str) -> Result<Option<Alert>, Crash> {
    now(handle(
        host,
        id,
        Event::Received {
            now_ms: host.now_ms.get(),
        },
    ))
}

#[test]
fn an_alert_is_saved_and_counted_once_when_its_timer_fires() {
    let host = Memory::default();
    assert_eq!(
        receive(&host, "a"),
        Ok(Some(Alert {
            count: 0,
            counted: false
        }))
    );
    assert_eq!(
        now(fire_timers(&host)),
        Ok(Some(TIMER_MS)),
        "too early, so nothing fires"
    );
    host.now_ms.set(TIMER_MS);
    assert_eq!(now(fire_timers(&host)), Ok(None));
    assert_eq!(
        host.alerts.borrow()["a"],
        Alert {
            count: 1,
            counted: true
        }
    );
    assert_eq!(
        *host.log.borrow(),
        [("a".into(), Entry::Saved), ("a".into(), Entry::Counted)]
    );
}

#[test]
fn sending_an_alert_again_changes_nothing() {
    let host = Memory::default();
    let first = receive(&host, "a");
    host.now_ms.set(5);
    assert_eq!(receive(&host, "a"), first);
    assert_eq!(host.timers.borrow().len(), 1);
}

#[test]
fn a_crash_at_any_point_loses_no_alert_and_counts_none_twice() {
    for changes in 0..=5 {
        let host = Memory::default();
        host.changes_left.set(Some(changes));
        let accepted = receive(&host, "a").is_ok();
        host.now_ms.set(TIMER_MS);
        let _ = now(fire_timers(&host));
        host.changes_left.set(None);
        assert_eq!(now(fire_timers(&host)), Ok(None));
        let alert = host.alerts.borrow().get("a").copied();
        let counted = Some(Alert {
            count: 1,
            counted: true,
        });
        assert!(
            alert == counted || (!accepted && alert.is_none()),
            "crash after {changes} changes: {alert:?}"
        );
    }
}

#[test]
fn an_alert_that_keeps_failing_holds_up_no_other_and_is_tried_again() {
    let host = Memory::default();
    for id in ["a", "b"] {
        assert!(receive(&host, id).is_ok());
    }
    host.broken.replace(Some("a".into()));
    for tries in 1..=8 {
        host.now_ms.set(tries * TIMER_MS);
        assert_eq!(now(fire_timers(&host)), Ok(Some((tries + 1) * TIMER_MS)));
    }
    assert!(host.alerts.borrow()["b"].counted);
    assert!(!host.alerts.borrow()["a"].counted);
    assert_eq!(*host.failures.borrow(), ["a"; 8]);
    host.broken.replace(None);
    host.now_ms.set(9 * TIMER_MS);
    assert_eq!(now(fire_timers(&host)), Ok(None));
    assert_eq!(host.alerts.borrow()["a"].count, 1);
}

#[test]
fn replaying_the_same_events_gives_the_same_states_and_actions() {
    let events = [
        Event::TimerFired,
        Event::Received { now_ms: 7 },
        Event::TimerFired,
        Event::Received { now_ms: 9 },
        Event::TimerFired,
    ];
    let replay = || {
        let mut saved = None;
        let step = |event| {
            let decision = decide(saved, event);
            saved = decision.alert;
            decision
        };
        events.into_iter().map(step).collect::<Vec<Decision>>()
    };
    assert_eq!(replay(), replay());
}
