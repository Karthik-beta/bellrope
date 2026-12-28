//! An in-memory [`Host`] for one alert, with a clock and a channel that the test controls.
#![expect(
    clippy::unused_async_trait_impl,
    reason = "the trait is async, but memory never waits"
)]
#![allow(dead_code, reason = "each test file uses its own part")]

use bellrope_cloudflare::pager::{Host, LAST_MESSAGE_FOR_MS};
use bellrope_cloudflare::saved::{version, Listed};
use bellrope_core::engine::{Alert, Entry, Place, Plan, Status, Timer};
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

/// What an alert tells the list of open alerts: when it is due, or `None` to take it off, and its version.
pub type Told = (Option<u64>, u64);

/// The program stopped here, as if the machine had failed.
#[derive(Debug, PartialEq, Eq)]
pub struct Crash;

/// Where the program stops during the next save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Before,
    After,
}

/// Everything that survives a crash, plus the clock and the channel.
#[derive(Default)]
pub struct Pocket {
    pub now_ms: Cell<u64>,
    pub saved: RefCell<Option<(Alert, Plan)>>,
    pub timers: RefCell<Vec<(u64, Timer)>>,
    pub history: RefCell<Vec<(Entry, Place)>>,
    pub last_message_until_ms: Cell<Option<u64>>,
    pub changed_ms: Cell<Option<u64>>,
    /// What the list of open alerts says about this one.
    pub listed_ms: Cell<Option<u64>>,
    pub listed_version: Cell<u64>,
    /// Holds back what the list is told, so that a test can deliver it in any order.
    pub held: RefCell<Option<Vec<Told>>>,
    /// When the program runs again by itself.
    pub alarm_ms: Cell<Option<u64>>,
    /// How many more changes succeed before the program crashes. `None` never crashes.
    pub changes_left: Cell<Option<u32>>,
    /// Nothing can be read either, as when an object can't start.
    pub unreadable: Cell<bool>,
    pub stop: Cell<Option<Stop>>,
    /// The steps whose messages the channel refuses.
    pub refuses: RefCell<BTreeSet<u32>>,
    /// Someone resolves the alert while its next message is on its way.
    pub resolved_meanwhile: Cell<bool>,
    /// Every message that the channel was given.
    pub messages: RefCell<Vec<Place>>,
    /// Those that it took, so that a person has them.
    pub taken: RefCell<Vec<Place>>,
    /// How many earlier messages still have to show an answer, and how many were changed.
    pub unshown: Cell<u32>,
    pub shown: Cell<u32>,
    /// How often the last message was tried, and whether the channel refuses it.
    pub last_messages: Cell<u32>,
    pub refuses_last: Cell<bool>,
}

impl Pocket {
    fn change(&self) -> Result<(), Crash> {
        match self.changes_left.get() {
            Some(0) => Err(Crash),
            left => {
                self.changes_left.set(left.map(|left| left - 1));
                Ok(())
            }
        }
    }

    fn read(&self) -> Result<(), Crash> {
        if self.unreadable.get() {
            Err(Crash)
        } else {
            Ok(())
        }
    }

    pub fn alert(&self) -> Option<Alert> {
        self.saved.borrow().as_ref().map(|(alert, _)| *alert)
    }

    /// The list of open alerts gets what this one told it.
    pub fn deliver(&self, (due_ms, version): Told) {
        let before = self.listed_ms.get().map(|due_ms| Listed {
            due_ms,
            version: self.listed_version.get(),
        });
        let after = before.unwrap_or_default().updated(due_ms, version);
        self.listed_ms.set(after.map(|listed| listed.due_ms));
        self.listed_version.set(after.unwrap_or_default().version);
    }
}

impl Host for Pocket {
    type Error = Crash;

    fn now_ms(&self) -> u64 {
        self.now_ms.get()
    }

    async fn load(&self) -> Result<Option<(Alert, Plan)>, Crash> {
        self.read()?;
        Ok(self.saved.borrow().clone())
    }

    async fn save(&self, alert: Alert, plan: &Plan, entry: Entry, at: Place) -> Result<(), Crash> {
        self.change()?;
        let stop = self.stop.take();
        if stop == Some(Stop::Before) {
            return Err(Crash);
        }
        *self.saved.borrow_mut() = Some((alert, plan.clone()));
        self.history.borrow_mut().push((entry, at));
        self.changed_ms.set(Some(self.now_ms.get()));
        let ended = alert.status == Status::Unanswered;
        self.last_message_until_ms
            .set(ended.then(|| self.now_ms.get() + LAST_MESSAGE_FOR_MS));
        if stop.is_some() {
            Err(Crash)
        } else {
            Ok(())
        }
    }

    async fn note(&self, entry: Entry, at: Place) -> Result<(), Crash> {
        self.change()?;
        self.history.borrow_mut().push((entry, at));
        Ok(())
    }

    async fn set_timer(&self, timer: Timer, due_ms: u64) -> Result<(), Crash> {
        self.change()?;
        let mut timers = self.timers.borrow_mut();
        timers.retain(|(_, other)| *other != timer);
        timers.push((due_ms, timer));
        timers.sort_by_key(|(due_ms, _)| *due_ms);
        Ok(())
    }

    async fn remove_timer(&self, timer: Timer) -> Result<(), Crash> {
        self.change()?;
        self.timers.borrow_mut().retain(|(_, other)| *other != timer);
        Ok(())
    }

    async fn timers(&self) -> Result<Vec<(u64, Timer)>, Crash> {
        self.read()?;
        Ok(self.timers.borrow().clone())
    }

    async fn wake_by(&self, at_ms: u64) -> Result<(), Crash> {
        self.change()?;
        let earliest = self.alarm_ms.get().map_or(at_ms, |alarm_ms| alarm_ms.min(at_ms));
        self.alarm_ms.set(Some(earliest));
        Ok(())
    }

    async fn list_open(&self, due_ms: Option<u64>) -> Result<(), Crash> {
        self.change()?;
        let lines = self.history.borrow().len() as u64;
        let told = (due_ms, version(self.alert(), lines, self.now_ms.get()));
        if let Some(held) = self.held.borrow_mut().as_mut() {
            held.push(told);
        } else {
            self.deliver(told);
        }
        Ok(())
    }

    async fn contact(&self, place: Place) -> Option<bool> {
        self.messages.borrow_mut().push(place);
        if self.resolved_meanwhile.take() {
            if let Some((alert, _)) = self.saved.borrow_mut().as_mut() {
                alert.status = Status::Resolved;
            }
        }
        let taken = !self.refuses.borrow().contains(&place.step);
        if taken {
            self.taken.borrow_mut().push(place);
        }
        Some(taken)
    }

    async fn show_answer(&self, most: u32) -> u32 {
        assert!(most > 0, "a run that may send nothing asks for nothing");
        let tried = self.unshown.get().min(most);
        self.unshown.set(self.unshown.get() - tried);
        self.shown.set(self.shown.get() + tried);
        tried
    }

    async fn last_message_until(&self) -> Result<Option<u64>, Crash> {
        Ok(self.last_message_until_ms.get())
    }

    async fn send_last_message(&self) -> bool {
        self.last_messages.set(self.last_messages.get() + 1);
        !self.refuses_last.get()
    }

    async fn last_message_done(&self) -> Result<(), Crash> {
        self.change()?;
        self.last_message_until_ms.set(None);
        Ok(())
    }

    async fn changed_ms(&self) -> Result<Option<u64>, Crash> {
        Ok(self.changed_ms.get())
    }

    async fn delete(&self) -> Result<(), Crash> {
        self.change()?;
        self.saved.take();
        self.timers.take();
        self.history.take();
        self.last_message_until_ms.take();
        self.changed_ms.take();
        self.alarm_ms.take();
        Ok(())
    }
}

/// Runs a future that never waits, which is true of everything in memory.
pub fn now<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("the in-memory host never waits"),
    }
}
