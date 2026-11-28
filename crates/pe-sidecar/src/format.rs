//! What a sidecar holds, and the rules every sidecar must satisfy.
//!
//! The names of the fields are the file format. A field added later takes
//! its default when an older file lacks it.
//!
//! Format 2 keeps each distinct custom profile once, in a `profiles` table
//! beside the versions: a version that uses one names its place in the
//! table (`profile`) and holds an empty `icc_base64`. Format 1 kept a copy
//! in every version. Format 3 is format 2 with the tone settings in each
//! version's edit document (`doc.tone`). Files of formats 1 and 2 are read
//! by [`crate::migrate`].

use crate::SidecarError;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use pe_color::IccProfile;
use pe_engine::{ConversionError, EditDoc, Fingerprint, InputProfileChoice, bounded};
use pe_io::ExportMeta;
use serde::{Deserialize, Deserializer, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const FORMAT_VERSION: u32 = 4;

/// The most `edit.json` may hold, stored or when read.
pub const MAX_EDIT_JSON_BYTES: u64 = 16 << 20;
/// The highest `save_count` a sidecar may hold. Nothing real comes near it
/// (a save every millisecond would take 285,000 years), so a file that
/// claims more is damaged or made up. Kept far below `u64::MAX` so that
/// counting on from any valid file can never wrap.
pub const MAX_SAVE_COUNT: u64 = (1 << 53) - 1;
/// The most `preview.jpg` may hold.
pub const MAX_PREVIEW_BYTES: u64 = 4 << 20;
/// The most entries the container may list: room for stage 4's heal patches.
pub const MAX_ZIP_ENTRIES: usize = 100_000;
/// The most the container's central directory may take (R5-M3). 100,000
/// entries named like `heals/<32 hex digits>.png` take under 10 MiB.
pub const MAX_CENTRAL_DIRECTORY_BYTES: u64 = 16 << 20;
/// The longest name an entry may have, in bytes.
pub const MAX_ENTRY_NAME_BYTES: usize = 512;

const MAX_VERSIONS: usize = 1000;
/// The most earlier lineages a set of edits remembers replacing. *Start
/// again* lets the oldest go once there are this many.
pub const MAX_SUPERSEDES: usize = 1000;
const MAX_NAME_CHARS: usize = 200;
/// The most a stored custom profile may be once decoded.
const MAX_PROFILE_BYTES: usize = 16 << 20;

/// One named set of edits to the photo.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub name: String,
    pub doc: EditDoc,
}

/// Stored in the file as format 4 (see the module notes); read through
/// [`crate::load`], which also reads formats 1 to 3.
#[derive(Clone, Debug, PartialEq)]
pub struct Sidecar {
    pub format_version: u32,
    pub fingerprint: Fingerprint,
    /// The scan's modified time and whole-file hash, recorded by the first
    /// save and kept up to date. Optional in the format so that a file
    /// without them still loads; the app then treats it as unconfirmed.
    pub scan_modified_ms: Option<i64>,
    pub scan_full_hash: Option<String>,
    /// Rises with every save within one `lineage`, across openings. Used to
    /// choose between a sidecar beside the scan and one in the fallback
    /// folder **only when they have the same lineage**.
    pub save_count: u64,
    /// A random id given to a set of edits when it is first created (and
    /// again by *Start again*) and copied into every later save. Two
    /// sidecars are only compared by `save_count` if this is equal and not
    /// empty.
    pub lineage: String,
    /// Lineages this set of edits replaced (*Start again* appends the one
    /// it replaces).
    pub supersedes: Vec<String>,
    pub versions: Vec<Version>,
    pub current: usize,
    pub export_meta: ExportMeta,
}

/// A sidecar as it is written in the file: the same fields, with the
/// versions in their stored form `V` and, from format 2, the profile table.
#[derive(Serialize, Deserialize)]
#[serde(bound(deserialize = "V: Deserialize<'de>"))]
pub(crate) struct Stored<V> {
    pub format_version: u32,
    pub fingerprint: Fingerprint,
    #[serde(default)]
    pub scan_modified_ms: Option<i64>,
    #[serde(default)]
    pub scan_full_hash: Option<String>,
    #[serde(default)]
    pub save_count: u64,
    #[serde(default)]
    pub lineage: String,
    #[serde(default, deserialize_with = "up_to_supersedes")]
    pub supersedes: Vec<String>,
    #[serde(deserialize_with = "up_to_versions")]
    pub versions: Vec<V>,
    pub current: usize,
    pub export_meta: ExportMeta,
    /// Every entry is used by a version, so there are no more than there
    /// are versions.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "up_to_versions"
    )]
    pub profiles: Vec<Arc<str>>,
}

fn up_to_versions<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Vec<T>, D::Error> {
    bounded(deserializer, MAX_VERSIONS)
}

fn up_to_supersedes<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    bounded(deserializer, MAX_SUPERSEDES)
}

impl<V> Stored<V> {
    /// The sidecar these fields describe, with `versions` in place of the
    /// stored ones, in the current format.
    pub(crate) fn into_sidecar(self, versions: Vec<Version>) -> Sidecar {
        Sidecar {
            format_version: FORMAT_VERSION,
            fingerprint: self.fingerprint,
            scan_modified_ms: self.scan_modified_ms,
            scan_full_hash: self.scan_full_hash,
            save_count: self.save_count,
            lineage: self.lineage,
            supersedes: self.supersedes,
            versions,
            current: self.current,
            export_meta: self.export_meta,
        }
    }
}

/// A version as formats 2 to 4 store it.
#[derive(Serialize, Deserialize)]
struct StoredVersion {
    name: String,
    doc: EditDoc,
    /// Its custom profile's place in the table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile: Option<usize>,
}

/// Whether any version's `doc.conversion.recipe` is above what this version
/// knows, found **before** the full read: a file from a newer version may
/// hold things this one cannot parse (a new variant, a changed type), and
/// must still be "made by a newer version", not damaged, so that its backup
/// is not taken for it. Everything but the recipes is ignored; the versions
/// are bounded as in the full read; a missing or null conversion or recipe
/// says nothing. A file this cannot make sense of says nothing either, and
/// the full read decides.
pub(crate) fn has_newer_recipe(json: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Recipe {
        #[serde(default)]
        recipe: Option<u64>,
    }
    #[derive(Deserialize)]
    struct Doc {
        #[serde(default)]
        conversion: Option<Recipe>,
    }
    #[derive(Deserialize)]
    struct Item {
        #[serde(default)]
        doc: Option<Doc>,
    }
    #[derive(Deserialize)]
    struct Probe {
        #[serde(default, deserialize_with = "up_to_versions")]
        versions: Vec<Item>,
    }
    serde_json::from_slice::<Probe>(json).is_ok_and(|probe| {
        probe.versions.iter().any(|version| {
            version
                .doc
                .as_ref()
                .and_then(|doc| doc.conversion.as_ref())
                .and_then(|conversion| conversion.recipe)
                .is_some_and(|recipe| recipe > u64::from(pe_engine::RECIPE))
        })
    })
}

impl Serialize for Sidecar {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut profiles: Vec<Arc<str>> = Vec::new();
        let versions = self
            .versions
            .iter()
            .map(|version| {
                let mut doc = version.doc.clone();
                let profile = match &mut doc.input_profile {
                    InputProfileChoice::Custom { icc_base64, .. } => {
                        let known = profiles
                            .iter()
                            .position(|p| Arc::ptr_eq(p, icc_base64) || **p == **icc_base64);
                        let place = known.unwrap_or_else(|| {
                            profiles.push(Arc::clone(icc_base64));
                            profiles.len() - 1
                        });
                        *icc_base64 = Arc::from("");
                        Some(place)
                    }
                    _ => None,
                };
                StoredVersion {
                    name: version.name.clone(),
                    doc,
                    profile,
                }
            })
            .collect();
        Stored {
            format_version: self.format_version,
            fingerprint: self.fingerprint.clone(),
            scan_modified_ms: self.scan_modified_ms,
            scan_full_hash: self.scan_full_hash.clone(),
            save_count: self.save_count,
            lineage: self.lineage.clone(),
            supersedes: self.supersedes.clone(),
            versions,
            current: self.current,
            export_meta: self.export_meta.clone(),
            profiles,
        }
        .serialize(serializer)
    }
}

/// Reads the shape that formats 2 to 4 share, keeping the file's own
/// `format_version`: [`crate::migrate`] reads formats 2 and 3 through it. Every
/// reference must name a table entry, every table entry must be used, and
/// a version holds its profile through the table or not at all. The
/// profiles and the tone settings themselves are checked by
/// [`Sidecar::validate`].
impl<'de> Deserialize<'de> for Sidecar {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut stored = Stored::<StoredVersion>::deserialize(deserializer)?;
        let bad = || serde::de::Error::custom("the profile table does not match the versions");
        // Each profile is stored once (IH-14). Hashed, so a table of long
        // entries that differ only at the end costs one pass, not a
        // comparison of every pair.
        let mut distinct = std::collections::HashSet::with_capacity(stored.profiles.len());
        if !stored.profiles.iter().all(|p| distinct.insert(&**p)) {
            return Err(bad());
        }
        let mut used = vec![false; stored.profiles.len()];
        let mut versions = Vec::with_capacity(stored.versions.len());
        for StoredVersion {
            name,
            mut doc,
            profile,
        } in std::mem::take(&mut stored.versions)
        {
            match (&mut doc.input_profile, profile) {
                (InputProfileChoice::Custom { icc_base64, .. }, Some(place))
                    if icc_base64.is_empty() =>
                {
                    *icc_base64 = Arc::clone(stored.profiles.get(place).ok_or_else(bad)?);
                    used[place] = true;
                }
                (InputProfileChoice::Custom { .. }, _) | (_, Some(_)) => return Err(bad()),
                (_, None) => {}
            }
            versions.push(Version { name, doc });
        }
        if used.contains(&false) {
            return Err(bad());
        }
        let format_version = stored.format_version;
        let mut sidecar = stored.into_sidecar(versions);
        sidecar.format_version = format_version;
        Ok(sidecar)
    }
}

/// `count` random bytes as lowercase hex.
pub(crate) fn random_hex(count: usize) -> String {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let mut bytes = vec![0u8; count];
    if getrandom::fill(&mut bytes).is_err() {
        // No random source: the time, the process and a counter still give
        // a name nothing else on this computer is using.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let mut hasher = blake3::Hasher::new();
        hasher.update(&nanos.to_le_bytes());
        hasher.update(&std::process::id().to_le_bytes());
        hasher.update(&CALLS.fetch_add(1, Ordering::Relaxed).to_le_bytes());
        hasher.finalize_xof().fill(&mut bytes);
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Sidecar {
    /// A new set of edits: one version named "Version 1", and a new random
    /// `lineage`.
    pub fn new(fingerprint: Fingerprint, doc: EditDoc) -> Self {
        Sidecar {
            format_version: FORMAT_VERSION,
            fingerprint,
            scan_modified_ms: None,
            scan_full_hash: None,
            save_count: 0,
            lineage: random_hex(16),
            supersedes: Vec::new(),
            versions: vec![Version {
                name: "Version 1".into(),
                doc,
            }],
            current: 0,
            export_meta: ExportMeta::default(),
        }
    }

    /// The rules every sidecar must satisfy. [`crate::load`] applies them
    /// before returning anything and [`crate::save`] before writing
    /// anything.
    ///
    /// - It is of this version of the format ([`SidecarError::TooNew`] if
    ///   it is of a later one).
    /// - There are between 1 and 1,000 versions, and `current` is one of
    ///   them.
    /// - Every version's name has between 1 and 200 characters.
    /// - Every rotation is 0 to 3 quarter turns.
    /// - Every tone keeps the rules of [`pe_engine::Tone::validate`].
    /// - Every conversion keeps the rules of
    ///   [`pe_engine::Conversion::validate`]. One whose recipe is newer
    ///   than this version knows makes the whole file [`SidecarError::TooNew`],
    ///   whatever else it holds: only a newer version knows its rules.
    /// - Every trim lies inside the scan (the fingerprint's width and
    ///   height) and is at least 64 pixels each way.
    /// - Every custom input profile is valid base64 of at most 16 MiB that
    ///   is a usable ICC profile.
    /// - `save_count` is at most [`MAX_SAVE_COUNT`].
    /// - At most [`MAX_SUPERSEDES`] replaced lineages are remembered.
    pub fn validate(&self) -> Result<(), SidecarError> {
        if self.format_version > FORMAT_VERSION
            || self.versions.iter().any(|v| {
                v.doc
                    .conversion
                    .as_ref()
                    .is_some_and(|c| c.validate() == Err(ConversionError::Newer))
            })
        {
            return Err(SidecarError::TooNew);
        }
        let shape_ok = self.format_version == FORMAT_VERSION
            && self.save_count <= MAX_SAVE_COUNT
            && self.supersedes.len() <= MAX_SUPERSEDES
            && (1..=MAX_VERSIONS).contains(&self.versions.len())
            && self.current < self.versions.len();
        if !shape_ok {
            return Err(SidecarError::Corrupt);
        }
        // Versions are copies of one another, so the same profile usually
        // appears many times: each distinct one is checked once.
        let mut checked: Vec<&str> = Vec::new();
        for version in &self.versions {
            let name_len = version.name.chars().count();
            if !(1..=MAX_NAME_CHARS).contains(&name_len)
                || version.doc.geometry.quarter_turns > 3
                || version.doc.tone.validate().is_err()
                || version
                    .doc
                    .conversion
                    .as_ref()
                    .is_some_and(|conversion| conversion.validate().is_err())
                || version.doc.geometry.trim.is_some_and(|trim| {
                    trim.validate(self.fingerprint.width, self.fingerprint.height)
                        .is_err()
                })
            {
                return Err(SidecarError::Corrupt);
            }
            if let InputProfileChoice::Custom { icc_base64, .. } = &version.doc.input_profile
                && !checked.contains(&&**icc_base64)
            {
                if !is_profile(icc_base64) {
                    return Err(SidecarError::Corrupt);
                }
                checked.push(&**icc_base64);
            }
        }
        Ok(())
    }

    /// Records that these edits replace the lineage `replaced`, letting the
    /// oldest remembered one go if there are already [`MAX_SUPERSEDES`].
    pub fn note_superseded(&mut self, replaced: String) {
        if self.supersedes.len() >= MAX_SUPERSEDES {
            let surplus = self.supersedes.len() + 1 - MAX_SUPERSEDES;
            self.supersedes.drain(..surplus);
        }
        self.supersedes.push(replaced);
    }

    /// Makes every version that holds the same custom profile hold one
    /// shared copy of it. Versions are copies of one another, so a file
    /// read from disk would otherwise hold a separate copy per version.
    pub fn share_profiles(&mut self) {
        let mut seen: Vec<std::sync::Arc<str>> = Vec::new();
        for version in &mut self.versions {
            if let InputProfileChoice::Custom { icc_base64, .. } = &mut version.doc.input_profile {
                match seen.iter().find(|known| **known == *icc_base64) {
                    Some(known) => *icc_base64 = std::sync::Arc::clone(known),
                    None => seen.push(std::sync::Arc::clone(icc_base64)),
                }
            }
        }
    }

    /// Whether `edit.json` for these edits would be small enough to save
    /// and load again. Counts the bytes without keeping them.
    pub fn fits_in_file(&self) -> bool {
        struct Count(u64);
        impl std::io::Write for Count {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0 += buf.len() as u64;
                if self.0 > MAX_EDIT_JSON_BYTES {
                    // Stop early: the answer is already known.
                    return Err(std::io::ErrorKind::FileTooLarge.into());
                }
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        serde_json::to_writer(&mut Count(0), self).is_ok()
    }

    /// Adds a copy of the current version under `name`, makes it current
    /// and returns its index. The name is made to fit the rules (see
    /// [`Sidecar::rename_version`]); one that says nothing becomes
    /// "Version N". With 1,000 versions already, nothing is added and the
    /// current index is returned.
    pub fn add_version(&mut self, name: &str) -> usize {
        if self.versions.len() >= MAX_VERSIONS {
            return self.current;
        }
        let name =
            usable_name(name).unwrap_or_else(|| format!("Version {}", self.versions.len() + 1));
        let doc = self.current_doc().clone();
        self.versions.push(Version { name, doc });
        self.current = self.versions.len() - 1;
        self.current
    }

    /// Renames version `i`. The name is trimmed and cut to 200 characters.
    /// No such version, or a name that says nothing: nothing happens.
    pub fn rename_version(&mut self, i: usize, name: &str) {
        if let (Some(version), Some(name)) = (self.versions.get_mut(i), usable_name(name)) {
            version.name = name;
        }
    }

    /// Deletes version `i`, keeping the same version current where it can;
    /// if the current one is deleted, its neighbour becomes current. The
    /// last version is never deleted. No such version: nothing happens.
    pub fn delete_version(&mut self, i: usize) -> Result<(), SidecarError> {
        if i >= self.versions.len() {
            return Ok(());
        }
        if self.versions.len() == 1 {
            return Err(SidecarError::LastVersion);
        }
        self.versions.remove(i);
        if i < self.current {
            self.current -= 1;
        }
        self.current = self.current.min(self.versions.len() - 1);
        Ok(())
    }

    /// The edits of the current version.
    ///
    /// If `current` has been set out of range, the last version's. Panics
    /// only if there are no versions at all, which nothing loaded or made
    /// by this crate allows.
    pub fn current_doc(&self) -> &EditDoc {
        let last = self.versions.len().saturating_sub(1);
        &self.versions[self.current.min(last)].doc
    }
}

/// `name` as a version may be called: trimmed and at most 200 characters.
/// `None` if nothing is left.
fn usable_name(name: &str) -> Option<String> {
    let name: String = name.trim().chars().take(MAX_NAME_CHARS).collect();
    let name = name.trim_end();
    (!name.is_empty()).then(|| name.to_string())
}

fn is_profile(icc_base64: &str) -> bool {
    // Four characters hold three bytes: refuse before decoding.
    if icc_base64.len() / 4 * 3 > MAX_PROFILE_BYTES + 3 {
        return false;
    }
    match STANDARD.decode(icc_base64) {
        Ok(bytes) => bytes.len() <= MAX_PROFILE_BYTES && IccProfile::from_bytes(&bytes).is_ok(),
        Err(_) => false,
    }
}

/// Whether `sidecar` was made for the scan with fingerprint `fp`.
pub fn matches(sidecar: &Sidecar, fp: &Fingerprint) -> bool {
    sidecar.fingerprint == *fp
}
