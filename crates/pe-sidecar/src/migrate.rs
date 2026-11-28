//! Reading the sidecars of earlier formats into the current one.
//!
//! Format 1 kept a copy of a custom profile in every version that used it;
//! its fields are otherwise those of format 2. Format 2 is format 3 without
//! the tone settings. Format 3 is format 4 without the film ticks, the
//! conversion and the trim. Each is read straight into its own shape, never
//! through a general JSON tree, and through the same bounded lists as the
//! current format.
//!
//! Decision 200: format 4 only *adds* fields, each with a default, and each
//! is reset when an older format is read (whatever the file holds under that
//! name), so reading format 3 through the current shape is safe and no
//! frozen format 3 shape is kept. The rule applies again whenever a format
//! changes or removes an existing field: reading the older format then
//! needs a shape of its own.

use crate::Sidecar;
use crate::format::{FORMAT_VERSION, Stored, Version};
use pe_engine::Tone;

/// The sidecar that format `from` wrote as `json`, in the current format.
/// `None` if it does not read as that format, or there is no such format
/// to read. The caller has already refused anything newer than
/// [`FORMAT_VERSION`] and reads the current format itself.
///
/// Neither format 1 nor format 2 had tone settings, so every version of
/// those has the default tone, whatever the file holds under that name.
/// Formats 1 to 3 had no film ticks, conversion or trim, so every version
/// of them has the defaults of those too.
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
            let mut sidecar = stored.into_sidecar(versions);
            reset_tone(&mut sidecar);
            sidecar
        }
        2 => {
            // Format 2's own reading: the profile table's checks and the
            // bounded lists are the current format's.
            let mut sidecar: Sidecar = serde_json::from_slice(json).ok()?;
            if sidecar.format_version != 2 {
                return None;
            }
            reset_tone(&mut sidecar);
            sidecar
        }
        3 => {
            let sidecar: Sidecar = serde_json::from_slice(json).ok()?;
            if sidecar.format_version != 3 {
                return None;
            }
            sidecar
        }
        _ => return None,
    };
    for version in &mut sidecar.versions {
        let doc = &mut version.doc;
        doc.conversion = None;
        doc.geometry.trim = None;
        doc.film.redscale = false;
        doc.film.cross_processed = false;
    }
    sidecar.format_version = FORMAT_VERSION;
    Some(sidecar)
}

/// Formats 1 and 2 had no tone settings.
fn reset_tone(sidecar: &mut Sidecar) {
    for version in &mut sidecar.versions {
        version.doc.tone = Tone::default();
    }
}
