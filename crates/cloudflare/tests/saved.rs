//! What is saved can be read again, and damage is noticed instead of guessed at (ENG-11, KEEP-3).

use bellrope_cloudflare::saved::{
    message_key, message_prefix, read_json, read_message, read_timer_key, status_name, timer_key, version,
    write_message, Line, Listed, Saved,
};
use bellrope_cloudflare::senders::Allowance;
use bellrope_cloudflare::telegram::{connect, Book, Button};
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
///
/// Stored as `alert`, `line:` and `timer:`. The value of a timer is its time, a plain number.
///
/// Every deployed version writes what is in this file, from the first deployment of the engine to 2401497. Only the
/// list of open alerts changed, and has tests of its own.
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
/// Stored as `open:`.
#[test]
fn the_list_of_open_alerts_stays_readable() {
    let listed = |due_ms, version| Some(Listed { due_ms, version });
    assert_eq!(Listed::read(&[70]), listed(70, 0));
    assert_eq!(Listed::read(&[70, 16]), listed(70, 16));
    assert_eq!(listed(70, 16).unwrap().write(), [70, 16]);
    assert_eq!((Listed::read(&[]), Listed::read(&[1, 2, 3])), (None, None));
}

/// How the list reads an entry at ffc92fe, and in every version before it, from the first deployment of the engine:
/// `number(&entry.get(1)).unwrap_or(0)`. A list of numbers isn't a number, so it reads as zero.
fn due_at_ffc92fe(stored: &[u64]) -> u64 {
    match *stored {
        [due_ms] => due_ms,
        _ => 0,
    }
}

/// After going back to such a version (FAIL-6), it can't read what this one writes. It doesn't fail. It takes the
/// alert for late, and puts the time of its check in the entry, which this version reads again. Then it wakes the
/// alert, which tells the list its time. Waking early changes nothing.
#[test]
fn a_version_from_before_wakes_an_alert_whose_entry_it_cannot_read() {
    let (now_ms, tomorrow_ms) = (1_000_000, 87_400_000);
    let written = Listed {
        due_ms: tomorrow_ms,
        version: 16,
    }
    .write();
    assert_eq!(due_at_ffc92fe(&written), 0);
    assert_eq!(due_at_ffc92fe(&[tomorrow_ms]), tomorrow_ms);
    assert_eq!(
        Listed::read(&[now_ms]),
        Some(Listed {
            due_ms: now_ms,
            version: 0
        })
    );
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
/// contacted. Stored as `people`. A damaged one moves to `people-damaged` as it is, and nothing reads it there.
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

/// Never change these names. Messages that were already sent are stored like this, under `message:`.
#[test]
fn messages_are_stored_in_the_order_of_their_steps() {
    let keys = [2, 10, 100].map(|step| message_key(Place { round: 7, step }));
    assert_eq!(keys[0], "message:00000000000000000007:0000000002");
    assert!(keys.is_sorted() && keys.iter().all(|key| key.starts_with(&message_prefix(7))));
}

/// Never change this example. A sent message is its chat, its number and its step.
#[test]
fn a_sent_message_stays_readable() {
    assert_eq!(
        read_message(&[4_503_599_627_370_495, 12, 2]),
        Some((4_503_599_627_370_495, 12, 2))
    );
    assert_eq!(write_message(101, 12, 2), [101, 12, 2]);
    // A number that is missing or can't be read leaves fewer, and then no message is changed.
    for damaged in [&[][..], &[101, 12], &[101, 12, 2, 0]] {
        assert_eq!(read_message(damaged), None);
    }
}

/// Never change these examples. Who the steps contact is stored as `names`, who has the last message as `told`, and
/// the answer that earlier messages still have to show, with the data of its button, as `answer`.
#[test]
fn the_stored_lists_stay_readable() {
    for (name, stored) in [
        ("names", r#"["alex","sam","alex"]"#),
        ("told", r#"["alex"]"#),
        ("told", "[]"),
    ] {
        let list: Vec<String> = read_json(name, stored).unwrap();
        assert_eq!(serde_json::to_string(&list).unwrap(), stored);
    }
    let stored = r#"["alex","Aaurq6urq6urq6urq6urq6urq6urq6urq6urq6urq6urAAAAAAAAAAcAAAAA"]"#;
    let answer: (String, String) = read_json("answer", stored).unwrap();
    assert_eq!(serde_json::to_string(&answer).unwrap(), stored);
    let button = Button::read(&answer.1).unwrap();
    assert_eq!(button.object_id(), "ab".repeat(32));
    assert_eq!(button.place, Place { round: 7, step: 0 });
    assert_eq!((answer.0.as_str(), button.write()), ("alex", answer.1));
}

/// A damaged value is an error that names it, and never repeats it, because it can be private.
#[test]
fn a_damaged_list_is_noticed() {
    let error = |name: &str| Some(format!("the saved {name} can't be read"));
    assert_eq!(read_json::<Vec<String>>("names", r#"["alex""#).err(), error("names"));
    assert_eq!(read_json::<Vec<String>>("told", "[1]").err(), error("told"));
    assert_eq!(
        read_json::<(String, String)>("answer", r#"["alex"]"#).err(),
        error("answer")
    );
    assert_eq!(read_json::<Book>("people", r#"{"chats":{}}"#).err(), error("people"));
    assert!(Button::read("alex").is_none());
}

/// The other values are plain, and Cloudflare converts them. `key` and `text` are the alert's strings, which the tests
/// in Cloudflare's runtime write and read. `checked` is the time of the last check, and nothing reads it. `full_ms` is
/// a sender's count, a number that says when everything it used has come back.
#[test]
fn a_stored_count_still_limits_its_sender() {
    let mut allowance = Allowance { full_ms: 86_400_000 };
    assert!(allowance.take(1_000, 3).is_err());
}
