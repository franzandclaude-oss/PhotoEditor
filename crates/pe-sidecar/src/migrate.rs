//! Reading the sidecars of earlier formats into the current one.
//!
//! Format 1 kept a copy of a custom profile in every version that used it;
//! its fields are otherwise those of format 2. Format 2 is format 3 without
//! the tone settings. Each is read straight into its own shape, never
//! through a general JSON tree, and through the same bounded lists as the
//! current format.

use crate::Sidecar;
use crate::format::{FORMAT_VERSION, Stored, Version};
use pe_engine::Tone;

/// The sidecar that format `from` wrote as `json`, in the current format.
/// `None` if it does not read as that format, or there is no such format
/// to read. The caller has already refused anything newer than
/// [`FORMAT_VERSION`] and reads the current format itself.
///
/// Neither format 1 nor format 2 had tone settings, so every version has
/// the default tone, whatever the file holds under that name.
pub(crate) fn read_older(json: &[u8], from: u32) -> Option<Sidecar> {
    debug_assert!(from < FORMAT_VERSION);
    let mut sidecar = match from {
        1 => {
            let stored: Stored<Version> = serde_json::from_slice(json).ok()?;
            // Format 1 had no table.
            if !stored.profiles.is_empty() || stored.format_version != 1 {
                return None;
            }
            let mut stored = stored;
            let versions = std::mem::take(&mut stored.versions);
            stored.into_sidecar(versions)
        }
        2 => {
            // Format 2's own reading: the profile table's checks and the
            // bounded lists are the current format's.
            let mut sidecar: Sidecar = serde_json::from_slice(json).ok()?;
            if sidecar.format_version != 2 {
                return None;
            }
            sidecar.format_version = FORMAT_VERSION;
            sidecar
        }
        _ => return None,
    };
    for version in &mut sidecar.versions {
        version.doc.tone = Tone::default();
    }
    Some(sidecar)
}
