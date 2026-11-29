//! The tile cache: working-space tiles of the open photo, kept up to a byte
//! budget, least recently used out first.
//!
//! A tile is a copy of pixels, never a handle on the scan, so nothing kept
//! here keeps a photo alive.

use crate::EngineError;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Side of a tile in pixels. Tiles lie on a grid of this pitch from the top
/// left; those at the right and bottom edges are smaller.
pub const TILE: u32 = 512;

/// One tile of one level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileId {
    pub level: u8,
    pub tx: u32,
    pub ty: u32,
}

/// Bytes the tile cache may hold on a machine with this much memory: an
/// eighth of it, but at least 256 MiB and at most 4 GiB.
pub fn cache_budget(total_ram_bytes: u64) -> u64 {
    const MIB: u64 = 1 << 20;
    (total_ram_bytes / 8).clamp(256 * MIB, 4096 * MIB)
}

/// The `input` of a raw negative's tiles: the scanner's own values, `k as
/// f32 / 65535.0` for the 16-bit step `k` (`k × 257` likewise for 8 bits),
/// with no colour transform and so no profile (stage 3, Task 5).
///
/// A profile's hash is `IccProfile::hash`, a 64-bit FNV-1a of the profile's
/// bytes; this is "SCANNER" and a zero byte in ASCII, a value no profile
/// that anyone has hands in has as its hash (the chance for a given file is
/// 2^-64). Reduced levels built for a raw negative carry it as their
/// `Reduced::built_for` too: whatever profile is chosen, they are the same.
pub const SCANNER_LINEAR: u64 = 0x5343_414e_4e45_5200;

/// Everything a cached working tile depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CacheKey {
    /// `Scan::id`: these exact pixels, not the heuristic fingerprint.
    pub scan: u64,
    /// `IccProfile::hash` of the input profile; [`SCANNER_LINEAR`] for a
    /// raw negative's scanner values.
    pub input: u64,
    /// `Reduced::built_for` of the levels the tile was read from; 0 for
    /// level 0.
    pub reduced: u64,
    pub id: TileId,
}

struct Entry {
    tile: Arc<[f32]>,
    bytes: u64,
    /// When it was last asked for; its key in `Inner::by_age`.
    used: u64,
}

#[derive(Default)]
struct Inner {
    entries: HashMap<CacheKey, Entry>,
    /// The entries by when they were last asked for, oldest first.
    by_age: BTreeMap<u64, CacheKey>,
    bytes: u64,
    /// Counts every use, so each has its own place in `by_age`.
    clock: u64,
    /// The one scan whose tiles may be stored, once one has been named.
    scan: Option<u64>,
}

impl Inner {
    fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }

    /// The tile under `key`, marked as just used.
    fn hit(&mut self, key: &CacheKey) -> Option<Arc<[f32]>> {
        let now = self.tick();
        let entry = self.entries.get_mut(key)?;
        self.by_age.remove(&entry.used);
        entry.used = now;
        self.by_age.insert(now, *key);
        Some(Arc::clone(&entry.tile))
    }

    fn remove_oldest(&mut self) -> bool {
        let Some((_, key)) = self.by_age.pop_first() else {
            return false;
        };
        if let Some(entry) = self.entries.remove(&key) {
            self.bytes -= entry.bytes;
        }
        true
    }
}

/// A byte-budgeted, least-recently-used store of working tiles, shared by
/// the whole app and safe to use from any thread.
pub struct TileCache {
    budget: u64,
    inner: Mutex<Inner>,
}

impl fmt::Debug for TileCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let inner = self.lock();
        f.debug_struct("TileCache")
            .field("budget", &self.budget)
            .field("bytes", &inner.bytes)
            .field("tiles", &inner.entries.len())
            .field("scan", &inner.scan)
            .finish()
    }
}

impl TileCache {
    pub fn new(budget_bytes: u64) -> Self {
        TileCache {
            budget: budget_bytes,
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // Nothing here can panic part-way through a change, so the contents
        // are whole even if some thread panicked while holding the lock.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The tile under `key`, made with `make` if it is not stored. `make`
    /// runs on the caller's thread, outside the cache's lock. A failure is
    /// returned and nothing is stored.
    ///
    /// If two threads miss the same key both may compute; the first insert
    /// wins and both get that `Arc`.
    ///
    /// A tile larger than the whole budget, or for a scan other than the
    /// one named with [`TileCache::set_scan`], is returned but not stored.
    pub fn get_or_insert(
        &self,
        key: CacheKey,
        make: impl FnOnce() -> Result<Arc<[f32]>, EngineError>,
    ) -> Result<Arc<[f32]>, EngineError> {
        if let Some(tile) = self.lock().hit(&key) {
            return Ok(tile);
        }
        let tile = make()?;
        let bytes = std::mem::size_of_val::<[f32]>(&tile) as u64;

        let mut inner = self.lock();
        if let Some(first) = inner.hit(&key) {
            return Ok(first);
        }
        let stored = inner.scan.is_none_or(|scan| scan == key.scan);
        if stored && bytes <= self.budget {
            let used = inner.tick();
            inner.by_age.insert(used, key);
            inner.bytes += bytes;
            inner.entries.insert(
                key,
                Entry {
                    tile: Arc::clone(&tile),
                    bytes,
                    used,
                },
            );
            while inner.bytes > self.budget && inner.remove_oldest() {}
        }
        Ok(tile)
    }

    /// Bytes of the tiles stored now.
    pub fn bytes_used(&self) -> u64 {
        self.lock().bytes
    }

    /// Drops every tile. The named scan stays named.
    pub fn clear(&self) {
        let mut inner = self.lock();
        inner.entries.clear();
        inner.by_age.clear();
        inner.bytes = 0;
    }

    /// Names the one scan whose tiles may be stored and drops every other
    /// entry. A `get_or_insert` for any other scan still computes and
    /// returns its tile but stores nothing, so late work for a photo that
    /// has been left cannot refill the cache.
    ///
    /// Until a scan has been named, tiles of any scan are stored.
    pub fn set_scan(&self, scan: u64) {
        let mut inner = self.lock();
        inner.scan = Some(scan);
        let Inner {
            entries,
            by_age,
            bytes,
            ..
        } = &mut *inner;
        entries.retain(|key, entry| {
            let keep = key.scan == scan;
            if !keep {
                by_age.remove(&entry.used);
                *bytes -= entry.bytes;
            }
            keep
        });
    }
}
