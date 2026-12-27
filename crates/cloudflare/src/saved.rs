//! How an engine alert is written to storage, as plain numbers.
//!
//! The first number is the format's version, so that a later one can still read this (ENG-11). Before you change
//! anything here, read "Change what is stored" in `docs/guides/recipes.md`.

use bellrope_core::engine::{Alert, Entry, Place, Plan, Status, Timer};

const VERSION: u64 = 1;
const STATUSES: [Status; 4] = [Status::Open, Status::Acknowledged, Status::Resolved, Status::Unanswered];
const ENTRIES: [(Entry, &str); 7] = [
    (Entry::Opened, "opened"),
    (Entry::Taken, "taken"),
    (Entry::Refused, "refused"),
    (Entry::TimedOut, "timed out"),
    (Entry::Missed, "missed"),
    (Entry::Acknowledged, "acknowledged"),
    (Entry::Resolved, "resolved"),
];

/// Everything that is saved for one alert in one change, except its history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// The alert.
    pub alert: Alert,
    /// The plan it started with.
    pub plan: Plan,
    /// Until when the last message to everyone is tried, if it is still to be sent. Stored as zero if not.
    pub last_message_until_ms: Option<u64>,
    /// How many lines its history has.
    pub lines: u64,
    /// When the last of them was added. An alert that has ended is deleted some time after this (KEEP-4).
    pub changed_ms: u64,
}

impl Saved {
    /// The numbers to store.
    #[must_use]
    pub fn write(&self) -> Vec<u64> {
        let Self { alert, plan, .. } = self;
        let status = STATUSES.iter().position(|status| *status == alert.status);
        let mut numbers = vec![
            VERSION,
            status.map_or(u64::MAX, |index| index as u64),
            alert.place.round,
            alert.place.step.into(),
            alert.sent.into(),
            alert.returns.into(),
            self.last_message_until_ms.unwrap_or(0),
            self.lines,
            plan.return_after_ms.is_some().into(),
            plan.return_after_ms.unwrap_or(0),
            alert.refused.into(),
            plan.steps_per_pass.into(),
            self.changed_ms,
        ];
        numbers.extend(&plan.waits_ms);
        numbers
    }

    /// Reads stored numbers. `None` means that they are damaged, or from a version this one doesn't know.
    #[must_use]
    pub fn read(numbers: &[u64]) -> Option<Self> {
        let (fields, waits_ms) = numbers.split_first_chunk::<13>()?;
        let [version, status, round, step, sent, returns, until_ms, lines, has_return, return_ms, refused, pass, at] =
            *fields;
        if version != VERSION {
            return None;
        }
        Some(Self {
            alert: Alert {
                status: *STATUSES.get(usize::try_from(status).ok()?)?,
                place: place(round, step)?,
                sent: flag(sent)?,
                refused: flag(refused)?,
                returns: flag(returns)?,
            },
            plan: Plan {
                waits_ms: waits_ms.to_vec(),
                steps_per_pass: u32::try_from(pass).ok()?,
                return_after_ms: flag(has_return)?.then_some(return_ms),
            },
            last_message_until_ms: (until_ms > 0).then_some(until_ms),
            lines,
            changed_ms: at,
        })
    }
}

/// One line of an alert's history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// When it happened.
    pub at_ms: u64,
    /// What happened.
    pub entry: Entry,
    /// The step it happened to.
    pub at: Place,
}

impl Line {
    /// The numbers to store.
    #[must_use]
    pub fn write(&self) -> Vec<u64> {
        let entry = ENTRIES.iter().position(|(entry, _)| *entry == self.entry);
        let entry = entry.map_or(u64::MAX, |index| index as u64);
        vec![self.at_ms, entry, self.at.round, self.at.step.into()]
    }

    /// Reads stored numbers. `None` means that they are damaged.
    #[must_use]
    pub fn read(numbers: &[u64]) -> Option<Self> {
        let [at_ms, entry, round, step] = *numbers else {
            return None;
        };
        let (entry, _) = *ENTRIES.get(usize::try_from(entry).ok()?)?;
        let at = place(round, step)?;
        Some(Self { at_ms, entry, at })
    }

    /// What the sender sees.
    #[must_use]
    pub fn json(&self) -> String {
        let what = ENTRIES.iter().find(|(entry, _)| *entry == self.entry);
        let what = what.map_or("", |(_, name)| name);
        let Place { round, step } = self.at;
        format!(
            r#"{{"at_ms":{},"what":"{what}","round":{round},"step":{step}}}"#,
            self.at_ms
        )
    }
}

/// The word for a status that the sender sees.
#[must_use]
pub fn status_name(status: Status) -> &'static str {
    match status {
        Status::Open => "open",
        Status::Acknowledged => "acknowledged",
        Status::Resolved => "resolved",
        Status::Unanswered => "unanswered",
    }
}

/// The storage key of a timer. Setting the same timer again replaces it.
#[must_use]
pub fn timer_key(timer: Timer) -> String {
    match timer {
        Timer::Step(Place { round, step }) => format!("timer:step:{round}:{step}"),
        Timer::Return { round } => format!("timer:return:{round}"),
    }
}

/// The timer that a storage key names.
#[must_use]
pub fn read_timer_key(key: &str) -> Option<Timer> {
    let (kind, rest) = key.strip_prefix("timer:")?.split_once(':')?;
    match kind {
        "step" => {
            let (round, step) = rest.split_once(':')?;
            Some(Timer::Step(place(round.parse().ok()?, step.parse().ok()?)?))
        }
        "return" => Some(Timer::Return {
            round: rest.parse().ok()?,
        }),
        _ => None,
    }
}

/// What the storage keys of all messages of one round start with.
#[must_use]
pub fn message_prefix(round: u64) -> String {
    format!("message:{round:020}:")
}

/// The storage key of a message that was sent. Fixed-width numbers, so that storage order is the order of the steps.
#[must_use]
pub fn message_key(Place { round, step }: Place) -> String {
    format!("{}{step:010}", message_prefix(round))
}

fn place(round: u64, step: u64) -> Option<Place> {
    let step = u32::try_from(step).ok()?;
    Some(Place { round, step })
}

fn flag(number: u64) -> Option<bool> {
    match number {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}
