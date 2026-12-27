//! The steps that turn events into decisions, and decisions into effects.

use bellrope_core::{decide, Action, Alert, Entry, Event, TIMER_MS};

/// Most timers handled in one run. The rest are handled in the next run, which starts at once.
pub const BATCH: usize = 50;

/// A timer that is waiting.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Due {
    /// When it fires, in milliseconds.
    pub due_ms: u64,
    /// The alert it belongs to.
    pub id: String,
}

/// Everything the journey needs from the outside: storage, timers, a clock and a log.
///
/// Every change must be safely stored before its method returns.
#[expect(async_fn_in_trait, reason = "only used inside this project, on one thread")]
pub trait Host {
    /// What a failed call returns.
    type Error;

    /// The current time, in milliseconds.
    fn now_ms(&self) -> u64;
    /// Reads a saved alert.
    async fn load(&self, id: &str) -> Result<Option<Alert>, Self::Error>;
    /// Saves an alert.
    async fn save(&self, id: &str, alert: Alert) -> Result<(), Self::Error>;
    /// Adds a timer for an alert.
    async fn add_timer(&self, due: &Due) -> Result<(), Self::Error>;
    /// Removes a timer that was handled.
    async fn remove_timer(&self, due: &Due) -> Result<(), Self::Error>;
    /// The earliest timers, in order, and at most `limit` of them.
    async fn timers(&self, limit: usize) -> Result<Vec<Due>, Self::Error>;
    /// Writes a log entry.
    fn record(&self, id: &str, entry: Entry, alert: Option<Alert>);
    /// Writes that an alert's timer failed, and will be tried again.
    fn failed(&self, id: &str, error: &Self::Error);
}

/// Handles one event for one alert, and returns the alert's new state.
///
/// # Errors
///
/// Returns the host's error and stops at the action that failed. The event can then be repeated.
pub async fn handle<H: Host>(host: &H, id: &str, event: Event) -> Result<Option<Alert>, H::Error> {
    let decision = decide(host.load(id).await?, event);
    for action in decision.actions {
        match action {
            Action::SetTimer { due_ms } => {
                let id = id.to_owned();
                host.add_timer(&Due { due_ms, id }).await?;
            }
            Action::Save { alert } => host.save(id, alert).await?,
            Action::Record { entry } => host.record(id, entry, decision.alert),
        }
    }
    Ok(decision.alert)
}

/// Handles every timer that is due, and returns when the next one fires.
///
/// An alert that fails is tried again later, so it never holds up the others.
///
/// # Errors
///
/// Returns the host's error if not even that can be stored. Every timer stays, so the run can be repeated.
pub async fn fire_timers<H: Host>(host: &H) -> Result<Option<u64>, H::Error> {
    let now_ms = host.now_ms();
    for due in host.timers(BATCH).await? {
        if due.due_ms > now_ms {
            break;
        }
        if let Err(error) = handle(host, &due.id, Event::TimerFired).await {
            host.failed(&due.id, &error);
            let due_ms = now_ms.saturating_add(TIMER_MS);
            let id = due.id.clone();
            host.add_timer(&Due { due_ms, id }).await?;
        }
        // The timer goes last: a crash before this repeats it, and a repeat is harmless.
        host.remove_timer(&due).await?;
    }
    Ok(host.timers(1).await?.first().map(|due| due.due_ms))
}
