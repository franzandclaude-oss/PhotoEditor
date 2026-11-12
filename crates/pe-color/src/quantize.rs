//! The last step: `f32` in 0..=1 down to 8-bit or 16-bit integers.

/// How far the dither noise stops short of half a step. A value that is
/// already exact in 8 bits can arrive a hair off (float rounding in the
/// colour conversion before it); this margin keeps such a value from being
/// tipped over to its neighbour.
const DITHER_MARGIN: f32 = 1.0 / 1024.0;

/// Noise for one pixel, uniform in (−0.5, +0.5) of one 8-bit step. It depends
/// only on where the pixel is, so tiles and row bands join invisibly and the
/// result is the same on every run.
fn dither_noise(x: u32, row: u32) -> f32 {
    // The splitmix64 finishing mix: every input bit affects every output bit.
    let mut z = (u64::from(row) << 32) | u64::from(x);
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    // The top 24 bits, centred on the middle of each of 2^24 slots. The half
    // added here is not exactly representable in f32 once the integer
    // reaches 2^23, so those sums are rounded to a whole number. That is
    // harmless: the noise still stays within ±0.4995 of a step and its mean
    // is off by less than 0.001 of a step.
    let unit = ((z >> 40) as f32 + 0.5) / 16_777_216.0;
    (unit - 0.5) * (1.0 - 2.0 * DITHER_MARGIN)
}

/// Quantises to 8 bits with dither.
///
/// `src` and `dst` hold `channels` interleaved values per pixel. `x0` is the
/// column of the first pixel and `row` is its row. All channels of a pixel
/// share one noise value, so a neutral grey stays neutral. Out-of-range input
/// is clamped to 0..=255.
///
/// # Panics
/// If `channels` is 0 or the slices are not the same whole number of pixels.
pub fn quantize_u8(src: &[f32], dst: &mut [u8], x0: u32, row: u32, channels: u32) {
    let channels = channels as usize;
    assert!(channels > 0, "channels must be at least 1");
    assert_eq!(
        src.len(),
        dst.len(),
        "source and destination lengths differ"
    );
    assert_eq!(src.len() % channels, 0, "not a whole number of pixels");

    let pixels = src
        .chunks_exact(channels)
        .zip(dst.chunks_exact_mut(channels));
    for (i, (s, d)) in pixels.enumerate() {
        let noise = dither_noise(x0.wrapping_add(i as u32), row);
        for (s, d) in s.iter().zip(d) {
            let v = (s * 255.0 + noise).clamp(0.0, 255.0);
            // `as` truncates, so adding a half rounds to nearest. NaN gives 0.
            *d = (v + 0.5) as u8;
        }
    }
}

/// Quantises to 16 bits: rounded to nearest, no dither. Out-of-range input is
/// clamped to 0..=65535.
///
/// # Panics
/// If the slices differ in length.
pub fn quantize_u16(src: &[f32], dst: &mut [u16]) {
    assert_eq!(
        src.len(),
        dst.len(),
        "source and destination lengths differ"
    );
    for (s, d) in src.iter().zip(dst) {
        *d = (s.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
    }
}
