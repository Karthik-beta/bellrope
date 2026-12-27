//! Carries out the engine's decisions for one alert, in an order that survives a crash at any point.
//!
//! A message is never sent while a request waits. The request saves the alert and asks to be woken,
//! and [`wake`] sends whatever the saved alert still needs. A crash before that is noticed repeats it.

use bellrope_core::engine::{decide, Action, Alert, Entry, Event, Place, Plan, Timer};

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
    /// becomes unanswered, the same change notes that the last message is due (PLAN-5).
    async fn save(&self, alert: Alert, plan: &Plan, entry: Entry, at: Place) -> Result<(), Self::Error>;
    /// Adds a timer. The same timer set again moves.
    async fn set_timer(&self, timer: Timer, due_ms: u64) -> Result<(), Self::Error>;
    /// Removes a timer that was handled.
    async fn remove_timer(&self, timer: Timer) -> Result<(), Self::Error>;
    /// Every timer that is waiting, and when it fires.
    async fn timers(&self) -> Result<Vec<(u64, Timer)>, Self::Error>;
    /// Makes sure that [`wake`] runs at this time or earlier.
    async fn wake_by(&self, at_ms: u64) -> Result<(), Self::Error>;
    /// Sends the message of a step, and says whether the channel took it.
    async fn contact(&self, place: Place) -> bool;
    /// Whether the last message to everyone is still due.
    async fn last_message_due(&self) -> Result<bool, Self::Error>;
    /// Sends the last message to everyone. It is tried once, because nothing depends on it.
    async fn send_last_message(&self);
    /// Notes that the last message was sent.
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
    let now_ms = host.now_ms();
    for (due_ms, timer) in host.timers().await? {
        if due_ms <= now_ms {
            handle(host, None, Event::Fired { timer, now_ms }).await?;
        }
    }
    // A refused message leads to the next step at once (ENG-6), so this can send more than one.
    while let Some(place) = unsent(host).await? {
        let event = if host.contact(place).await {
            Event::Taken(place)
        } else {
            let now_ms = host.now_ms();
            Event::Refused { place, now_ms }
        };
        handle(host, None, event).await?;
    }
    if host.last_message_due().await? {
        host.send_last_message().await;
        host.last_message_done().await?;
    }
    Ok(host.timers().await?.into_iter().map(|(due_ms, _)| due_ms).min())
}

/// The step whose message the channel hasn't taken yet.
async fn unsent<H: Host>(host: &H) -> Result<Option<Place>, H::Error> {
    let saved = host.load().await?;
    Ok(saved.and_then(|(alert, plan)| decide(&plan, Some(alert), Event::Restarted).contact))
}
