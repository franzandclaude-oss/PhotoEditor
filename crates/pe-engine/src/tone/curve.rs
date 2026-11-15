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

impl Default for Curve {
    fn default() -> Self {
        Curve::identity()
    }
}
