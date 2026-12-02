//! Generated raw scanner negatives, with known truth (stage 3, Task 7).
//!
//! [`negative`] makes the file a SilverFast HDRi RAW negative scan would be:
//! linear, 16-bit, one value per dye channel, untagged, with the SilverFast
//! XMP (`Negative=Yes`, `Gamma=1`) so the classifier calls it a raw negative.
//! [`NegSpec::truth`] says what is where and what the numbers should be.
//!
//! # Physics
//!
//! A scene is a field of known linear light values `L` in 0 to 1 per colour
//! channel. As on real negative film, more light makes more density: the
//! film turns it into a density above its base,
//! `D_c = gamma_c * log10(max(L_c, L_MIN) / L_MIN)` with `L_MIN` = 0.005
//! (light at or below it leaves the film unexposed), clipped to
//! `0 ..= cap_c`, where `cap_c` keeps the total density (base included)
//! below 3.9 (`DENSITY_MAX` in `pe-engine` is 4.0). What the scanner
//! measures is the transmission, `T_c = base_c * 10^(-D_c)`, stored as
//! `round(T * 65535)` plus noise.
//!
//! * Unexposed film (the border) is the base itself: `T = base`.
//! * Open light (an open holder margin, a sprocket hole) is bare light at
//!   [`NegSpec::bare`] of full scale in every channel, with noise; a `bare`
//!   of 1 is exactly 65535 (saturated, no noise). Film is never clearer than
//!   bare light: [`NegSpec::truth`] refuses a base at or above `bare` when
//!   bare light is shown.
//! * An opaque holder is `T = 0.005 * base_c` (0.5 % of the base), exactly,
//!   no noise; with [`NegSpec::flare`], 1 % of the base, rising to 3 % over
//!   its inner `flare` pixels (light scattered under its edge, as on Ste's
//!   scanner).
//! * Frames of a strip that overlap add their light there (a double
//!   exposure: `L = L_1 + L_2` before the density is worked out), up to the
//!   cap.
//! * Noise is added to border, picture and unsaturated bare light pixels: a
//!   seeded sum of four uniform values with standard deviation `noise` (a
//!   fraction of full scale; 0.0005 is about 33 counts). The noise of a
//!   pixel depends on its position relative to the picture and the seed
//!   only, so [`NegSpec::frame_only`] reproduces the picture's pixels byte
//!   for byte.
//!
//! # Layout
//!
//! From the outside in: the holder margin (`Holder`, the same width on every
//! side), the border (`border`, per side, `[left, top, right, bottom]`), the
//! picture. The picture holds `frames` frames along the long axis of the
//! image (x when `width >= height`, else y); with two or more frames the
//! first and last run a quarter of a frame off the ends of the picture. In
//! a frame, `u` runs along the strip and `v` across it; see [`Scene`].
//!
//! Sprocket holes are bare-light rectangles inside the two long-edge border
//! bands, centred across the band and sized and spaced by the band's
//! thickness `t` in the proportions of 35 mm film (pitch 4.75 mm, hole 2.8 mm
//! along by 2.0 mm across, band 5.5 mm): pitch `0.864 t`, along `0.509 t`,
//! across `0.364 t`. A band under 3 px gets no holes.
//!
//! Output is streamed row by row: nothing larger than one row is held besides
//! the output itself, and [`negative_to_file`] holds not even that.

use crate::SILVERFAST_HDRI_XMP;
use std::io::{self, BufWriter, Write};
use std::path::Path;

/// What surrounds the film on the scanner bed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    /// Nothing: the film (border or picture) runs to the edge of the image.
    None,
    /// A margin this many pixels wide on every side that passes no light.
    Opaque(u32),
    /// A margin this many pixels wide on every side of bare light (at
    /// [`NegSpec::bare`]).
    Open(u32),
}

impl Holder {
    /// The margin width in pixels (0 for `None`).
    pub fn width(self) -> u32 {
        match self {
            Holder::None => 0,
            Holder::Opaque(w) | Holder::Open(w) => w,
        }
    }
}

/// The picture content of every frame.
///
/// `u` is the position along the strip and `v` across it, both 0 to 1 over
/// the frame. Linear values per channel; all grey unless said.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Scene {
    /// Top 40 % of `v`: a grey ramp `L = 10^(-2.3 (1 - u))` (0.005 to 1),
    /// so density about `2.3 gamma u`: the film base at `u = 0`, densest at
    /// 1.
    /// Next 30 %: three colour patches (red, green, blue casts, side by side
    /// in thirds of `u`; frame `k` rotates them by `k`). Rest: flat grey 0.18.
    Standard,
    /// The same value everywhere.
    Flat(f32),
    /// Pure black: `L = 0`, no exposure: the picture is the film base.
    Black,
    /// Pure white: `L = 1`, density `gamma log10(200)` (capped): dense.
    White,
    /// One colour everywhere.
    Single([f32; 3]),
    /// A low-contrast (fogged) grey ramp, `L = 0.4 + 0.2 u`.
    Fog,
}

/// Everything that makes one generated negative. Same spec, same bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct NegSpec {
    /// Image size in pixels, holder and border included.
    pub width: u32,
    pub height: u32,
    /// Film base: the transmission (0 to 1) of unexposed film, per channel.
    /// One-channel output uses `base[0]`, `gamma[0]` and the mean of the
    /// scene's three channels.
    pub base: [f32; 3],
    /// Density per unit log10 exposure, per channel.
    pub gamma: [f32; 3],
    /// Border widths, `[left, top, right, bottom]`; 0 for none.
    pub border: [u32; 4],
    pub holder: Holder,
    /// 35 mm holes of bare light in the long-edge borders.
    pub sprockets: bool,
    /// Frames in the strip (0 is taken as 1).
    pub frames: u8,
    /// Pixels two neighbouring frames overlap; their light adds there.
    pub overlap: u32,
    /// 1 (grey) or 3 (RGB).
    pub channels: u8,
    pub scene: Scene,
    /// Noise standard deviation, as a fraction of full scale.
    pub noise: f32,
    /// Bare light (open holder, sprocket holes), as a fraction of full
    /// scale, the same in every channel. 1 is exactly 65535 with no noise;
    /// below 1 it has noise like the film. 0.99 by default: Ste's scanner
    /// puts bare light near full scale but mostly not clipped.
    pub bare: f32,
    /// Pixels of an opaque holder's inner edge over which it flares (see
    /// the module notes); 0 for a hard edge.
    pub flare: u32,
    pub seed: u64,
    /// Add the scanner's infrared page after the picture: a full-size 16-bit
    /// grey page, as SilverFast's "64 Bit HDRi RAW" has. RGB output only.
    /// Off by default, so every other negative's bytes are unchanged.
    pub ir: bool,
}

impl NegSpec {
    /// A three-channel, single-frame standard scene with no border or holder.
    pub fn new(width: u32, height: u32, base: [f32; 3]) -> Self {
        Self {
            width,
            height,
            base,
            gamma: [0.55, 0.65, 0.75],
            border: [0; 4],
            holder: Holder::None,
            sprockets: false,
            frames: 1,
            overlap: 0,
            channels: 3,
            scene: Scene::Standard,
            noise: 0.0005,
            seed: 1,
            bare: 0.99,
            flare: 0,
            ir: false,
        }
    }

    /// The spec of the same picture with everything around it cut away: same
    /// scene, frames, base, noise and seed, size of the picture, no border,
    /// no holder, no holes. Its pixels equal the picture pixels of `self`
    /// byte for byte.
    pub fn frame_only(&self) -> NegSpec {
        let p = self.truth().picture;
        NegSpec {
            width: p.x1 - p.x0,
            height: p.y1 - p.y0,
            border: [0; 4],
            holder: Holder::None,
            sprockets: false,
            ..self.clone()
        }
    }

    /// The exact size in bytes of the file [`negative`] makes.
    pub fn file_len(&self) -> u64 {
        let head = Header::new(self);
        u64::from(head.pixels_at) + head.pixel_bytes + head.ir_tail.len() as u64 + head.ir_bytes
    }

    /// What is where in the image and what the numbers should be.
    ///
    /// # Panics
    ///
    /// If the holder and border leave no picture, `overlap` is not smaller
    /// than a frame, or `channels` is not 1 or 3.
    pub fn truth(&self) -> NegTruth {
        NegTruth::new(self)
    }
}

/// A half-open rectangle of pixels, level 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl Rect {
    pub fn contains(&self, x: u32, y: u32) -> bool {
        (self.x0..self.x1).contains(&x) && (self.y0..self.y1).contains(&y)
    }
}

/// What a pixel is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    /// The holder margin (open or opaque, as the spec says).
    Holder,
    /// Unexposed film (the base).
    Border,
    /// A sprocket hole (bare light).
    Hole,
    /// Inside the picture area.
    Picture,
}

/// Where one frame lies along the strip, in pixels from the start of the
/// picture area along the long axis. `start` may be below 0 and `end` above
/// the picture length: the picture runs off the ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSpan {
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Clone)]
struct HoleBand {
    /// Cross-axis extent of the holes of this band.
    c0: u32,
    c1: u32,
    /// Per along-axis index: is a hole there.
    along: Vec<bool>,
}

/// The truth of a [`NegSpec`]. Built by [`NegSpec::truth`]; holds tables
/// of a few values per picture column or row, never a whole image.
#[derive(Debug, Clone)]
pub struct NegTruth {
    pub spec: NegSpec,
    /// Image size.
    pub width: u32,
    pub height: u32,
    /// 1 or 3.
    pub channels: u8,
    /// The picture area (inside holder and border).
    pub picture: Rect,
    /// True when the long axis (and the strip) runs along x.
    pub along_x: bool,
    /// The frames, along the long axis, from the start of the picture area.
    pub frames: Vec<FrameSpan>,
    /// The film base per channel as given (0 to 1), and in 16-bit counts.
    pub base: [f32; 3],
    pub base_counts: [f64; 3],
    /// The holder margin width.
    pub holder_width: u32,
    /// The sprocket holes (empty without `sprockets`).
    pub holes: Vec<Rect>,
    /// The design range of one frame's scene density (above the base) per
    /// channel, `(min, max)`. Pixel extremes lie slightly inside. In an
    /// overlap, the light adds (up to the cap); see [`NegTruth::density_at`].
    pub scene_density: [(f32, f32); 3],
    /// The most density (above base) a channel can have.
    pub density_cap: [f32; 3],
    // Layout, in along/cross terms.
    len_a: u32,
    len_c: u32,
    pic_a0: u32,
    pic_a1: u32,
    pic_c0: u32,
    pic_c1: u32,
    hole_bands: Vec<HoleBand>,
    spans_f: Vec<f64>,
    frame_len: f64,
    band_of_c: Vec<u8>,
    /// Per band, per picture along index: scene density per channel.
    dens: Vec<Vec<[f32; 3]>>,
    /// Same, as transmission (0 to 1).
    trans: Vec<Vec<[f32; 3]>>,
}

const OPAQUE_FRACTION: f32 = 0.005;
/// A flared opaque holder passes this share of the base at its outer part,
/// rising to `FLARE_TO` at its inner edge.
const FLARE_FROM: f32 = 0.01;
const FLARE_TO: f32 = 0.03;
/// Light at or below this leaves the film unexposed.
const L_MIN: f32 = 0.005;

/// One-channel film sees the mean of the scene's three channels.
fn one_channel(l: [f32; 3], nch: usize) -> [f32; 3] {
    if nch == 1 {
        [(l[0] + l[1] + l[2]) / 3.0; 3]
    } else {
        l
    }
}
const TOTAL_DENSITY_CAP: f32 = 3.9;

impl NegTruth {
    fn new(spec: &NegSpec) -> Self {
        assert!(
            spec.channels == 1 || spec.channels == 3,
            "channels is 1 or 3"
        );
        let (w, h) = (spec.width, spec.height);
        let hw = spec.holder.width();
        let [bl, bt, br, bb] = spec.border;
        let along_x = w >= h;
        let (len_a, len_c) = if along_x { (w, h) } else { (h, w) };
        // Border sides in along/cross terms.
        let (a_lo, c_lo, a_hi, c_hi) = if along_x {
            (bl, bt, br, bb)
        } else {
            (bt, bl, bb, br)
        };
        let fits = |len: u32, lo: u32, hi: u32| {
            u64::from(len) > 2 * u64::from(hw) + u64::from(lo) + u64::from(hi)
        };
        assert!(
            fits(len_a, a_lo, a_hi) && fits(len_c, c_lo, c_hi),
            "the holder and border leave no picture"
        );
        let (pic_a0, pic_a1) = (hw + a_lo, len_a - hw - a_hi);
        let (pic_c0, pic_c1) = (hw + c_lo, len_c - hw - c_hi);
        let picture = if along_x {
            Rect {
                x0: pic_a0,
                y0: pic_c0,
                x1: pic_a1,
                y1: pic_c1,
            }
        } else {
            Rect {
                x0: pic_c0,
                y0: pic_a0,
                x1: pic_c1,
                y1: pic_a1,
            }
        };
        let pic_len = f64::from(pic_a1 - pic_a0);

        // Frames along the strip.
        let n = usize::from(spec.frames.max(1));
        let overlap = f64::from(spec.overlap);
        let (frame_len, first) = if n == 1 {
            (pic_len, 0.0)
        } else {
            let f = (pic_len + (n as f64 - 1.0) * overlap) / (n as f64 - 0.5);
            (f, -f / 4.0)
        };
        assert!(overlap < frame_len, "overlap must be smaller than a frame");
        let spans_f: Vec<f64> = (0..n)
            .map(|k| first + k as f64 * (frame_len - overlap))
            .collect();
        let frames: Vec<FrameSpan> = spans_f
            .iter()
            .map(|&s| {
                let start = s.round() as i64;
                FrameSpan {
                    start,
                    end: start + frame_len.ceil() as i64,
                }
            })
            .collect();

        // Densities.
        let base = spec.base;
        let nch = usize::from(spec.channels);
        let shows_bare = spec.sprockets || matches!(spec.holder, Holder::Open(_));
        assert!(
            !shows_bare || base[..nch].iter().all(|&b| b < spec.bare),
            "film is never clearer than bare light: base {base:?}, bare {}",
            spec.bare
        );
        let density_cap = std::array::from_fn(|c| {
            let b = if nch == 1 { base[0] } else { base[c] };
            (TOTAL_DENSITY_CAP + b.max(1e-6).log10()).max(0.0)
        });

        let mut truth = NegTruth {
            spec: spec.clone(),
            width: w,
            height: h,
            channels: spec.channels,
            picture,
            along_x,
            frames,
            base,
            base_counts: base.map(|b| f64::from(b) * 65535.0),
            holder_width: hw,
            holes: Vec::new(),
            scene_density: [(0.0, 0.0); 3],
            density_cap,
            len_a,
            len_c,
            pic_a0,
            pic_a1,
            pic_c0,
            pic_c1,
            hole_bands: Vec::new(),
            spans_f,
            frame_len,
            band_of_c: Vec::new(),
            dens: Vec::new(),
            trans: Vec::new(),
        };

        // Bands across the picture, and the density/transmission tables.
        let bands = bands_of(spec.scene);
        let pc = pic_c1 - pic_c0;
        truth.band_of_c = (0..pc)
            .map(|c| band_of(spec.scene, (f64::from(c) + 0.5) / f64::from(pc)))
            .collect();
        let pa = (pic_a1 - pic_a0) as usize;
        for band in 0..bands {
            let mut d = Vec::with_capacity(pa);
            let mut t = Vec::with_capacity(pa);
            for a in 0..pa {
                let dens = truth.frame_density(a as u32, band);
                t.push(std::array::from_fn(|c| {
                    let b = if nch == 1 { base[0] } else { base[c] };
                    b * 10f32.powf(-dens[c])
                }));
                d.push(dens);
            }
            truth.dens.push(d);
            truth.trans.push(t);
        }
        truth.scene_density = truth.design_range();
        truth.build_holes();
        truth
    }

    /// Scene density (above base) at picture along index `a`, in `band`:
    /// the light of every frame there added, then made into density.
    fn frame_density(&self, a: u32, band: usize) -> [f32; 3] {
        let spec = &self.spec;
        let nch = usize::from(spec.channels);
        let pos = f64::from(a) + 0.5;
        let mut light = [0f32; 3];
        for (k, span) in self.frames.iter().enumerate() {
            if pos < span.start as f64 || pos >= span.end as f64 {
                continue;
            }
            let u = ((pos - self.spans_f[k]) / self.frame_len).clamp(0.0, 0.999_999);
            let l = one_channel(scene_light(spec.scene, k, u, band), nch);
            for c in 0..3 {
                light[c] += l[c];
            }
        }
        std::array::from_fn(|c| self.density_of(light[c], c))
    }

    /// The density (above base) that light `l` makes in channel `c`.
    fn density_of(&self, l: f32, c: usize) -> f32 {
        let spec = &self.spec;
        let g = if spec.channels == 1 {
            spec.gamma[0]
        } else {
            spec.gamma[c]
        };
        (g * (l.max(L_MIN) / L_MIN).log10()).min(self.density_cap[c])
    }

    /// Min and max density of one frame's scene by sampling its design.
    fn design_range(&self) -> [(f32, f32); 3] {
        let spec = &self.spec;
        let nch = usize::from(spec.channels);
        let mut range = [(f32::MAX, f32::MIN); 3];
        for band in 0..bands_of(spec.scene) {
            for i in 0..4096 {
                let u = (f64::from(i) + 0.5) / 4096.0;
                let l = one_channel(scene_light(spec.scene, 0, u, band), nch);
                for c in 0..3 {
                    let d = self.density_of(l[c], c);
                    range[c] = (range[c].0.min(d), range[c].1.max(d));
                }
            }
        }
        range
    }

    fn build_holes(&mut self) {
        if !self.spec.sprockets {
            return;
        }
        let hw = self.holder_width;
        let [bl, bt, br, bb] = self.spec.border;
        let (c_lo, c_hi) = if self.along_x { (bt, bb) } else { (bl, br) };
        let bands = [
            (hw, c_lo),
            (self.len_c - hw - c_hi, c_hi), // start, thickness
        ];
        for (start, t) in bands {
            if t < 3 {
                continue;
            }
            let tf = f64::from(t);
            let across = ((0.364 * tf).round() as u32).max(2);
            let along = ((0.509 * tf).round() as u32).max(2);
            let pitch = ((0.864 * tf).round() as u32).max(along + 2);
            let c0 = start + (t - across) / 2;
            let mut table = vec![false; self.len_a as usize];
            let mut j = 0u32;
            loop {
                let a0 = hw + j * pitch + (pitch - along) / 2;
                let a1 = a0 + along;
                if a1 + hw > self.len_a {
                    break;
                }
                for slot in &mut table[a0 as usize..a1 as usize] {
                    *slot = true;
                }
                self.holes.push(if self.along_x {
                    Rect {
                        x0: a0,
                        y0: c0,
                        x1: a1,
                        y1: c0 + across,
                    }
                } else {
                    Rect {
                        x0: c0,
                        y0: a0,
                        x1: c0 + across,
                        y1: a1,
                    }
                });
                j += 1;
            }
            self.hole_bands.push(HoleBand {
                c0,
                c1: c0 + across,
                along: table,
            });
        }
    }

    fn split(&self, x: u32, y: u32) -> (u32, u32) {
        if self.along_x { (x, y) } else { (y, x) }
    }

    /// What the pixel is.
    pub fn region(&self, x: u32, y: u32) -> Region {
        let (a, c) = self.split(x, y);
        let hw = self.holder_width;
        if a < hw || c < hw || a >= self.len_a - hw || c >= self.len_c - hw {
            return Region::Holder;
        }
        if (self.pic_a0..self.pic_a1).contains(&a) && (self.pic_c0..self.pic_c1).contains(&c) {
            return Region::Picture;
        }
        for hb in &self.hole_bands {
            if (hb.c0..hb.c1).contains(&c) && hb.along[a as usize] {
                return Region::Hole;
            }
        }
        Region::Border
    }

    /// The scene density above base at a picture pixel (from the light of
    /// overlapping frames added, capped), without noise. `None` outside the
    /// picture area.
    pub fn density_at(&self, x: u32, y: u32) -> Option<[f32; 3]> {
        let (band, a) = self.picture_index(x, y)?;
        let d = self.dens[band][a];
        Some(if self.channels == 1 { [d[0]; 3] } else { d })
    }

    fn picture_index(&self, x: u32, y: u32) -> Option<(usize, usize)> {
        let (a, c) = self.split(x, y);
        if !((self.pic_a0..self.pic_a1).contains(&a) && (self.pic_c0..self.pic_c1).contains(&c)) {
            return None;
        }
        Some((
            usize::from(self.band_of_c[(c - self.pic_c0) as usize]),
            (a - self.pic_a0) as usize,
        ))
    }

    /// The transmission (0 to 1) a pixel should have without noise. One
    /// channel output reads index 0 (the others repeat it).
    pub fn transmission_at(&self, x: u32, y: u32) -> [f32; 3] {
        let one = |t: [f32; 3]| if self.channels == 1 { [t[0]; 3] } else { t };
        match self.region(x, y) {
            Region::Hole => [self.spec.bare; 3],
            Region::Holder => match self.spec.holder {
                Holder::Open(_) => [self.spec.bare; 3],
                _ => {
                    let share = self.opaque_share(x, y);
                    one(self.base.map(|b| b * share))
                }
            },
            Region::Border => one(self.base),
            Region::Picture => {
                let (band, a) = self.picture_index(x, y).unwrap_or((0, 0));
                one(self.trans[band][a])
            }
        }
    }

    /// The share of the base an opaque holder passes at (x, y).
    fn opaque_share(&self, x: u32, y: u32) -> f32 {
        let flare = self.spec.flare;
        if flare == 0 {
            return OPAQUE_FRACTION;
        }
        let (a, c) = self.split(x, y);
        let from_edge = a.min(c).min(self.len_a - 1 - a).min(self.len_c - 1 - c);
        // 0 at the holder's innermost pixel.
        let inner = (self.holder_width - 1).saturating_sub(from_edge);
        if inner >= flare {
            FLARE_FROM
        } else {
            FLARE_TO - (FLARE_TO - FLARE_FROM) * inner as f32 / flare as f32
        }
    }

    /// The 16-bit counts a pixel should have without noise.
    pub fn counts_at(&self, x: u32, y: u32) -> [u16; 3] {
        self.transmission_at(x, y).map(to_counts)
    }

    /// Whether the pixel carries noise: border and picture, and bare light
    /// below full scale.
    pub fn is_noisy(&self, x: u32, y: u32) -> bool {
        match self.region(x, y) {
            Region::Border | Region::Picture => true,
            Region::Hole => self.spec.bare < 1.0,
            Region::Holder => matches!(self.spec.holder, Holder::Open(_)) && self.spec.bare < 1.0,
        }
    }

    /// The standard deviation of the noise in counts.
    pub fn noise_counts(&self) -> f64 {
        f64::from(self.spec.noise) * 65535.0
    }
}

fn to_counts(t: f32) -> u16 {
    (f64::from(t) * 65535.0).round().clamp(0.0, 65535.0) as u16
}

fn bands_of(scene: Scene) -> usize {
    match scene {
        Scene::Standard => 3,
        _ => 1,
    }
}

fn band_of(scene: Scene, v: f64) -> u8 {
    match scene {
        Scene::Standard => {
            if v < 0.4 {
                0
            } else if v < 0.7 {
                1
            } else {
                2
            }
        }
        _ => 0,
    }
}

/// The linear light of frame `k` at `u` in a band.
fn scene_light(scene: Scene, k: usize, u: f64, band: usize) -> [f32; 3] {
    const PATCHES: [[f32; 3]; 3] = [[0.5, 0.1, 0.08], [0.08, 0.4, 0.1], [0.07, 0.12, 0.5]];
    match scene {
        Scene::Standard => match band {
            0 => [10f64.powf(-2.3 * (1.0 - u)) as f32; 3],
            1 => PATCHES[((u * 3.0) as usize + k) % 3],
            _ => [0.18; 3],
        },
        Scene::Flat(v) => [v; 3],
        Scene::Black => [0.0; 3],
        Scene::White => [1.0; 3],
        Scene::Single(c) => c,
        Scene::Fog => [(0.4 + 0.2 * u) as f32; 3],
    }
}

/// Approximately normal noise with standard deviation 1: four uniforms.
fn noise_unit(seed: u64, xr: u32, yr: u32, c: u32) -> f32 {
    let mut z = seed
        ^ (u64::from(xr) << 32 | u64::from(yr)).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ u64::from(c).wrapping_mul(0xD1B5_4A32_D192_ED03);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let mut sum = 0f32;
    for i in 0..4 {
        let u = ((z >> (16 * i)) & 0xFFFF) as f32 / 65536.0;
        sum += u - 0.5;
    }
    // Four uniform(-0.5, 0.5) have a standard deviation of sqrt(4/12).
    sum / 0.577_350_3
}

// ------------------------------------------------------------------ TIFF

/// The header of the one-page TIFF: little-endian, uncompressed, one row per
/// strip (as SilverFast writes), carrying the SilverFast XMP.
struct Header {
    bytes: Vec<u8>,
    pixels_at: u32,
    pixel_bytes: u64,
    /// The infrared page's directory and strip tables, written after the
    /// picture's pixels (empty without an infrared page).
    ir_tail: Vec<u8>,
    /// The infrared page's pixel bytes, written after `ir_tail`.
    ir_bytes: u64,
}

const SOFTWARE: &[u8] = b"SilverFast 9.2.9\0";

impl Header {
    fn new(spec: &NegSpec) -> Self {
        let nch = u32::from(spec.channels);
        let (w, h) = (spec.width, spec.height);
        let row_bytes = w * nch * 2;
        let pixel_bytes = u64::from(row_bytes) * u64::from(h);
        let xmp = SILVERFAST_HDRI_XMP.as_bytes();
        let n_fields = 16u32;
        let data_at = 8 + 2 + n_fields * 12 + 4;
        // Tag data after the IFD: bits per sample (three channels only),
        // strip offsets, strip byte counts, two resolutions, software, XMP.
        let even = |n: u32| n + n % 2;
        let bits_len = if nch == 3 { 6 } else { 0 };
        let offsets_at = data_at + bits_len;
        let counts_at = offsets_at + 4 * h;
        let xres_at = counts_at + 4 * h;
        let yres_at = xres_at + 8;
        let software_at = yres_at + 8;
        let xmp_at = software_at + even(SOFTWARE.len() as u32);
        let pixels_at = xmp_at + even(xmp.len() as u32);
        let with_ir = spec.ir && nch == 3;
        let ir_row_bytes = w * 2;
        let ir_bytes = if with_ir {
            u64::from(ir_row_bytes) * u64::from(h)
        } else {
            0
        };
        let ir_ifd_at = u64::from(pixels_at) + pixel_bytes;
        let ir_fields = 13u32;
        let ir_offsets_at = ir_ifd_at + u64::from(2 + ir_fields * 12 + 4);
        let ir_counts_at = ir_offsets_at + u64::from(4 * h);
        let ir_pixels_at = ir_counts_at + u64::from(4 * h);
        assert!(
            ir_pixels_at + ir_bytes <= u64::from(u32::MAX),
            "negative does not fit in a classic (4 GiB) TIFF"
        );

        let mut b: Vec<u8> = Vec::with_capacity(pixels_at as usize);
        b.extend(b"II");
        b.extend(42u16.to_le_bytes());
        b.extend(8u32.to_le_bytes());
        b.extend((n_fields as u16).to_le_bytes());
        let mut field = |tag: u16, typ: u16, count: u32, value: u32| {
            b.extend(tag.to_le_bytes());
            b.extend(typ.to_le_bytes());
            b.extend(count.to_le_bytes());
            b.extend(value.to_le_bytes());
        };
        let (byte, ascii, short, long, rational) = (1, 2, 3, 4, 5);
        field(254, long, 1, 0);
        field(256, long, 1, w);
        field(257, long, 1, h);
        field(258, short, nch, if nch == 3 { data_at } else { 16 });
        field(259, short, 1, 1);
        field(262, short, 1, if nch == 1 { 1 } else { 2 });
        // One strip's offset and length fit in the entry itself, where TIFF
        // puts them (the tables written below then go unread).
        field(273, long, h, if h == 1 { pixels_at } else { offsets_at });
        field(277, short, 1, nch);
        field(278, long, 1, 1);
        field(279, long, h, if h == 1 { row_bytes } else { counts_at });
        field(282, rational, 1, xres_at);
        field(283, rational, 1, yres_at);
        field(284, short, 1, 1);
        field(296, short, 1, 2);
        field(305, ascii, SOFTWARE.len() as u32, software_at);
        field(700, byte, xmp.len() as u32, xmp_at);
        // The next directory: the infrared page, or none.
        b.extend((if with_ir { ir_ifd_at as u32 } else { 0 }).to_le_bytes());
        if nch == 3 {
            for _ in 0..3 {
                b.extend(16u16.to_le_bytes());
            }
        }
        for i in 0..h {
            b.extend((pixels_at + i * row_bytes).to_le_bytes());
        }
        for _ in 0..h {
            b.extend(row_bytes.to_le_bytes());
        }
        for _ in 0..2 {
            b.extend(300u32.to_le_bytes());
            b.extend(1u32.to_le_bytes());
        }
        b.extend(SOFTWARE);
        b.resize(xmp_at as usize, 0);
        b.extend(xmp);
        b.resize(pixels_at as usize, 0);
        let mut tail = Vec::new();
        if with_ir {
            tail.extend((ir_fields as u16).to_le_bytes());
            let mut field = |tag: u16, typ: u16, count: u32, value: u32| {
                tail.extend(tag.to_le_bytes());
                tail.extend(typ.to_le_bytes());
                tail.extend(count.to_le_bytes());
                tail.extend(value.to_le_bytes());
            };
            field(256, long, 1, w);
            field(257, long, 1, h);
            field(258, short, 1, 16);
            field(259, short, 1, 1);
            field(262, short, 1, 1);
            field(
                273,
                long,
                h,
                if h == 1 {
                    ir_pixels_at as u32
                } else {
                    ir_offsets_at as u32
                },
            );
            field(277, short, 1, 1);
            field(278, long, 1, 1);
            field(
                279,
                long,
                h,
                if h == 1 {
                    ir_row_bytes
                } else {
                    ir_counts_at as u32
                },
            );
            field(282, rational, 1, xres_at);
            field(283, rational, 1, yres_at);
            field(284, short, 1, 1);
            field(296, short, 1, 2);
            tail.extend(0u32.to_le_bytes());
            for i in 0..h {
                tail.extend(((ir_pixels_at as u32) + i * ir_row_bytes).to_le_bytes());
            }
            for _ in 0..h {
                tail.extend(ir_row_bytes.to_le_bytes());
            }
        }
        Header {
            bytes: b,
            pixels_at,
            pixel_bytes,
            ir_tail: tail,
            ir_bytes,
        }
    }
}

/// Writes the negative as a TIFF to `out`, one row at a time.
pub fn negative_to_writer<W: Write>(spec: &NegSpec, out: &mut W) -> io::Result<()> {
    let truth = spec.truth();
    let head = Header::new(spec);
    out.write_all(&head.bytes)?;
    let nch = usize::from(spec.channels);
    let (w, h) = (spec.width, spec.height);
    let mut row = vec![0u8; w as usize * nch * 2];
    let noise = f64::from(spec.noise) * 65535.0;
    let (ox, oy) = (truth.picture.x0, truth.picture.y0);
    for y in 0..h {
        for x in 0..w {
            let t = truth.transmission_at(x, y);
            let noisy = noise > 0.0 && truth.is_noisy(x, y);
            for (c, &tc) in t.iter().enumerate().take(nch) {
                let mut v = f64::from(tc) * 65535.0;
                if noisy {
                    let n = noise_unit(spec.seed, x.wrapping_sub(ox), y.wrapping_sub(oy), c as u32);
                    v += noise * f64::from(n);
                }
                let counts = v.round().clamp(0.0, 65535.0) as u16;
                let i = (x as usize * nch + c) * 2;
                row[i..i + 2].copy_from_slice(&counts.to_le_bytes());
            }
        }
        out.write_all(&row)?;
    }
    if head.ir_bytes > 0 {
        out.write_all(&head.ir_tail)?;
        // Mostly clear (about 0.93), with a little noise and dust: a
        // plausible but cheap page. Same spec, same bytes.
        let mut ir_row = vec![0u8; w as usize * 2];
        for y in 0..h {
            for x in 0..w {
                let n = noise_unit(spec.seed ^ 0x1F, x, y, 7);
                let dust = u32::from(x % 997 == 13 && y % 811 == 5);
                let v = 0.93 * 65535.0 + 300.0 * f64::from(n) - 30_000.0 * f64::from(dust);
                let counts = v.round().clamp(0.0, 65535.0) as u16;
                ir_row[x as usize * 2..x as usize * 2 + 2].copy_from_slice(&counts.to_le_bytes());
            }
            out.write_all(&ir_row)?;
        }
    }
    Ok(())
}

/// The negative as the bytes of a TIFF file. Holds the output once and one row.
pub fn negative(spec: &NegSpec) -> Vec<u8> {
    let len = usize::try_from(spec.file_len()).expect("negative fits in memory");
    let mut out = Vec::with_capacity(len);
    negative_to_writer(spec, &mut out).expect("writing into memory cannot fail");
    debug_assert_eq!(out.len(), len);
    out
}

/// Writes the negative to a file at `path`, holding only one row in memory.
pub fn negative_to_file(spec: &NegSpec, path: &Path) -> io::Result<()> {
    let mut out = BufWriter::with_capacity(1 << 20, std::fs::File::create(path)?);
    negative_to_writer(spec, &mut out)?;
    out.flush()
}
