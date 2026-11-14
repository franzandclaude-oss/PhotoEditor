//! Structural limits checked when a file is opened, before anything is
//! allocated from a size the file declares.

/// Longest side of a page, in pixels. The widest sample scan is 23,651 px.
pub const MAX_SIDE: u32 = 100_000;
/// Most pixels in a page. The largest expected scan is about 40 MP.
pub const MAX_PIXELS: u64 = 500_000_000;
/// Most pages in a file. SilverFast writes at most 3.
pub const MAX_PAGES: usize = 16;
/// Largest single metadata value (ICC profile, XMP packet), in bytes.
pub const MAX_TAG_BYTES: usize = 64 << 20;
/// 12-bit LZW cannot expand its input by more than this factor.
pub const MAX_LZW_EXPANSION: u64 = 4096;
/// Largest decoded size of one LZW strip, in bytes. A strip is decoded
/// whole, so this bounds what one read can make the reader hold. The largest
/// expected scan is about 240 MB in all.
pub const MAX_LZW_STRIP_BYTES: u64 = 1 << 30;
