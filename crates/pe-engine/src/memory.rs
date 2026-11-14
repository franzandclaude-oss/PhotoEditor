//! One ledger for every large pixel buffer in the process.
//!
//! A buffer is allocated only from a [`Reservation`], and a reservation
//! gives its bytes back only when it is dropped, which a buffer's owner does
//! when the buffer itself is dropped. So the ledger counts every distinct
//! live buffer, whoever holds it, and cannot be satisfied by a promise to
//! release.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The budget for whole-image buffers, and how much of it is in use.
#[derive(Debug)]
pub struct ScanMemory {
    budget: u64,
    used: AtomicU64,
}

/// A grant of bytes from a [`ScanMemory`]. Gives its bytes back to the
/// ledger when dropped.
#[derive(Debug)]
pub struct Reservation {
    memory: Arc<ScanMemory>,
    bytes: u64,
}

impl ScanMemory {
    pub fn new(budget_bytes: u64) -> Arc<Self> {
        Arc::new(ScanMemory {
            budget: budget_bytes,
            used: AtomicU64::new(0),
        })
    }

    /// `None` if `bytes` more would exceed the budget. Nothing is allocated
    /// before this succeeds.
    pub fn reserve(self: &Arc<Self>, bytes: u64) -> Option<Reservation> {
        let mut used = self.used.load(Ordering::SeqCst);
        loop {
            let sum = used.checked_add(bytes).filter(|&sum| sum <= self.budget)?;
            match self
                .used
                .compare_exchange_weak(used, sum, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => break,
                Err(now) => used = now,
            }
        }
        Some(Reservation {
            memory: Arc::clone(self),
            bytes,
        })
    }

    /// Whether `bytes` could be granted if nothing else were in use.
    pub fn could_ever_fit(&self, bytes: u64) -> bool {
        bytes <= self.budget
    }

    /// Bytes granted and not yet given back.
    pub fn used(&self) -> u64 {
        self.used.load(Ordering::SeqCst)
    }

    pub fn budget(&self) -> u64 {
        self.budget
    }
}

impl Reservation {
    /// Splits off `bytes` of this grant for one buffer. `None` if the grant
    /// is too small. Each part returns its own bytes when dropped, so a whole
    /// operation can be granted once, up front, and carved up as it goes.
    pub fn take(&mut self, bytes: u64) -> Option<Reservation> {
        self.bytes = self.bytes.checked_sub(bytes)?;
        Some(Reservation {
            memory: Arc::clone(&self.memory),
            bytes,
        })
    }

    /// Bytes this grant still holds.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.memory.used.fetch_sub(self.bytes, Ordering::SeqCst);
    }
}

/// The ledger's budget on a machine with this much RAM: a quarter of it.
pub fn scan_budget(total_ram_bytes: u64) -> u64 {
    total_ram_bytes / 4
}
