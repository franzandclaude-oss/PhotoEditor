//! The conversion as tables: one f64 entry per 16-bit scanner step per
//! channel, made from the reference, then the working-space matrix, and one
//! rounding to f32 at the very end. That is the only place anything is
//! rounded.

use std::sync::{Arc, OnceLock};

use pe_color::{IccProfile, ToWorking};

use super::Conversion;
use super::reference::Channel;
use crate::V_FLOOR;

/// Steps of a 16-bit scanner value.
const STEPS: usize = 65536;

type Table = Box<[f64; STEPS]>;

/// A zeroed table on the heap, never built on the stack.
fn zeroed() -> Table {
    match vec![0.0_f64; STEPS].into_boxed_slice().try_into() {
        Ok(table) => table,
        // The slice is exactly STEPS long.
        Err(_) => unreachable!("a table is STEPS long"),
    }
}

/// `log10(max(v_k, V_FLOOR))` for every step `k`, where `v_k` is the f32 the
/// cache holds for step `k` (`k as f32 / 65535.0`), taken in f64. Made once,
/// and kept for the life of the process: 512 KiB that is not part of any
/// plan's 1.5 MiB (3 tables) figure.
fn log_v() -> &'static [f64; STEPS] {
    static LOG_V: OnceLock<Table> = OnceLock::new();
    LOG_V.get_or_init(|| {
        let mut table = zeroed();
        for (k, entry) in table.iter_mut().enumerate() {
            let v = f64::from(k as f32 / 65535.0);
            *entry = v.max(V_FLOOR).log10();
        }
        table
    })
}

/// The matrix from linear Adobe RGB to the working space, made once (building
/// a Little CMS transform is not cheap). `None` only if the built-in profile
/// were not a linear matrix profile, which would be a bug.
pub(crate) fn adobe_to_working() -> Option<[[f64; 3]; 3]> {
    static MATRIX: OnceLock<Option<[[f64; 3]; 3]>> = OnceLock::new();
    *MATRIX.get_or_init(|| ToWorking::matrix_of(&IccProfile::linear_adobe_rgb()))
}

/// A scanner value, its working through the formula, and what it came to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConversionTrace {
    /// The scanner values given (channels past the plan's are 0).
    pub scanner: [f32; 3],
    /// Density above the base, per channel.
    pub density: [f64; 3],
    /// Position between the black (0) and white (1) point, per channel.
    pub t: [f64; 3],
    /// After contrast and the clamp, per channel.
    pub u: [f64; 3],
    /// The positive value per channel, in f64, before the matrix.
    pub l: [f64; 3],
    /// The working values, rounded once to f32 (the same as `apply` gives
    /// for a value on the grid).
    pub out: [f32; 3],
}

/// The conversion of 16-bit raw negative values to working values.
#[derive(Debug)]
pub struct ConversionPlan {
    /// One table per channel (one for grey).
    tables: Vec<Table>,
    channels_def: [Channel; 3],
    /// `None` for grey: one `L` is linear grey.
    matrix: Option<[[f64; 3]; 3]>,
    channels: u8,
}

impl ConversionPlan {
    /// `None` in exactly two cases: the conversion is off (`conv.on` is
    /// false), or `channels` is not 1 or 3. A grey plan (1) uses channel 0's
    /// settings and no matrix. Built on the calling thread, one table after
    /// another, holding no lock: about 200,000 powers.
    ///
    /// A colour plan needs the Adobe-to-working matrix, made once for the
    /// process. If that were ever missing (a bug: the profile is built in)
    /// debug builds panic, and release builds use the identity matrix, so
    /// the picture is wrong in colour but the plan still exists and is never
    /// mistaken for "off".
    pub fn new(conv: &Conversion, channels: u8) -> Option<Arc<Self>> {
        if !conv.on || !matches!(channels, 1 | 3) {
            return None;
        }
        let matrix = if channels == 3 {
            let m = adobe_to_working();
            debug_assert!(m.is_some(), "the linear Adobe RGB profile has no matrix");
            Some(m.unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]))
        } else {
            None
        };
        let channels_def = [
            Channel::new(conv, 0),
            Channel::new(conv, 1),
            Channel::new(conv, 2),
        ];
        let logs = log_v();
        let mut tables = Vec::with_capacity(usize::from(channels));
        for ch in &channels_def[..usize::from(channels)] {
            let mut table = zeroed();
            for (entry, &log_v) in table.iter_mut().zip(logs.iter()) {
                *entry = ch.work_density(ch.density(log_v)).l;
            }
            tables.push(table);
        }
        Some(Arc::new(ConversionPlan {
            tables,
            channels_def,
            matrix,
            channels,
        }))
    }

    /// Channels per pixel: 1 or 3.
    pub fn channels(&self) -> u8 {
        self.channels
    }

    /// Bytes the tables hold.
    pub fn memory_bytes(&self) -> usize {
        self.tables.len() * std::mem::size_of::<[f64; STEPS]>()
    }

    /// Channel `c`'s table: entry `k` is the reference at `k as f32 /
    /// 65535.0`. (A grey plan has only channel 0.)
    #[doc(hidden)]
    pub fn table(&self, c: usize) -> &[f64; STEPS] {
        &self.tables[c.min(self.tables.len() - 1)]
    }

    /// Scanner values from cached tiles (n pixels of `channels` values on the
    /// 16-bit grid) to working values (n pixels of `channels`): each
    /// channel's table entry, the matrix in f64 (row times column, summed
    /// left to right), rounded to f32 once.
    ///
    /// The slices should hold the same whole number of pixels (checked in
    /// debug builds); in a release build this stops at the shorter and
    /// leaves any partial pixel alone.
    pub fn apply(&self, scanner: &[f32], working: &mut [f32]) {
        let n = usize::from(self.channels);
        debug_assert_eq!(scanner.len() % n, 0, "part of a pixel in scanner");
        debug_assert_eq!(scanner.len(), working.len(), "lengths differ");
        let pixels = scanner.chunks_exact(n).zip(working.chunks_exact_mut(n));
        match &self.matrix {
            None => {
                for (src, dst) in pixels {
                    dst[0] = self.tables[0][index(src[0])] as f32;
                }
            }
            Some(m) => {
                for (src, dst) in pixels {
                    let l = [
                        self.tables[0][index(src[0])],
                        self.tables[1][index(src[1])],
                        self.tables[2][index(src[2])],
                    ];
                    for (out, row) in dst.iter_mut().zip(m) {
                        *out = (row[0] * l[0] + row[1] * l[1] + row[2] * l[2]) as f32;
                    }
                }
            }
        }
    }

    /// One pixel that may lie between steps (an averaged base sample):
    /// the reference in f64, then the same f64 matrix, rounded once. Reads
    /// the first `channels` values of `scanner` (missing ones count as 0).
    pub fn trace(&self, scanner: &[f32]) -> ConversionTrace {
        let n = usize::from(self.channels);
        let mut tr = ConversionTrace {
            scanner: [0.0; 3],
            density: [0.0; 3],
            t: [0.0; 3],
            u: [0.0; 3],
            l: [0.0; 3],
            out: [0.0; 3],
        };
        for c in 0..n {
            let v = scanner.get(c).copied().unwrap_or(0.0);
            let ch = &self.channels_def[c];
            let d = ch.density_of(f64::from(v));
            let w = ch.work_density(d);
            tr.scanner[c] = v;
            tr.density[c] = d;
            tr.t[c] = w.t;
            tr.u[c] = w.u;
            tr.l[c] = w.l;
        }
        match &self.matrix {
            None => tr.out[0] = tr.l[0] as f32,
            Some(m) => {
                for (out, row) in tr.out.iter_mut().zip(m) {
                    *out = (row[0] * tr.l[0] + row[1] * tr.l[1] + row[2] * tr.l[2]) as f32;
                }
            }
        }
        tr
    }
}

/// The step of a value on the 16-bit grid. Debug builds check the value is
/// exactly what the cache holds for that step.
fn index(x: f32) -> usize {
    let k = ((x * 65535.0).round() as usize).min(STEPS - 1);
    debug_assert_eq!(
        (k as f32 / 65535.0).to_bits(),
        x.to_bits(),
        "{x} is not on the 16-bit grid"
    );
    k
}
