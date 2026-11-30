//! Cancellation of running commands.
//!
//! Each engine has a [`Canceller`], a flag that any thread may set while a
//! command runs. `Engine::call` makes the flag of its engine the current one
//! for the calling thread, and long loops test it with [`cancelled`] at
//! coarse checkpoints (once per start, pass or design row, never in inner
//! loops): a thread-local read and one relaxed atomic load each.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Error text of a cancelled command.
pub const CANCELLED: &str = "cancelled";

/// Handle that cancels the command running on an engine.
#[derive(Clone, Debug, Default)]
pub struct Canceller(Arc<AtomicBool>);

impl Canceller {
    pub fn new() -> Canceller {
        Canceller::default()
    }

    /// Requests cancellation of the running command (or of the next one, when
    /// none runs).
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Clears the request and returns whether one was pending.
    pub(crate) fn take(&self) -> bool {
        self.0.swap(false, Ordering::Relaxed)
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Canceller>> = const { RefCell::new(None) };
}

/// Makes `c` the current canceller of this thread until the returned guard is
/// dropped (also during unwinding), restoring the previous one.
pub(crate) struct Scope(Option<Canceller>);

pub(crate) fn enter(c: &Canceller) -> Scope {
    Scope(CURRENT.with(|cur| cur.replace(Some(c.clone()))))
}

impl Drop for Scope {
    fn drop(&mut self) {
        let prev = self.0.take();
        CURRENT.with(|cur| *cur.borrow_mut() = prev);
    }
}

/// True when the command running on this thread was cancelled. Outside an
/// engine command this is always false.
#[inline]
pub fn cancelled() -> bool {
    CURRENT.with(|cur| cur.borrow().as_ref().is_some_and(Canceller::is_cancelled))
}
