//! The tiles uploaded to the GPU, as textures: kept within a budget, least
//! recently drawn first out, and keyed by stream and generation so that a
//! tile of the previous generation stays on screen until its replacement
//! has arrived (plan, Task 13b). The after and the before pictures (Task
//! 17) are two streams, each with its own generations: nothing is ever
//! drawn for one from the other. The GPU itself is behind [`TextureAlloc`],
//! so all of this is tested without one.

use crate::before_after::Stream;
use pe_engine::{DisplayTile, GUTTER, TileId};
use std::cell::Cell;
use std::collections::HashMap;

const MIB: u64 = 1024 * 1024;

/// Bytes of textures the viewer may hold on a machine with this much
/// memory: a thirty-second of it, between 128 MiB and 1 GiB.
pub fn texture_budget(total_ram_bytes: u64) -> u64 {
    (total_ram_bytes / 32).clamp(128 * MIB, 1024 * MIB)
}

/// Makes a GPU texture from a finished tile. Dropping the handle frees it.
pub trait TextureAlloc {
    type Handle;
    /// `linear`: linear filtering (views below 100%); else nearest.
    fn upload(&mut self, tile: &DisplayTile, linear: bool) -> Self::Handle;
}

struct Entry<H> {
    handle: H,
    bytes: u64,
    /// When it was last inserted or drawn, for eviction.
    used: Cell<u64>,
}

type Key = (Stream, u64, TileId);

/// See the module's description.
pub struct GpuTiles<A: TextureAlloc> {
    budget: u64,
    held: u64,
    /// Both streams are in use: each may hold half the budget.
    both: bool,
    clock: Cell<u64>,
    entries: HashMap<Key, Entry<A::Handle>>,
}

impl<A: TextureAlloc> GpuTiles<A> {
    pub fn new(budget_bytes: u64) -> Self {
        GpuTiles {
            budget: budget_bytes,
            held: 0,
            both: false,
            clock: Cell::new(0),
            entries: HashMap::new(),
        }
    }

    fn tick(&self) -> u64 {
        let now = self.clock.get() + 1;
        self.clock.set(now);
        now
    }

    fn remove(&mut self, key: &Key) {
        if let Some(entry) = self.entries.remove(key) {
            self.held -= entry.bytes;
        }
    }

    /// Bytes held for `stream`.
    fn held_by(&self, stream: Stream) -> u64 {
        self.entries
            .iter()
            .filter(|((s, _, _), _)| *s == stream)
            .map(|(_, entry)| entry.bytes)
            .sum()
    }

    /// Whether the textures of `stream` are over what it may hold: the
    /// whole budget, or half of it while both streams are in use.
    fn over_budget(&self, stream: Stream) -> bool {
        match self.both {
            true => self.held_by(stream) > self.budget / 2,
            false => self.held > self.budget,
        }
    }

    /// Whether both streams are in use: each then holds at most half the
    /// budget, and is trimmed to it now. Going back to one does not free
    /// anything by itself: the caller forgets the stream it has stopped
    /// using, or leaves its textures to be freed, least recently used
    /// first, as the one budget fills.
    pub fn set_both_streams(&mut self, both: bool) {
        if self.both == both {
            return;
        }
        self.both = both;
        // Each stream is cut back to its half at once, not at its next
        // upload: an idle split view holds no more than the budget.
        if both {
            self.trim(Stream::After, None);
            self.trim(Stream::Before, None);
        }
    }

    /// Frees every texture of `stream`.
    pub fn forget_stream(&mut self, stream: Stream) {
        self.forget_where(|(s, _, _)| *s == stream);
    }

    /// Uploads `tile` for `generation` of `stream`, then frees the least
    /// recently drawn textures until the total is within the budget again
    /// (the stream's half of it, while both are in use). The new one is
    /// never the one freed.
    pub fn insert(
        &mut self,
        stream: Stream,
        generation: u64,
        tile: DisplayTile,
        alloc: &mut A,
        linear: bool,
    ) {
        let key = (stream, generation, tile.id);
        self.remove(&key);
        let bytes = texture_bytes(&tile);
        let handle = alloc.upload(&tile, linear);
        let used = Cell::new(self.tick());
        self.entries.insert(
            key,
            Entry {
                handle,
                bytes,
                used,
            },
        );
        self.held += bytes;
        self.trim(stream, Some(key));
    }

    /// Frees the least recently drawn textures until `stream` is within
    /// its budget, never the one `keep`.
    fn trim(&mut self, stream: Stream, keep: Option<Key>) {
        while self.over_budget(stream) {
            let oldest = self
                .entries
                .iter()
                .filter(|(k, _)| Some(**k) != keep && (!self.both || k.0 == stream))
                .min_by_key(|(_, entry)| entry.used.get())
                .map(|(k, _)| *k);
            match oldest {
                Some(oldest) => self.remove(&oldest),
                None => break,
            }
        }
    }

    /// The texture to draw for `id`: this generation's of `stream`, else
    /// the newest older one of the same stream. Counts as drawn.
    pub fn best_for(&self, stream: Stream, generation: u64, id: TileId) -> Option<&A::Handle> {
        let entry = match self.entries.get(&(stream, generation, id)) {
            Some(entry) => entry,
            None => self
                .entries
                .iter()
                .filter(|((s, g, i), _)| *s == stream && *i == id && *g < generation)
                .max_by_key(|((_, g, _), _)| *g)
                .map(|(_, entry)| entry)?,
        };
        entry.used.set(self.tick());
        Some(&entry.handle)
    }

    /// The generation of the texture [`GpuTiles::best_for`] would give for
    /// `id`, without counting it as drawn.
    pub fn newest(&self, stream: Stream, generation: u64, id: TileId) -> Option<u64> {
        self.entries
            .keys()
            .filter(|(s, g, i)| *s == stream && *i == id && *g <= generation)
            .map(|(_, g, _)| *g)
            .max()
    }

    /// Frees the older generations' textures of `id` in `stream`: called
    /// when this generation's has arrived.
    pub fn retire_older_than(&mut self, stream: Stream, generation: u64, id: TileId) {
        self.forget_where(|(s, g, i)| *s == stream && *i == id && *g < generation);
    }

    /// Frees every texture of `stream` older than `generation`: for a new
    /// photo, or a change of layout (a turn), where an older tile would be
    /// drawn in the wrong place.
    pub fn forget_older_than(&mut self, stream: Stream, generation: u64) {
        self.forget_where(|(s, g, _)| *s == stream && *g < generation);
    }

    fn forget_where(&mut self, gone: impl Fn(&Key) -> bool) {
        let keys: Vec<_> = self.entries.keys().filter(|k| gone(k)).copied().collect();
        for key in keys {
            self.remove(&key);
        }
    }

    /// Whether this generation's texture of `id` is here (not an older
    /// one): if not, the tile is still wanted.
    pub fn contains(&self, stream: Stream, generation: u64, id: TileId) -> bool {
        self.entries.contains_key(&(stream, generation, id))
    }

    /// Bytes held.
    pub fn held_bytes(&self) -> u64 {
        self.held
    }

    /// Textures held.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Bytes of a tile's texture, border included.
fn texture_bytes(tile: &DisplayTile) -> u64 {
    u64::from(tile.width + 2 * GUTTER) * u64::from(tile.height + 2 * GUTTER) * 4
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    const GIB: u64 = 1024 * MIB;

    /// Stands in for the GPU: counts the textures alive.
    #[derive(Default)]
    struct Fake {
        alive: Rc<Cell<usize>>,
        uploads: usize,
    }

    struct FakeTexture {
        name: (u64, TileId),
        alive: Rc<Cell<usize>>,
    }

    impl Drop for FakeTexture {
        fn drop(&mut self) {
            self.alive.set(self.alive.get() - 1);
        }
    }

    impl TextureAlloc for Fake {
        type Handle = FakeTexture;
        fn upload(&mut self, tile: &DisplayTile, _linear: bool) -> FakeTexture {
            self.alive.set(self.alive.get() + 1);
            self.uploads += 1;
            FakeTexture {
                // The generation is not part of a tile: tests read it back
                // through the red byte.
                name: (u64::from(tile.rgba[0]), tile.id),
                alive: Rc::clone(&self.alive),
            }
        }
    }

    fn id(tx: u32) -> TileId {
        TileId {
            level: 0,
            tx,
            ty: 0,
        }
    }

    /// A full 512 × 512 tile, marked with its generation.
    fn tile(generation: u64, id: TileId) -> DisplayTile {
        let side = 512 + 2 * GUTTER;
        let mut rgba = vec![0u8; (side * side * 4) as usize];
        rgba[0] = generation as u8;
        DisplayTile {
            id,
            width: 512,
            height: 512,
            rgba,
        }
    }

    #[test]
    fn texture_budget_values() {
        assert_eq!(texture_budget(8 * GIB), 256 * MIB);
        assert_eq!(texture_budget(32 * GIB), GIB);
        assert_eq!(texture_budget(64 * GIB), GIB);
        assert_eq!(texture_budget(2 * GIB), 128 * MIB);
    }

    #[test]
    fn gpu_tiles_evicts_to_budget() {
        let one = texture_bytes(&tile(1, id(0)));
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(3 * one);
        for tx in 0..3 {
            tiles.insert(Stream::After, 1, tile(1, id(tx)), &mut alloc, true);
        }
        assert_eq!(tiles.len(), 3);
        // Tile 0 is drawn, so tile 1 is now the least recently used.
        assert!(tiles.best_for(Stream::After, 1, id(0)).is_some());
        tiles.insert(Stream::After, 1, tile(1, id(3)), &mut alloc, true);

        assert_eq!(tiles.len(), 3);
        assert!(tiles.held_bytes() <= 3 * one);
        assert_eq!(alloc.alive.get(), 3, "the evicted texture was not freed");
        assert!(tiles.best_for(Stream::After, 1, id(1)).is_none());
        for tx in [0, 2, 3] {
            assert!(
                tiles.best_for(Stream::After, 1, id(tx)).is_some(),
                "tile {tx}"
            );
        }

        // A budget smaller than one tile still keeps the newest.
        let mut small = GpuTiles::new(one / 2);
        small.insert(Stream::After, 1, tile(1, id(0)), &mut alloc, true);
        small.insert(Stream::After, 1, tile(1, id(1)), &mut alloc, true);
        assert_eq!(small.len(), 1);
        assert!(small.best_for(Stream::After, 1, id(1)).is_some());
    }

    #[test]
    fn old_generation_is_served_until_replaced() {
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(GIB);
        tiles.insert(Stream::After, 1, tile(1, id(0)), &mut alloc, true);

        // Generation 2 wanted, not yet here: generation 1 is drawn.
        assert_eq!(
            tiles.best_for(Stream::After, 2, id(0)).unwrap().name,
            (1, id(0))
        );
        // A newer generation than the one asked for is never drawn.
        assert!(tiles.best_for(Stream::After, 0, id(0)).is_none());

        assert!(
            !tiles.contains(Stream::After, 2, id(0)),
            "an older one is not this generation's"
        );
        tiles.insert(Stream::After, 2, tile(2, id(0)), &mut alloc, true);
        assert!(tiles.contains(Stream::After, 2, id(0)));
        assert_eq!(
            tiles.best_for(Stream::After, 2, id(0)).unwrap().name,
            (2, id(0))
        );
        assert_eq!(alloc.alive.get(), 2);
        tiles.retire_older_than(Stream::After, 2, id(0));
        assert_eq!(alloc.alive.get(), 1, "generation 1 was not freed");
        assert_eq!(
            tiles.best_for(Stream::After, 2, id(0)).unwrap().name,
            (2, id(0))
        );
        assert_eq!(tiles.held_bytes(), texture_bytes(&tile(2, id(0))));
    }

    #[test]
    fn the_newest_older_generation_is_chosen() {
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(GIB);
        tiles.insert(Stream::After, 1, tile(1, id(0)), &mut alloc, true);
        tiles.insert(Stream::After, 3, tile(3, id(0)), &mut alloc, true);
        assert_eq!(
            tiles.best_for(Stream::After, 5, id(0)).unwrap().name,
            (3, id(0))
        );
        assert_eq!(
            tiles.best_for(Stream::After, 2, id(0)).unwrap().name,
            (1, id(0))
        );
    }

    #[test]
    fn forgetting_older_generations_frees_them_all() {
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(GIB);
        for tx in 0..4 {
            tiles.insert(Stream::After, 1, tile(1, id(tx)), &mut alloc, true);
        }
        tiles.insert(Stream::After, 2, tile(2, id(0)), &mut alloc, false);
        tiles.forget_older_than(Stream::After, 2);
        assert_eq!(tiles.len(), 1);
        assert_eq!(alloc.alive.get(), 1);
        assert!(tiles.best_for(Stream::After, 2, id(1)).is_none());
        assert_eq!(tiles.held_bytes(), texture_bytes(&tile(2, id(0))));
    }

    #[test]
    fn reinserting_a_tile_replaces_it() {
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(GIB);
        tiles.insert(Stream::After, 1, tile(1, id(0)), &mut alloc, true);
        tiles.insert(Stream::After, 1, tile(1, id(0)), &mut alloc, true);
        assert_eq!(tiles.len(), 1);
        assert_eq!(alloc.alive.get(), 1);
        assert_eq!(tiles.held_bytes(), texture_bytes(&tile(1, id(0))));
    }

    #[test]
    fn a_missing_after_tile_is_never_drawn_from_before() {
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(GIB);
        // Only the before side has the tile, in an older generation too.
        tiles.insert(Stream::Before, 1, tile(1, id(0)), &mut alloc, true);
        tiles.insert(Stream::Before, 2, tile(2, id(0)), &mut alloc, true);
        assert!(tiles.best_for(Stream::After, 2, id(0)).is_none());
        assert!(tiles.best_for(Stream::After, 9, id(0)).is_none());
        assert_eq!(tiles.newest(Stream::After, 9, id(0)), None);
        assert!(!tiles.contains(Stream::After, 2, id(0)));
        // And the other way round.
        tiles.insert(Stream::After, 1, tile(1, id(1)), &mut alloc, true);
        assert!(tiles.best_for(Stream::Before, 5, id(1)).is_none());
        // Each side falls back within itself.
        assert_eq!(
            tiles.best_for(Stream::Before, 5, id(0)).unwrap().name,
            (2, id(0))
        );
    }

    #[test]
    fn retiring_and_forgetting_stay_within_a_stream() {
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(GIB);
        for stream in [Stream::After, Stream::Before] {
            tiles.insert(stream, 1, tile(1, id(0)), &mut alloc, true);
            tiles.insert(stream, 2, tile(2, id(0)), &mut alloc, true);
        }
        tiles.retire_older_than(Stream::After, 2, id(0));
        assert_eq!(tiles.len(), 3);
        assert!(tiles.contains(Stream::Before, 1, id(0)));
        tiles.forget_older_than(Stream::Before, 3);
        assert_eq!(tiles.len(), 1);
        assert!(tiles.contains(Stream::After, 2, id(0)));
    }

    #[test]
    fn while_both_streams_are_used_each_gets_half_the_budget() {
        let one = texture_bytes(&tile(1, id(0)));
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(4 * one);
        tiles.set_both_streams(true);
        for tx in 0..6 {
            tiles.insert(Stream::After, 1, tile(1, id(tx)), &mut alloc, true);
        }
        // The after side alone can't take more than half.
        assert_eq!(tiles.len(), 2);
        for tx in 0..2 {
            tiles.insert(Stream::Before, 1, tile(1, id(tx)), &mut alloc, true);
        }
        assert_eq!(tiles.len(), 4);
        assert!(tiles.held_bytes() <= 4 * one);
        // The before side's textures go when the split view closes, and
        // the after side may use it all again.
        tiles.set_both_streams(false);
        tiles.forget_stream(Stream::Before);
        assert_eq!(tiles.len(), 2);
        assert_eq!(alloc.alive.get(), 2);
        for tx in 2..6 {
            tiles.insert(Stream::After, 1, tile(1, id(tx)), &mut alloc, true);
        }
        assert_eq!(tiles.len(), 4);
    }

    #[test]
    fn starting_the_split_trims_each_stream_to_half_at_once() {
        let one = texture_bytes(&tile(1, id(0)));
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(4 * one);
        for tx in 0..4 {
            tiles.insert(Stream::After, 1, tile(1, id(tx)), &mut alloc, true);
        }
        assert_eq!(tiles.held_bytes(), 4 * one);
        tiles.set_both_streams(true);
        assert!(tiles.held_bytes() <= 2 * one, "{}", tiles.held_bytes());
        assert_eq!(alloc.alive.get(), 2);
        // Setting it again changes nothing more.
        tiles.set_both_streams(true);
        assert_eq!(tiles.len(), 2);
    }
}
