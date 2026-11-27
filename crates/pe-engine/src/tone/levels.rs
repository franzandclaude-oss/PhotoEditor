//! Levels on perceptual values.

use super::LevelsChannel;
use super::power::power;

/// One Levels channel on a perceptual value: clamp((v − in_black) /
/// max(in_white − in_black, 1/255), 0, 1) raised to 1/gamma, then mapped
/// onto out_black..out_white (either order). NaN in gives NaN out.
pub fn levels(ch: &LevelsChannel, v: f32) -> f32 {
    levels_f64(ch, f64::from(v)) as f32
}

/// [`levels`] in f64, for the exact per-pixel path. NaN in gives NaN out;
/// nothing panics. A gamma of exactly 1 skips the power (an exact identity).
/// The power is the stage's own (`power`), within 12 f64 steps of `powf`.
pub fn levels_f64(ch: &LevelsChannel, v: f64) -> f64 {
    let (in_black, in_white) = (f64::from(ch.in_black), f64::from(ch.in_white));
    let span = (in_white - in_black).max(1.0 / 255.0);
    let u = ((v - in_black) / span).clamp(0.0, 1.0);
    let t = if ch.gamma == 1.0 {
        u
    } else {
        power(u, 1.0 / f64::from(ch.gamma))
    };
    let (out_black, out_white) = (f64::from(ch.out_black), f64::from(ch.out_white));
    out_black + t * (out_white - out_black)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(
        in_black: f32,
        in_white: f32,
        gamma: f32,
        out_black: f32,
        out_white: f32,
    ) -> LevelsChannel {
        LevelsChannel {
            in_black,
            in_white,
            gamma,
            out_black,
            out_white,
        }
    }

    #[test]
    fn identity_levels_is_identity_within_0_to_1() {
        let c = LevelsChannel::default();
        for i in 0..=1000 {
            let v = i as f32 / 1000.0;
            assert_eq!(levels(&c, v), v);
            assert_eq!(levels_f64(&c, f64::from(v)), f64::from(v));
        }
        assert_eq!(levels(&c, -0.5), 0.0);
        assert_eq!(levels(&c, 1.5), 1.0);
    }

    #[test]
    fn levels_known_values() {
        let c = ch(0.2, 0.8, 1.0, 0.0, 1.0);
        assert!((levels(&c, 0.5) - 0.5).abs() < 1e-6);
        assert_eq!(levels(&c, 0.2), 0.0);
        assert!((levels(&c, 0.8) - 1.0).abs() < 1e-6);
        let g = ch(0.2, 0.8, 2.0, 0.0, 1.0);
        assert!((levels(&g, 0.5) - 0.5f32.powf(0.5)).abs() < 1e-6);
        let o = ch(0.0, 1.0, 1.0, 0.2, 0.6);
        assert!((levels(&o, 0.5) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn levels_edges() {
        for gamma in [0.10, 9.99] {
            let c = ch(0.0, 1.0, gamma, 0.0, 1.0);
            for i in 0..=100 {
                let r = levels(&c, i as f32 / 100.0);
                assert!((0.0..=1.0).contains(&r), "gamma {gamma}: {r}");
            }
            assert_eq!(levels(&c, 0.0), 0.0);
            assert_eq!(levels(&c, 1.0), 1.0);
        }
        // in_black == in_white: no division by zero; a hard threshold.
        let t = ch(0.5, 0.5, 1.0, 0.0, 1.0);
        for v in [0.0, 0.49, 0.5, 0.51, 1.0] {
            assert!(levels(&t, v).is_finite());
        }
        assert_eq!(levels(&t, 0.4), 0.0);
        assert_eq!(levels(&t, 0.6), 1.0);
        // Output black above output white inverts.
        let inv = ch(0.0, 1.0, 1.0, 1.0, 0.0);
        assert_eq!(levels(&inv, 0.0), 1.0);
        assert_eq!(levels(&inv, 1.0), 0.0);
        assert!((levels(&inv, 0.25) - 0.75).abs() < 1e-6);
        // Outside the input range clips.
        let c = ch(0.2, 0.8, 1.0, 0.1, 0.9);
        assert_eq!(levels(&c, 0.0), 0.1);
        assert_eq!(levels(&c, 1.0), 0.9);
    }

    #[test]
    fn nan_in_gives_nan_out() {
        let c = ch(0.1, 0.9, 2.0, 0.0, 1.0);
        assert!(levels_f64(&c, f64::NAN).is_nan());
        assert!(levels(&c, f32::NAN).is_nan());
        assert!(levels_f64(&LevelsChannel::default(), f64::NAN).is_nan());
    }

    #[test]
    fn gamma_one_is_an_exact_identity_inside_the_input_range() {
        let c = ch(0.25, 0.75, 1.0, 0.0, 1.0);
        for i in 0..=1000 {
            let t = f64::from(i) / 1000.0;
            let v = 0.25 + t * 0.5;
            let want = (v - 0.25) / 0.5;
            assert_eq!(levels_f64(&c, v), want.clamp(0.0, 1.0));
        }
    }

    #[test]
    fn levels_f32_matches_f64() {
        let mut worst = 0.0f64;
        for gamma in [0.1f32, 0.5, 1.0, 2.0, 9.99] {
            let c = ch(0.1, 0.9, gamma, 0.05, 0.95);
            for i in 0..=10_000 {
                let v = i as f32 / 10_000.0;
                let d = (f64::from(levels(&c, v)) - levels_f64(&c, f64::from(v))).abs();
                worst = worst.max(d);
            }
        }
        assert!(worst < 1e-6, "worst {worst}");
    }

    /// The gamma's power is the stage's own (`power`), not the system's:
    /// bit for bit what the formula gives with it.
    #[test]
    fn the_gamma_takes_the_stages_own_power() {
        for gamma in [0.10_f32, 0.5, 0.9, 1.3, 2.2, 9.99] {
            let c = ch(0.05, 0.92, gamma, 0.02, 0.97);
            for i in 0..=10_000 {
                let v = f64::from(i) / 10_000.0;
                let u = ((v - f64::from(c.in_black))
                    / (f64::from(c.in_white) - f64::from(c.in_black)))
                .clamp(0.0, 1.0);
                let t = crate::tone::power::power(u, 1.0 / f64::from(gamma));
                let want =
                    f64::from(c.out_black) + t * (f64::from(c.out_white) - f64::from(c.out_black));
                assert_eq!(
                    levels_f64(&c, v).to_bits(),
                    want.to_bits(),
                    "gamma {gamma} at {v}"
                );
            }
        }
    }
}
