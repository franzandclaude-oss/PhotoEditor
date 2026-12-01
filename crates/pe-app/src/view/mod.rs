//! The viewer: where the picture goes on screen. `transform` is pure maths
//! with no window types, so it is tested without a screen.

pub mod transform;

pub mod gpu_tiles;
pub mod pacing;
pub mod viewer;
pub mod whole_scan;
