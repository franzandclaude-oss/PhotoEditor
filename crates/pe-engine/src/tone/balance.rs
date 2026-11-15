//! Colour balance: temperature and tint as linear gains (call C7).

use super::Balance;

/// Linear gains for R, G, B (call C7): temperature t gives red 2^(t/200) and
/// blue 2^(−t/200); tint m gives green 2^(−m/200). The three are then divided
/// by the working-space luminance of (gain_r, gain_g, gain_b), so a neutral
/// grey keeps its brightness.
pub fn balance_gains(b: &Balance) -> [f32; 3] {
    let r = (f64::from(b.temperature) / 200.0).exp2();
    let blue = (-f64::from(b.temperature) / 200.0).exp2();
    let g = (-f64::from(b.tint) / 200.0).exp2();
    let y = ROMM_Y[0] * r + ROMM_Y[1] * g + ROMM_Y[2] * blue;
    [(r / y) as f32, (g / y) as f32, (blue / y) as f32]
}

/// The Y row of the ROMM (linear ProPhoto) matrix: the luminance weights of
/// red, green and blue in the working space.
const ROMM_Y: [f64; 3] = [0.2880, 0.7119, 0.0001];

#[cfg(test)]
mod tests {
    use super::*;

    /// Y row of the ROMM (ProPhoto) matrix.
    fn luminance(g: [f32; 3]) -> f64 {
        0.2880 * f64::from(g[0]) + 0.7119 * f64::from(g[1]) + 0.0001 * f64::from(g[2])
    }

    fn bal(temperature: f32, tint: f32) -> Balance {
        Balance {
            on: true,
            temperature,
            tint,
        }
    }

    #[test]
    fn zero_balance_is_unit_gains() {
        assert_eq!(balance_gains(&bal(0.0, 0.0)), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn warmer_raises_red_over_blue() {
        let g = balance_gains(&bal(50.0, 0.0));
        assert!(g[0] > 1.0 && g[2] < 1.0 && g[0] > g[2]);
        assert!((g[1] - 1.0).abs() < 0.2);
        let c = balance_gains(&bal(-50.0, 0.0));
        assert!(c[0] < c[2]);
        // The ends: a full stop between red and blue before the brightness fix.
        let e = balance_gains(&bal(100.0, 0.0));
        let ratio = f64::from(e[0]) / f64::from(e[2]);
        assert!((ratio - 2.0).abs() < 1e-6, "ratio {ratio}");
        // Tint moves green down for positive values.
        let t = balance_gains(&bal(0.0, 100.0));
        assert!(t[1] < t[0] && t[1] < t[2]);
    }

    #[test]
    fn neutral_brightness_is_kept() {
        for ti in -20..=20 {
            for mi in -20..=20 {
                let g = balance_gains(&bal(ti as f32 * 5.0, mi as f32 * 5.0));
                let y = luminance(g);
                assert!((y - 1.0).abs() < 1e-6, "t {ti} m {mi}: {y}");
            }
        }
    }
}
