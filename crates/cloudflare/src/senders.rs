//! Who may send alerts, with what text, and how often (SEND-4 to SEND-6).

use crate::outside::{Failure, Storage, Value};

/// The shortest secret that is accepted: 128 random bits, written as hexadecimal digits. Wrong guesses
/// aren't limited, so a secret has to be too long to guess.
pub const SECRET_LENGTH: usize = 32;
/// The longest text, counted as Telegram counts. Its message holds 4,096, so 1,096 are left for the rest.
const TEXT_LENGTH: usize = 3_000;
/// No text within [`TEXT_LENGTH`] has more bytes, so nobody has to read further.
pub const TEXT_BYTES: usize = 3 * TEXT_LENGTH;
/// The most alerts that one sender may start in a day of steady sending. An hour's share may come at once.
const STARTS_A_DAY: u64 = 600;
/// The stored rows that one sender's alerts may write in a day. The free plan allows 100,000, and the hour's share
/// comes on top of this.
const ROWS_A_DAY: u64 = 90_000;
/// The most stored rows that a step writes, and what an alert writes besides its steps. Counted in the code. The
/// second one includes 39 for the refused messages that are tried again, and 3 for the alarm that is set before the
/// last message and may run for nothing. The alerts that were measured wrote about a quarter less, without such tries
/// (`docs/engine.md`).
const STEP_ROWS: u64 = 9;
const OTHER_ROWS: u64 = 73;
const DAY_MS: u64 = 24 * 60 * 60_000;
/// What a sender is told when a request can't be read or saved, whichever object it failed in (KEEP-8).
pub const NOT_SAVED: &str = "this alert can't be read or saved, so it isn't accepted. Storage may be full, or \
    Cloudflare's free plan used up until 00:00 UTC. Reach a person another way, and send it again";

/// A sender, and one of its secrets.
pub struct Sender {
    /// What the maintainer calls it.
    pub name: String,
    secret: String,
}

/// Whether this can be the key of an alert, or the name of a sender.
#[must_use]
pub fn good_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// Compares every byte, so the time taken does not show how much of the secret matched.
#[must_use]
pub fn same_secret(left: &str, right: &str) -> bool {
    left.len() == right.len() && left.bytes().zip(right.bytes()).fold(0, |all, (x, y)| all | (x ^ y)) == 0
}

/// Reads the list of senders: a line `NAME SECRET` for each. A name may come twice, so that an old and a new
/// secret work side by side.
///
/// # Errors
///
/// Says which line is wrong. It never repeats the line, because that could show a secret.
pub fn read_senders(list: &str) -> Result<Vec<Sender>, String> {
    let mut senders: Vec<Sender> = Vec::new();
    for (line, number) in list.lines().zip(1..) {
        let mut words = line.split_whitespace();
        let (name, secret) = match (words.next(), words.next(), words.next()) {
            (None, ..) => continue,
            (Some(name), Some(secret), None) => (name, secret),
            _ => return Err(format!("line {number} isn't a name and a secret")),
        };
        if !good_id(name) {
            return Err(format!("line {number}: a name is 1 to 64 letters, digits or hyphens"));
        }
        if secret.len() < SECRET_LENGTH {
            return Err(format!(
                "line {number}: a secret has at least {SECRET_LENGTH} characters"
            ));
        }
        if senders.iter().any(|sender| same_secret(&sender.secret, secret)) {
            return Err(format!("line {number}: this secret is already on another line"));
        }
        let (name, secret) = (name.to_owned(), secret.to_owned());
        senders.push(Sender { name, secret });
    }
    if senders.is_empty() {
        return Err("it is empty".into());
    }
    Ok(senders)
}

/// The sender with this secret. It compares with every entry, so the time taken doesn't show which one matched.
#[must_use]
pub fn find_sender<'a>(senders: &'a [Sender], secret: &str) -> Option<&'a Sender> {
    senders.iter().fold(None, |found, sender| {
        if same_secret(&sender.secret, secret) {
            Some(sender)
        } else {
            found
        }
    })
}

/// Whether a request carries the owner's secret. Only the owner connects people, so it must differ from every sender's.
///
/// # Errors
///
/// Says what is wrong with `OWNER_SECRET`, without repeating it. Nobody is the owner then.
pub fn is_owner(given: &str, owner: &str, senders: &str) -> Result<bool, &'static str> {
    if owner.len() < SECRET_LENGTH {
        return Err("it has fewer than 32 characters");
    }
    if read_senders(senders).is_ok_and(|senders| find_sender(&senders, owner).is_some()) {
        return Err("it is also a sender's secret");
    }
    Ok(same_secret(given, owner))
}

/// The text of an alert, from the body of its request (SEND-5).
///
/// # Errors
///
/// Returns the HTTP status and the reason for the sender.
pub fn read_text(body: Vec<u8>) -> Result<String, (u16, String)> {
    let too_long = || (413, format!("the text is longer than {TEXT_LENGTH} characters"));
    if body.len() > TEXT_BYTES {
        return Err(too_long());
    }
    let text = String::from_utf8(body).map_err(|_| (400, "the text isn't valid UTF-8".to_owned()))?;
    if text.trim().is_empty() {
        return Err((
            400,
            "the request's body must be a short text that says what is wrong".into(),
        ));
    }
    if text.encode_utf16().count() > TEXT_LENGTH {
        return Err(too_long());
    }
    Ok(text)
}

/// How many alerts a sender can still start. A new one allows an hour's share at once.
#[derive(Clone, Copy, Debug, Default)]
pub struct Allowance {
    /// When everything that was used has come back. This is all that has to be saved.
    pub full_ms: u64,
}

impl Allowance {
    /// Counts one start. `steps` is how many steps the plan has, with every repeat: a long plan writes more, so it
    /// allows fewer alerts.
    ///
    /// # Errors
    ///
    /// Returns how many milliseconds to wait if there is none left. That try isn't counted.
    pub fn take(&mut self, now_ms: u64, steps: usize) -> Result<(), u64> {
        let rows = (steps as u64).saturating_mul(STEP_ROWS).saturating_add(OTHER_ROWS);
        let starts = (ROWS_A_DAY / rows).clamp(24, STARTS_A_DAY);
        let full_ms = self.full_ms.max(now_ms).saturating_add(DAY_MS / starts);
        let wait_ms = full_ms.saturating_sub(now_ms).saturating_sub(DAY_MS / 24);
        if wait_ms > 0 {
            return Err(wait_ms);
        }
        self.full_ms = full_ms;
        Ok(())
    }
}

/// Counts one start of a sender, in the storage of its count. The inner error is how many milliseconds to wait.
///
/// # Errors
///
/// If the count can't be saved. The alert isn't started then.
pub async fn count(storage: &impl Storage, steps: usize) -> Result<Result<(), u64>, Failure> {
    // A count that can't be read must not stop an alert, so it starts again.
    let full_ms = match storage.get("full_ms").await {
        Ok(Some(Value::Number(full_ms))) => full_ms,
        _ => 0,
    };
    let mut allowance = Allowance { full_ms };
    let taken = allowance.take(storage.now_ms(), steps);
    if taken.is_ok() {
        let full_ms = Value::Number(allowance.full_ms);
        storage.put(vec![("full_ms".into(), full_ms)]).await?;
    }
    Ok(taken)
}
