//! Sends any sequence of events to the core, and checks what must always hold (TST-3).
#![no_main]

use arbitrary::Arbitrary;
use bellrope_core::{decide, Event};

#[derive(Arbitrary, Debug)]
enum Input {
    Received(u64),
    TimerFired,
}

libfuzzer_sys::fuzz_target!(|inputs: Vec<Input>| {
    let mut saved = None;
    for input in inputs {
        let event = match input {
            Input::Received(now_ms) => Event::Received { now_ms },
            Input::TimerFired => Event::TimerFired,
        };
        let next = decide(saved, event).alert;
        assert!(saved.is_none() || next.is_some(), "a saved alert was lost");
        saved = next;
    }
    assert!(saved.is_none_or(|alert| alert.count == u32::from(alert.counted)), "counted more than once");
});
