//! What an object needs from Cloudflare. The code that decides anything uses only this, so that tests can run the same
//! code with a pretend Cloudflare (SIM-3).

use crate::saved::read_json;
use crate::telegram::Call;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::fmt;

/// Something that couldn't be done, and why. It must hold nothing private, because it goes into the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure(pub String);

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Shorthand for a failure with this text.
pub(crate) fn failed<T>(why: impl Into<String>) -> Result<T, Failure> {
    Err(Failure(why.into()))
}

/// Everything that Bellrope stores is one of these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// A whole number that JavaScript keeps exactly.
    Number(u64),
    /// A list of such numbers.
    Numbers(Vec<u64>),
    /// A text.
    Text(String),
    /// Something else, so it is damaged.
    Unreadable,
}

/// Which stored values to list. They come in the order of their names.
#[derive(Clone, Copy, Default)]
pub struct Listing<'a> {
    /// What the names start with.
    pub prefix: &'a str,
    /// The first name, if not the first one with the prefix.
    pub start: Option<&'a str>,
    /// The most values.
    pub limit: Option<usize>,
    /// From the last one backwards.
    pub reverse: bool,
}

/// The storage and the clock of one object.
///
/// No other event of the object runs during any of these, except during `sync`. Changes are stored in their order, and
/// nothing leaves the object before the changes that came first are stored.
#[expect(async_fn_in_trait, reason = "only used inside this project, on one thread")]
pub trait Storage {
    /// The current time, in milliseconds.
    fn now_ms(&self) -> u64;
    /// The value with this name.
    async fn get(&self, name: &str) -> Result<Option<Value>, Failure>;
    /// Stores all of these or none.
    async fn put(&self, changes: Vec<(String, Value)>) -> Result<(), Failure>;
    /// Deletes one value.
    async fn delete(&self, name: &str) -> Result<(), Failure>;
    /// Deletes everything, and the alarm.
    async fn delete_all(&self) -> Result<(), Failure>;
    /// The values that match.
    async fn list(&self, what: Listing<'_>) -> Result<Vec<(String, Value)>, Failure>;
    /// Waits until everything is stored.
    async fn sync(&self) -> Result<(), Failure>;
    /// When the alarm is set for.
    async fn get_alarm(&self) -> Result<Option<u64>, Failure>;
    /// Sets the one alarm to run after this many milliseconds.
    async fn set_alarm(&self, wait_ms: u64) -> Result<(), Failure>;
}

/// The other parts that an alert calls. Other events of the alert run during any of these.
#[expect(async_fn_in_trait, reason = "only used inside this project, on one thread")]
pub trait Others {
    /// The chat numbers of the people with these names. Whoever hasn't connected is missing.
    async fn people(&self, names: &[String]) -> Result<BTreeMap<String, i64>, Failure>;
    /// Sends something to Telegram, and returns the answer if it was a good one. It takes at most ten seconds.
    async fn tell(&self, call: Call) -> Option<String>;
    /// Tells the list of open alerts when this one is due, or takes it off with `None`.
    async fn tell_list(&self, due_ms: Option<u64>, version: u64) -> Result<(), Failure>;
    /// Writes one line about this alert to the log.
    fn log(&self, step: &str, error: &str);
}

/// Reads something that is stored as JSON. The error says only what it was, because JSON's own errors repeat its content.
///
/// # Errors
///
/// If the storage fails, or the value is damaged.
pub async fn stored<T: DeserializeOwned>(storage: &impl Storage, name: &str) -> Result<Option<T>, Failure> {
    let Some(text) = stored_text(storage, name).await? else {
        return Ok(None);
    };
    read_json(name, &text).map(Some).map_err(Failure)
}

/// Reads a text.
///
/// # Errors
///
/// If the storage fails, or the value isn't a text.
pub async fn stored_text(storage: &impl Storage, name: &str) -> Result<Option<String>, Failure> {
    match storage.get(name).await? {
        None => Ok(None),
        Some(Value::Text(text)) => Ok(Some(text)),
        Some(_) => unreadable(name),
    }
}

/// The failure for a stored value that is damaged.
pub(crate) fn unreadable<T>(name: &str) -> Result<T, Failure> {
    failed(format!("the saved {name} can't be read"))
}

/// Fails while a store pretends to refuse every change: from the first to the second time in a key such as
/// `full-1000-2000`. Only for tests (KEEP-8).
pub(crate) fn refusing(key: &str, now_ms: u64) -> Result<(), Failure> {
    if cfg!(feature = "test-faults") {
        let times = key.split_once("full-").map_or("", |(_, times)| times);
        let mut times = times.split('-').map_while(|time| time.parse::<u64>().ok());
        if let (Some(from), Some(until)) = (times.next(), times.next()) {
            if (from..until).contains(&now_ms) {
                return failed("database or disk is full: SQLITE_FULL");
            }
        }
    }
    Ok(())
}

/// Something as JSON text.
///
/// # Errors
///
/// Never for the plain lists and maps that Bellrope stores.
pub(crate) fn json(value: &impl serde::Serialize) -> Result<String, Failure> {
    serde_json::to_string(value).map_err(|_| Failure("it can't be written as JSON".into()))
}
