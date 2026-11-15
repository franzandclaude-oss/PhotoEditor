//! What the viewer does each frame with its tiles, without a window: takes
//! the tiles the worker has finished and uploads them, decides which
//! generation is being drawn, asks the worker for what is missing, and says
//! what to paint (plan, Task 9). The window ([`super::viewer`]) wraps it;
//! the tests and the redraw bench drive it headlessly, with the time passed
//! in.

use crate::view::gpu_tiles::{GpuTiles, TextureAlloc};
use crate::view::viewer::coarser;
use crate::worker::{TileFailure, TileRequest, Worker};
use pe_color::IccProfile;
use pe_engine::{DisplayTile, EditDoc, Renderer, TileId};
use std::collections::HashSet;
use std::sync::{Arc, Weak};
use std::time::Instant;

/// Where the viewer's tiles come from: the worker, or a stand-in in tests.
pub trait TileSource {
    /// Replaces the whole wanted list.
    fn want_tiles(&self, request: &TileRequest, ids: &[TileId]);
    /// Up to `max` finished tiles, with their generation.
    fn take_tiles(&self, max: usize) -> Vec<(u64, DisplayTile)>;
    /// The tiles of the current generation that couldn't be drawn.
    fn tile_failures(&self) -> Vec<TileFailure>;
}

impl TileSource for Worker {
    fn want_tiles(&self, request: &TileRequest, ids: &[TileId]) {
        Worker::want_tiles(self, request, ids);
    }

    fn take_tiles(&self, max: usize) -> Vec<(u64, DisplayTile)> {
        Worker::take_tiles(self, max)
    }

    fn tile_failures(&self) -> Vec<TileFailure> {
        Worker::tile_failures(self)
    }
}

/// What the tiles on screen are drawn for, apart from the document. When
/// any of it changes, a new generation starts at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawKey {
    /// The opening of the photo (its renderer).
    pub photo: u64,
    pub version: usize,
    /// The screen's colour profile.
    pub display: u64,
    /// Linear filtering (below 100%), else nearest.
    pub linear: bool,
}

/// What one frame is drawn from.
pub struct FrameInput<'a> {
    pub now: Instant,
    pub key: DrawKey,
    /// The photo's document as it is now.
    pub doc: &'a Arc<EditDoc>,
    pub renderer: Weak<Renderer>,
    pub display: &'a IccProfile,
    /// Another photo, or a turn: older tiles would be in the wrong place.
    pub new_layout: bool,
    /// The window, zoom or pan changed since the last frame.
    pub moved: bool,
    /// The level the zoom asks for.
    pub level: u8,
    /// How many levels the photo has.
    pub levels: u8,
    /// The visible tiles of a level, nearest the middle first.
    pub visible: &'a dyn Fn(u8) -> Vec<TileId>,
    /// At most this many finished tiles are uploaded this frame.
    pub uploads: usize,
}

/// What a frame did.
#[derive(Debug, Default)]
pub struct FrameOutcome {
    /// The tiles to paint, in order (later ones on top). Each is painted
    /// with [`TileView::texture`].
    pub draw: Vec<TileId>,
}

/// The generation being drawn.
struct Current {
    key: DrawKey,
    /// Held, so that its address cannot be reused by another document
    /// while it is compared.
    doc: Arc<EditDoc>,
}

/// See the module's description.
pub struct TileView<A: TextureAlloc> {
    gpu: GpuTiles<A>,
    generation: u64,
    current: Option<Current>,
    /// On the last frame, every visible tile was there at the level the
    /// zoom asks for (those that failed aside).
    sharp: bool,
}

impl<A: TextureAlloc> TileView<A> {
    pub fn new(texture_budget: u64) -> Self {
        TileView {
            gpu: GpuTiles::new(texture_budget),
            generation: 0,
            current: None,
            sharp: false,
        }
    }

    /// The generation being drawn. It goes up whenever what the tiles are
    /// drawn from changes. Not the photo's own generation (B7).
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// See [`TileView`]'s `sharp`.
    pub fn sharp(&self) -> bool {
        self.sharp
    }

    /// The texture to paint for `id`.
    pub fn texture(&self, id: TileId) -> Option<&A::Handle> {
        self.gpu.best_for(self.generation, id)
    }

    /// No photo is open: frees every texture.
    pub fn clear(&mut self) {
        self.gpu.forget_older_than(u64::MAX);
        self.current = None;
        self.sharp = false;
    }

    /// One frame: see the module's description.
    pub fn frame(
        &mut self,
        input: &FrameInput<'_>,
        source: &impl TileSource,
        alloc: &mut A,
    ) -> FrameOutcome {
        let same = self
            .current
            .as_ref()
            .is_some_and(|c| c.key == input.key && Arc::ptr_eq(&c.doc, input.doc));
        if !same {
            self.generation += 1;
            self.current = Some(Current {
                key: input.key,
                doc: Arc::clone(input.doc),
            });
        }
        let generation = self.generation;
        if input.new_layout {
            self.gpu.forget_older_than(generation);
        }

        // Take what has finished; ask for what is missing.
        for (made_for, tile) in source.take_tiles(input.uploads) {
            if made_for == generation {
                let id = tile.id;
                self.gpu.insert(generation, tile, alloc, input.key.linear);
                self.gpu.retire_older_than(generation, id);
            }
        }
        let ids = (input.visible)(input.level);
        let missing: Vec<TileId> = ids
            .iter()
            .copied()
            .filter(|id| !self.gpu.contains(generation, *id))
            .collect();
        self.sharp = missing.is_empty();
        let doc = self
            .current
            .as_ref()
            .map_or_else(|| Arc::clone(input.doc), |c| Arc::clone(&c.doc));
        source.want_tiles(
            &TileRequest {
                generation,
                renderer: input.renderer.clone(),
                doc,
                display: input.display.clone(),
            },
            &missing,
        );

        // Under tiles not yet here: the nearest coarser tile already
        // uploaded. Then the tiles themselves, or their previous version.
        let mut draw = Vec::new();
        let mut underneath = HashSet::new();
        for id in &ids {
            if self.gpu.best_for(generation, *id).is_some() {
                continue;
            }
            for coarse in coarser(*id, input.levels) {
                if underneath.contains(&coarse) {
                    break;
                }
                if self.gpu.best_for(generation, coarse).is_some() {
                    draw.push(coarse);
                    underneath.insert(coarse);
                    break;
                }
            }
        }
        for id in &ids {
            if self.gpu.best_for(generation, *id).is_some() {
                draw.push(*id);
            }
        }
        FrameOutcome { draw }
    }
}
