//! Carries out the engine's decisions for one alert, in an order that survives a crash at any point.
//!
//! A message is never sent while a request waits. The request saves the alert and asks to be woken,
//! and [`wake`] sends whatever the saved alert still needs. A crash before that is noticed repeats it.

use bellrope_core::engine::{decide, Action, Alert, Entry, Event, Place, Plan, Timer};

/// How long the last message is tried before it is given up.
pub const LAST_MESSAGE_FOR_MS: u64 = 60 * 60_000;
/// The time between two tries. Each one costs stored rows, so it isn't shorter.
pub const LAST_MESSAGE_EVERY_MS: u64 = 5 * 60_000;
/// How late an alarm is when it counts as lost.
const LOST_MS: u64 = 60_000;

/// The time to set the alarm to, so that it runs by `at_ms`. `None` means that the one in `set_ms` is soon enough.
///
/// Never now, because an alarm often runs in the very millisecond it was set for. Setting that time again while it
/// runs changes nothing for Cloudflare, which then sees the alarm as done. It would stay stored, and never run.
#[must_use]
pub fn alarm_at(set_ms: Option<u64>, at_ms: u64, now_ms: u64) -> Option<u64> {
    let soonest = now_ms.saturating_add(1);
    match set_ms {
        // Whatever it was for is late, so it doesn't wait for `at_ms`.
        Some(set_ms) if set_ms.saturating_add(LOST_MS) < now_ms => Some(soonest),
        Some(set_ms) if set_ms <= at_ms => None,
        _ => Some(at_ms.max(soonest)),
    }
}

/// Everything the engine needs from the outside, for one alert.
///
/// Every change must be safely stored before its method returns.
#[expect(async_fn_in_trait, reason = "only used inside this project, on one thread")]
pub trait Host {
    /// What a failed call returns.
    type Error;

    /// The current time, in milliseconds.
    fn now_ms(&self) -> u64;
    /// The saved alert, and the plan it started with.
    async fn load(&self) -> Result<Option<(Alert, Plan)>, Self::Error>;
    /// Saves the alert, its plan and a line of its history together, or none of them. When the alert
    /// becomes unanswered, the same change notes that the last message is due, for [`LAST_MESSAGE_FOR_MS`] from now (PLAN-5).
    async fn save(&self, alert: Alert, plan: &Plan, entry: Entry, at: Place) -> Result<(), Self::Error>;
    /// Adds a timer. The same timer set again moves.
    async fn set_timer(&self, timer: Timer, due_ms: u64) -> Result<(), Self::Error>;
    /// Removes a timer that was handled.
    async fn remove_timer(&self, timer: Timer) -> Result<(), Self::Error>;
    /// Every timer that is waiting, and when it fires.
    async fn timers(&self) -> Result<Vec<(u64, Timer)>, Self::Error>;
    /// Makes sure that [`wake`] runs at this time or earlier.
    async fn wake_by(&self, at_ms: u64) -> Result<(), Self::Error>;
    /// Tells the list of open alerts when this one has something to do. `None` takes it off the list (KEEP-2).
    async fn list_open(&self, due_ms: Option<u64>) -> Result<(), Self::Error>;
    /// Sends the message of a step, and says whether the channel took it.
    async fn contact(&self, place: Place) -> bool;
    /// Until when the last message to everyone is tried. `None` means that it isn't due.
    async fn last_message_until(&self) -> Result<Option<u64>, Self::Error>;
    /// Sends the last message to everyone, and says whether the channel took it.
    async fn send_last_message(&self) -> bool;
    /// Notes that the last message was sent or given up.
    async fn last_message_done(&self) -> Result<(), Self::Error>;
}

/// Handles one event, and returns the alert's new state. `plan` is the current plan. An open alert keeps
/// the one it started with (PLAN-2), and only a new round takes it.
///
/// # Errors
///
/// Returns the host's error and stops at the action that failed. The event can then be repeated.
pub async fn handle<H: Host>(host: &H, plan: Option<&Plan>, event: Event) -> Result<Option<Alert>, H::Error> {
    let saved = host.load().await?;
    let alert = saved.as_ref().map(|(alert, _)| *alert);
    let nobody = Plan {
        waits_ms: Vec::new(),
        steps_per_pass: 0,
        return_after_ms: None,
    };
    let kept = saved.as_ref().map(|(_, plan)| plan);
    // Only a key that arrives can start a round with a new plan, and it changes nothing about an open alert.
    let plan = match event {
        Event::Received { .. } => plan.or(kept),
        _ => kept,
    }
    .unwrap_or(&nobody);
    let decision = decide(plan, alert, event);
    for action in decision.actions() {
        match action {
            Action::SetTimer { timer, due_ms } => {
                // An open step also needs its message sent, and that is the next wake's work.
                let wake_ms = match timer {
                    Timer::Step(_) => host.now_ms(),
                    Timer::Return { .. } => due_ms,
                };
                host.wake_by(wake_ms).await?;
                host.set_timer(timer, due_ms).await?;
            }
            Action::Save { alert, entry, at } => host.save(alert, plan, entry, at).await?,
            Action::RemoveTimer(timer) => host.remove_timer(timer).await?,
            // Asked for by the timer above, and sent by `wake`.
            Action::Contact(_) => {}
        }
    }
    Ok(decision.alert)
}

/// Fires the timers that are due, sends what is still to be sent, and returns when to wake again.
///
/// # Errors
///
/// Returns the host's error. Nothing is lost, and the whole run can be repeated.
pub async fn wake<H: Host>(host: &H) -> Result<Option<u64>, H::Error> {
    loop {
        // First, because a run that comes late would otherwise time out a step whose message never went out.
        send(host).await?;
        // One at a time, because handling a timer can move the others.
        let now_ms = host.now_ms();
        let earliest = host.timers().await?.into_iter().min_by_key(|(due_ms, _)| *due_ms);
        let Some((_, timer)) = earliest.filter(|(due_ms, _)| *due_ms <= now_ms) else {
            break;
        };
        handle(host, None, Event::Fired { timer, now_ms }).await?;
    }
    if let Some(until_ms) = host.last_message_until().await? {
        if host.send_last_message().await || host.now_ms() >= until_ms {
            host.last_message_done().await?;
        }
    }
    report(host).await
}

/// Brings the list of open alerts up to date, and returns when the alert has something to do.
///
/// "Accepted" may only be answered after this, so that a second mechanism knows the alert (KEEP-2).
///
/// # Errors
///
/// Returns the host's error. The list then still holds an earlier time, or the sender knows of the failure.
pub async fn report<H: Host>(host: &H) -> Result<Option<u64>, H::Error> {
    let next = if unsent(host).await?.is_some() {
        Some(host.now_ms())
    } else {
        let again = host.last_message_until().await?;
        let again = again.map(|until_ms| until_ms.min(host.now_ms().saturating_add(LAST_MESSAGE_EVERY_MS)));
        let timers = host.timers().await?.into_iter().map(|(due_ms, _)| due_ms);
        timers.chain(again).min()
    };
    host.list_open(next).await?;
    Ok(next)
}

/// Sends the message of the current step, if it is still to be sent.
async fn send<H: Host>(host: &H) -> Result<(), H::Error> {
    // A refused message leads to the next step at once, until the plan repeats (ENG-6). So this can send several.
    while let Some(place) = unsent(host).await? {
        let event = if host.contact(place).await {
            Event::Taken(place)
        } else {
            let now_ms = host.now_ms();
            Event::Refused { place, now_ms }
        };
        handle(host, None, event).await?;
    }
    Ok(())
}

/// The step whose message the channel hasn't taken yet.
async fn unsent<H: Host>(host: &H) -> Result<Option<Place>, H::Error> {
    let saved = host.load().await?;
    Ok(saved.and_then(|(alert, plan)| decide(&plan, Some(alert), Event::Restarted).contact))
}
