//! A pixel buffer at native depth, counted by the memory ledger.

use crate::{EngineError, Reservation};
use pe_color::Ch;
use pe_io::{Channels, SampleDepth, Samples};

/// Samples per pixel of a channel layout.
pub fn channel_count(channels: Channels) -> u8 {
    match channels {
        Channels::Gray => 1,
        Channels::Rgb => 3,
    }
}

/// The colour crate's name for a channel layout.
pub fn ch_of(channels: Channels) -> Ch {
    match channels {
        Channels::Gray => Ch::Gray,
        Channels::Rgb => Ch::Rgb,
    }
}

pub(crate) fn depth_bytes(depth: SampleDepth) -> u64 {
    match depth {
        SampleDepth::U8 => 1,
        SampleDepth::U16 => 2,
    }
}

/// Bytes of a buffer of this shape; `None` if that does not fit in 64 bits.
pub(crate) fn raster_bytes(
    width: u32,
    height: u32,
    channels: u8,
    depth: SampleDepth,
) -> Option<u64> {
    u64::from(width)
        .checked_mul(u64::from(height))?
        .checked_mul(u64::from(channels))?
        .checked_mul(depth_bytes(depth))
}

/// A pixel buffer at native depth, interleaved, rows top to bottom.
///
/// It owns the [`Reservation`] for its bytes, so the ledger falls when it is
/// dropped and not before. It cannot be cloned: a second copy of the pixels
/// would be a buffer the ledger had not granted. Share it with `Arc`.
#[derive(Debug)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    /// Samples per pixel: 1 for grey, 3 for RGB.
    pub channels: u8,
    pub samples: Samples,
    _reservation: Reservation,
}

impl Raster {
    /// A zeroed buffer. Its size is worked out with checked arithmetic and
    /// taken from `grant` before anything is allocated; `TooLarge` if the
    /// grant is too small or the system refuses the memory.
    pub fn alloc(
        width: u32,
        height: u32,
        channels: u8,
        depth: SampleDepth,
        grant: &mut Reservation,
    ) -> Result<Self, EngineError> {
        let bytes = raster_bytes(width, height, channels, depth)
            .ok_or_else(EngineError::beyond_counting)?;
        let count = usize::try_from(bytes / depth_bytes(depth))
            .map_err(|_| EngineError::too_large(bytes))?;
        let reservation = grant
            .take(bytes)
            .ok_or_else(|| EngineError::too_large(bytes))?;

        fn zeros<T: Clone + Default>(count: usize, bytes: u64) -> Result<Vec<T>, EngineError> {
            let mut v = Vec::new();
            v.try_reserve_exact(count)
                .map_err(|_| EngineError::too_large(bytes))?;
            v.resize(count, T::default());
            Ok(v)
        }
        // On an early return here `reservation` is dropped: the bytes go back.
        let samples = match depth {
            SampleDepth::U8 => Samples::U8(zeros(count, bytes)?),
            SampleDepth::U16 => Samples::U16(zeros(count, bytes)?),
        };
        Ok(Raster {
            width,
            height,
            channels,
            samples,
            _reservation: reservation,
        })
    }

    pub fn depth(&self) -> SampleDepth {
        match self.samples {
            Samples::U8(_) => SampleDepth::U8,
            Samples::U16(_) => SampleDepth::U16,
        }
    }
}
