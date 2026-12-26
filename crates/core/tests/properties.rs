//! Properties that hold for every input. A failure prints the smallest input and saves its seed (TST-1).

use bellrope_core::{decide, next_count, Action, Alert, Event, COUNT_LIMIT, TIMER_MS};
use proptest::prelude::*;

fn alert() -> impl Strategy<Value = Alert> {
    (any::<u32>(), any::<bool>()).prop_map(|(count, counted)| Alert { count, counted })
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        any::<u64>().prop_map(|now_ms| Event::Received { now_ms }),
        Just(Event::TimerFired)
    ]
}

proptest! {
    #[test]
    fn a_count_never_passes_its_limit(count: u32, limit: u32) {
        prop_assert!(next_count(count, limit) <= limit);
    }

    #[test]
    fn a_new_alert_waits_ten_seconds(now_ms: u64) {
        let due_ms = now_ms.saturating_add(TIMER_MS);
        prop_assert_eq!(decide(None, Event::Received { now_ms }).actions[0], Action::SetTimer { due_ms });
    }

    #[test]
    fn any_order_of_events_counts_once(events in proptest::collection::vec(event(), 0..20)) {
        let mut saved = None;
        for event in events {
            let next = decide(saved, event).alert;
            prop_assert!(saved.is_none() || next.is_some(), "a saved alert was lost");
            saved = next;
        }
        prop_assert!(saved.is_none_or(|alert| alert.count == u32::from(alert.counted)));
    }

    #[test]
    fn what_is_saved_is_the_new_state(saved in proptest::option::of(alert()), event in event()) {
        let decision = decide(saved, event);
        for action in &decision.actions {
            if let Action::Save { alert } = action {
                prop_assert_eq!(decision.alert, Some(*alert));
                prop_assert!(alert.count <= COUNT_LIMIT);
            }
        }
        let saves = decision.actions.iter().any(|action| matches!(action, Action::Save { .. }));
        prop_assert_eq!(saves, decision.alert != saved);
    }
}
