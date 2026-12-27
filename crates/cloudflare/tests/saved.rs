//! What is saved can be read again, and damage is noticed instead of guessed at (ENG-11, KEEP-3).

use bellrope_cloudflare::saved::{read_timer_key, status_name, timer_key, Line, Saved};
use bellrope_core::engine::{Alert, Entry, Place, Plan, Status, Timer};

const PLACE: Place = Place { round: 7, step: 2 };

fn saved(status: Status, flags: [bool; 4], return_after_ms: Option<u64>) -> Saved {
    let [sent, returns, due, refused] = flags;
    Saved {
        alert: Alert {
            status,
            place: PLACE,
            sent,
            refused,
            returns,
        },
        plan: Plan {
            waits_ms: vec![10, 20, 30],
            steps_per_pass: 3,
            return_after_ms,
        },
        last_message_until_ms: due.then_some(80),
        lines: 9,
    }
}

#[test]
fn everything_that_is_saved_can_be_read_again() {
    for status in [Status::Open, Status::Acknowledged, Status::Resolved, Status::Unanswered] {
        for flag in 0..4 {
            let flags = [0, 1, 2, 3].map(|index| index == flag);
            for return_after_ms in [None, Some(0), Some(50)] {
                let saved = saved(status, flags, return_after_ms);
                assert_eq!(Saved::read(&saved.write()), Some(saved));
            }
        }
    }
}

/// Never change these numbers. Alerts that are already stored look like this.
#[test]
fn version_1_stays_readable() {
    let numbers = [1, 1, 7, 2, 1, 1, 0, 9, 1, 50, 0, 3, 10, 20, 30];
    let expected = saved(Status::Acknowledged, [true, true, false, false], Some(50));
    assert_eq!(Saved::read(&numbers), Some(expected.clone()));
    assert_eq!(expected.write(), numbers);
    let line = Line {
        at_ms: 5,
        entry: Entry::TimedOut,
        at: PLACE,
    };
    assert_eq!(Line::read(&[5, 3, 7, 2]), Some(line));
    assert_eq!(line.write(), [5, 3, 7, 2]);
}

#[test]
fn a_damaged_alert_is_noticed() {
    let good = saved(Status::Open, [true, false, false, false], None).write();
    // Each of these fields has values that nothing writes: version, status, step, the yes-or-no ones and
    // the length of a pass.
    for field in [0, 1, 3, 4, 5, 8, 10, 11] {
        let mut damaged = good.clone();
        damaged[field] = u64::MAX;
        assert_eq!(Saved::read(&damaged), None, "field {field}");
    }
    assert_eq!(Saved::read(&good[..11]), None);
    for damaged in [&[1, 7, 0, 0][..], &[1, 0, 0, u64::MAX], &[1, 0, 0]] {
        assert_eq!(Line::read(damaged), None);
    }
}

#[test]
fn every_line_of_the_history_has_its_own_words() {
    let entries = [
        (Entry::Opened, "opened"),
        (Entry::Taken, "taken"),
        (Entry::Refused, "refused"),
        (Entry::TimedOut, "timed out"),
        (Entry::Missed, "missed"),
        (Entry::Acknowledged, "acknowledged"),
        (Entry::Resolved, "resolved"),
    ];
    for (entry, what) in entries {
        let line = Line {
            at_ms: 5,
            entry,
            at: PLACE,
        };
        assert_eq!(Line::read(&line.write()), Some(line));
        assert_eq!(
            line.json(),
            format!(r#"{{"at_ms":5,"what":"{what}","round":7,"step":2}}"#)
        );
    }
    let names = [Status::Open, Status::Acknowledged, Status::Resolved, Status::Unanswered].map(status_name);
    assert_eq!(names, ["open", "acknowledged", "resolved", "unanswered"]);
}

#[test]
fn a_timer_key_names_its_timer() {
    for timer in [Timer::Step(PLACE), Timer::Return { round: 7 }] {
        assert_eq!(read_timer_key(&timer_key(timer)), Some(timer));
    }
    for key in ["timer:other:7", "timer:step:7", "timer:return:x", "step:7:2"] {
        assert_eq!(read_timer_key(key), None, "{key}");
    }
}
