//! A curve: the points the user placed, in the perceptual encoding (both
//! axes 0..=1). Its maths (a natural cubic spline) comes in Task 5.

use crate::bounded::bounded;
use serde::{Deserialize, Deserializer, Serialize};

/// The most points a curve may have (call C12, agreed by Ste on 14
/// November): a little above Photoshop's 14, so nothing made there is
/// refused here, and a damaged file can't hold millions. Enforced while the
/// points are read.
pub const MAX_CURVE_POINTS: usize = 16;

/// One curve: its points as `[input, output]`, perceptual, sorted by input.
/// The rules a stored curve keeps are [`crate::Tone::validate`]'s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curve {
    #[serde(deserialize_with = "up_to_max_points")]
    pub points: Vec<[f32; 2]>,
}

fn up_to_max_points<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<[f32; 2]>, D::Error> {
    bounded(deserializer, MAX_CURVE_POINTS)
}

impl Curve {
    /// The straight line from (0, 0) to (1, 1): changes nothing.
    pub fn identity() -> Self {
        Curve {
            points: vec![[0.0, 0.0], [1.0, 1.0]],
        }
    }

    /// Whether this curve is the straight line from (0, 0) to (1, 1) with
    /// no other points.
    pub fn is_identity(&self) -> bool {
        self.points == [[0.0, 0.0], [1.0, 1.0]]
    }
}

impl Curve {
    /// Natural cubic spline through the points (second derivative 0 at both
    /// ends), the result clamped to 0..=1. Below the first point's x it gives
    /// the first point's y; above the last, the last's.
    ///
    /// This rebuilds the spline on every call, so it is for tests, the UI
    /// and one-off use. Per-pixel code must call [`Curve::spline`] once and
    /// reuse the [`Spline`]. Solved in f64 and rounded once, so it agrees with
    /// [`Spline::eval`]. NaN in gives NaN out.
    pub fn eval(&self, x: f32) -> f32 {
        self.spline().eval(f64::from(x)) as f32
    }

    /// The spline solved once, in f64, for the tone stage (S2-B1): at most 15
    /// segments of four coefficients. [`Spline::eval`] finds the segment by
    /// binary search and evaluates its cubic; it gives the same values as
    /// [`Curve::eval`]. A point is skipped if its x or y is not finite, or its x
    /// does not exceed the previous kept x. A curve with no points is the
    /// identity and one with a single point is flat.
    pub fn spline(&self) -> Spline {
        let mut xs: Vec<f64> = Vec::with_capacity(self.points.len());
        let mut ys: Vec<f64> = Vec::with_capacity(self.points.len());
        for p in &self.points {
            let (x, y) = (f64::from(p[0]), f64::from(p[1]));
            if x.is_finite() && y.is_finite() && xs.last().is_none_or(|&last| x > last) {
                xs.push(x);
                ys.push(y);
            }
        }
        if xs.is_empty() {
            xs = vec![0.0, 1.0];
            ys = vec![0.0, 1.0];
        }
        let n = xs.len();
        if n == 1 {
            return Spline {
                xs,
                coefs: vec![[ys[0], 0.0, 0.0, 0.0]],
                ends: [ys[0], ys[0]],
            };
        }
        let h: Vec<f64> = (0..n - 1).map(|i| xs[i + 1] - xs[i]).collect();
        let slope: Vec<f64> = (0..n - 1).map(|i| (ys[i + 1] - ys[i]) / h[i]).collect();
        // c[i] is half the second derivative at point i; natural ends are 0.
        // The interior equations are tridiagonal (Thomas algorithm).
        let mut c = vec![0.0f64; n];
        if n > 2 {
            let m = n - 2;
            let mut diag = vec![0.0f64; m];
            let mut rhs = vec![0.0f64; m];
            for k in 0..m {
                diag[k] = 2.0 * (h[k] + h[k + 1]);
                rhs[k] = 3.0 * (slope[k + 1] - slope[k]);
            }
            for k in 1..m {
                let w = h[k] / diag[k - 1];
                diag[k] -= w * h[k];
                rhs[k] -= w * rhs[k - 1];
            }
            c[m] = rhs[m - 1] / diag[m - 1];
            for k in (0..m - 1).rev() {
                c[k + 1] = (rhs[k] - h[k + 1] * c[k + 2]) / diag[k];
            }
        }
        let coefs = (0..n - 1)
            .map(|i| {
                let b = slope[i] - h[i] * (2.0 * c[i] + c[i + 1]) / 3.0;
                let d = (c[i + 1] - c[i]) / (3.0 * h[i]);
                [ys[i], b, c[i], d]
            })
            .collect();
        Spline {
            ends: [ys[0].clamp(0.0, 1.0), ys[n - 1].clamp(0.0, 1.0)],
            xs,
            coefs,
        }
    }
}

/// A curve's natural cubic spline, solved once in f64. Holds the segment
/// start points and four coefficients per segment only (under 1 KB).
#[derive(Clone, Debug, PartialEq)]
pub struct Spline {
    /// The x of every point, rising.
    xs: Vec<f64>,
    /// Per segment `[a, b, c, d]`: y = a + b·t + c·t² + d·t³, t = x − xs[i].
    coefs: Vec<[f64; 4]>,
    /// The (clamped) y at the first and last points.
    ends: [f64; 2],
}

impl Spline {
    /// The curve's output at `x`, clamped to 0..=1; flat beyond the end points.
    /// NaN in gives NaN out; nothing panics.
    pub fn eval(&self, x: f64) -> f64 {
        if x.is_nan() {
            return f64::NAN;
        }
        if x <= self.xs[0] {
            return self.ends[0];
        }
        if x >= self.xs[self.xs.len() - 1] {
            return self.ends[1];
        }
        self.eval_raw(x).clamp(0.0, 1.0)
    }

    /// The cubic of the segment holding `x`, before clamping (inside the end
    /// points only; outside, the nearest end segment continues).
    fn eval_raw(&self, x: f64) -> f64 {
        let last = self.coefs.len() - 1;
        let i = self
            .xs
            .partition_point(|&p| p <= x)
            .saturating_sub(1)
            .min(last);
        let [a, b, c, d] = self.coefs[i];
        let t = x - self.xs[i];
        a + t * (b + t * (c + t * d))
    }
}

impl Spline {
    /// The bytes the spline holds outside itself: its points and
    /// coefficients (for the tone stage's `memory_bytes`).
    pub(crate) fn heap_bytes(&self) -> usize {
        self.xs.capacity() * size_of::<f64>() + self.coefs.capacity() * size_of::<[f64; 4]>()
    }
}

impl Default for Curve {
    fn default() -> Self {
        Curve::identity()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(points: &[[f32; 2]]) -> Curve {
        Curve {
            points: points.to_vec(),
        }
    }

    fn s_curve() -> Curve {
        curve(&[[0.0, 0.0], [0.25, 0.15], [0.75, 0.85], [1.0, 1.0]])
    }

    fn steep() -> Curve {
        curve(&[[0.0, 0.0], [0.2, 0.0], [0.25, 0.5], [1.0, 1.0]])
    }

    fn sixteen() -> Curve {
        let points = (0..16)
            .map(|i| {
                let x = i as f32 / 15.0;
                [x, (x + 0.08 * (i as f32 * 1.7).sin()).clamp(0.0, 1.0)]
            })
            .collect();
        Curve { points }
    }

    fn all() -> Vec<Curve> {
        vec![
            Curve::identity(),
            s_curve(),
            steep(),
            sixteen(),
            curve(&[[0.1, 0.3], [0.9, 0.6]]),
            curve(&[[0.0, 1.0], [1.0, 0.0]]),
            curve(&[[0.3, 0.3]]),
            one_step_apart(),
            tight_sixteen(),
        ]
    }

    /// Points exactly 1/255 apart (the closest a valid curve may be).
    fn one_step_apart() -> Curve {
        curve(&[
            [0.0, 0.0],
            [100.0 / 255.0, 0.2],
            [101.0 / 255.0, 0.8],
            [102.0 / 255.0, 0.3],
            [1.0, 1.0],
        ])
    }

    /// Sixteen points within a few steps of each other, zig-zagging.
    fn tight_sixteen() -> Curve {
        let points = (0..16)
            .map(|i| {
                let x = (100 + 2 * i) as f32 / 255.0;
                [x, if i % 2 == 0 { 0.3 } else { 0.6 } + 0.01 * i as f32]
            })
            .collect();
        Curve { points }
    }

    #[test]
    fn identity_curve_is_identity() {
        let c = Curve::identity();
        for i in 0..=1000 {
            let x = i as f32 / 1000.0;
            assert!((c.eval(x) - x).abs() < 1e-6, "{x}");
        }
    }

    #[test]
    fn the_spline_passes_through_every_point() {
        for c in all() {
            let s = c.spline();
            for p in &c.points {
                assert!((c.eval(p[0]) - p[1]).abs() < 1e-6, "{p:?}");
                assert!(
                    (s.eval(f64::from(p[0])) - f64::from(p[1])).abs() < 1e-12,
                    "{p:?}"
                );
            }
        }
        // Also a curve whose spline leaves 0..1 between points.
        let c = sixteen();
        for p in &c.points {
            assert!((c.eval(p[0]) - p[1]).abs() < 1e-6);
        }
    }

    #[test]
    fn flat_beyond_the_end_points() {
        let c = curve(&[[0.2, 0.3], [0.5, 0.9], [0.8, 0.6]]);
        let s = c.spline();
        for x in [0.0, 0.1, 0.2] {
            assert!((c.eval(x) - 0.3).abs() < 1e-6);
            assert!((s.eval(f64::from(x)) - 0.3).abs() < 1e-6);
        }
        for x in [0.8, 0.9, 1.0, 5.0, -3.0] {
            let want = if x < 0.5 { 0.3 } else { 0.6 };
            assert!((c.eval(x) - want).abs() < 1e-6, "{x}");
        }
    }

    #[test]
    fn s_curve_is_symmetric_and_monotone() {
        let c = s_curve();
        let mut last = -1.0f32;
        for i in 0..=1000 {
            let x = i as f32 / 1000.0;
            let y = c.eval(x);
            assert!(y >= last, "not monotone at {x}: {y} < {last}");
            last = y;
            let mirror = 1.0 - c.eval(1.0 - x);
            assert!((y - mirror).abs() < 1e-6, "not symmetric at {x}");
        }
        assert!(c.eval(0.1) < 0.1 && c.eval(0.9) > 0.9);
    }

    #[test]
    fn close_steep_points_overshoot_then_clamp() {
        let c = steep();
        let s = c.spline();
        let (mut lo, mut hi) = (f64::MAX, f64::MIN);
        for i in 0..=10_000 {
            let x = f64::from(i) / 10_000.0;
            let raw = s.eval_raw(x);
            lo = lo.min(raw);
            hi = hi.max(raw);
            let y = c.eval(x as f32);
            assert!((0.0..=1.0).contains(&y), "{x}: {y}");
        }
        assert!(lo < 0.0 || hi > 1.0, "no overshoot: {lo}..{hi}");
    }

    #[test]
    fn sixteen_points_evaluate() {
        let c = sixteen();
        assert_eq!(c.points.len(), MAX_CURVE_POINTS);
        let s = c.spline();
        assert!(s.coefs.len() <= 15);
        assert!(size_of::<Spline>() + s.xs.len() * 8 + s.coefs.len() * 32 < 1024);
        for i in 0..=1000 {
            let y = c.eval(i as f32 / 1000.0);
            assert!(y.is_finite() && (0.0..=1.0).contains(&y));
        }
    }

    /// An independent reference: the natural spline's second derivatives by
    /// dense Gaussian elimination, evaluated in the textbook form.
    fn reference(points: &[[f32; 2]], x: f64) -> f64 {
        let n = points.len();
        let px: Vec<f64> = points.iter().map(|p| f64::from(p[0])).collect();
        let py: Vec<f64> = points.iter().map(|p| f64::from(p[1])).collect();
        if n == 1 || x <= px[0] {
            return py[0].clamp(0.0, 1.0);
        }
        if x >= px[n - 1] {
            return py[n - 1].clamp(0.0, 1.0);
        }
        let mut m = vec![vec![0.0f64; n + 1]; n];
        m[0][0] = 1.0;
        m[n - 1][n - 1] = 1.0;
        for i in 1..n - 1 {
            let (h0, h1) = (px[i] - px[i - 1], px[i + 1] - px[i]);
            m[i][i - 1] = h0;
            m[i][i] = 2.0 * (h0 + h1);
            m[i][i + 1] = h1;
            m[i][n] = 6.0 * ((py[i + 1] - py[i]) / h1 - (py[i] - py[i - 1]) / h0);
        }
        for col in 0..n {
            let piv = (col..n)
                .max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))
                .unwrap();
            m.swap(col, piv);
            let pivot_row = m[col].clone();
            for (r, row) in m.iter_mut().enumerate() {
                if r != col {
                    let f = row[col] / pivot_row[col];
                    for (cell, p) in row.iter_mut().zip(&pivot_row) {
                        *cell -= f * p;
                    }
                }
            }
        }
        let z: Vec<f64> = (0..n).map(|i| m[i][n] / m[i][i]).collect();
        let i = (0..n - 1).rev().find(|&i| px[i] <= x).unwrap();
        let h = px[i + 1] - px[i];
        let (a, b) = (px[i + 1] - x, x - px[i]);
        let y = z[i] * a.powi(3) / (6.0 * h)
            + z[i + 1] * b.powi(3) / (6.0 * h)
            + (py[i] / h - z[i] * h / 6.0) * a
            + (py[i + 1] / h - z[i + 1] * h / 6.0) * b;
        y.clamp(0.0, 1.0)
    }

    #[test]
    fn the_solved_spline_matches_eval() {
        let mut worst_spline = 0.0f64;
        let mut worst_ref = 0.0f64;
        for c in all() {
            let s = c.spline();
            for i in 0..10_000 {
                let x = i as f32 / 9_999.0;
                let e = f64::from(c.eval(x));
                worst_spline = worst_spline.max((e - s.eval(f64::from(x))).abs());
                worst_ref = worst_ref.max((e - reference(&c.points, f64::from(x))).abs());
            }
        }
        eprintln!("worst spline vs eval {worst_spline:e}, eval vs reference {worst_ref:e}");
        assert!(worst_spline < 1e-6, "{worst_spline}");
        assert!(worst_ref < 1e-6, "{worst_ref}");
    }

    #[test]
    fn spline_eval_matches_the_dense_reference_in_f64() {
        let mut worst = 0.0f64;
        for c in all() {
            let s = c.spline();
            for i in 0..10_000 {
                let x = f64::from(i) / 9_999.0 * 1.2 - 0.1;
                worst = worst.max((s.eval(x) - reference(&c.points, x)).abs());
            }
        }
        eprintln!("worst Spline::eval vs dense reference {worst:e}");
        assert!(worst < 1e-9, "{worst}");
    }

    #[test]
    fn spline_eval_at_interior_knots_hits_the_points() {
        for c in all() {
            let s = c.spline();
            for p in &c.points {
                let (x, y) = (f64::from(p[0]), f64::from(p[1]));
                assert!((s.eval(x) - y).abs() < 1e-12, "{p:?}");
            }
        }
    }

    #[test]
    fn nan_in_gives_nan_out() {
        for c in all() {
            assert!(c.spline().eval(f64::NAN).is_nan());
            assert!(c.eval(f32::NAN).is_nan());
        }
    }
}
