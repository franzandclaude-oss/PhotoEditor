//! Per-value linearisation of a scan's encoding, so that the pyramid's
//! levels average in linear light.

use pe_color::{Ch, IccProfile, ToWorking};
use std::sync::atomic::{AtomicU64, Ordering};

/// Entries of the inverse table.
const INVERSE: usize = 4096;

/// Largest difference, as a share of full scale, at which two channels'
/// curves count as the same, so that one table serves them all.
const SAME_CURVE: f32 = 1.0e-4;

/// Encoded value → linear light and back, for averaging.
///
/// Either the identity (the encoding is already linear: integers are
/// averaged directly and no table is touched) or tables made from the
/// profile's channel curves: one set shared by every channel when the
/// curves are the same (greyscale, and most RGB profiles), or one set per
/// channel when they differ (an RGB matrix profile may give red, green and
/// blue different tone curves, R5-M1).
#[derive(Debug)]
pub struct Linearizer {
    tables: Option<Tables>,
    /// Samples that went through the tables. A statistic, for tests.
    lookups: AtomicU64,
}

#[derive(Debug)]
pub(crate) struct Tables {
    /// One curve shared by every channel, or one per channel.
    curves: Vec<Curve>,
}

#[derive(Debug)]
pub(crate) struct Curve {
    /// Linear light of each 8-bit value.
    forward8: Vec<f32>,
    /// Linear light of each 16-bit value.
    forward16: Vec<f32>,
    /// Encoded value, 0..=1, at `INVERSE` points. Entry `i` is for the
    /// linear value `(i / (INVERSE - 1))² × top`: spaced by square root, so
    /// the dark end, where gamma encodings are steep, gets most of the table.
    inverse: Vec<f32>,
    /// Linear light of the highest encoded value.
    top: f32,
}

impl Linearizer {
    /// For data that is already linear.
    pub fn identity() -> Self {
        Linearizer {
            tables: None,
            lookups: AtomicU64::new(0),
        }
    }

    /// From the channel curves of `profile`. A linear profile (every curve is
    /// the identity to within one 16-bit step) gives the `identity()` form, so
    /// raw files take the fast path without the caller choosing it. So does
    /// a profile no ramp can be made from: this only decides how views below
    /// 100% are averaged.
    pub fn from_profile(profile: &IccProfile) -> Self {
        Linearizer {
            tables: Tables::from_profile(profile),
            lookups: AtomicU64::new(0),
        }
    }

    /// Whether integers are averaged directly, with no table.
    pub fn is_identity(&self) -> bool {
        self.tables.is_none()
    }

    /// How many samples have gone through the tables so far.
    pub fn table_lookups(&self) -> u64 {
        self.lookups.load(Ordering::Relaxed)
    }

    pub(crate) fn tables(&self) -> Option<&Tables> {
        self.tables.as_ref()
    }

    pub(crate) fn count_lookups(&self, samples: u64) {
        self.lookups.fetch_add(samples, Ordering::Relaxed);
    }
}

impl Tables {
    /// Each channel's curve is measured by a ramp of that channel alone, the
    /// others at zero, and read as how far along that channel's own full
    /// value the working-space result lies. For a matrix profile this is
    /// exactly the channel's tone curve, so averages are in linear light.
    /// For a LUT-based profile it is an approximation (views below 100%
    /// only), forced to rise.
    fn from_profile(profile: &IccProfile) -> Option<Self> {
        let ch = if profile.is_gray() { Ch::Gray } else { Ch::Rgb };
        let to_working = ToWorking::new(profile, ch).ok()?;
        let n = match ch {
            Ch::Gray => 1,
            Ch::Rgb => 3,
        };
        let mut curves = Vec::with_capacity(n);
        for c in 0..n {
            curves.push(Curve::measure(&to_working, n, c)?);
        }
        let is_linear = curves.iter().all(|curve| {
            curve
                .forward16
                .iter()
                .enumerate()
                .all(|(v, &y)| (y / curve.top * 65535.0 - v as f32).abs() <= 1.0)
        });
        if is_linear {
            return None;
        }
        let same = curves[1..].iter().all(|other| {
            other
                .forward16
                .iter()
                .zip(&curves[0].forward16)
                .all(|(&a, &b)| (a / other.top - b / curves[0].top).abs() <= SAME_CURVE)
        });
        if same {
            curves.truncate(1);
        }
        Some(Tables { curves })
    }

    /// The curve for channel `c`.
    #[inline]
    pub(crate) fn curve(&self, c: usize) -> &Curve {
        &self.curves[if self.curves.len() == 1 { 0 } else { c }]
    }
}

impl Curve {
    /// The curve of channel `c` of `n`, from a ramp of that channel alone.
    fn measure(to_working: &ToWorking, n: usize, c: usize) -> Option<Self> {
        let ramp16: Vec<u16> = (0..=u16::MAX)
            .flat_map(|v| (0..n).map(move |k| if k == c { v } else { 0 }))
            .collect();
        let mut out16 = vec![0.0f32; ramp16.len()];
        to_working.apply_u16(&ramp16, &mut out16);
        let ramp8: Vec<u8> = (0..=u8::MAX)
            .flat_map(|v| (0..n).map(move |k| if k == c { v } else { 0 }))
            .collect();
        let mut out8 = vec![0.0f32; ramp8.len()];
        to_working.apply_u8(&ramp8, &mut out8);

        // How far along the channel's full value each result lies: its
        // projection onto the result for the highest 16-bit value.
        let full: Vec<f32> = out16[65535 * n..].to_vec();
        let full_sq: f32 = full.iter().map(|f| f * f).sum();
        if full_sq <= 0.0 || !full_sq.is_finite() {
            return None;
        }
        let along = |out: &[f32]| -> Vec<f32> {
            out.chunks_exact(n)
                .map(|px| px.iter().zip(&full).map(|(p, f)| p * f).sum::<f32>() / full_sq)
                .collect()
        };
        let mut forward16 = along(&out16);
        let mut forward8 = along(&out8);

        // Force both tables to rise (never fall), from 0.
        for table in [&mut forward8, &mut forward16] {
            let mut highest = 0.0f32;
            for y in table.iter_mut() {
                if y.is_nan() {
                    *y = highest;
                }
                highest = highest.max(*y);
                *y = highest;
            }
        }
        let top = forward16[65535].max(forward8[255]);
        if top <= 0.0 || !top.is_finite() {
            return None;
        }

        // Invert the 16-bit table by walking it once.
        let mut inverse = Vec::with_capacity(INVERSE);
        let mut j = 0usize;
        for i in 0..INVERSE {
            let t = i as f32 / (INVERSE - 1) as f32;
            let target = t * t * top;
            while j < 65534 && forward16[j + 1] < target {
                j += 1;
            }
            let (low, high) = (forward16[j], forward16[j + 1]);
            let part = if high > low {
                ((target - low) / (high - low)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            inverse.push((j as f32 + part) / 65535.0);
        }
        Some(Curve {
            forward8,
            forward16,
            inverse,
            top,
        })
    }
    pub(crate) fn forward8(&self) -> &[f32] {
        &self.forward8
    }

    pub(crate) fn forward16(&self) -> &[f32] {
        &self.forward16
    }

    /// The encoded value, 0..=1, of a linear one: a table lookup with linear
    /// interpolation, not a search.
    #[inline]
    pub(crate) fn encode(&self, linear: f32) -> f32 {
        let t = (linear / self.top).clamp(0.0, 1.0).sqrt() * (INVERSE - 1) as f32;
        let i = (t as usize).min(INVERSE - 2);
        let part = t - i as f32;
        let (low, high) = (self.inverse[i], self.inverse[i + 1]);
        low + (high - low) * part
    }
}
