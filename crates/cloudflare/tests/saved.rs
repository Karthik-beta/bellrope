//! What is saved can be read again, and damage is noticed instead of guessed at (ENG-11, KEEP-3).

use bellrope_cloudflare::saved::{
    message_key, message_prefix, read_timer_key, status_name, timer_key, version, Line, Listed, Saved,
};
use bellrope_cloudflare::telegram::{connect, Book};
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
        changed_ms: 70,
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

/// Never change or remove an example. Alerts that are already stored look like this, and so do those that the
/// previous version finds after a rollback. A new format adds examples: see "Change what is stored" in the recipes.
#[test]
fn version_1_stays_readable() {
    let none = [false; 4];
    let examples = [
        (
            vec![1, 0, 7, 2, 1, 0, 0, 9, 0, 0, 0, 3, 70, 10, 20, 30],
            saved(Status::Open, [true, false, false, false], None),
        ),
        (
            vec![1, 0, 7, 2, 0, 0, 0, 9, 0, 0, 1, 3, 70, 10, 20, 30],
            saved(Status::Open, [false, false, false, true], None),
        ),
        (
            vec![1, 1, 7, 2, 1, 1, 0, 9, 1, 50, 0, 3, 70, 10, 20, 30],
            saved(Status::Acknowledged, [true, true, false, false], Some(50)),
        ),
        (
            vec![1, 2, 7, 2, 0, 0, 0, 9, 0, 0, 0, 3, 70, 10, 20, 30],
            saved(Status::Resolved, none, None),
        ),
        (
            vec![1, 3, 7, 2, 0, 0, 80, 9, 0, 0, 0, 3, 70, 10, 20, 30],
            saved(Status::Unanswered, [false, false, true, false], None),
        ),
    ];
    for (numbers, expected) in examples {
        assert_eq!(Saved::read(&numbers), Some(expected.clone()));
        assert_eq!(expected.write(), numbers);
    }
    let entries = [
        Entry::Opened,
        Entry::Taken,
        Entry::Refused,
        Entry::TimedOut,
        Entry::Missed,
        Entry::Acknowledged,
        Entry::Resolved,
    ];
    for (number, entry) in (0..).zip(entries) {
        let line = Line {
            at_ms: 5,
            entry,
            at: PLACE,
        };
        assert_eq!(Line::read(&[5, number, 7, 2]), Some(line));
        assert_eq!(line.write(), [5, number, 7, 2]);
    }
    for (key, timer) in [
        ("timer:step:7:2", Timer::Step(PLACE)),
        ("timer:return:7", Timer::Return { round: 7 }),
    ] {
        assert_eq!(read_timer_key(key), Some(timer));
        assert_eq!(timer_key(timer), key);
    }
}

/// Never change these examples. Until December 2026, an entry in the list of open alerts was only a time.
#[test]
fn the_list_of_open_alerts_stays_readable() {
    let listed = |due_ms, version| Some(Listed { due_ms, version });
    assert_eq!(Listed::read(&[70]), listed(70, 0));
    assert_eq!(Listed::read(&[70, 16]), listed(70, 16));
    assert_eq!(listed(70, 16).unwrap().write(), [70, 16]);
    assert_eq!((Listed::read(&[]), Listed::read(&[1, 2, 3])), (None, None));
}

/// Old and new versions run side by side after a deployment (FAIL-6). An old one tells the list no version.
#[test]
fn an_older_update_never_removes_or_delays_an_entry_of_the_list() {
    let entry = |due_ms, version| Listed { due_ms, version };
    let old = entry(70, 0);
    assert_eq!(old.updated(Some(80), 0), Some(entry(80, 0)));
    assert_eq!(old.updated(None, 0), None);
    assert_eq!(old.updated(Some(80), 16), Some(entry(80, 16)));
    assert_eq!(old.updated(None, 16), None);
    let new = entry(70, 16);
    assert_eq!(new.updated(Some(80), 16), Some(entry(80, 16)));
    assert_eq!(new.updated(None, 16), None);
    for older in [0, 15] {
        assert_eq!(new.updated(None, older), Some(new));
        assert_eq!(new.updated(Some(80), older), Some(new));
        assert_eq!(new.updated(Some(60), older), Some(entry(60, 16)));
    }
}

#[test]
fn a_version_grows_with_each_line_and_after_a_deletion() {
    let alert = saved(Status::Open, [false; 4], None).alert;
    assert_eq!(version(Some(alert), 9, 1_000), 16);
    assert_eq!(version(None, 0, 1_000), 1_000);
}

/// Never change this example. The people who have connected are stored like this, and without them nobody can be
/// contacted.
#[test]
fn the_people_stay_readable() {
    let stored = r#"{"chats":{"alex":101,"sam":4503599627370495},"waiting":[{"person":"kim","code":"0123456789ABCDEF","expires_ms":5}]}"#;
    let mut book: Book = serde_json::from_str(stored).unwrap();
    assert_eq!(serde_json::to_string(&book).unwrap(), stored);
    assert_eq!((book.chats["alex"], book.chats["sam"]), (101, 4_503_599_627_370_495));
    assert_eq!(
        connect(&mut book.waiting, "0123456789ABCDEF", 4).as_deref(),
        Some("kim")
    );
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
    assert_eq!(Saved::read(&good[..12]), None);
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

/// Never change these names. Messages that were already sent are stored like this.
#[test]
fn messages_are_stored_in_the_order_of_their_steps() {
    let keys = [2, 10, 100].map(|step| message_key(Place { round: 7, step }));
    assert_eq!(keys[0], "message:00000000000000000007:0000000002");
    assert!(keys.is_sorted() && keys.iter().all(|key| key.starts_with(&message_prefix(7))));
}
