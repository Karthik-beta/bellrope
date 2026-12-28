//! Sends any sequence of events to the engine, and checks what must always hold (TST-3).
#![no_main]

use arbitrary::Arbitrary;
use bellrope_core::engine::{decide, Action, Answer, Event, Place, Plan, Status, Timer};

/// Which round and step an event is about, counted back from where the alert stands. Zero is the current one.
#[derive(Arbitrary, Debug)]
struct Back {
    rounds: u8,
    steps: u8,
}

#[derive(Arbitrary, Debug)]
enum Input {
    Received(u64),
    Taken(Back),
    Refused(Back, u64),
    StepFired(Back, u64),
    ReturnFired(Back, u64),
    Acknowledged(Back, u64),
    Resolved(Back, u64),
    Restarted,
}

#[derive(Arbitrary, Debug)]
struct History {
    waits_ms: Vec<u64>,
    steps_per_pass: u32,
    return_after_ms: Option<u64>,
    inputs: Vec<Input>,
}

fn event(input: &Input, now: Place) -> Event {
    let place = |back: &Back| Place {
        round: now.round.wrapping_sub(back.rounds.into()),
        step: now.step.wrapping_sub(back.steps.into()),
    };
    let answered = |back, answer, now_ms| Event::Answered {
        round: place(back).round,
        answer,
        now_ms,
    };
    match *input {
        Input::Received(now_ms) => Event::Received { now_ms },
        Input::Taken(ref back) => Event::Taken(place(back)),
        Input::Refused(ref back, now_ms) => Event::Refused {
            place: place(back),
            now_ms,
        },
        Input::StepFired(ref back, now_ms) => Event::Fired {
            timer: Timer::Step(place(back)),
            now_ms,
        },
        Input::ReturnFired(ref back, now_ms) => Event::Fired {
            timer: Timer::Return {
                round: place(back).round,
            },
            now_ms,
        },
        Input::Acknowledged(ref back, now_ms) => answered(back, Answer::Acknowledge, now_ms),
        Input::Resolved(ref back, now_ms) => answered(back, Answer::Resolve, now_ms),
        Input::Restarted => Event::Restarted,
    }
}

libfuzzer_sys::fuzz_target!(|history: History| {
    let History {
        waits_ms,
        steps_per_pass,
        return_after_ms,
        inputs,
    } = history;
    let plan = Plan {
        waits_ms,
        steps_per_pass,
        return_after_ms,
    };
    let mut saved = None;
    // The timer that the alert needs, once it is set.
    let mut waiting = None;
    for input in &inputs {
        let now = saved.map_or(Place { round: 0, step: 0 }, |alert: bellrope_core::engine::Alert| {
            alert.place
        });
        let decision = decide(&plan, saved, event(input, now));
        assert!(saved.is_none() || decision.alert.is_some(), "a saved alert was lost");
        let mut stored = saved;
        for action in decision.actions() {
            match action {
                Action::SetTimer { timer, .. } => waiting = Some(timer),
                Action::Save { alert, .. } => stored = Some(alert),
                Action::Contact(place) => {
                    let open = stored.is_some_and(|alert| alert.status == Status::Open && alert.place == place);
                    assert!(open, "someone was contacted who shouldn't be");
                }
                Action::RemoveTimer(_) => {}
            }
        }
        assert_eq!(stored, decision.alert, "a change wasn't saved");
        if let Some(alert) = stored {
            let after = [now.step, now.step.saturating_add(1), 0];
            assert!(after.contains(&alert.place.step), "a step was skipped");
            assert!(
                alert.place.step == 0 || (alert.place.step as usize) < plan.waits_ms.len(),
                "there is no such step"
            );
            if alert.status == Status::Open {
                assert_eq!(
                    waiting,
                    Some(Timer::Step(alert.place)),
                    "an open alert waits without a timer"
                );
            }
        }
        saved = stored;
    }
});
