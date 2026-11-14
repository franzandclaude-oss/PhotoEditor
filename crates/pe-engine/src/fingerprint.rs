//! A fast fingerprint of a scan file: a heuristic with stated limits.
//!
//! It hashes about 4 MiB of the file wherever the file's size: the first
//! MiB, the last MiB and 32 blocks of 64 KiB spread evenly over what lies
//! between. A change that keeps the length and touches none of those places
//! is not seen; the whole-file hash (`hash_source`) is what sees it.

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Seek, SeekFrom};

const EDGE: u64 = 1 << 20;
const BLOCK: u64 = 64 * 1024;
const BLOCKS: u64 = 32;
/// Files shorter than this are hashed whole.
const SAMPLED_FROM: u64 = 4 << 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fingerprint {
    pub file_len: u64,
    pub width: u32,
    pub height: u32,
    /// blake3, in hex, of the sampled parts of the file in file order.
    pub sample_hash: String,
}

/// The sample hash of a file of `len` bytes.
pub(crate) fn sample_hash<R: Read + Seek>(reader: &mut R, len: u64) -> io::Result<String> {
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; BLOCK as usize];
    let mut feed = |start: u64, count: u64| -> io::Result<()> {
        reader.seek(SeekFrom::Start(start))?;
        let mut left = count;
        while left > 0 {
            let n = left.min(BLOCK) as usize;
            reader.read_exact(&mut buf[..n])?;
            hasher.update(&buf[..n]);
            left -= n as u64;
        }
        Ok(())
    };
    if len < SAMPLED_FROM {
        feed(0, len)?;
    } else {
        feed(0, EDGE)?;
        // At least 2 MiB, so the 32 blocks never overlap the edges.
        let middle_len = len - 2 * EDGE;
        for i in 0..BLOCKS {
            feed(EDGE + i * (middle_len - BLOCK) / (BLOCKS - 1), BLOCK)?;
        }
        feed(len - EDGE, EDGE)?;
    }
    Ok(hasher.finalize().to_hex().to_string())
}
