//! Reading the sidecars of earlier formats into the current one.
//!
//! Format 1 kept a copy of a custom profile in every version that used it;
//! its fields are otherwise those of format 2. It is read straight into its
//! own shape, never through a general JSON tree.

use crate::Sidecar;
use crate::format::{FORMAT_VERSION, Stored, Version};

/// The sidecar that format `from` wrote as `json`, in the current format.
/// `None` if it does not read as that format, or there is no such format
/// to read. The caller has already refused anything newer than
/// [`FORMAT_VERSION`] and reads the current format itself.
pub(crate) fn read_older(json: &[u8], from: u32) -> Option<Sidecar> {
    debug_assert!(from < FORMAT_VERSION);
    match from {
        1 => {
            let stored: Stored<Version> = serde_json::from_slice(json).ok()?;
            // Format 1 had no table.
            if !stored.profiles.is_empty() || stored.format_version != 1 {
                return None;
            }
            let mut stored = stored;
            let versions = std::mem::take(&mut stored.versions);
            Some(stored.into_sidecar(versions))
        }
        _ => None,
    }
}
