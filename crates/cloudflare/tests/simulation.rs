//! Many alerts, with random delays, crashes, restarts and repeated timers (TST-4). A seed decides
//! everything, so a failure can be repeated exactly.

mod memory;

use bellrope_cloudflare::journey::{fire_timers, handle, BATCH};
use bellrope_core::{Alert, Entry, Event};
use memory::{now, Memory};
use std::collections::{BTreeMap, BTreeSet};

/// A small random number generator (`SplitMix64`), so the same seed gives the same run everywhere.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % limit
    }
}

type Outcome = (BTreeMap<String, Alert>, Vec<(String, Entry)>);

/// Runs one simulated history and checks it. Returns everything that can be seen from outside.
fn simulate(seed: u64) -> Outcome {
    let mut random = Random(seed);
    let host = Memory::default();
    let mut accepted = BTreeSet::new();
    for _ in 0..200 {
        // About one in three steps crashes within its first few changes.
        let crash = random.below(3) == 0;
        host.changes_left
            .set(crash.then(|| u32::try_from(random.below(6)).unwrap_or(0)));
        host.now_ms.set(host.now_ms.get() + random.below(4_000));
        if random.below(2) == 0 {
            let id = random.below(100).to_string();
            let event = Event::Received {
                now_ms: host.now_ms.get(),
            };
            if now(handle(&host, &id, event)).is_ok() {
                accepted.insert(id);
            }
        } else {
            let _ = now(fire_timers(&host));
        }
    }
    host.changes_left.set(None);
    let mut next = now(fire_timers(&host));
    for _ in 0..200 {
        let Ok(Some(due_ms)) = next else { break };
        host.now_ms.set(host.now_ms.get().max(due_ms));
        next = now(fire_timers(&host));
    }
    assert_eq!(next, Ok(None), "seed {seed}: the timers never end");
    let alerts = host.alerts.take();
    for id in &accepted {
        assert_eq!(
            alerts.get(id),
            Some(&Alert {
                count: 1,
                counted: true
            }),
            "seed {seed}, alert {id}"
        );
    }
    (alerts, host.log.take())
}

#[test]
fn no_accepted_alert_is_lost_or_counted_twice() {
    // The nightly check asks for more (CHK-3).
    let seeds: u64 = std::env::var("BELLROPE_SEEDS")
        .map_or(500, |text| text.parse().expect("BELLROPE_SEEDS must be a whole number"));
    for seed in 0..seeds {
        simulate(seed);
    }
}

#[test]
fn the_same_seed_gives_the_same_result() {
    assert_eq!(simulate(42), simulate(42));
    assert_ne!(simulate(42), simulate(43));
}

#[test]
fn more_timers_than_one_batch_are_all_handled() {
    let host = Memory::default();
    for id in 0..=BATCH {
        assert!(now(handle(&host, &id.to_string(), Event::Received { now_ms: 0 })).is_ok());
    }
    host.now_ms.set(u64::MAX);
    assert!(
        matches!(now(fire_timers(&host)), Ok(Some(_))),
        "one is left for the next run"
    );
    assert_eq!(now(fire_timers(&host)), Ok(None));
    assert!(host.alerts.borrow().values().all(|alert| alert.counted));
}
