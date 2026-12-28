//! The list of open alerts, and which of them are late (KEEP-2, ENG-10). It holds keys and times only.

use crate::outside::{refusing, Failure, Listing, Storage, Value};
use crate::saved::Listed;

/// How late an alert's own timer may be before the check wakes it.
const GRACE_MS: u64 = if cfg!(feature = "test-faults") { 1_000 } else { 60_000 };
/// Most alerts woken in one run. The free plan allows 50 requests to other objects and services in each.
const BATCH: usize = 40;

/// Handles what an alert told the list. A `due_ms` of `None` takes it off.
///
/// # Errors
///
/// If the storage fails.
pub async fn update(storage: &impl Storage, key: &str, due_ms: Option<u64>, version: u64) -> Result<(), Failure> {
    let name = format!("open:{key}");
    let before = storage.get(&name).await?;
    let after = match before.as_ref().map(read) {
        // This call may be older than the entry was, and then the alert is still open. So the next check looks at it.
        Some(None) => Some(Listed { due_ms: 0, version }),
        known => known.flatten().unwrap_or_default().updated(due_ms, version),
    };
    match after {
        Some(listed) => storage.put(vec![(name, write(listed))]).await?,
        None => storage.delete(&name).await?,
    }
    storage.sync().await
}

/// The keys of the alerts that are late. With `heartbeat`, it fails unless something can be written.
///
/// # Errors
///
/// If the storage fails.
pub async fn late(storage: &impl Storage, heartbeat: bool) -> Result<Vec<String>, Failure> {
    let now_ms = storage.now_ms();
    let prefix = "open:";
    let found = storage
        .list(Listing {
            prefix,
            ..Listing::default()
        })
        .await?;
    let mut late = Vec::new();
    for (name, value) in found {
        // One that can't be read counts as late, so that its alert is looked at.
        let listed = read(&value).unwrap_or_default();
        let due_ms = listed.due_ms;
        // Only while it is open. Once it has ended, it is listed for the day it is deleted.
        let open = due_ms < now_ms.saturating_add(60_000);
        if cfg!(feature = "test-faults") && open && name.starts_with("open:unchecked-") {
            return Err(Failure("deliberate failure of the check".into()));
        }
        refusing(&name, now_ms)?;
        if due_ms.saturating_add(GRACE_MS) <= now_ms {
            late.push((due_ms, name, listed.version));
        }
    }
    late.sort();
    late.truncate(BATCH);
    for (_, name, version) in &late {
        // To the back of the queue, so that alerts which can't be woken never hold up the others (KEEP-3).
        let listed = Listed {
            due_ms: now_ms,
            version: *version,
        };
        storage.put(vec![(name.clone(), write(listed))]).await?;
    }
    if heartbeat {
        // Reading can still work when nothing can be written, and then no alert can go on (FAIL-10).
        storage.put(vec![("checked".to_owned(), Value::Number(now_ms))]).await?;
        storage.sync().await?;
    }
    let keys = late.iter().filter_map(|(_, name, _)| name.strip_prefix(prefix));
    Ok(keys.map(str::to_owned).collect())
}

fn write(listed: Listed) -> Value {
    Value::Numbers(listed.write().to_vec())
}

/// Reads an entry: two numbers, or one from before there were versions.
fn read(value: &Value) -> Option<Listed> {
    match value {
        Value::Number(due_ms) => Listed::read(&[*due_ms]),
        Value::Numbers(numbers) => Listed::read(numbers),
        _ => None,
    }
}
