//! Small helpers for tests of this crate. Not for use by the app.

use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Lets a hook hold a thread until the test says go.
#[derive(Debug, Default)]
pub struct Gate {
    /// Open or not, and how many threads have reached the gate.
    state: Mutex<(bool, usize)>,
    changed: Condvar,
}

impl Gate {
    /// Blocks the calling thread until the gate is open.
    pub fn pass(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.1 += 1;
        self.changed.notify_all();
        while !state.0 {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Lets everything waiting, and everything that arrives later, through.
    pub fn open(&self) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).0 = true;
        self.changed.notify_all();
    }

    /// Closes the gate again.
    pub fn close(&self) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).0 = false;
    }

    /// How many threads have reached the gate so far.
    pub fn arrived(&self) -> usize {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).1
    }
}

/// Waits up to 30 seconds for `ready` to be true.
///
/// # Panics
/// If it does not become true in time.
pub fn wait_until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !ready() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Stands in for the GPU in tests and benches: uploads nothing.
#[derive(Debug, Default)]
pub struct NoTextures;

impl crate::view::gpu_tiles::TextureAlloc for NoTextures {
    type Handle = ();

    fn upload(&mut self, _tile: &pe_engine::DisplayTile, _linear: bool) {}
}
