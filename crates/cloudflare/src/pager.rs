//! Carries out the engine's decisions for one alert, in an order that survives a crash at any point.
//!
//! A message is never sent while a request waits. The request saves the alert and asks to be woken,
//! and [`wake`] sends whatever the saved alert still needs. A crash before that is noticed repeats it.

use bellrope_core::engine::{decide, Action, Alert, Entry, Event, Place, Plan, Status, Timer};

/// How long the last message is tried before it is given up.
pub const LAST_MESSAGE_FOR_MS: u64 = 60 * 60_000;
/// The time between two tries. Each one costs stored rows, so it isn't shorter.
pub const LAST_MESSAGE_EVERY_MS: u64 = if cfg!(feature = "test-faults") {
    2_000
} else {
    5 * 60_000
};
/// How long an alert is kept after it ended (KEEP-4).
pub const KEEP_MS: u64 = 30 * 24 * 60 * 60_000;
/// How long to wait before a run that failed is repeated.
pub const RETRY_MS: u64 = 30_000;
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

/// The time to set the alarm to in a run that has changed nothing yet. It sets even the same time again, because the
/// run may send only after a change that was stored (KEEP-8).
#[must_use]
pub fn first_alarm_at(set_ms: Option<u64>, at_ms: u64, now_ms: u64) -> Option<u64> {
    alarm_at(set_ms, at_ms, now_ms).or_else(|| alarm_at(None, set_ms?, now_ms))
}

/// Whether another run still sends messages. A second one would send the same again. `alive_ms` is its last sign of
/// life, or zero. A run that Cloudflare stopped gives none, so it doesn't block the alert for longer than this.
#[must_use]
pub fn busy(alive_ms: u64, now_ms: u64) -> bool {
    now_ms < alive_ms.saturating_add(RETRY_MS)
}

/// The most messages in one run. Cloudflare's free plan allows 50 requests in each, and a few are needed for the rest.
pub const MOST_MESSAGES: u32 = 40;

/// Everything the engine needs from the outside, for one alert.
///
/// No change may be lost while a later one is kept, and nothing may leave the program before the changes
/// that came first are stored. While storage is read or changed, no other event may be handled. Each `.await` here, in
/// `alert.rs` and in `engine_object.rs` is marked `// storage` if that holds, or `// others` if other events of the same
/// alert can run meanwhile. After one of those, what was read before may be old. `spec/overlap.qnt` says what can happen
/// (SIM-2).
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
    /// Any other change notes that none is due.
    async fn save(&self, alert: Alert, plan: &Plan, entry: Entry, at: Place) -> Result<(), Self::Error>;
    /// Adds a line to the history of a saved alert, and changes nothing else.
    async fn note(&self, entry: Entry, at: Place) -> Result<(), Self::Error>;
    /// Adds a timer. The same timer set again moves.
    async fn set_timer(&self, timer: Timer, due_ms: u64) -> Result<(), Self::Error>;
    /// Removes a timer that was handled.
    async fn remove_timer(&self, timer: Timer) -> Result<(), Self::Error>;
    /// Every timer that is waiting, and when it fires.
    async fn timers(&self) -> Result<Vec<(u64, Timer)>, Self::Error>;
    /// Makes sure that [`wake`] runs at this time or earlier. Fails while the store refuses changes, unless this run
    /// has stored one already.
    async fn wake_by(&self, at_ms: u64) -> Result<(), Self::Error>;
    /// Tells the list of open alerts when this one has something to do. `None` takes it off the list (KEEP-2).
    async fn list_open(&self, due_ms: Option<u64>) -> Result<(), Self::Error>;
    /// Sends the message of a step, and says whether the channel took it. `None` means that the alert moved on before
    /// the message could go out, so nothing was sent.
    async fn contact(&self, place: Place) -> Option<bool>;
    /// Changes earlier messages to show who answered, `most` of them in one call (TEL-5). Returns how many it tried.
    /// It never fails, because the answer is saved already and nothing may depend on this.
    async fn show_answer(&self, most: u32) -> u32;
    /// Until when the last message to everyone is tried. `None` means that it isn't due.
    async fn last_message_until(&self) -> Result<Option<u64>, Self::Error>;
    /// Sends the last message to everyone who hasn't taken it yet, at most [`MOST_MESSAGES`] people. Says whether
    /// everyone has it now.
    async fn send_last_message(&self) -> bool;
    /// Notes that the last message was sent or given up.
    async fn last_message_done(&self) -> Result<(), Self::Error>;
    /// When [`Host::save`] last ran. An alert that has ended isn't saved again, so this is when it ended.
    async fn changed_ms(&self) -> Result<Option<u64>, Self::Error>;
    /// Deletes the alert, its history and its timers together, so that nothing is left.
    async fn delete(&self) -> Result<(), Self::Error>;
}

/// Handles one event, and returns the alert's new state. `plan` is the current plan. An open alert keeps
/// the one it started with (PLAN-2), and only a new round takes it.
///
/// # Errors
///
/// Returns the host's error and stops at the action that failed. The event can then be repeated.
pub async fn handle<H: Host>(host: &H, plan: Option<&Plan>, event: Event) -> Result<Option<Alert>, H::Error> {
    let saved = host.load().await?; // storage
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
    let before = match event {
        Event::Received { now_ms } if alert.is_none() => now_ms.checked_sub(1).map(unused),
        _ => alert,
    };
    let decision = decide(plan, before, event);
    for action in decision.actions() {
        match action {
            Action::SetTimer { timer, due_ms } => {
                // An open step also needs its message sent, and that is the next wake's work.
                let wake_ms = match timer {
                    Timer::Step(_) => host.now_ms(),
                    Timer::Return { .. } => due_ms,
                };
                host.wake_by(wake_ms).await?; // storage
                host.set_timer(timer, due_ms).await?; // storage
            }
            Action::Save { alert, entry, at } => {
                if matches!(entry, Entry::Acknowledged | Entry::Resolved) {
                    // The earlier messages are changed by the next wake, so that whoever answered doesn't wait for it.
                    host.wake_by(host.now_ms()).await?; // storage
                }
                host.save(alert, plan, entry, at).await?; // others
            }
            // storage
            Action::RemoveTimer(timer) => host.remove_timer(timer).await?,
            // Asked for by the timer above, and sent by `wake`.
            Action::Contact(_) => {}
        }
    }
    Ok(decision.alert)
}

/// What the core is told about a key without a saved alert: that one ended in this round.
///
/// The first round is then the time in milliseconds, and never one that a deleted alert had. Its buttons stay
/// in the channel for ever, and with the same round they would answer the new alert (TEL-2).
fn unused(round: u64) -> Alert {
    Alert {
        status: Status::Resolved,
        place: Place { round, step: 0 },
        sent: false,
        refused: false,
        returns: false,
    }
}

/// Fires the timers that are due, sends what is still to be sent, and returns when to wake again. An alert
/// that ended long enough ago is deleted. A run that may send nothing more asks for another one at once.
///
/// # Errors
///
/// Returns the host's error. Nothing is lost, and the whole run can be repeated.
pub async fn wake<H: Host>(host: &H) -> Result<Option<u64>, H::Error> {
    let mut left = MOST_MESSAGES;
    // Before the timers, so that a refused step gets a last try when its time is over.
    // storage
    let waiting = refused(host).await?;
    // Not in the run right after the refusal.
    let ready = |(_, started_ms, wait_ms): &(Place, u64, u64)| {
        host.now_ms() >= started_ms.saturating_add(RETRY_MS.min(*wait_ms))
    };
    if let Some((place, started_ms, wait_ms)) = waiting.filter(ready) {
        left -= 1;
        let now_ms = host.now_ms();
        // After the last try, the wait starts again or the step ends.
        let next_ms = next_try(started_ms, wait_ms, now_ms).unwrap_or(now_ms.saturating_add(wait_ms));
        // First, because an alarm is a change too. While the store refuses it, the message would go out at every try,
        // since nothing could save that it was taken (KEEP-8).
        // storage
        host.wake_by(next_ms).await?;
        // others
        if host.contact(place).await == Some(true) {
            allow_time(host, place).await?; // storage
            told(host, place, true).await?; // others
        }
    }
    loop {
        // First, because a run that comes late would otherwise time out a step whose message never went out.
        left = send(host, left).await?; // others
        if left == 0 {
            break;
        }
        // One at a time, because handling a timer can move the others.
        let now_ms = host.now_ms();
        let earliest = host.timers().await?.into_iter().min_by_key(|(due_ms, _)| *due_ms); // storage
        let Some((_, timer)) = earliest.filter(|(due_ms, _)| *due_ms <= now_ms) else {
            break;
        };
        handle(host, None, Event::Fired { timer, now_ms }).await?; // others
    }
    if left > 0 {
        left = left.saturating_sub(host.show_answer(left).await); // others
    }
    let mut again = left == 0;
    // storage
    if let Some(until_ms) = host.last_message_until().await? {
        // It can go to as many people as one run can reach, so it gets a run of its own.
        if left < MOST_MESSAGES {
            again = true;
        } else {
            let next_ms = host.now_ms().saturating_add(LAST_MESSAGE_EVERY_MS);
            // First, for the same reason as above.
            // storage
            host.wake_by(next_ms).await?;
            // others
            if host.send_last_message().await || host.now_ms() >= until_ms {
                host.last_message_done().await?; // storage
            }
        }
    }
    if again {
        let now_ms = host.now_ms();
        host.list_open(Some(now_ms)).await?; // others
        return Ok(Some(now_ms));
    }
    let next = report(host).await?; // others
    if next.is_some() {
        return Ok(next);
    }
    // Read again, because the alert can have started over while the list was told.
    // storage
    let Some(delete_ms) = delete_at(host).await? else {
        return Ok(None);
    };
    if host.now_ms() < delete_ms {
        return Ok(Some(delete_ms));
    }
    host.delete().await?; // storage
    Ok(None)
}

/// When the alert may be deleted. `None` means that it is open, comes back later, or doesn't exist.
///
/// An acknowledged alert that never comes back has ended too: the only thing that can still happen is that
/// its sender resolves it or starts it again.
async fn delete_at<H: Host>(host: &H) -> Result<Option<u64>, H::Error> {
    // storage
    let ended = host.load().await?.is_some_and(|(alert, _)| match alert.status {
        Status::Open => false,
        Status::Acknowledged => !alert.returns,
        Status::Resolved | Status::Unanswered => true,
    });
    let changed_ms = host.changed_ms().await?; // storage
    Ok(changed_ms
        .filter(|_| ended)
        .map(|changed_ms| changed_ms.saturating_add(KEEP_MS)))
}

/// When to wake again after a run that failed: after [`RETRY_MS`], or sooner if a timer fires before that (F-17).
pub async fn retry_at<H: Host>(host: &H) -> u64 {
    let now_ms = host.now_ms();
    // If not even the timers can be read, the usual wait is all that is known.
    let timers = host.timers().await.unwrap_or_default(); // storage
    let ahead = timers.into_iter().map(|(due_ms, _)| due_ms);
    // A timer that is already late may be what failed, so it waits like everything else.
    ahead
        .filter(|due_ms| *due_ms > now_ms)
        .fold(now_ms.saturating_add(RETRY_MS), u64::min)
}

/// Brings the list of open alerts up to date, and returns when the alert has something to do.
///
/// Being deleted doesn't count. The list would hold every alert for 30 days, and each minute's check reads all of
/// it. If the alarm of an ended alert is lost, it stays stored until its key is used again, and nobody is missed.
///
/// "Accepted" may only be answered after this, so that a second mechanism knows the alert (KEEP-2).
///
/// # Errors
///
/// Returns the host's error. The list then still holds an earlier time, or the sender knows of the failure.
pub async fn report<H: Host>(host: &H) -> Result<Option<u64>, H::Error> {
    // storage
    let next = if unsent(host).await?.is_some() {
        Some(host.now_ms())
    } else {
        let again = host.last_message_until().await?; // storage
        let again = again.map(|until_ms| until_ms.min(host.now_ms().saturating_add(LAST_MESSAGE_EVERY_MS)));
        // storage
        let retry = refused(host).await?;
        let retry = retry.and_then(|(_, started_ms, wait_ms)| next_try(started_ms, wait_ms, host.now_ms()));
        let timers = host.timers().await?.into_iter().map(|(due_ms, _)| due_ms); // storage
        timers.chain(again).chain(retry).min()
    };
    host.list_open(next).await?; // others
    Ok(next)
}

/// When a refused message is tried again: after 30 seconds, 2 minutes, 8 minutes and so on, because each try costs
/// stored rows. The last try comes when the step's time is over, and there is none after it.
fn next_try(started_ms: u64, wait_ms: u64, now_ms: u64) -> Option<u64> {
    let last_ms = started_ms.saturating_add(wait_ms);
    std::iter::successors(Some(RETRY_MS), |after_ms| after_ms.checked_mul(4))
        .map(|after_ms| started_ms.saturating_add(after_ms).min(last_ms))
        .find(|at_ms| *at_ms > now_ms)
}

/// Sends the message of the current step, if it is still to be sent. `left` is how many this run may send, and the
/// result is how many it may send after this.
async fn send<H: Host>(host: &H, mut left: u32) -> Result<u32, H::Error> {
    // A refused message leads to the next step at once, until the plan repeats (ENG-6). So this can send several.
    while left > 0 {
        // storage
        let Some(place) = unsent(host).await? else {
            break;
        };
        left -= 1;
        // storage
        allow_time(host, place).await?;
        // others
        if let Some(taken) = host.contact(place).await {
            told(host, place, taken).await?; // others
        }
    }
    Ok(left)
}

/// Handles what the channel said about a message. If someone answered while it was on its way, only the history
/// changes, because every attempt is in it (ENG-8).
async fn told<H: Host>(host: &H, place: Place, taken: bool) -> Result<(), H::Error> {
    // storage
    let Some((alert, _)) = host.load().await? else {
        return Ok(());
    };
    if alert.status != Status::Open || alert.place != place {
        let entry = if taken { Entry::Taken } else { Entry::Refused };
        return host.note(entry, place).await; // storage
    }
    let now_ms = host.now_ms();
    let event = if taken {
        Event::Taken(place)
    } else {
        Event::Refused { place, now_ms }
    };
    handle(host, None, event).await.map(|_| ()) // others
}

/// Starts the wait of a step again if its message goes out late. Otherwise an outage, or a refusal that lasted, would
/// leave the person no time to answer. Then it sets the alarm for the end of the wait, so this fails while the store
/// refuses changes, and nothing may be sent (KEEP-8).
async fn allow_time<H: Host>(host: &H, place: Place) -> Result<(), H::Error> {
    // storage
    let Some((started_ms, wait_ms)) = time_of(host, place).await? else {
        return Ok(());
    };
    let now_ms = host.now_ms();
    let late = now_ms.saturating_sub(started_ms) > LOST_MS.min(wait_ms / 2);
    let due_ms = if late { now_ms } else { started_ms }.saturating_add(wait_ms);
    if late {
        host.set_timer(Timer::Step(place), due_ms).await?; // storage
    }
    host.wake_by(due_ms).await // storage
}

/// When the wait of a step started, and how long it is.
async fn time_of<H: Host>(host: &H, place: Place) -> Result<Option<(u64, u64)>, H::Error> {
    let timers = host.timers().await?; // storage
    let due_ms = timers.iter().find(|(_, timer)| *timer == Timer::Step(place));
    let saved = host.load().await?; // storage
    let wait_ms = saved.and_then(|(_, plan)| plan.waits_ms.get(place.step as usize).copied());
    Ok(due_ms
        .zip(wait_ms)
        .map(|((due_ms, _), wait_ms)| (due_ms.saturating_sub(wait_ms), wait_ms)))
}

/// The step that waits although its message was refused, when it started and how long it waits. The channel gets
/// the message again during that time (ENG-6).
async fn refused<H: Host>(host: &H) -> Result<Option<(Place, u64, u64)>, H::Error> {
    // storage
    let Some((alert, _)) = host.load().await? else {
        return Ok(None);
    };
    if alert.status != Status::Open || !alert.refused || alert.sent {
        return Ok(None);
    }
    let time = time_of(host, alert.place).await?; // storage
    Ok(time.map(|(started_ms, wait_ms)| (alert.place, started_ms, wait_ms)))
}

/// The step whose message the channel hasn't taken yet.
async fn unsent<H: Host>(host: &H) -> Result<Option<Place>, H::Error> {
    let saved = host.load().await?; // storage
    Ok(saved.and_then(|(alert, plan)| decide(&plan, Some(alert), Event::Restarted).contact))
}
