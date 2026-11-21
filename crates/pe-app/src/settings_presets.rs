//! Saved settings (plan, Task 18; design 5.4): named JSON files of chosen
//! groups of tone settings, in `Documents/PhotoEditor/Presets`, so they can
//! be copied between machines.
//!
//! All the file work here runs on the worker; the window never calls
//! [`list_presets`] or [`save_preset`]. Reading trusts nothing (R-C8): only
//! small regular files, at most 500 of them, parsed by readers that refuse
//! unknown fields and over-long lists, then checked by `Tone::validate`.
//! Saving never replaces and never deletes a preset (call C13).

use crate::dirs::AppDirs;
use pe_engine::{
    Balance, BwMix, Curves, EditDoc, Levels, Saturation, Tone, Toning, move_no_replace,
};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// The format this build writes and reads. A file with a higher one is
/// from a newer version of the app.
pub const PRESET_FORMAT: u32 = 1;
/// The most preset files that are read from the folder.
pub const MAX_PRESET_FILES: usize = 500;
/// The largest file that is read (more than any preset needs).
pub const MAX_PRESET_BYTES: u64 = 64 * 1024;
/// The longest name, in characters.
pub const MAX_NAME_CHARS: usize = 100;

/// The undo-step names of the three ways settings arrive in one step
/// (decisions 129 and 137: a menu choice is one edit with its own name).
pub const APPLY_NAME: &str = "apply settings";
pub const CURVE_PRESET_NAME: &str = "curve preset";
pub const COPY_NAME: &str = "copy from previous";

/// A group of settings a preset can hold. Negative conversion and
/// sharpening join in later stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Group {
    Balance,
    Levels,
    Curves,
    Saturation,
    BwToning,
}

impl Group {
    pub const ALL: [Group; 5] = [
        Group::Balance,
        Group::Levels,
        Group::Curves,
        Group::Saturation,
        Group::BwToning,
    ];

    /// As the panels call it.
    pub fn label(self) -> &'static str {
        match self {
            Group::Balance => "Colour balance",
            Group::Levels => "Levels",
            Group::Curves => "Curves",
            Group::Saturation => "Saturation and vibrance",
            Group::BwToning => "Black-and-white and toning",
        }
    }

    /// Meaningless on a grey scan: not offered there, and skipped.
    pub fn colour_only(self) -> bool {
        matches!(self, Group::Balance | Group::Saturation)
    }

    /// The groups that can be offered for a photo.
    pub fn offered(gray: bool) -> Vec<Group> {
        Group::ALL
            .into_iter()
            .filter(|group| !(gray && group.colour_only()))
            .collect()
    }
}

/// What a preset file holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsPreset {
    pub name: String,
    pub format: u32,
    pub groups: GroupValues,
}

/// The settings of the groups a preset holds; a group it doesn't hold is
/// `None`. `BwToning` is the pair `bw` and `toning`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GroupValues {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance: Option<Balance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub levels: Option<Levels>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curves: Option<Curves>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saturation: Option<Saturation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bw: Option<BwMix>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toning: Option<Toning>,
}

impl GroupValues {
    /// The `groups` of `tone`, as a preset on a `gray` or colour photo
    /// would hold them. On a grey photo the colour-only groups are left
    /// out, the black-and-white mix too, and Levels and Curves hold their
    /// master part alone (the other channels mean nothing there, and what
    /// is in them is not the user's).
    pub fn from_tone(tone: &Tone, groups: &[Group], gray: bool) -> GroupValues {
        let mut values = GroupValues::default();
        for group in groups {
            match group {
                Group::Balance if !gray => values.balance = Some(tone.balance.clone()),
                Group::Saturation if !gray => values.saturation = Some(tone.saturation.clone()),
                Group::Levels => {
                    let mut levels = tone.levels.clone();
                    if gray {
                        levels = Levels {
                            on: levels.on,
                            master: levels.master,
                            ..Levels::default()
                        };
                    }
                    values.levels = Some(levels);
                }
                Group::Curves => {
                    let mut curves = tone.curves.clone();
                    if gray {
                        curves = Curves {
                            on: curves.on,
                            master: curves.master,
                            ..Curves::default()
                        };
                    }
                    values.curves = Some(curves);
                }
                Group::BwToning => {
                    if !gray {
                        values.bw = Some(tone.bw.clone());
                    }
                    values.toning = Some(tone.toning.clone());
                }
                Group::Balance | Group::Saturation => {}
            }
        }
        values
    }

    /// The groups held.
    pub fn groups(&self) -> Vec<Group> {
        let held = [
            (Group::Balance, self.balance.is_some()),
            (Group::Levels, self.levels.is_some()),
            (Group::Curves, self.curves.is_some()),
            (Group::Saturation, self.saturation.is_some()),
            (Group::BwToning, self.bw.is_some() || self.toning.is_some()),
        ];
        held.into_iter()
            .filter(|(_, held)| *held)
            .map(|(group, _)| group)
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.groups().is_empty()
    }

    pub fn holds_curves(&self) -> bool {
        self.curves.is_some()
    }

    /// Only the Curves of these (call C11), whatever else is held.
    pub fn only_curves(&self) -> GroupValues {
        GroupValues {
            curves: self.curves.clone(),
            ..GroupValues::default()
        }
    }

    /// The tone these settings make over the defaults, for checking them.
    fn as_tone(&self) -> Tone {
        let mut tone = Tone::default();
        if let Some(balance) = &self.balance {
            tone.balance = balance.clone();
        }
        if let Some(levels) = &self.levels {
            tone.levels = levels.clone();
        }
        if let Some(curves) = &self.curves {
            tone.curves = curves.clone();
        }
        if let Some(saturation) = &self.saturation {
            tone.saturation = saturation.clone();
        }
        if let Some(bw) = &self.bw {
            tone.bw = bw.clone();
        }
        if let Some(toning) = &self.toning {
            tone.toning = toning.clone();
        }
        tone
    }

    /// Whether these settings keep the rules of `Tone::validate`, and if
    /// not, which they break.
    pub fn check(&self) -> Result<(), String> {
        self.as_tone().validate().map_err(|why| why.to_string())
    }
}

/// Puts `groups` into `doc`'s tone, then makes it valid. Film setup, input
/// profile, heals and geometry (turns) are never touched.
///
/// On a `gray` photo what the panels couldn't have made is left alone: the
/// colour-only groups (colour balance, saturation), the black-and-white mix,
/// and the red, green and blue parts of Levels and Curves are skipped, so
/// the document stays one the panels could have produced. Toning still
/// applies; so do the master parts of Levels and Curves, with their switch.
pub fn apply(groups: &GroupValues, doc: &mut EditDoc, gray: bool) {
    let tone = &mut doc.tone;
    if let Some(levels) = &groups.levels {
        tone.levels.on = levels.on;
        tone.levels.master = levels.master.clone();
        if !gray {
            tone.levels.red = levels.red.clone();
            tone.levels.green = levels.green.clone();
            tone.levels.blue = levels.blue.clone();
        }
    }
    if let Some(curves) = &groups.curves {
        tone.curves.on = curves.on;
        tone.curves.master = curves.master.clone();
        if !gray {
            tone.curves.red = curves.red.clone();
            tone.curves.green = curves.green.clone();
            tone.curves.blue = curves.blue.clone();
        }
    }
    if !gray {
        if let Some(balance) = &groups.balance {
            tone.balance = balance.clone();
        }
        if let Some(saturation) = &groups.saturation {
            tone.saturation = saturation.clone();
        }
        if let Some(bw) = &groups.bw {
            tone.bw = bw.clone();
        }
    }
    if let Some(toning) = &groups.toning {
        tone.toning = toning.clone();
    }
    tone.make_valid();
}

/// `Documents/PhotoEditor/Presets` (design 5.4).
pub fn preset_folder(dirs: &AppDirs) -> PathBuf {
    dirs.documents.join("Presets")
}

/// One file of the folder: the preset, or its name and why it can't be
/// used.
pub type Listed = Result<SettingsPreset, (String, String)>;

// ------------------------------------------------------------ reading

/// Every preset file of `folder`, by file name: at most
/// [`MAX_PRESET_FILES`] of them. A folder that isn't there has none. A
/// file that can't be used is listed with the reason, never applicable.
/// Only regular files ending `.json` are looked at (by `symlink_metadata`,
/// so links, folders and pipes are skipped).
pub fn list_presets(folder: &Path) -> Vec<Listed> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Vec::new(),
        Err(err) => {
            return vec![Err((
                String::new(),
                format!("The Presets folder can't be read ({err})."),
            ))];
        }
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| is_json_name(&entry.file_name()))
        .filter(|entry| {
            fs::symlink_metadata(entry.path()).is_ok_and(|meta| meta.file_type().is_file())
        })
        .map(|entry| entry.path())
        .collect();
    files.sort();
    files.truncate(MAX_PRESET_FILES);
    files.iter().map(|path| read_preset_file(path)).collect()
}

fn is_json_name(name: &std::ffi::OsStr) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Reads one preset file, or says why it can't be used.
pub fn read_preset_file(path: &Path) -> Listed {
    let stem = stem_of(path);
    let unusable = |why: &str| Err((stem.clone(), why.to_string()));
    if stem.chars().count() > MAX_NAME_CHARS {
        return unusable("its file name is longer than 100 characters");
    }
    let mut bytes = Vec::new();
    let read =
        File::open(path).and_then(|file| file.take(MAX_PRESET_BYTES + 1).read_to_end(&mut bytes));
    if let Err(err) = read {
        return unusable(&format!("it can't be read ({err})"));
    }
    if bytes.len() as u64 > MAX_PRESET_BYTES {
        return unusable("it is larger than 64 KB");
    }
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return unusable("it is empty");
    }
    let value: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(_) => return unusable("it isn't a settings file"),
    };
    // Before anything else: a newer file may hold things this build
    // can't read, and says so by its format.
    if value
        .get("format")
        .and_then(serde_json::Value::as_u64)
        .is_some_and(|format| format > u64::from(PRESET_FORMAT))
    {
        return unusable("made by a newer version of the app");
    }
    let preset: SettingsPreset = match serde_json::from_value(value) {
        Ok(preset) => preset,
        Err(err) => return unusable(&data_reason(&err.to_string())),
    };
    if preset.format != PRESET_FORMAT {
        return unusable("its format isn't one this version knows");
    }
    if preset.name.trim().is_empty() {
        return unusable("it has no name");
    }
    if preset.name.chars().count() > MAX_NAME_CHARS {
        return unusable("its name is longer than 100 characters");
    }
    if preset.groups.is_empty() {
        return unusable("it holds no settings");
    }
    match preset.groups.check() {
        Ok(()) => Ok(preset),
        Err(why) => Err((
            stem,
            format!("it holds a value that is out of range ({why})"),
        )),
    }
}

/// A sentence for a serde failure on a file that parsed as JSON.
fn data_reason(message: &str) -> String {
    if message.contains("unknown field") {
        "it holds a kind of setting this version doesn't know".into()
    } else if message.contains("longer than the format allows") {
        "a curve in it has more points than the app allows".into()
    } else {
        "it isn't a settings file".into()
    }
}

// ------------------------------------------------------------- saving

/// Why `name` can't be a preset's name, if it can't. The file is
/// `{name}.json`, so these are the rules for a file name on both the Mac
/// and Windows.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Give the settings a name.".into());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err("Choose a name of 100 characters or fewer.".into());
    }
    if name != name.trim() {
        return Err("A name can't start or end with a space.".into());
    }
    if name.ends_with('.') {
        return Err("A name can't end with a full stop.".into());
    }
    if name
        .chars()
        .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c))
    {
        return Err("A name can't contain any of / \\ : * ? \" < > |".into());
    }
    if is_reserved(name) {
        return Err(format!(
            "{name} is a name Windows keeps for itself. Choose another name."
        ));
    }
    Ok(())
}

/// The names Windows keeps for devices, with or without an extension.
fn is_reserved(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or_default().trim_end();
    let base = base.to_uppercase();
    let numbered = |prefix: &str| {
        base.strip_prefix(prefix).is_some_and(|rest| {
            matches!(
                rest,
                "1" | "2"
                    | "3"
                    | "4"
                    | "5"
                    | "6"
                    | "7"
                    | "8"
                    | "9"
                    | "\u{b9}"
                    | "\u{b2}"
                    | "\u{b3}"
            )
        })
    };
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || numbered("COM")
        || numbered("LPT")
}

/// The sentence for a name already in use (call C13).
pub fn name_in_use(name: &str) -> String {
    format!("A preset called {name} already exists. Choose another name.")
}

/// Writes `preset` as `{name}.json` in `folder`, made first if need be:
/// to a new temporary file with a random name, then moved into place
/// without replacing anything. Where the disk can't move like that, the
/// bytes go into a new file made at the name instead (copy or refuse).
/// A name already in use, in any case, is refused and nothing is changed
/// (call C13). Nothing is ever replaced or deleted. A temporary file left
/// by a failed or copied save is `.preset-<random>.tmp`, not `.json`, so
/// it is never listed.
pub fn save_preset(folder: &Path, preset: &SettingsPreset) -> Result<PathBuf, String> {
    check_name(&preset.name)?;
    if preset.groups.is_empty() {
        return Err("Choose at least one group of settings to save.".into());
    }
    preset
        .groups
        .check()
        .map_err(|why| format!("These settings can't be saved ({why})"))?;
    let bytes = serde_json::to_vec_pretty(&SettingsPreset {
        format: PRESET_FORMAT,
        ..preset.clone()
    })
    .map_err(|_| "The settings couldn't be written.".to_string())?;
    let failed = |err: io::Error| format!("The settings couldn't be saved ({err}).");
    fs::create_dir_all(folder).map_err(failed)?;

    let file_name = format!("{}.json", preset.name);
    let wanted = file_name.to_lowercase();
    let taken = fs::read_dir(folder)
        .map_err(failed)?
        .flatten()
        .any(|entry| entry.file_name().to_string_lossy().to_lowercase() == wanted);
    if taken {
        return Err(name_in_use(&preset.name));
    }
    let to = folder.join(&file_name);

    let (temp, mut file) = new_temp(folder).map_err(failed)?;
    let written = file.write_all(&bytes).and_then(|()| file.sync_all());
    if let Err(err) = written {
        // Emptied through its own handle and left: nothing here deletes.
        let _ = file.set_len(0);
        return Err(failed(err));
    }
    drop(file);
    let placed = match move_no_replace(&temp, &to) {
        Ok(_) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::Unsupported => copy_into_new(&bytes, &to),
        Err(err) => Err(err),
    };
    match placed {
        Ok(()) => Ok(to),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Err(name_in_use(&preset.name)),
        Err(err) => Err(failed(err)),
    }
}

/// A new file in `folder` with a name nothing else has: `create_new`
/// refuses one that exists.
fn new_temp(folder: &Path) -> io::Result<(PathBuf, File)> {
    let mut last = io::Error::other("no temporary name was free");
    for _ in 0..8 {
        let mut name = OsString::from(".preset-");
        name.push(format!("{:016x}", random_u64()));
        name.push(".tmp");
        let path = folder.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => last = err,
            Err(err) => return Err(err),
        }
    }
    Err(last)
}

fn random_u64() -> u64 {
    // The standard library seeds each `RandomState` from the system.
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    hasher.finish()
}

/// Writes `bytes` into a file made at `to` only if there is none. A copy
/// that fails part-way empties the file it made, through its own handle,
/// and leaves it (removing it by name could remove another file).
fn copy_into_new(bytes: &[u8], to: &Path) -> io::Result<()> {
    let mut dst = OpenOptions::new().write(true).create_new(true).open(to)?;
    let copied = dst.write_all(bytes).and_then(|()| dst.sync_all());
    if copied.is_err() {
        let _ = dst.set_len(0);
    }
    copied
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_groups_of_a_tone_come_out_as_the_groups_asked_for() {
        let tone = Tone::default();
        let values = GroupValues::from_tone(&tone, &[Group::Levels, Group::BwToning], false);
        assert_eq!(values.groups(), vec![Group::Levels, Group::BwToning]);
        assert!(values.bw.is_some() && values.toning.is_some());
    }

    #[test]
    fn a_grey_photo_saves_no_colour_only_group_and_master_parts() {
        let mut tone = Tone::default();
        tone.levels.red.gamma = 2.0;
        tone.levels.master.gamma = 1.5;
        let all = Group::ALL;
        let values = GroupValues::from_tone(&tone, &all, true);
        assert_eq!(
            values.groups(),
            vec![Group::Levels, Group::Curves, Group::BwToning]
        );
        assert!(values.bw.is_none() && values.toning.is_some());
        let levels = values.levels.unwrap();
        assert_eq!(levels.master.gamma, 1.5);
        assert_eq!(levels.red.gamma, 1.0);
    }

    #[test]
    fn names_that_cannot_be_files_are_refused() {
        for bad in [
            "", " ", "a/b", "a\\b", "a:b", "x.", "x ", " x", "CON", "con", "Nul.txt", "COM1",
            "lpt9", "AUX ", "a\u{0}b", "a*b", "a?b", "a|b", "a<b",
        ] {
            assert!(check_name(bad).is_err(), "{bad:?} should be refused");
        }
        for good in ["Portra 400", "COM10", "console", "a.b", "Ünï"] {
            assert!(check_name(good).is_ok(), "{good:?} should be fine");
        }
        assert!(check_name(&"x".repeat(101)).is_err());
        assert!(check_name(&"x".repeat(100)).is_ok());
    }
}
