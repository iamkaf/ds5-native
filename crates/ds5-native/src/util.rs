//! Small shared helpers.

use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// A wake-up signal with a generation counter, so a waiter never misses a notification that
/// arrived between its last check and its wait.
#[derive(Debug, Default)]
pub(crate) struct Notify {
    generation: Mutex<u64>,
    cond: Condvar,
}

impl Notify {
    pub(crate) fn notify(&self) {
        let mut g = self.generation.lock().unwrap_or_else(|e| e.into_inner());
        *g = g.wrapping_add(1);
        self.cond.notify_all();
    }

    /// Current generation; pass it to [`wait`](Self::wait).
    pub(crate) fn generation(&self) -> u64 {
        *self.generation.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits until the generation differs from `seen` or `timeout` passes.
    pub(crate) fn wait(&self, seen: u64, timeout: Duration) -> u64 {
        let g = self.generation.lock().unwrap_or_else(|e| e.into_inner());
        let (g, _) = self
            .cond
            .wait_timeout_while(g, timeout, |g| *g == seen)
            .unwrap_or_else(|e| e.into_inner());
        *g
    }
}
