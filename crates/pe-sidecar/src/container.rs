//! The check every container passes before the zip reader sees it (R5-M3).
//!
//! The zip reader builds its index of the container's entries as it is
//! opened, sized by what the container declares, so its own limits come too
//! late. This reads the end of the container and its central directory
//! directly, within fixed limits, and refuses anything our writer would
//! not have made: more than [`MAX_ZIP_ENTRIES`] entries, a directory over
//! [`MAX_CENTRAL_DIRECTORY_BYTES`], counts, sizes and offsets that do not
//! agree with each other or with the records actually there, a name over
//! [`MAX_ENTRY_NAME_BYTES`], or the same name twice. ZIP64 is read, since
//! the writer uses it past 65,535 entries.
//!
//! Every number is checked before it is used to seek or to size a buffer.

use crate::format::{MAX_CENTRAL_DIRECTORY_BYTES, MAX_ENTRY_NAME_BYTES, MAX_ZIP_ENTRIES};
use std::collections::HashSet;
use std::io::{self, Read, Seek, SeekFrom};

const EOCD_SIGNATURE: u32 = 0x0605_4b50;
const EOCD_LEN: u64 = 22;
const MAX_COMMENT: u64 = 0xFFFF;
const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
const ZIP64_LOCATOR_LEN: u64 = 20;
const ZIP64_EOCD_SIGNATURE: u32 = 0x0606_4b50;
/// The ZIP64 record's fixed part, after its signature and size field.
const ZIP64_EOCD_FIXED: u64 = 44;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const CENTRAL_FIXED: usize = 46;

/// What the end of the container says about its central directory.
struct Directory {
    entries: u64,
    size: u64,
    offset: u64,
    /// Where the directory must end: the start of the end records.
    ends_at: u64,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

fn read_at<R: Read + Seek>(reader: &mut R, at: u64, len: usize) -> io::Result<Vec<u8>> {
    reader.seek(SeekFrom::Start(at))?;
    let mut bytes = vec![0; len];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// `Ok(true)` if the container may be handed to the zip reader, `Ok(false)`
/// if it must be refused as damaged, `Err` if it could not be read. Leaves
/// the reader at the start.
pub(crate) fn check<R: Read + Seek>(reader: &mut R) -> io::Result<bool> {
    let verdict = match directory(reader)? {
        Some(dir) => records_agree(reader, &dir)?,
        None => false,
    };
    reader.seek(SeekFrom::Start(0))?;
    Ok(verdict)
}

/// Reads the end records. `None` if they are missing, inconsistent or over
/// the limits.
fn directory<R: Read + Seek>(reader: &mut R) -> io::Result<Option<Directory>> {
    let len = reader.seek(SeekFrom::End(0))?;
    if len < EOCD_LEN {
        return Ok(None);
    }
    // The end record sits in the last 22 bytes plus at most a 64 KiB comment.
    let tail_len = len.min(EOCD_LEN + MAX_COMMENT);
    let tail_start = len - tail_len;
    let tail = read_at(reader, tail_start, tail_len as usize)?;
    // The last signature whose record, with its comment, ends exactly at the
    // end of the file.
    let found = (0..=tail.len() - EOCD_LEN as usize).rev().find(|&at| {
        u32_at(&tail, at) == Some(EOCD_SIGNATURE)
            && u16_at(&tail, at + 20)
                .is_some_and(|comment| at + EOCD_LEN as usize + usize::from(comment) == tail.len())
    });
    let Some(at) = found else {
        return Ok(None);
    };
    let eocd = &tail[at..];
    let eocd_pos = tail_start + at as u64;
    let field16 = |n| u16_at(eocd, n).map_or(0, u64::from);
    let field32 = |n| u32_at(eocd, n).map_or(0, u64::from);
    let (disk, dir_disk) = (field16(4), field16(6));
    let (on_disk, total) = (field16(8), field16(10));
    let (size, offset) = (field32(12), field32(16));
    if disk != 0 || dir_disk != 0 || on_disk != total {
        return Ok(None);
    }

    // A ZIP64 locator, if there is one, sits just before the end record.
    let locator = match eocd_pos.checked_sub(ZIP64_LOCATOR_LEN) {
        Some(start) => {
            let bytes = read_at(reader, start, ZIP64_LOCATOR_LEN as usize)?;
            (u32_at(&bytes, 0) == Some(ZIP64_LOCATOR_SIGNATURE)).then_some((start, bytes))
        }
        None => None,
    };
    let Some((locator_pos, locator)) = locator else {
        return Ok(Some(Directory {
            entries: total,
            size,
            offset,
            ends_at: eocd_pos,
        }));
    };
    let (Some(record_disk), Some(record_pos), Some(disks)) = (
        u32_at(&locator, 4),
        u64_at(&locator, 8),
        u32_at(&locator, 16),
    ) else {
        return Ok(None);
    };
    if record_disk != 0 || disks != 1 || record_pos >= locator_pos {
        return Ok(None);
    }
    let record_len = locator_pos - record_pos;
    if !(12 + ZIP64_EOCD_FIXED..=12 + ZIP64_EOCD_FIXED + MAX_COMMENT).contains(&record_len) {
        return Ok(None);
    }
    let record = read_at(reader, record_pos, record_len as usize)?;
    let fields = (
        u32_at(&record, 0),
        u64_at(&record, 4),
        u32_at(&record, 16),
        u32_at(&record, 20),
        u64_at(&record, 24),
        u64_at(&record, 32),
        u64_at(&record, 40),
        u64_at(&record, 48),
    );
    let (
        Some(ZIP64_EOCD_SIGNATURE),
        Some(declared_len),
        Some(0),
        Some(0),
        Some(on_disk64),
        Some(total64),
        Some(size64),
        Some(offset64),
    ) = fields
    else {
        return Ok(None);
    };
    // The record says how long it is: it must reach the locator exactly.
    // Each classic field is either saturated or the same as its ZIP64 one.
    let agrees = |classic: u64, saturated: u64, wide: u64| classic == saturated || classic == wide;
    let consistent = declared_len.checked_add(12) == Some(record_len)
        && on_disk64 == total64
        && agrees(total, 0xFFFF, total64)
        && agrees(size, 0xFFFF_FFFF, size64)
        && agrees(offset, 0xFFFF_FFFF, offset64);
    Ok(consistent.then_some(Directory {
        entries: total64,
        size: size64,
        offset: offset64,
        ends_at: record_pos,
    }))
}

/// Within the limits, and the directory's records are exactly what the end
/// records declare: the right number, filling the directory, each name at
/// most [`MAX_ENTRY_NAME_BYTES`] and none twice.
fn records_agree<R: Read + Seek>(reader: &mut R, dir: &Directory) -> io::Result<bool> {
    let within = dir.entries <= MAX_ZIP_ENTRIES as u64
        && dir.size <= MAX_CENTRAL_DIRECTORY_BYTES
        && dir.offset.checked_add(dir.size) == Some(dir.ends_at);
    if !within {
        return Ok(false);
    }
    let bytes = read_at(reader, dir.offset, dir.size as usize)?;
    let mut names: HashSet<&[u8]> = HashSet::new();
    let mut at = 0usize;
    let mut count = 0u64;
    while at < bytes.len() {
        let header = (
            u32_at(&bytes, at),
            u16_at(&bytes, at + 28),
            u16_at(&bytes, at + 30),
            u16_at(&bytes, at + 32),
        );
        let (Some(CENTRAL_SIGNATURE), Some(name_len), Some(extra_len), Some(comment_len)) = header
        else {
            return Ok(false);
        };
        let name_len = usize::from(name_len);
        if name_len > MAX_ENTRY_NAME_BYTES {
            return Ok(false);
        }
        let name_start = at + CENTRAL_FIXED;
        let next = name_start + name_len + usize::from(extra_len) + usize::from(comment_len);
        let Some(name) = bytes.get(name_start..name_start + name_len) else {
            return Ok(false);
        };
        if next > bytes.len() || !names.insert(name) {
            return Ok(false);
        }
        count += 1;
        if count > dir.entries {
            return Ok(false);
        }
        at = next;
    }
    Ok(count == dir.entries)
}

/// [`check`] on a container held in memory. For tests.
#[doc(hidden)]
pub fn container_is_acceptable(bytes: &[u8]) -> bool {
    check(&mut io::Cursor::new(bytes)).unwrap_or(false)
}
