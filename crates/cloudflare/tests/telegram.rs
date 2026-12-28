//! What is said to Telegram and read from it, without Telegram (TEL-1 to TEL-6). Every number and name is made up.

use bellrope_cloudflare::outside::Failure;
use bellrope_cloudflare::telegram::{
    alert, answered, connect, connected, from_telegram, invite, press, read_chats, read_update, remove, reply, taken,
    unanswered, Book, Button, Call, Outcome, Update, CODE_FOR_MS,
};
use bellrope_core::engine::{Alert, Answer, Place, Plan, Status};
use serde_json::{json, Value};

const OBJECT: &str = "00ff10a27c0000000000000000000000000000000000000000000000000abcde";
const PLACE: Place = Place { round: 7, step: 2 };
const ADA: i64 = 4_503_599_627_370_495;
const BEN: i64 = 12;

fn button(answer: Answer) -> Button {
    Button::new(OBJECT, PLACE, answer).expect("a good ID")
}

fn body(call: &Call, method: &str) -> Value {
    assert_eq!(call.method, method);
    serde_json::from_str(&call.body).expect("JSON")
}

fn units(value: &Value) -> usize {
    value.as_str().expect("a text").encode_utf16().count()
}

#[test]
fn an_alert_shows_its_text_as_it_is_with_both_buttons() {
    let text = "<b>disk</b> *full* \"\\ \u{0}";
    let sent = body(&alert(ADA, "disk-full", text, button(Answer::Resolve)), "sendMessage");
    let expected = json!({
        "chat_id": ADA,
        "text": format!("{text}\n\nAlert disk-full"),
        "link_preview_options": { "is_disabled": true },
        "reply_markup": { "inline_keyboard": [[
            { "text": "Acknowledge", "callback_data": button(Answer::Acknowledge).write() },
            { "text": "Resolve", "callback_data": button(Answer::Resolve).write() },
        ]] },
    });
    assert_eq!(sent, expected);
}

#[test]
fn the_last_message_says_that_nobody_answered_and_has_no_buttons() {
    let sent = body(&unanswered(BEN, "disk-full", "The disk is full"), "sendMessage");
    assert_eq!(sent["chat_id"], BEN);
    assert_eq!(
        sent["text"],
        "The disk is full\n\nNobody answered alert disk-full, and nobody else will be contacted."
    );
    assert_eq!(sent.get("reply_markup"), None);
}

#[test]
fn an_earlier_message_shows_who_answered_and_can_be_resolved_only_after_an_acknowledgement() {
    let edit = |answer| {
        let call = answered(ADA, 31, "disk-full", "The disk is full", "Ben", button(answer));
        body(&call, "editMessageText")
    };
    let acknowledged = edit(Answer::Acknowledge);
    assert_eq!(
        (&acknowledged["chat_id"], &acknowledged["message_id"]),
        (&json!(ADA), &json!(31))
    );
    assert_eq!(
        acknowledged["text"],
        "The disk is full\n\nAlert disk-full: acknowledged by Ben"
    );
    let resolve = json!([[{ "text": "Resolve", "callback_data": button(Answer::Resolve).write() }]]);
    assert_eq!(acknowledged["reply_markup"]["inline_keyboard"], resolve);

    let resolved = edit(Answer::Resolve);
    assert_eq!(resolved["text"], "The disk is full\n\nAlert disk-full: resolved by Ben");
    assert_eq!(resolved.get("reply_markup"), None);
}

#[test]
fn a_long_text_is_cut_to_the_limit_without_splitting_a_character_or_losing_the_note() {
    let note = "\n\nAlert k";
    let text = |text: &str| body(&alert(ADA, "k", text, button(Answer::Resolve)), "sendMessage")["text"].clone();
    let room = 4096 - note.len();
    let whole = "a".repeat(room);
    assert_eq!(text(&whole), format!("{whole}{note}"));
    let short = "a".repeat(room - 1);
    assert_eq!(text(&"a".repeat(room + 1)), format!("{short}…{note}"));
    // Each bell counts twice, and the room for them is odd or even.
    for start in ["", "a"] {
        let long = text(&format!("{start}{}", "🔔".repeat(5_000)));
        assert!((4095..=4096).contains(&units(&long)), "{}", units(&long));
        assert!(long.as_str().is_some_and(|long| long.ends_with(&format!("🔔…{note}"))));
    }
    let name = "é".repeat(9_000);
    let call = answered(ADA, 1, "k", &name, &name, button(Answer::Resolve));
    let long = body(&call, "editMessageText")["text"].clone();
    assert_eq!(units(&long), 4096);
    let end = format!("\n\nAlert k: resolved by {}…", "é".repeat(99));
    assert!(long.as_str().is_some_and(|long| long.ends_with(&end)));
}

#[test]
fn a_button_names_its_alert_round_step_and_answer_within_the_limit() {
    let largest = Place {
        round: u64::MAX,
        step: u32::MAX,
    };
    for object in [OBJECT, &"f".repeat(64), &"0".repeat(64)] {
        for place in [PLACE, largest, Place { round: 0, step: 0 }] {
            for answer in [Answer::Acknowledge, Answer::Resolve] {
                let button = Button::new(object, place, answer).expect("a good ID");
                let data = button.write();
                assert_eq!(data.len(), 60);
                assert_eq!(Button::read(&data), Some(button));
                assert_eq!(button.object_id(), object);
            }
        }
    }
    for wrong in [
        "",
        "00",
        &"g".repeat(64),
        &"+f".repeat(32),
        &"é".repeat(32),
        &"0".repeat(66),
    ] {
        assert_eq!(Button::new(wrong, PLACE, Answer::Resolve), None);
    }
}

/// Never change this. Buttons that were already sent look like it.
#[test]
fn a_button_that_was_already_sent_stays_readable() {
    let data = "AgD_EKJ8AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAACrzeAAAAAAAAAAcAAAAC";
    assert_eq!(button(Answer::Resolve).write(), data);
}

#[test]
fn data_that_bellrope_did_not_write_is_no_button() {
    let good = button(Answer::Acknowledge).write();
    let unknown_answer = format!("Aw{}", &good[2..]);
    let wrong = [
        "",
        "AAAA",
        &good[..59],
        &format!("{good}A"),
        &format!("{}+", &good[..59]),
        &"é".repeat(30),
        &unknown_answer,
    ];
    for data in wrong {
        assert_eq!(Button::read(data), None, "{data}");
    }
}

#[test]
fn a_press_counts_only_for_people_in_the_plan_and_the_current_round() {
    let plan = Plan {
        waits_ms: vec![10, 20, 30],
        steps_per_pass: 0,
        return_after_ms: None,
    };
    let saved = |status, round| Alert {
        status,
        place: Place { round, step: 0 },
        sent: true,
        refused: false,
        returns: false,
    };
    let (acknowledge, resolve) = (button(Answer::Acknowledge), button(Answer::Resolve));
    let people = [ADA, BEN];
    let outcome = |status, button| press(Some((saved(status, 7), &plan)), &people, BEN, button);

    // The alert has moved to another step, and the button still counts.
    let counts = [
        (Status::Open, acknowledge),
        (Status::Open, resolve),
        (Status::Acknowledged, resolve),
    ];
    for (status, button) in counts {
        assert_eq!(outcome(status, button), Outcome::Counts(button.answer));
    }
    let late = [
        (Status::Acknowledged, acknowledge),
        (Status::Resolved, resolve),
        (Status::Unanswered, resolve),
    ];
    for (status, button) in late {
        assert_eq!(outcome(status, button), Outcome::Already(status));
    }

    for round in [6, 8] {
        let other = Some((saved(Status::Open, round), &plan));
        assert_eq!(press(other, &people, ADA, resolve), Outcome::Old);
    }
    assert_eq!(press(None, &people, ADA, resolve), Outcome::Old);
    // A stranger gets the same answer whether or not the alert exists.
    for alert in [None, Some((saved(Status::Open, 7), &plan))] {
        assert_eq!(press(alert, &people, 13, resolve), Outcome::Stranger);
        assert_eq!(press(alert, &[], ADA, resolve), Outcome::Stranger);
    }
}

#[test]
fn every_press_gets_a_reply_that_says_what_happened() {
    let replies = [
        (Outcome::Counts(Answer::Acknowledge), "You acknowledged this alert."),
        (Outcome::Counts(Answer::Resolve), "You resolved this alert."),
        (
            Outcome::Already(Status::Unanswered),
            "This alert is already unanswered. Nothing changed.",
        ),
        (Outcome::Old, "This button is from an earlier alert. Nothing changed."),
        (
            Outcome::Stranger,
            "You aren't in the plan of this alert. Nothing changed.",
        ),
    ];
    for (outcome, text) in replies {
        let sent = body(&reply("q\"1", outcome), "answerCallbackQuery");
        assert_eq!(sent, json!({ "callback_query_id": "q\"1", "text": text }));
    }
}

#[test]
fn only_the_agreed_secret_is_accepted() {
    let agreed = &"s".repeat(32);
    assert!(from_telegram(Some(agreed), agreed));
    for wrong in [&"S".repeat(32), &agreed[1..], &"s".repeat(33), ""] {
        assert!(!from_telegram(Some(wrong), agreed));
    }
    assert!(!from_telegram(None, agreed));
    for short in ["", &agreed[1..]] {
        assert!(!from_telegram(Some(short), short), "a secret that can be guessed");
    }
}

#[test]
fn a_press_and_a_private_text_are_read() {
    let data = button(Answer::Resolve).write();
    let pressed = json!({
        "update_id": 1,
        "callback_query": {
            "id": "77", "from": { "id": ADA, "is_bot": false, "first_name": "Ada" }, "chat_instance": "1", "data": data,
            "message": { "message_id": 31, "date": 0, "chat": { "id": ADA, "type": "private" } },
        },
    });
    let expected = |button| Update::Press {
        query: "77".into(),
        person: ADA,
        button,
    };
    assert!(read_update(&pressed.to_string()) == Some(expected(Some(button(Answer::Resolve)))));
    for data in [json!("something else"), Value::Null] {
        let mut other = pressed.clone();
        other["callback_query"]["data"] = data;
        assert!(read_update(&other.to_string()) == Some(expected(None)));
    }

    let written = |kind: &str| {
        let chat = json!({ "id": BEN, "type": kind });
        json!({ "update_id": 2, "message": { "message_id": 1, "date": 1, "chat": chat, "text": "hello" } }).to_string()
    };
    let text = Update::Text {
        person: BEN,
        text: "hello".into(),
    };
    assert!(read_update(&written("private")) == Some(text));
    assert!(read_update(&written("group")).is_none());
}

#[test]
fn everything_else_is_ignored_without_a_panic() {
    let deep = "[".repeat(100_000);
    let ignored = [
        "",
        "null",
        "[]",
        "{}",
        "\u{0}",
        &deep,
        r#"{"update_id":1,"edited_message":{"chat":{"id":1,"type":"private"},"text":"hello"}}"#,
        r#"{"message":{"chat":{"id":1,"type":"private"},"photo":[]}}"#,
        r#"{"message":{"chat":{"id":99999999999999999999,"type":"private"},"text":"a"}}"#,
        r#"{"message":{"chat":{"id":1.5,"type":"private"},"text":"a"}}"#,
        r#"{"message":{"chat":{"id":1,"type":"private"},"text":["a"]}}"#,
        r#"{"message":{"chat":{"id":1,"type":"private"},"text":"\ud800"}}"#,
        r#"{"callback_query":{"id":"1","data":"a"}}"#,
        r#"{"callback_query":{"id":1,"from":{"id":1}}}"#,
    ];
    for body in ignored {
        assert!(read_update(body).is_none(), "{}", &body[..body.len().min(80)]);
    }
}

/// Damages good requests in many ways. Only a panic can fail this.
#[test]
fn a_damaged_update_never_stops_the_worker() {
    let data = button(Answer::Resolve).write();
    let good = format!(
        r#"{{"callback_query":{{"id":"77","from":{{"id":1}},"data":"{data}"}},"message":{{"chat":{{"id":1,"type":"private"}},"text":"é"}}}}"#
    );
    for at in 0..good.len() {
        for byte in [0, b'"', b'}', b'9', b'\\', 0xff] {
            let mut bytes = good.clone().into_bytes();
            bytes[at] = byte;
            let body = String::from_utf8_lossy(&bytes);
            let _ = read_update(&body);
            let _ = taken(200, &body);
            if let Some((start, _)) = body.split_at_checked(at) {
                let _ = read_update(start);
            }
        }
    }
}

#[test]
fn only_a_clear_yes_counts_as_taken() {
    let yes = r#"{"ok":true,"result":{"message_id":31,"date":1,"chat":{"id":1,"type":"private"},"text":"a"}}"#;
    assert_eq!(taken(200, yes), Some(31));
    let refused = [
        (500, yes),
        (200, ""),
        (200, "<html>"),
        (200, "{}"),
        (200, r#"{"ok":true}"#),
        (200, r#"{"ok":true,"result":true}"#),
        (200, r#"{"ok":true,"result":{}}"#),
        (200, r#"{"ok":true,"result":{"message_id":0}}"#),
        (200, r#"{"ok":false,"result":{"message_id":31}}"#),
        (200, r#"{"ok":"true","result":{"message_id":31}}"#),
        (
            403,
            r#"{"ok":false,"error_code":403,"description":"Forbidden: bot was blocked by the user"}"#,
        ),
        (
            429,
            r#"{"ok":false,"error_code":429,"description":"Too Many Requests","parameters":{"retry_after":5}}"#,
        ),
    ];
    for (status, body) in refused {
        assert_eq!(taken(status, body), None, "{status} {body}");
    }
}

fn random(start: u8) -> [u8; 16] {
    std::array::from_fn(|at| start.wrapping_add(u8::try_from(at).expect("a small number")))
}

#[test]
fn a_code_connects_its_person_once() {
    let mut waiting = Vec::new();
    let ada = invite(&mut waiting, "ada", random(0), 1_000);
    let ben = invite(&mut waiting, "ben", random(250), 1_000);
    assert_eq!((ada.as_str(), ben.as_str()), ("0123456789ABCDEF", "TVWXYZ0123456789"));
    for wrong in ["", "/start", "hello", "0123456789ABCDE", "0123456789ABCDEG", "ada"] {
        assert_eq!(connect(&mut waiting, wrong, 1_000), None);
    }
    assert_eq!(
        connect(&mut waiting, &format!("/start {ada}"), 1_000).as_deref(),
        Some("ada")
    );
    assert_eq!(connect(&mut waiting, &ada, 1_000), None);
    let typed = format!(" {}\n", ben.to_lowercase());
    assert_eq!(connect(&mut waiting, &typed, 1_000).as_deref(), Some("ben"));
    assert!(waiting.is_empty());
}

#[test]
fn a_code_ends_after_its_time_or_when_the_person_gets_another() {
    let mut waiting = Vec::new();
    let first = invite(&mut waiting, "ada", random(0), 0);
    assert_eq!(
        connect(&mut waiting.clone(), &first, CODE_FOR_MS - 1).as_deref(),
        Some("ada")
    );
    assert_eq!(connect(&mut waiting, &first, CODE_FOR_MS), None);

    let second = invite(&mut waiting, "ada", random(9), 5);
    assert_eq!(connect(&mut waiting.clone(), &first, 5), None);
    assert_eq!(connect(&mut waiting.clone(), &second, 5).as_deref(), Some("ada"));

    invite(&mut waiting, "ben", random(1), 5 + CODE_FOR_MS);
    assert_eq!(waiting.len(), 1, "a code that ended is removed");
}

#[test]
fn removing_a_person_forgets_their_chat_and_their_code() {
    let mut book = Book::default();
    let code = invite(&mut book.waiting, "ada", random(0), 0);
    assert!(!remove(&mut book, "ada"), "ada hasn't connected");
    assert_eq!(connect(&mut book.waiting.clone(), &code, 0).as_deref(), Some("ada"));

    book.chats.extend([("ada".into(), ADA), ("ben".into(), BEN)]);
    invite(&mut book.waiting, "ben", random(1), 0);
    assert!(remove(&mut book, "ada"));
    assert_eq!(book.chats.into_iter().collect::<Vec<_>>(), [("ben".into(), BEN)]);
    assert_eq!(book.waiting.len(), 1);
    assert_eq!(connect(&mut book.waiting, &code, 0), None);
}

#[test]
fn a_person_who_connected_gets_a_test_message() {
    let sent = body(&connected(BEN), "sendMessage");
    assert_eq!(sent["chat_id"], BEN);
    assert!(sent["text"]
        .as_str()
        .is_some_and(|text| text.starts_with("This is a test message.")));
}

#[test]
fn a_code_works_for_fifteen_minutes() {
    assert_eq!(CODE_FOR_MS, 900_000);
}

/// The simulator has a copy of this, because it also runs with versions that don't have it.
#[test]
fn a_damaged_list_of_people_differs_from_no_answer() {
    let read = |status, body| read_chats(status, body).map_err(|Failure(why)| why);
    assert_eq!(read(200, r#"{"alex":101}"#), Ok([("alex".to_owned(), 101)].into()));
    assert_eq!(read(500, "{}"), Err("the list of people is damaged".into()));
    assert_eq!(read(200, "{broken"), Err("the list of people can't be read".into()));
}
