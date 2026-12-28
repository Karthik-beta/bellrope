//! What Bellrope says to Telegram's Bot API, and what it reads from it. Nothing here sends anything.
//!
//! Types that can hold a chat number, a text or a code have no `Debug`, so that they can't end up in a log.

use bellrope_core::engine::{decide, Alert, Answer, Event, Place, Plan, Status};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

use crate::outside::{json, Failure, Storage, Value as Stored};
use crate::saved::{read_json, status_name};
use crate::senders::{same_secret, SECRET_LENGTH};

/// Telegram takes 4096 characters. Counted as UTF-16, which is never less than any other way to count them.
const TEXT_LIMIT: usize = 4096;
/// So that a name can't push the alert's text out of a message.
const NAME_LIMIT: usize = 100;
/// How long a code to connect can be used.
pub const CODE_FOR_MS: u64 = 15 * 60_000;
/// 32 characters, so that a random byte picks each one equally often. Without I, L, O and U, which are misread.
const CODE_LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const BASE64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// A request to the Bot API.
pub struct Call {
    /// The last part of the address.
    pub method: &'static str,
    /// The JSON to post.
    pub body: String,
}

/// What a button stands for: its alert, round and step, and the answer it gives (TEL-2).
///
/// An alert's key can be longer than a button's data. So this holds the ID that Cloudflare derives from the key,
/// which is the address of the alert's object. No table is needed, and an ID that was altered leads to no alert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Button {
    object: [u8; 32],
    /// The step whose message carries the button.
    pub place: Place,
    /// What pressing it says.
    pub answer: Answer,
}

impl Button {
    /// `object_id` is the ID of the alert's object as Cloudflare writes it. `None` means that it isn't 64 hexadecimal digits.
    #[must_use]
    pub fn new(object_id: &str, place: Place, answer: Answer) -> Option<Self> {
        let mut object = [0; 32];
        if object_id.len() != 64 {
            return None;
        }
        for (byte, [high, low]) in object.iter_mut().zip(object_id.as_bytes().as_chunks().0) {
            let digit = |letter: &u8| char::from(*letter).to_digit(16);
            *byte = u8::try_from(digit(high)? * 16 + digit(low)?).ok()?;
        }
        Some(Self { object, place, answer })
    }

    /// The ID of the alert's object, as Cloudflare writes it.
    #[must_use]
    pub fn object_id(&self) -> String {
        let digits = self.object.iter().flat_map(|byte| [byte >> 4, byte & 15]);
        digits
            .map(|digit| char::from(b"0123456789abcdef"[usize::from(digit)]))
            .collect()
    }

    /// The button's data: 45 bytes, which are 60 of the 64 characters that Telegram allows.
    #[must_use]
    pub fn write(&self) -> String {
        let answer = match self.answer {
            Answer::Acknowledge => 1,
            Answer::Resolve => 2,
        };
        let mut bytes = vec![answer];
        bytes.extend(self.object);
        bytes.extend(self.place.round.to_be_bytes());
        bytes.extend(self.place.step.to_be_bytes());
        let mut data = String::new();
        for three in bytes.as_chunks::<3>().0 {
            let bits = three.iter().fold(0, |bits, byte| (bits << 8) + usize::from(*byte));
            data.extend([18, 12, 6, 0].map(|shift| char::from(BASE64URL[bits >> shift & 63])));
        }
        data
    }

    /// Reads a button's data. `None` means that Bellrope didn't write it.
    #[must_use]
    pub fn read(data: &str) -> Option<Self> {
        if data.len() != 60 {
            return None;
        }
        let mut bytes = Vec::new();
        for four in data.as_bytes().as_chunks::<4>().0 {
            let mut bits = 0_u32;
            for letter in four {
                let value = BASE64URL.iter().position(|known| known == letter)?;
                bits = (bits << 6) + u32::try_from(value).ok()?;
            }
            bytes.extend(&bits.to_be_bytes()[1..]);
        }
        let (answer, rest) = bytes.split_first()?;
        let (object, rest) = rest.split_first_chunk()?;
        let (round, step) = rest.split_first_chunk()?;
        Some(Self {
            object: *object,
            place: Place {
                round: u64::from_be_bytes(*round),
                step: u32::from_be_bytes(step.try_into().ok()?),
            },
            answer: match answer {
                1 => Answer::Acknowledge,
                2 => Answer::Resolve,
                _ => return None,
            },
        })
    }

    fn json(self, label: &str) -> Value {
        json!({ "text": label, "callback_data": self.write() })
    }
}

/// The start of a text, with a sign that something is missing. No character is split.
fn cut(text: &str, limit: usize) -> String {
    if text.encode_utf16().count() <= limit {
        return text.to_owned();
    }
    let mut used = 1;
    let fits = |letter: &char| {
        used += letter.len_utf16();
        used <= limit
    };
    text.chars().take_while(fits).chain(['…']).collect()
}

/// A plain text, because without a `parse_mode` nothing in an alert can become formatting. The note always fits.
/// Previews are off, because Telegram would open the links in an alert to make them.
fn message(chat: i64, text: &str, note: &str, buttons: &[Value]) -> Value {
    let room = TEXT_LIMIT.saturating_sub(note.encode_utf16().count() + 2);
    let mut body = json!({
        "chat_id": chat,
        "text": format!("{}\n\n{note}", cut(text, room)),
        "link_preview_options": { "is_disabled": true },
    });
    // An edit without this field removes the buttons that were there.
    if !buttons.is_empty() {
        body["reply_markup"] = json!({ "inline_keyboard": [buttons] });
    }
    body
}

fn send(body: &Value) -> Call {
    Call {
        method: "sendMessage",
        body: body.to_string(),
    }
}

/// The message of a step, with both buttons (TEL-1). `button` names the step, and its answer isn't used.
#[must_use]
pub fn alert(chat: i64, key: &str, text: &str, button: Button) -> Call {
    let answers = [(Answer::Acknowledge, "Acknowledge"), (Answer::Resolve, "Resolve")];
    let buttons = answers.map(|(answer, label)| Button { answer, ..button }.json(label));
    send(&message(chat, text, &format!("Alert {key}"), &buttons))
}

/// The last message, when nobody answered (PLAN-5). It has no buttons, because an answer no longer counts.
#[must_use]
pub fn unanswered(chat: i64, key: &str, text: &str) -> Call {
    let note = format!("Nobody answered alert {key}, and nobody else will be contacted.");
    send(&message(chat, text, &note, &[]))
}

/// Changes an earlier message to show who answered (TEL-5). `button` is the answer that counted.
/// An acknowledged alert can still be resolved, so that button stays.
#[must_use]
pub fn answered(chat: i64, message_id: i64, key: &str, text: &str, who: &str, button: Button) -> Call {
    let who = cut(who, NAME_LIMIT);
    let (note, buttons) = match button.answer {
        Answer::Acknowledge => {
            let resolve = Button {
                answer: Answer::Resolve,
                ..button
            };
            (
                format!("Alert {key}: acknowledged by {who}"),
                vec![resolve.json("Resolve")],
            )
        }
        Answer::Resolve => (format!("Alert {key}: resolved by {who}"), vec![]),
    };
    let mut body = message(chat, text, &note, &buttons);
    body["message_id"] = message_id.into();
    Call {
        method: "editMessageText",
        body: body.to_string(),
    }
}

/// The test message after a person has connected (TEL-6).
#[must_use]
pub fn connected(chat: i64) -> Call {
    let text = "This is a test message. You are connected, and Bellrope can reach you here.";
    send(&json!({ "chat_id": chat, "text": text }))
}

/// What pressing a button led to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It counts. The engine must now be given the answer.
    Counts(Answer),
    /// The alert is already in this state, so nothing changes.
    Already(Status),
    /// The button is from an earlier round, or of no alert that is known, so nothing changes (TEL-2).
    Old,
    /// This person isn't in the alert's plan, so nothing changes (TEL-3).
    Stranger,
}

/// Decides whether a button counts. `saved` is the alert that it names, with its plan, and `people` are the chat numbers
/// of everyone in that plan.
#[must_use]
pub fn press(saved: Option<(Alert, &Plan)>, people: &[i64], person: i64, button: Button) -> Outcome {
    // First, so that a stranger learns nothing about the alert.
    if !people.contains(&person) {
        return Outcome::Stranger;
    }
    let (round, answer) = (button.place.round, button.answer);
    let Some((alert, plan)) = saved.filter(|(alert, _)| alert.place.round == round) else {
        return Outcome::Old;
    };
    // The core decides what counts. The time only sets when a timer fires, and that isn't used here.
    let event = Event::Answered {
        round,
        answer,
        now_ms: 0,
    };
    if decide(plan, Some(alert), event).save.is_some() {
        Outcome::Counts(answer)
    } else {
        Outcome::Already(alert.status)
    }
}

/// The reply to a button, which Telegram shows for a moment. Every press needs one, or the button seems to hang.
#[must_use]
pub fn reply(query: &str, outcome: Outcome) -> Call {
    let text = match outcome {
        Outcome::Counts(Answer::Acknowledge) => "You acknowledged this alert.".to_owned(),
        Outcome::Counts(Answer::Resolve) => "You resolved this alert.".to_owned(),
        Outcome::Already(status) => format!("This alert is already {}. Nothing changed.", status_name(status)),
        Outcome::Old => "This button is from an earlier alert. Nothing changed.".to_owned(),
        Outcome::Stranger => "You aren't in the plan of this alert. Nothing changed.".to_owned(),
    };
    Call {
        method: "answerCallbackQuery",
        body: json!({ "callback_query_id": query, "text": text }).to_string(),
    }
}

/// Whether a request carries the secret agreed with Telegram, in `X-Telegram-Bot-Api-Secret-Token` (TEL-3).
/// With a secret that is short enough to guess, nothing is accepted.
#[must_use]
pub fn from_telegram(header: Option<&str>, secret: &str) -> bool {
    secret.len() >= SECRET_LENGTH && header.is_some_and(|header| same_secret(header, secret))
}

/// Something that a person did in Telegram.
#[derive(PartialEq, Eq)]
pub enum Update {
    /// They pressed a button.
    Press {
        /// What the reply must name.
        query: String,
        /// Their number, which is also the number of their private chat.
        person: i64,
        /// The button. `None` means that Bellrope didn't write it.
        button: Option<Button>,
    },
    /// They wrote to the bot in a private chat.
    Text {
        /// Their number.
        person: i64,
        /// What they wrote.
        text: String,
    },
}

#[derive(Deserialize)]
struct RawUpdate {
    callback_query: Option<RawPress>,
    message: Option<RawMessage>,
}

#[derive(Deserialize)]
struct RawPress {
    id: String,
    from: RawPerson,
    data: Option<String>,
}

#[derive(Deserialize)]
struct RawPerson {
    id: i64,
}

#[derive(Deserialize)]
struct RawMessage {
    chat: RawChat,
    text: Option<String>,
}

#[derive(Deserialize)]
struct RawChat {
    id: i64,
    #[serde(rename = "type")]
    kind: String,
}

/// Reads what Telegram sent. `None` means that there is nothing to do, and Telegram must still get a 200,
/// or it sends the same thing again.
#[must_use]
pub fn read_update(body: &str) -> Option<Update> {
    let update: RawUpdate = serde_json::from_str(body).ok()?;
    if let Some(RawPress { id, from, data }) = update.callback_query {
        return Some(Update::Press {
            query: id,
            person: from.id,
            button: data.as_deref().and_then(Button::read),
        });
    }
    let RawMessage { chat, text } = update.message?;
    // In a group, everyone could read a code, and answers would come from people who never connected.
    if chat.kind != "private" {
        return None;
    }
    Some(Update::Text {
        person: chat.id,
        text: text?,
    })
}

#[derive(Deserialize)]
struct RawReply {
    ok: bool,
    result: Option<RawSent>,
}

#[derive(Deserialize)]
struct RawSent {
    message_id: i64,
}

/// The number of a message that Telegram took. `None` means refused, and so does every reply that isn't clear (TEL-4).
#[must_use]
pub fn taken(status: u16, body: &str) -> Option<i64> {
    let reply: RawReply = serde_json::from_str(body).ok()?;
    let sent = reply.result.filter(|_| reply.ok && status == 200)?;
    // Zero means that the message is only scheduled, or can't be changed later.
    (sent.message_id > 0).then_some(sent.message_id)
}

/// A code that waits for one person to connect. All of them are saved together as one value.
#[derive(Clone, Deserialize, PartialEq, Eq, Serialize)]
pub struct Invite {
    /// The person's name in the plan.
    pub person: String,
    code: String,
    expires_ms: u64,
}

/// Everyone who has connected, and the codes that wait. Saved as one value, so a code is used up in the same change
/// that saves its person.
#[derive(Default, Deserialize, Serialize)]
pub struct Book {
    /// The chat number of each person.
    pub chats: BTreeMap<String, i64>,
    /// The codes that nobody has used yet.
    pub waiting: Vec<Invite>,
}

/// Makes a code for a person, and forgets the one they had. `random` must come from a secure source.
///
/// Guessing is limited by the code itself: 80 random bits, for 15 minutes, and one code for each person. A million guesses
/// each second would find one with a chance of about 1 in 10^15. Wrong guesses aren't counted, because then a stranger
/// could use up stored rows, or stop a real person from connecting.
pub fn invite(waiting: &mut Vec<Invite>, person: &str, random: [u8; 16], now_ms: u64) -> String {
    let code: String = random
        .map(|byte| char::from(CODE_LETTERS[usize::from(byte % 32)]))
        .iter()
        .collect();
    waiting.retain(|invite| invite.person != person && now_ms < invite.expires_ms);
    waiting.push(Invite {
        person: person.to_owned(),
        code: code.clone(),
        expires_ms: now_ms.saturating_add(CODE_FOR_MS),
    });
    code
}

/// Forgets how to reach a person, and any code that waits for them (TEL-7). `false` means that they hadn't
/// connected, and nothing changed.
pub fn remove(book: &mut Book, person: &str) -> bool {
    let connected = book.chats.remove(person).is_some();
    if connected {
        book.waiting.retain(|invite| invite.person != person);
    }
    connected
}

/// Finds whose code a text is, and uses it up. The text can also be `/start CODE`, which Telegram sends for a link
/// such as `https://t.me/BOT?start=CODE`.
///
/// When this returns a name, the caller saves the person's number and the codes that are left in one change.
pub fn connect(waiting: &mut Vec<Invite>, text: &str, now_ms: u64) -> Option<String> {
    let code = text.strip_prefix("/start").unwrap_or(text).trim().to_ascii_uppercase();
    let found = waiting
        .iter()
        .position(|invite| now_ms < invite.expires_ms && same_secret(&invite.code, &code))?;
    Some(waiting.swap_remove(found).person)
}

/// Why nobody can be contacted while the stored list of people can't be understood (FAIL-12).
pub const DAMAGED: &str = "the list of people is damaged";

/// Answers a request to the list of people, whose storage this is. Returns the HTTP status and the body. `random` must
/// come from a secure source for `/invite`, and isn't used for the others.
///
/// If the list is damaged, everything is refused with 500, except that `/invite` starts a new list. A damaged text is
/// kept beside it, because it can be the only record of who was connected.
///
/// # Errors
///
/// If the storage fails.
pub async fn answer_people(
    storage: &impl Storage,
    path: &str,
    body: &str,
    random: [u8; 16],
) -> Result<(u16, String), Failure> {
    let saved = storage.get("people").await?;
    let read = match &saved {
        None => Some(Book::default()),
        Some(Stored::Text(text)) => read_json("people", text).ok(),
        Some(_) => None,
    };
    let damaged = read.is_none();
    if damaged && path != "/invite" {
        return Ok((500, format!("{DAMAGED}. Connecting a person again starts a new list")));
    }
    let mut book = read.unwrap_or_default();
    let now_ms = storage.now_ms();
    let answer = match path {
        "/chats" => {
            let names: Vec<String> = serde_json::from_str(body).unwrap_or_default();
            book.chats.retain(|name, _| names.contains(name));
            return Ok((200, json(&book.chats)?));
        }
        "/invite" => invite(&mut book.waiting, body, random, now_ms),
        // Only the names. A chat number never leaves this object for the owner.
        "/people" => return Ok((200, json(&book.chats.keys().collect::<Vec<_>>())?)),
        "/remove" => {
            if !remove(&mut book, body) {
                return Ok((404, format!("{body} isn't connected, so nothing was changed")));
            }
            "removed".into()
        }
        "/connect" => {
            let Some(Update::Text { person, text }) = read_update(body) else {
                return Ok((404, "not a text".into()));
            };
            let Some(name) = connect(&mut book.waiting, &text, now_ms) else {
                return Ok((404, "not a code".into()));
            };
            book.chats.insert(name, person);
            String::new()
        }
        _ => return Ok((404, "not found".into())),
    };
    let mut changes = vec![("people".to_owned(), Stored::Text(json(&book)?))];
    if let Some(text @ Stored::Text(_)) = saved.filter(|_| damaged) {
        changes.push(("people-damaged".to_owned(), text));
    }
    storage.put(changes).await?;
    Ok((200, answer))
}

/// Reads what `/chats` answered.
///
/// # Errors
///
/// `DAMAGED` if the list is, or another reason if the answer can't be read.
pub fn read_chats(status: u16, body: &str) -> Result<BTreeMap<String, i64>, Failure> {
    if status == 500 {
        return Err(Failure(DAMAGED.into()));
    }
    serde_json::from_str(body).map_err(|_| Failure("the list of people can't be read".into()))
}
