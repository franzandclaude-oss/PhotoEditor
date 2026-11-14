#![allow(clippy::unwrap_used)]
use pe_color::{Ch, IccProfile, ToWorking};
use pe_engine::{Linearizer, Progress, Raster, ScanMemory, build_reduced, reduced_bytes_needed};
use pe_io::{SampleDepth, Samples};
use std::sync::atomic::AtomicBool;

// Start with the committed Adobe RGB matrix profile and give its three
// channels independent ICC parametric tone curves. No external fixture.
fn profile_with_curves(gammas: [f64; 3]) -> IccProfile {
    let mut bytes = IccProfile::adobe_rgb().bytes().to_vec();
    let count = u32::from_be_bytes(bytes[128..132].try_into().unwrap()) as usize;
    for (tag, gamma) in [b"rTRC", b"gTRC", b"bTRC"].into_iter().zip(gammas) {
        let entry = (0..count)
            .map(|i| 132 + i * 12)
            .find(|&at| &bytes[at..at + 4] == tag)
            .unwrap();
        let offset = bytes.len() as u32;
        let mut curve = b"para\0\0\0\0\0\0\0\0".to_vec();
        curve.extend_from_slice(&((gamma * 65536.0).round() as i32).to_be_bytes());
        bytes.extend_from_slice(&curve);
        bytes[entry + 4..entry + 8].copy_from_slice(&offset.to_be_bytes());
        bytes[entry + 8..entry + 12].copy_from_slice(&(curve.len() as u32).to_be_bytes());
    }
    let len = bytes.len() as u32;
    bytes[..4].copy_from_slice(&len.to_be_bytes());
    bytes[84..100].fill(0); // no claimed ICC profile ID after modifying it
    IccProfile::from_bytes(&bytes).unwrap()
}

fn verify_linear_average(gammas: [f64; 3]) {
    let profile = profile_with_curves(gammas);
    let to = ToWorking::new(&profile, Ch::Rgb).unwrap();
    let mem = ScanMemory::new(1 << 20);
    let mut grant = mem.reserve(1024 * 2 * 3 * 2).unwrap();
    let mut raster = Raster::alloc(1024, 2, 3, SampleDepth::U16, &mut grant).unwrap();
    let Samples::U16(pixels) = &mut raster.samples else {
        panic!("fixture depth");
    };
    for y in 0..2 {
        for x in 0..1024 {
            let v = if (x + y) % 2 == 0 { 0 } else { 65535 };
            pixels[(y * 1024 + x) * 3..][..3].fill(v);
        }
    }
    let mut original = [0f32; 12];
    to.apply_u16(
        &[0, 0, 0, 65535, 65535, 65535, 65535, 65535, 65535, 0, 0, 0],
        &mut original,
    );
    let expected: Vec<f32> = (0..3)
        .map(|c| (0..4).map(|p| original[p * 3 + c]).sum::<f32>() / 4.0)
        .collect();
    let grant = mem
        .reserve(reduced_bytes_needed(1024, 2, 3, SampleDepth::U16).unwrap())
        .unwrap();
    let cancel = AtomicBool::new(false);
    let reduced = build_reduced(
        &raster,
        &Linearizer::from_profile(&profile),
        profile.hash(),
        grant,
        &Progress {
            cancel: &cancel,
            report: &|_| {},
        },
    )
    .unwrap();
    let Samples::U16(averaged) = &reduced.levels[0].samples else {
        panic!("fixture depth");
    };
    let mut actual = [0f32; 3];
    to.apply_u16(&averaged[..3], &mut actual);
    eprintln!(
        "expected linear average={expected:?}; actual={actual:?}; encoded={:?}",
        &averaged[..3]
    );
    for c in 0..3 {
        assert!(
            (actual[c] - expected[c]).abs() < 0.002,
            "channel {c} has a visible colour error after reduction"
        );
    }
}

#[test]
fn equal_curve_control_is_averaged_in_linear_light() {
    verify_linear_average([2.2, 2.2, 2.2]);
}

#[test]
fn matrix_profile_with_unequal_curves_is_averaged_in_linear_light() {
    verify_linear_average([1.8, 2.2, 2.6]);
}

// ---- Added with the R5-M1 fix: 8-bit samples and odd edges, as the review
// asked. Each output pixel of the first reduced level must be the average,
// in linear light, of the source pixels it covers.

fn check_reduced_pixel(gammas: [f64; 3], depth: SampleDepth, w: u32, h: u32, out: (usize, usize)) {
    let profile = profile_with_curves(gammas);
    let to = ToWorking::new(&profile, Ch::Rgb).unwrap();
    let (wu, hu) = (w as usize, h as usize);
    // A colour pattern, so the three channels differ from each other.
    let value = |x: usize, y: usize, c: usize| -> u16 {
        let k = (x * 7 + y * 13 + c * 5) % 4;
        [0u16, 9000, 30000, 65535][k]
    };
    let mem = ScanMemory::new(1 << 22);
    let bytes = match depth {
        SampleDepth::U8 => 1,
        SampleDepth::U16 => 2,
    };
    let mut grant = mem.reserve((wu * hu * 3 * bytes) as u64).unwrap();
    let mut raster = Raster::alloc(w, h, 3, depth, &mut grant).unwrap();
    for y in 0..hu {
        for x in 0..wu {
            for c in 0..3 {
                let v = value(x, y, c);
                match &mut raster.samples {
                    Samples::U8(p) => p[(y * wu + x) * 3 + c] = (v >> 8) as u8,
                    Samples::U16(p) => p[(y * wu + x) * 3 + c] = v,
                }
            }
        }
    }
    let linear_of = |x: usize, y: usize| -> [f32; 3] {
        let mut o = [0f32; 3];
        match &raster.samples {
            Samples::U8(p) => to.apply_u8(&p[(y * wu + x) * 3..][..3], &mut o),
            Samples::U16(p) => to.apply_u16(&p[(y * wu + x) * 3..][..3], &mut o),
        }
        o
    };
    let (ox, oy) = out;
    let mut expected = [0f32; 3];
    let mut n = 0.0f32;
    for y in 2 * oy..(2 * oy + 2).min(hu) {
        for x in 2 * ox..(2 * ox + 2).min(wu) {
            let l = linear_of(x, y);
            for c in 0..3 {
                expected[c] += l[c];
            }
            n += 1.0;
        }
    }
    expected.iter_mut().for_each(|e| *e /= n);

    let grant = mem
        .reserve(reduced_bytes_needed(w, h, 3, depth).unwrap())
        .unwrap();
    let cancel = AtomicBool::new(false);
    let reduced = build_reduced(
        &raster,
        &Linearizer::from_profile(&profile),
        profile.hash(),
        grant,
        &Progress {
            cancel: &cancel,
            report: &|_| {},
        },
    )
    .unwrap();
    let level = &reduced.levels[0];
    let at = (oy * level.width as usize + ox) * 3;
    let mut actual = [0f32; 3];
    match &level.samples {
        Samples::U8(p) => to.apply_u8(&p[at..][..3], &mut actual),
        Samples::U16(p) => to.apply_u16(&p[at..][..3], &mut actual),
    }
    // One 8-bit step near white is about 0.009 in linear light.
    let tolerance = match depth {
        SampleDepth::U8 => 0.012,
        SampleDepth::U16 => 0.002,
    };
    for c in 0..3 {
        assert!(
            (actual[c] - expected[c]).abs() < tolerance,
            "{depth:?} {w}x{h} pixel {out:?} channel {c}: expected {expected:?}, got {actual:?}"
        );
    }
}

#[test]
fn unequal_curves_are_averaged_in_linear_light_in_8_bit() {
    check_reduced_pixel([1.8, 2.2, 2.6], SampleDepth::U8, 1024, 2, (3, 0));
}

#[test]
fn unequal_curves_are_averaged_in_linear_light_at_odd_edges() {
    for depth in [SampleDepth::U8, SampleDepth::U16] {
        // The last column has no right-hand neighbour, the last row none below.
        check_reduced_pixel([1.8, 2.2, 2.6], depth, 1025, 3, (512, 0));
        check_reduced_pixel([1.8, 2.2, 2.6], depth, 1025, 3, (0, 1));
        check_reduced_pixel([1.8, 2.2, 2.6], depth, 1025, 3, (512, 1));
    }
}
