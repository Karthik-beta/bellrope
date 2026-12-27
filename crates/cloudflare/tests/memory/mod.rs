//! An in-memory [`Host`]: the same journey as on Cloudflare, with a clock the test controls.
#![expect(
    clippy::unused_async_trait_impl,
    reason = "the trait is async, but memory never waits"
)]

use bellrope_cloudflare::journey::{Due, Host};
use bellrope_core::{Alert, Entry};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

/// The program stopped here, as if the machine had failed.
#[derive(Debug, PartialEq, Eq)]
pub struct Crash;

/// Everything that survives a crash, plus the log and the clock.
#[derive(Default)]
pub struct Memory {
    pub now_ms: Cell<u64>,
    pub alerts: RefCell<BTreeMap<String, Alert>>,
    pub timers: RefCell<BTreeSet<Due>>,
    pub log: RefCell<Vec<(String, Entry)>>,
    /// How many more changes succeed before the program crashes. `None` never crashes.
    pub changes_left: Cell<Option<u32>>,
    /// An alert that can't be saved, however often it is tried.
    pub broken: RefCell<Option<String>>,
    /// The alerts whose timers failed.
    pub failures: RefCell<Vec<String>>,
}

impl Memory {
    fn change(&self) -> Result<(), Crash> {
        match self.changes_left.get() {
            Some(0) => Err(Crash),
            left => {
                self.changes_left.set(left.map(|left| left - 1));
                Ok(())
            }
        }
    }
}

impl Host for Memory {
    type Error = Crash;

    fn now_ms(&self) -> u64 {
        self.now_ms.get()
    }

    async fn load(&self, id: &str) -> Result<Option<Alert>, Crash> {
        Ok(self.alerts.borrow().get(id).copied())
    }

    async fn save(&self, id: &str, alert: Alert) -> Result<(), Crash> {
        if self.broken.borrow().as_deref() == Some(id) {
            return Err(Crash);
        }
        self.change()?;
        self.alerts.borrow_mut().insert(id.to_owned(), alert);
        Ok(())
    }

    async fn add_timer(&self, due: &Due) -> Result<(), Crash> {
        self.change()?;
        self.timers.borrow_mut().insert(due.clone());
        Ok(())
    }

    async fn remove_timer(&self, due: &Due) -> Result<(), Crash> {
        self.change()?;
        self.timers.borrow_mut().remove(due);
        Ok(())
    }

    async fn timers(&self, limit: usize) -> Result<Vec<Due>, Crash> {
        Ok(self.timers.borrow().iter().take(limit).cloned().collect())
    }

    fn record(&self, id: &str, entry: Entry, _alert: Option<Alert>) {
        self.log.borrow_mut().push((id.to_owned(), entry));
    }

    fn failed(&self, id: &str, _error: &Crash) {
        self.failures.borrow_mut().push(id.to_owned());
    }
}

/// Runs a future that never waits, which is true of everything in memory.
pub fn now<T>(future: impl Future<Output = T>) -> T {
    match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(value) => value,
        Poll::Pending => unreachable!("the in-memory host never waits"),
    }
}
