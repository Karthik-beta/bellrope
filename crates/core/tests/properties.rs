//! Properties that hold for every input. A failure prints the smallest input and saves its seed (TST-1).

use bellrope_core::engine::{decide, Action, Alert, Answer, Decision, Event, Place, Plan, Status, Timer};
use proptest::prelude::*;

/// Numbers that are often equal, and sometimes the largest there is.
fn number() -> impl Strategy<Value = u64> {
    prop_oneof![4 => 0..4_u64, 1 => any::<u64>(), 1 => Just(u64::MAX)]
}

fn place() -> impl Strategy<Value = Place> {
    let step = prop_oneof![8 => 0..6_u32, 1 => Just(u32::MAX)];
    (number(), step).prop_map(|(round, step)| Place { round, step })
}

fn plan() -> impl Strategy<Value = Plan> {
    let waits = proptest::collection::vec(number(), 0..6);
    (waits, 0..4_u32, proptest::option::of(number())).prop_map(|(waits_ms, steps_per_pass, return_after_ms)| Plan {
        waits_ms,
        steps_per_pass,
        return_after_ms,
    })
}

fn alert() -> impl Strategy<Value = Alert> {
    let status = prop_oneof![
        Just(Status::Open),
        Just(Status::Acknowledged),
        Just(Status::Resolved),
        Just(Status::Unanswered)
    ];
    let marks = (any::<bool>(), any::<bool>(), any::<bool>());
    (status, place(), marks).prop_map(|(status, place, (sent, refused, returns))| Alert {
        status,
        place,
        sent,
        refused,
        returns,
    })
}

fn event() -> impl Strategy<Value = Event> {
    let timer = prop_oneof![
        3 => place().prop_map(Timer::Step),
        1 => number().prop_map(|round| Timer::Return { round })
    ];
    let answer = prop_oneof![Just(Answer::Acknowledge), Just(Answer::Resolve)];
    prop_oneof![
        number().prop_map(|now_ms| Event::Received { now_ms }),
        place().prop_map(Event::Taken),
        (place(), number()).prop_map(|(place, now_ms)| Event::Refused { place, now_ms }),
        (timer, number()).prop_map(|(timer, now_ms)| Event::Fired { timer, now_ms }),
        (number(), answer, number()).prop_map(|(round, answer, now_ms)| Event::Answered { round, answer, now_ms }),
        Just(Event::Restarted)
    ]
}

fn events() -> impl Strategy<Value = Vec<Event>> {
    proptest::collection::vec(event(), 0..40)
}

/// Every decision about one alert, from its first event on.
fn replay(plan: &Plan, events: &[Event]) -> Vec<Decision> {
    let mut saved = None;
    let step = |event: &Event| {
        let decision = decide(plan, saved, *event);
        saved = decision.alert;
        decision
    };
    events.iter().map(step).collect()
}

proptest! {
    #[test]
    fn a_step_never_passes_the_end_of_its_plan(plan in plan(), events in events()) {
        for alert in replay(&plan, &events).iter().filter_map(|decision| decision.alert) {
            prop_assert!(alert.place.step == 0 || (alert.place.step as usize) < plan.waits_ms.len());
        }
    }

    #[test]
    fn a_new_alert_waits_as_long_as_its_first_step(now_ms in number(), wait_ms in number()) {
        let plan = Plan { waits_ms: vec![wait_ms], steps_per_pass: 0, return_after_ms: None };
        let timer = Timer::Step(Place { round: 0, step: 0 });
        let due_ms = now_ms.saturating_add(wait_ms);
        let decision = decide(&plan, None, Event::Received { now_ms });
        prop_assert_eq!(decision.actions()[0], Action::SetTimer { timer, due_ms });
    }

    #[test]
    fn any_order_of_events_loses_no_alert_and_skips_no_step(plan in plan(), events in events()) {
        let mut saved: Option<Alert> = None;
        for decision in replay(&plan, &events) {
            if let Some(before) = saved {
                prop_assert!(decision.alert.is_some(), "a saved alert was lost");
                let (old, new) = (before.place, decision.alert.unwrap().place);
                let next = Place { step: old.step.saturating_add(1), ..old };
                let again = Place { round: old.round.saturating_add(1), step: 0 };
                prop_assert!([old, next, again].contains(&new), "{:?} after {:?}", new, old);
            }
            if let Some(alert) = decision.alert.filter(|alert| alert.status == Status::Open) {
                let is_new = saved.is_none_or(|before| (before.status, before.place) != (Status::Open, alert.place));
                let timer = decision.set.map(|(timer, _)| timer);
                prop_assert_eq!(timer, is_new.then_some(Timer::Step(alert.place)), "each step has its timer");
            }
            saved = decision.alert;
        }
    }

    #[test]
    fn what_is_saved_is_the_new_state(plan in plan(), saved in proptest::option::of(alert()), event in event()) {
        let decision = decide(&plan, saved, event);
        let actions = decision.actions();
        for action in &actions {
            match action {
                Action::Save { alert, .. } => prop_assert_eq!(decision.alert, Some(*alert)),
                Action::Contact(place) => {
                    let alert = decision.alert.unwrap();
                    prop_assert_eq!((alert.status, alert.place), (Status::Open, *place));
                }
                Action::SetTimer { .. } | Action::RemoveTimer(_) => {}
            }
        }
        let saves = actions.iter().any(|action| matches!(action, Action::Save { .. }));
        // A new round in the last possible round can look like the one before it.
        let last_round = saved.is_some_and(|alert| alert.place.round == u64::MAX);
        prop_assert!(saves == (decision.alert != saved) || (saves && last_round));
    }

    #[test]
    fn replaying_the_same_events_gives_the_same_states_and_actions(plan in plan(), events in events()) {
        let [first, second] = [(); 2].map(|()| {
            let decisions = replay(&plan, &events);
            let actions: Vec<_> = decisions.iter().map(Decision::actions).collect();
            (decisions, actions)
        });
        prop_assert_eq!(first, second);
    }
}
