//! The tiles uploaded to the GPU, as textures: kept within a budget, least
//! recently drawn first out, and keyed by generation so that a tile of the
//! previous generation stays on screen until its replacement has arrived
//! (plan, Task 13b). The GPU itself is behind [`TextureAlloc`], so all of
//! this is tested without one.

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

/// See the module's description.
pub struct GpuTiles<A: TextureAlloc> {
    budget: u64,
    held: u64,
    clock: Cell<u64>,
    entries: HashMap<(u64, TileId), Entry<A::Handle>>,
}

impl<A: TextureAlloc> GpuTiles<A> {
    pub fn new(budget_bytes: u64) -> Self {
        GpuTiles {
            budget: budget_bytes,
            held: 0,
            clock: Cell::new(0),
            entries: HashMap::new(),
        }
    }

    fn tick(&self) -> u64 {
        let now = self.clock.get() + 1;
        self.clock.set(now);
        now
    }

    fn remove(&mut self, key: &(u64, TileId)) {
        if let Some(entry) = self.entries.remove(key) {
            self.held -= entry.bytes;
        }
    }

    /// Uploads `tile` for `generation`, then frees the least recently drawn
    /// textures until the total is within the budget again. The new one is
    /// never the one freed.
    pub fn insert(&mut self, generation: u64, tile: DisplayTile, alloc: &mut A, linear: bool) {
        let key = (generation, tile.id);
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
        while self.held > self.budget && self.entries.len() > 1 {
            let oldest = self
                .entries
                .iter()
                .filter(|(k, _)| **k != key)
                .min_by_key(|(_, entry)| entry.used.get())
                .map(|(k, _)| *k);
            match oldest {
                Some(oldest) => self.remove(&oldest),
                None => break,
            }
        }
    }

    /// The texture to draw for `id`: this generation's, else the newest
    /// older one. Counts as drawn.
    pub fn best_for(&self, generation: u64, id: TileId) -> Option<&A::Handle> {
        let entry = match self.entries.get(&(generation, id)) {
            Some(entry) => entry,
            None => self
                .entries
                .iter()
                .filter(|((g, i), _)| *i == id && *g < generation)
                .max_by_key(|((g, _), _)| *g)
                .map(|(_, entry)| entry)?,
        };
        entry.used.set(self.tick());
        Some(&entry.handle)
    }

    /// The generation of the texture [`GpuTiles::best_for`] would give for
    /// `id`, without counting it as drawn.
    pub fn newest(&self, generation: u64, id: TileId) -> Option<u64> {
        self.entries
            .keys()
            .filter(|(g, i)| *i == id && *g <= generation)
            .map(|(g, _)| *g)
            .max()
    }

    /// Frees the older generations' textures of `id`: called when this
    /// generation's has arrived.
    pub fn retire_older_than(&mut self, generation: u64, id: TileId) {
        let older: Vec<_> = self
            .entries
            .keys()
            .filter(|(g, i)| *i == id && *g < generation)
            .copied()
            .collect();
        for key in older {
            self.remove(&key);
        }
    }

    /// Frees every texture older than `generation`: for a new photo, or a
    /// change of layout (a turn), where an older tile would be drawn in the
    /// wrong place.
    pub fn forget_older_than(&mut self, generation: u64) {
        let older: Vec<_> = self
            .entries
            .keys()
            .filter(|(g, _)| *g < generation)
            .copied()
            .collect();
        for key in older {
            self.remove(&key);
        }
    }

    /// Whether this generation's texture of `id` is here (not an older
    /// one): if not, the tile is still wanted.
    pub fn contains(&self, generation: u64, id: TileId) -> bool {
        self.entries.contains_key(&(generation, id))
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
            tiles.insert(1, tile(1, id(tx)), &mut alloc, true);
        }
        assert_eq!(tiles.len(), 3);
        // Tile 0 is drawn, so tile 1 is now the least recently used.
        assert!(tiles.best_for(1, id(0)).is_some());
        tiles.insert(1, tile(1, id(3)), &mut alloc, true);

        assert_eq!(tiles.len(), 3);
        assert!(tiles.held_bytes() <= 3 * one);
        assert_eq!(alloc.alive.get(), 3, "the evicted texture was not freed");
        assert!(tiles.best_for(1, id(1)).is_none());
        for tx in [0, 2, 3] {
            assert!(tiles.best_for(1, id(tx)).is_some(), "tile {tx}");
        }

        // A budget smaller than one tile still keeps the newest.
        let mut small = GpuTiles::new(one / 2);
        small.insert(1, tile(1, id(0)), &mut alloc, true);
        small.insert(1, tile(1, id(1)), &mut alloc, true);
        assert_eq!(small.len(), 1);
        assert!(small.best_for(1, id(1)).is_some());
    }

    #[test]
    fn old_generation_is_served_until_replaced() {
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(GIB);
        tiles.insert(1, tile(1, id(0)), &mut alloc, true);

        // Generation 2 wanted, not yet here: generation 1 is drawn.
        assert_eq!(tiles.best_for(2, id(0)).unwrap().name, (1, id(0)));
        // A newer generation than the one asked for is never drawn.
        assert!(tiles.best_for(0, id(0)).is_none());

        assert!(
            !tiles.contains(2, id(0)),
            "an older one is not this generation's"
        );
        tiles.insert(2, tile(2, id(0)), &mut alloc, true);
        assert!(tiles.contains(2, id(0)));
        assert_eq!(tiles.best_for(2, id(0)).unwrap().name, (2, id(0)));
        assert_eq!(alloc.alive.get(), 2);
        tiles.retire_older_than(2, id(0));
        assert_eq!(alloc.alive.get(), 1, "generation 1 was not freed");
        assert_eq!(tiles.best_for(2, id(0)).unwrap().name, (2, id(0)));
        assert_eq!(tiles.held_bytes(), texture_bytes(&tile(2, id(0))));
    }

    #[test]
    fn the_newest_older_generation_is_chosen() {
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(GIB);
        tiles.insert(1, tile(1, id(0)), &mut alloc, true);
        tiles.insert(3, tile(3, id(0)), &mut alloc, true);
        assert_eq!(tiles.best_for(5, id(0)).unwrap().name, (3, id(0)));
        assert_eq!(tiles.best_for(2, id(0)).unwrap().name, (1, id(0)));
    }

    #[test]
    fn forgetting_older_generations_frees_them_all() {
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(GIB);
        for tx in 0..4 {
            tiles.insert(1, tile(1, id(tx)), &mut alloc, true);
        }
        tiles.insert(2, tile(2, id(0)), &mut alloc, false);
        tiles.forget_older_than(2);
        assert_eq!(tiles.len(), 1);
        assert_eq!(alloc.alive.get(), 1);
        assert!(tiles.best_for(2, id(1)).is_none());
        assert_eq!(tiles.held_bytes(), texture_bytes(&tile(2, id(0))));
    }

    #[test]
    fn reinserting_a_tile_replaces_it() {
        let mut alloc = Fake::default();
        let mut tiles = GpuTiles::new(GIB);
        tiles.insert(1, tile(1, id(0)), &mut alloc, true);
        tiles.insert(1, tile(1, id(0)), &mut alloc, true);
        assert_eq!(tiles.len(), 1);
        assert_eq!(alloc.alive.get(), 1);
        assert_eq!(tiles.held_bytes(), texture_bytes(&tile(1, id(0))));
    }
}
