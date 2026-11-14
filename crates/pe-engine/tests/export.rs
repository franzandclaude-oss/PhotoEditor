//! Resizing and exporting (plan, Task 11).

#![allow(clippy::unwrap_used)]

use pe_engine::{EngineError, Resizer};

/// Runs `rows` through a resizer and collects what comes out.
fn resize(
    src: (u32, u32),
    dst: (u32, u32),
    channels: u8,
    row: impl Fn(u32) -> Vec<f32>,
) -> Vec<Vec<f32>> {
    let mut r = Resizer::new(src.0, src.1, dst.0, dst.1, channels).unwrap();
    let mut out = Vec::new();
    for y in 0..src.1 {
        r.push_row(&row(y), &mut |done| out.push(done.to_vec()));
    }
    r.finish(&mut |done| out.push(done.to_vec()));
    out
}

#[test]
fn resize_identity_is_exact() {
    let row = |y: u32| {
        (0..40 * 3)
            .map(|i| (i as f32 * 0.013 + y as f32 * 0.7).sin())
            .collect()
    };
    let out = resize((40, 25), (40, 25), 3, row);
    assert_eq!(out.len(), 25);
    for (y, got) in out.iter().enumerate() {
        assert_eq!(*got, row(y as u32));
    }
}

#[test]
fn resize_keeps_flat_field_flat() {
    for dst in [(333, 233), (1500, 1050)] {
        let out = resize((1000, 700), dst, 3, |_| vec![0.37; 3000]);
        assert_eq!(out.len(), dst.1 as usize);
        for row in &out {
            assert_eq!(row.len(), dst.0 as usize * 3);
            for v in row {
                assert!((v - 0.37).abs() < 1e-5, "{v} for {dst:?}");
            }
        }
    }
}

#[test]
fn resize_emits_exact_row_count() {
    for (src, dst) in [
        ((100, 77), (31, 13)),
        ((100, 77), (100, 300)),
        ((5, 1), (9, 1)),
        ((1, 9), (1, 2)),
        ((300, 3), (3, 300)),
    ] {
        let out = resize(src, dst, 1, |_| vec![0.5; src.0 as usize]);
        assert_eq!(out.len(), dst.1 as usize, "{src:?} → {dst:?}");
        assert!(out.iter().all(|r| r.len() == dst.0 as usize));
    }
}

#[test]
fn resizer_keeps_overshoot() {
    // A step from 0 to 1 in the middle of each row, enlarged.
    let row = |_| (0..64).map(|x| if x < 32 { 0.0 } else { 1.0 }).collect();
    let out = resize((64, 8), (200, 8), 1, row);
    let all: Vec<f32> = out.concat();
    assert!(all.iter().any(|v| *v < -0.01), "no undershoot");
    assert!(all.iter().any(|v| *v > 1.01), "no overshoot");
}

#[test]
fn resizer_refuses_a_zero_side() {
    for (sw, sh, dw, dh) in [(0, 5, 5, 5), (5, 0, 5, 5), (5, 5, 0, 5), (5, 5, 5, 0)] {
        assert!(matches!(
            Resizer::new(sw, sh, dw, dh, 3),
            Err(EngineError::BadExportSize(_))
        ));
    }
}
