#![allow(clippy::unwrap_used, clippy::needless_range_loop)]
//! Sanity tests of the generated negatives: the generator's own checks.

use pe_testkit::{Holder, NegSpec, Region, Scene, negative, negative_to_file};

/// What the test reads back out of the one-page TIFF.
struct Tiff {
    width: u32,
    height: u32,
    channels: u32,
    bits: u32,
    data_at: usize,
    bytes: Vec<u8>,
}

fn u16_at(b: &[u8], i: usize) -> u32 {
    u32::from(u16::from_le_bytes([b[i], b[i + 1]]))
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn parse(bytes: Vec<u8>) -> Tiff {
    assert_eq!(&bytes[..4], b"II\x2a\x00");
    let ifd = u32_at(&bytes, 4) as usize;
    let n = u16_at(&bytes, ifd) as usize;
    let (mut width, mut height, mut channels, mut bits, mut data_at) = (0, 0, 0, 0, 0);
    let mut xmp = String::new();
    for i in 0..n {
        let e = ifd + 2 + i * 12;
        let (tag, typ, count, value) = (
            u16_at(&bytes, e),
            u16_at(&bytes, e + 2),
            u32_at(&bytes, e + 4),
            u32_at(&bytes, e + 8),
        );
        match tag {
            256 => width = value,
            257 => height = value,
            277 => channels = value,
            258 => {
                bits = if count == 1 {
                    value & 0xFFFF
                } else {
                    u16_at(&bytes, value as usize)
                }
            }
            // One strip: the offset is in the entry itself (TIFF 6.0).
            273 if count == 1 => data_at = value as usize,
            273 => data_at = u32_at(&bytes, value as usize) as usize,
            700 => {
                assert_eq!(typ, 1);
                xmp = String::from_utf8_lossy(&bytes[value as usize..(value + count) as usize])
                    .into_owned();
            }
            _ => {}
        }
    }
    assert!(xmp.contains("Silverfast:Negative=\"Yes\"") && xmp.contains("Silverfast:Gamma=\"1\""));
    Tiff {
        width,
        height,
        channels,
        bits,
        data_at,
        bytes,
    }
}

impl Tiff {
    fn px(&self, x: u32, y: u32) -> Vec<u16> {
        (0..self.channels)
            .map(|c| {
                let i = self.data_at + ((y * self.width + x) * self.channels + c) as usize * 2;
                u16::from_le_bytes([self.bytes[i], self.bytes[i + 1]])
            })
            .collect()
    }
}

/// The reviewer's case: a full-scale open margin.
fn reviewer_case() -> NegSpec {
    NegSpec {
        holder: Holder::Open(10),
        border: [20, 20, 20, 20],
        bare: 1.0,
        ..NegSpec::new(160, 128, [0.6, 0.4, 0.2])
    }
}

#[test]
fn same_spec_same_bytes_and_different_seed_differs() {
    let spec = reviewer_case();
    assert_eq!(negative(&spec), negative(&spec));
    let other = NegSpec {
        seed: 2,
        ..spec.clone()
    };
    assert_ne!(negative(&spec), negative(&other));
}

#[test]
fn dimensions_channels_and_length() {
    for (w, h, ch) in [(160, 128, 3u8), (64, 64, 3), (63, 40, 3), (63, 40, 1)] {
        let spec = NegSpec {
            channels: ch,
            ..NegSpec::new(w, h, [0.6, 0.4, 0.2])
        };
        let bytes = negative(&spec);
        assert_eq!(bytes.len() as u64, spec.file_len());
        let t = parse(bytes);
        assert_eq!((t.width, t.height, t.bits), (w, h, 16));
        assert_eq!(t.channels, u32::from(ch));
        assert_eq!(
            t.bytes.len(),
            t.data_at + (w * h * u32::from(ch) * 2) as usize
        );
    }
}

#[test]
fn border_is_the_base_within_the_noise_holder_is_bare_light() {
    let spec = reviewer_case();
    let truth = spec.truth();
    let t = parse(negative(&spec));
    let sigma = truth.noise_counts();
    let mut border = 0;
    for y in 0..128 {
        for x in 0..160 {
            let p = t.px(x, y);
            match truth.region(x, y) {
                Region::Holder => {
                    assert!(x < 10 || y < 10 || x >= 150 || y >= 118);
                    assert_eq!(p, vec![65535; 3]);
                }
                Region::Border => {
                    border += 1;
                    for c in 0..3 {
                        assert!(
                            (f64::from(p[c]) - truth.base_counts[c]).abs() < 6.0 * sigma,
                            "{x},{y},{c}"
                        );
                    }
                }
                Region::Picture => assert!(truth.picture.contains(x, y)),
                Region::Hole => panic!("no sprockets asked for"),
            }
        }
    }
    assert!(border > 1000);
    let p = truth.picture;
    assert_eq!((p.x0, p.y0, p.x1, p.y1), (30, 30, 130, 98));
    // The noise really has about the spread asked for.
    let mut sum2 = 0.0;
    let mut n = 0.0;
    for y in 10..30 {
        for x in 10..150 {
            let v = f64::from(t.px(x, y)[0]) - truth.base_counts[0];
            sum2 += v * v;
            n += 1.0;
        }
    }
    let measured = (sum2 / n).sqrt();
    // Top border rows 20..30 only; rows 10..20 are border too (border 20).
    assert!(
        (measured / sigma - 1.0).abs() < 0.15,
        "{measured} vs {sigma}"
    );
}

#[test]
fn bare_light_below_full_scale_has_noise() {
    // By default near full scale, as on Ste's scanner.
    assert_eq!(NegSpec::new(8, 8, [0.5; 3]).bare, 0.99);
    let spec = NegSpec {
        holder: Holder::Open(10),
        border: [20, 20, 20, 20],
        sprockets: true,
        bare: 0.45,
        ..NegSpec::new(320, 128, [0.27, 0.18, 0.09])
    };
    let truth = spec.truth();
    let t = parse(negative(&spec));
    let sigma = truth.noise_counts();
    let want = 0.45 * 65535.0;
    let mut seen = 0;
    let mut differ = false;
    for y in 0..128 {
        for x in 0..320 {
            if matches!(truth.region(x, y), Region::Holder | Region::Hole) {
                let p = t.px(x, y);
                assert!(truth.is_noisy(x, y));
                for &v in &p {
                    assert!((f64::from(v) - want).abs() < 6.0 * sigma, "{x},{y}: {p:?}");
                    differ |= f64::from(v) != want.round();
                }
                seen += 1;
            }
        }
    }
    assert!(seen > 1000 && differ);
    assert!(!truth.holes.is_empty());
}

#[test]
#[should_panic(expected = "never clearer than bare light")]
fn film_clearer_than_bare_light_is_refused() {
    let _ = NegSpec {
        holder: Holder::Open(10),
        bare: 0.5,
        ..NegSpec::new(160, 128, [0.6, 0.4, 0.2])
    }
    .truth();
}

#[test]
fn one_row_negatives_hold_their_one_strip_in_the_entry() {
    for (w, h) in [(1, 1), (5, 1), (1, 3)] {
        let spec = NegSpec {
            noise: 0.0,
            ..NegSpec::new(w, h, [0.6, 0.4, 0.2])
        };
        let truth = spec.truth();
        let t = parse(negative(&spec));
        for y in 0..h {
            for x in 0..w {
                assert_eq!(
                    t.px(x, y),
                    truth.counts_at(x, y).to_vec(),
                    "{w} x {h}: {x},{y}"
                );
            }
        }
    }
}

#[test]
fn opaque_holder_is_under_two_percent_of_base() {
    let spec = NegSpec {
        holder: Holder::Opaque(6),
        ..NegSpec::new(64, 64, [0.6, 0.4, 0.2])
    };
    let t = parse(negative(&spec));
    for (x, y) in [(0, 0), (5, 30), (63, 63), (30, 58)] {
        let p = t.px(x, y);
        for c in 0..3 {
            let base = [0.6, 0.4, 0.2][c] * 65535.0;
            assert!(f64::from(p[c]) < 0.02 * base && p[c] > 0, "{p:?}");
        }
    }
    assert_eq!(spec.truth().region(6, 6), Region::Picture);
}

#[test]
fn a_flared_opaque_holder_rises_from_one_to_three_percent() {
    let spec = NegSpec {
        holder: Holder::Opaque(12),
        flare: 8,
        border: [6; 4],
        ..NegSpec::new(128, 96, [0.6, 0.4, 0.2])
    };
    let truth = spec.truth();
    let share = |x: u32, y: u32| truth.transmission_at(x, y)[0] / 0.6;
    // Outer part: 1 %; the innermost holder pixel: 3 %; rising in between.
    assert!((share(0, 50) - 0.01).abs() < 1e-6);
    assert!((share(3, 50) - 0.01).abs() < 1e-6);
    assert!((share(11, 50) - 0.03).abs() < 1e-6);
    assert!((share(50, 11) - 0.03).abs() < 1e-6);
    assert!((share(127 - 11, 50) - 0.03).abs() < 1e-6);
    let mut last = 0.0;
    for x in 3..12 {
        assert!(share(x, 50) >= last, "{x}");
        last = share(x, 50);
    }
    assert_eq!(truth.region(12, 50), Region::Border);
}

#[test]
fn no_border_no_holder_is_all_picture() {
    let spec = NegSpec::new(63, 40, [0.5; 3]);
    let truth = spec.truth();
    assert_eq!((truth.picture.x1, truth.picture.y1), (63, 40));
    assert_eq!(truth.region(0, 0), Region::Picture);
}

#[test]
fn scene_pixels_follow_the_density_curve() {
    let spec = NegSpec {
        noise: 0.0,
        ..NegSpec::new(200, 100, [0.6, 0.4, 0.2])
    };
    let truth = spec.truth();
    let t = parse(negative(&spec));
    // Noise-free: the bytes are exactly the truth.
    for (x, y) in [(0, 0), (199, 10), (100, 50), (30, 99), (150, 55), (199, 99)] {
        assert_eq!(t.px(x, y), truth.counts_at(x, y).to_vec(), "{x},{y}");
    }
    // Grey ramp, top band: L = 10^(-2.3 (1-u)); D = gamma * log10(L / 0.005)
    // = gamma * (2.3 u + log10(200) - 2.3): more light, more density.
    let (x, y) = (150u32, 5u32);
    let u = (f64::from(x) + 0.5) / 200.0;
    let d = truth.density_at(x, y).unwrap();
    for c in 0..3 {
        let expect = f64::from(spec.gamma[c]) * (2.3 * u + 200f64.log10() - 2.3);
        assert!((f64::from(d[c]) - expect).abs() < 1e-4, "{c}");
        let want = f64::from(spec.base[c]) * 10f64.powf(-expect) * 65535.0;
        assert!((f64::from(t.px(x, y)[c]) - want).abs() <= 1.0, "{c}");
    }
    // Colour patches (middle band): the red patch is red-heavy in light, so
    // its red channel has the most density.
    let d = truth.density_at(20, 50).unwrap();
    assert!(d[0] > d[1] && d[1] > 0.0);
    // Along the ramp, density rises with the scene's light.
    let mut last = -1.0;
    for x in (0..200).step_by(10) {
        let d = truth.density_at(x, 5).unwrap()[1];
        assert!(d > last, "{x}");
        last = d;
    }
    // The design range covers the ramp's ends.
    for c in 0..3 {
        let (lo, hi) = truth.scene_density[c];
        assert!(lo < 0.01 && hi > 2.0 * spec.gamma[c] * 0.95);
        assert!(hi <= truth.density_cap[c] + 1e-6);
    }
}

#[test]
fn one_channel_output_is_one_channel() {
    let spec = NegSpec {
        channels: 1,
        border: [4, 4, 4, 4],
        ..NegSpec::new(63, 40, [0.6, 0.4, 0.2])
    };
    let t = parse(negative(&spec));
    assert_eq!(t.channels, 1);
    let p = t.px(0, 0);
    assert_eq!(p.len(), 1);
    assert!((f64::from(p[0]) - 0.6 * 65535.0).abs() < 400.0);
}

#[test]
fn sprocket_holes_sit_in_long_edge_borders_at_full_scale() {
    let spec = NegSpec {
        border: [0, 20, 0, 20],
        holder: Holder::Open(4),
        sprockets: true,
        bare: 1.0,
        ..NegSpec::new(300, 120, [0.6, 0.4, 0.2])
    };
    let truth = spec.truth();
    assert!(truth.holes.len() >= 2 * 10, "{}", truth.holes.len());
    let t = parse(negative(&spec));
    for hole in &truth.holes {
        // Inside a long-edge border band, inside the holder margin.
        let top = hole.y1 <= 24;
        let bottom = hole.y0 >= 120 - 24;
        assert!(top || bottom, "{hole:?}");
        assert!(hole.x0 >= 4 && hole.x1 <= 296);
        for y in hole.y0..hole.y1 {
            for x in hole.x0..hole.x1 {
                assert_eq!(truth.region(x, y), Region::Hole);
                assert_eq!(t.px(x, y), vec![65535; 3]);
            }
        }
    }
    // Pitch proportions of 35 mm: pitch 0.864 t = 17, hole 10 x 7 for t = 20.
    let (a, b) = (truth.holes[0], truth.holes[1]);
    assert_eq!((a.x1 - a.x0, a.y1 - a.y0), (10, 7));
    assert_eq!(b.x0 - a.x0, 17);
    assert_eq!(truth.region(150, 60), Region::Picture);
}

#[test]
fn portrait_strip_has_run_off_overlapping_frames() {
    let spec = NegSpec {
        border: [4, 0, 4, 0],
        frames: 3,
        overlap: 20,
        noise: 0.0,
        scene: Scene::Flat(0.1),
        ..NegSpec::new(56, 175, [0.6, 0.4, 0.2])
    };
    let truth = spec.truth();
    assert!(!truth.along_x);
    assert_eq!(truth.frames.len(), 3);
    assert!(truth.frames[0].start < 0);
    assert!(truth.frames[2].end > 175);
    for k in 0..2 {
        // Neighbours overlap by `overlap` (rounding: a pixel either way).
        let o = truth.frames[k].end - truth.frames[k + 1].start;
        assert!((19..=21).contains(&o), "{o}");
    }
    // Flat 0.1 is density gamma log10(0.1 / 0.005) per frame; where two
    // frames overlap their light adds (0.2).
    let mid = (truth.frames[1].start + 3) as u32;
    let single = truth.density_at(10, 5).unwrap();
    let both = truth.density_at(10, mid).unwrap();
    for c in 0..3 {
        assert!((single[c] - spec.gamma[c] * 20f32.log10()).abs() < 1e-5);
        assert!((both[c] - spec.gamma[c] * 40f32.log10()).abs() < 1e-5);
    }
    // Borders on the long edges only.
    assert_eq!(truth.region(2, 100), Region::Border);
    assert_eq!(truth.region(10, 0), Region::Picture);
}

#[test]
fn frame_only_is_the_picture_cut_out_byte_for_byte() {
    // Bare light below full scale (with noise) around it.
    let spec = NegSpec {
        holder: Holder::Open(10),
        border: [12, 12, 12, 12],
        frames: 2,
        overlap: 6,
        ..NegSpec::new(160, 128, [0.3, 0.2, 0.1])
    };
    let cut = spec.frame_only();
    let (full, small) = (parse(negative(&spec)), parse(negative(&cut)));
    let p = spec.truth().picture;
    assert_eq!((small.width, small.height), (p.x1 - p.x0, p.y1 - p.y0));
    for y in 0..small.height {
        for x in 0..small.width {
            assert_eq!(full.px(p.x0 + x, p.y0 + y), small.px(x, y), "{x},{y}");
        }
    }
}

#[test]
fn simple_scenes() {
    let base = [0.6, 0.4, 0.2];
    let make = |scene| NegSpec {
        scene,
        noise: 0.0,
        ..NegSpec::new(64, 64, base)
    };
    // Black: no exposure, the picture is the base.
    let t = make(Scene::Black).truth();
    assert_eq!(t.scene_density, [(0.0, 0.0); 3]);
    assert_eq!(t.counts_at(5, 5), [39321, 26214, 13107]);
    // White: L = 1, density gamma log10(200) (under the cap here): dense.
    let t = make(Scene::White).truth();
    let gamma = [0.55f32, 0.65, 0.75];
    for c in 0..3 {
        let (lo, hi) = t.scene_density[c];
        assert_eq!(lo, hi);
        assert!((hi - 200f32.log10() * gamma[c]).abs() < 1e-4, "{c}: {hi}");
        assert!(hi <= t.density_cap[c] + 1e-6);
    }
    // Flat and single colour.
    let t = make(Scene::Flat(0.1)).truth();
    let d = t.density_at(3, 3).unwrap();
    assert!((d[1] - 0.65 * 20f32.log10()).abs() < 1e-5);
    let t = make(Scene::Single([1.0, 0.1, 0.005])).truth();
    let d = t.density_at(3, 3).unwrap();
    assert!(d[2] == 0.0 && d[1] > 0.0 && d[0] > d[1]);
    // Fog: a narrow density range.
    let t = make(Scene::Fog).truth();
    let (lo, hi) = t.scene_density[1];
    assert!(hi - lo < 0.2 && hi > 0.1);
}

#[test]
fn strip_streams_to_a_file_same_bytes() {
    // A six-frame 35 mm strip at small size: same code path as full size.
    let spec = NegSpec {
        border: [0, 60, 0, 60],
        sprockets: true,
        frames: 6,
        overlap: 40,
        ..NegSpec::new(2900, 300, [0.3, 0.2, 0.1])
    };
    assert!(spec.truth().holes.len() > 100);
    let dir = std::env::temp_dir().join(format!("pe-testkit-neg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("strip.tif");
    negative_to_file(&spec, &path).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), spec.file_len());
    assert_eq!(std::fs::read(&path).unwrap(), negative(&spec));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The full-size six-frame 35 mm strip, 29,000 x 3,000 (about 520 MB).
#[test]
#[ignore = "large: run by hand"]
fn full_size_35mm_strip_to_file() {
    let spec = NegSpec {
        border: [0, 471, 0, 471],
        holder: Holder::Open(10),
        sprockets: true,
        frames: 6,
        overlap: 150,
        bare: 1.0,
        ..NegSpec::new(29_000, 3_000, [0.6, 0.4, 0.2])
    };
    let dir = std::env::temp_dir().join(format!("pe-testkit-big-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("strip35.tif");
    negative_to_file(&spec, &path).unwrap();
    let len = std::fs::metadata(&path).unwrap().len();
    assert_eq!(len, spec.file_len());
    assert!(len > 520_000_000 && len < 530_000_000, "{len}");
    std::fs::remove_dir_all(&dir).unwrap();
}
