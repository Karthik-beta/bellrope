//! Who may send, what a text may be, and how often one sender may start an alert (SEND-4 to SEND-6).

use bellrope_cloudflare::senders::{
    find_sender, good_id, is_owner, read_senders, read_text, same_secret, Allowance, TEXT_BYTES,
};

const OLD: &str = "made-up-old-secret-of-32-letters";
const NEW: &str = "made-up-new-secret-of-32-letters";
const OTHER: &str = "made-up-other-secret-of-34-letters";

/// The name of the sender with this secret, or why the list is refused.
fn name(list: &str, secret: &str) -> Result<Option<String>, String> {
    let senders = read_senders(list)?;
    Ok(find_sender(&senders, secret).map(|sender| sender.name.clone()))
}

#[test]
fn a_secret_is_replaced_while_the_other_sender_goes_on() {
    let lists = [
        format!("backup {OLD}\ndisk {OTHER}\n"),
        format!("backup {OLD}\r\n\r\nbackup {NEW}\r\ndisk {OTHER}"),
        format!("backup {NEW}\ndisk {OTHER}"),
    ];
    let found = |secret| lists.each_ref().map(|list| name(list, secret).unwrap());
    let backup = || Some("backup".to_owned());
    assert_eq!(found(OLD), [backup(), backup(), None]);
    assert_eq!(found(NEW), [None, backup(), backup()]);
    assert_eq!(found(OTHER), [(); 3].map(|()| Some("disk".to_owned())));
    assert_eq!(found(""), [None, None, None]);
}

#[test]
fn a_malformed_list_is_refused_with_its_line_and_without_its_content() {
    let short = &OLD[1..];
    for (line, reason) in [
        (OTHER.to_owned(), "line 2 isn't a name and a secret"),
        (format!("disk {OTHER} more"), "line 2 isn't a name and a secret"),
        (
            format!("disk_1 {OTHER}"),
            "line 2: a name is 1 to 64 letters, digits or hyphens",
        ),
        (format!("disk {short}"), "line 2: a secret has at least 32 characters"),
        (format!("disk {OLD}"), "line 2: this secret is already on another line"),
    ] {
        assert_eq!(name(&format!("backup {OLD}\n{line}"), OLD), Err(reason.to_owned()));
    }
    assert_eq!(name(" \n", ""), Err("it is empty".to_owned()));
}

#[test]
fn only_the_same_secret_matches() {
    assert!(same_secret("abc", "abc"));
    for other in ["", "ab", "abcd", "abx", "xbc", "bac"] {
        assert!(!same_secret("abc", other), "{other}");
    }
}

#[test]
fn a_key_is_short_and_plain() {
    assert!(good_id("disk-full-1") && good_id(&"a".repeat(64)));
    for bad in ["", "a_b", "a b", "é", &"a".repeat(65)] {
        assert!(!good_id(bad), "{bad}");
    }
}

#[test]
fn a_text_that_is_missing_unreadable_or_too_long_is_refused() {
    let status = |body: Vec<u8>| read_text(body).map_err(|(status, _)| status);
    assert_eq!(
        status(b" The disk is full\n".to_vec()),
        Ok(" The disk is full\n".into())
    );
    assert_eq!(status(Vec::new()), Err(400));
    assert_eq!(status(b" \r\n\t".to_vec()), Err(400));
    assert_eq!(status(vec![0xff, 0xfe]), Err(400));
    // Each of these takes the most bytes for its length, and the second counts double, as in Telegram.
    for (longest, more) in [("\u{20ac}".repeat(3_000), "a"), ("\u{1f514}".repeat(1_500), "a")] {
        assert!(longest.len() <= TEXT_BYTES);
        assert_eq!(status(longest.clone().into_bytes()), Ok(longest.clone()));
        assert_eq!(status((longest + more).into_bytes()), Err(413));
    }
    assert_eq!(
        status(vec![0xff; TEXT_BYTES + 1]),
        Err(413),
        "refused before it is decoded"
    );
}

#[test]
fn a_sender_over_its_limit_waits_until_one_start_has_come_back() {
    const START: u64 = 1_000_000;
    const EVERY: u64 = 144_000;
    let mut allowance = Allowance::default();
    for _ in 0..25 {
        assert_eq!(allowance.take(START, 3), Ok(()));
    }
    assert_eq!(allowance.take(START, 3), Err(EVERY));
    assert_eq!(
        allowance.take(START + EVERY - 1, 3),
        Err(1),
        "a refused try isn't counted"
    );
    assert_eq!(allowance.take(START + EVERY, 3), Ok(()));
    assert_eq!(allowance.take(START + EVERY, 3), Err(EVERY));
}

/// How many alerts a sender starts that tries every second for a day.
fn started_in_a_day(steps: usize) -> usize {
    let mut allowance = Allowance::default();
    let day = 1_000_000..1_000_000 + 24 * 60 * 60;
    day.filter(|second| allowance.take(second * 1_000, steps).is_ok())
        .count()
}

#[test]
fn trying_all_day_starts_no_more_than_the_limit() {
    for steps in [0, 1, 3, 13] {
        assert_eq!(
            started_in_a_day(steps),
            600 + 24,
            "a day's share, and what was unused at the start"
        );
    }
}

#[test]
fn a_long_plan_allows_fewer_alerts_so_that_one_sender_never_uses_up_the_day() {
    assert_eq!(
        started_in_a_day(120),
        81 + 3,
        "a day's share, and what was unused at the start"
    );
    for steps in 1..=120 {
        let rows = started_in_a_day(steps) * (9 * steps + 31);
        assert!(rows < 100_000, "{rows} rows with {steps} steps");
    }
}

#[test]
fn only_the_owners_own_secret_makes_someone_the_owner() {
    let [owner, sender] = ["o", "s"].map(|letter| letter.repeat(32));
    let senders = format!("backup {sender}");
    assert_eq!(is_owner(&owner, &owner, &senders), Ok(true));
    for wrong in ["", &sender, &owner[1..]] {
        assert_eq!(is_owner(wrong, &owner, &senders), Ok(false));
    }
    assert!(is_owner("", "", &senders).is_err());
    assert!(is_owner(&owner[1..], &owner[1..], &senders).is_err());
    assert!(is_owner(&sender, &sender, &senders).is_err());
}
