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
    Balance, BaseFrom, BwMix, Conversion, Curves, EditDoc, Left, Levels, NotPlaced, Saturation,
    ScanType, Tone, Toning, copy_into_new, copy_reader_into_new, move_no_replace,
};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// The newest format this build reads and writes (stage 3 added format 2,
/// with the negative conversion and film base groups). A file with a higher
/// one is from a newer version of the app.
pub const PRESET_FORMAT: u32 = 2;
/// The first format, which stage 2 reads. A preset that holds neither of
/// the new groups is still written in it (call C18), so the stage 2 build
/// can read what this one saves.
pub const PRESET_FORMAT_1: u32 = 1;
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

/// A group of settings a preset can hold. Sharpening joins in a later
/// stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Group {
    /// A film stock: the black and white points, the balances, exposure
    /// and contrast of the negative conversion. No base, no trim (call
    /// C13).
    Conversion,
    /// A roll's measurement: the film base and where it came from.
    FilmBase,
    Balance,
    Levels,
    Curves,
    Saturation,
    BwToning,
}

impl Group {
    pub const ALL: [Group; 7] = [
        Group::Conversion,
        Group::FilmBase,
        Group::Balance,
        Group::Levels,
        Group::Curves,
        Group::Saturation,
        Group::BwToning,
    ];

    /// As the panels call it.
    pub fn label(self) -> &'static str {
        match self {
            Group::Conversion => "Negative conversion",
            Group::FilmBase => "Film base",
            Group::Balance => "Colour Balance",
            Group::Levels => "Levels",
            Group::Curves => "Curves",
            Group::Saturation => "Saturation & Vibrance",
            Group::BwToning => "Black & White and Toning",
        }
    }

    /// Meaningless on a grey scan: not offered there, and skipped.
    pub fn colour_only(self) -> bool {
        matches!(self, Group::Balance | Group::Saturation)
    }

    /// Only for a raw negative: the conversion's own groups.
    pub fn raw_negative_only(self) -> bool {
        matches!(self, Group::Conversion | Group::FilmBase)
    }

    /// The groups that can be offered for a photo of this scan type and
    /// channel count: the conversion's two only on a raw negative, and the
    /// colour-only ones not on a grey scan.
    pub fn offered(scan_type: ScanType, channels: u8) -> Vec<Group> {
        let gray = channels == 1;
        let raw = scan_type == ScanType::RawNegative;
        Group::ALL
            .into_iter()
            .filter(|group| !(gray && group.colour_only()))
            .filter(|group| raw || !group.raw_negative_only())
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
    /// The name of the file it was read from, without `.json`; empty for
    /// one that was not read from a file. Never written.
    #[serde(skip)]
    pub file_stem: String,
}

impl SettingsPreset {
    /// What a list calls it: the name inside the file, with the file's name
    /// after it in brackets when that is another name, `Portra (Portra
    /// copy)`: a copy made in Finder or Explorer keeps the inner name, and
    /// would otherwise look the same. Names are compared composed and
    /// without regard to case, as a save compares them.
    pub fn label(&self) -> String {
        if self.file_stem.is_empty() || fold(&self.file_stem) == fold(&self.name) {
            self.name.clone()
        } else {
            format!("{} ({})", self.name, self.file_stem)
        }
    }
}

/// A film stock (`Group::Conversion`): the settings of a negative
/// conversion that belong to the film and not to a roll or a frame. No
/// base, no trim, and not the on switch. Made on a scan of `channels`
/// channels, it is applied only to one with as many.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilmStock {
    pub channels: u8,
    /// The recipe the points were set with.
    pub recipe: u8,
    pub shadows: [f32; 3],
    pub highlights: [f32; 3],
    pub shadow_balance: [f32; 3],
    pub highlight_balance: [f32; 3],
    pub exposure: f32,
    pub contrast: f32,
}

/// A film base (`Group::FilmBase`): one roll's measurement, and where it
/// came from when it was saved. Applied only to a scan of `channels`
/// channels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilmBase {
    pub channels: u8,
    pub base: [f32; 3],
    pub base_from: BaseFrom,
}

/// The settings of the groups a preset holds; a group it doesn't hold is
/// `None`. `BwToning` is the pair `bw` and `toning`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GroupValues {
    /// Format 2: a film stock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversion: Option<FilmStock>,
    /// Format 2: a film base.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub film_base: Option<FilmBase>,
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
    /// Made on a grey scan: Levels and Curves carry their master part
    /// alone, and applying them to any photo leaves its red, green and
    /// blue parts as they are.
    pub master_only: bool,
}

impl GroupValues {
    /// The `groups` of `tone`, as a preset on a `gray` or colour photo
    /// would hold them. On a grey photo the colour-only groups are left
    /// out, the black-and-white mix too, and Levels and Curves hold their
    /// master part alone (the other channels mean nothing there, and what
    /// is in them is not the user's).
    pub fn from_tone(tone: &Tone, groups: &[Group], gray: bool) -> GroupValues {
        let mut values = GroupValues {
            master_only: gray,
            ..GroupValues::default()
        };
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
                Group::Balance | Group::Saturation | Group::Conversion | Group::FilmBase => {}
            }
        }
        values
    }

    /// As [`GroupValues::from_tone`], and the conversion's groups too for a
    /// raw negative that has a conversion. `channels` is the scan's.
    pub fn from_doc(doc: &EditDoc, groups: &[Group], channels: u8) -> GroupValues {
        let mut values = GroupValues::from_tone(&doc.tone, groups, channels == 1);
        if let Some(c) = doc.conversion.as_ref().filter(|_| doc.is_raw_negative()) {
            if groups.contains(&Group::Conversion) {
                values.conversion = Some(FilmStock {
                    channels,
                    recipe: c.recipe,
                    shadows: c.shadows,
                    highlights: c.highlights,
                    shadow_balance: c.shadow_balance,
                    highlight_balance: c.highlight_balance,
                    exposure: c.exposure,
                    contrast: c.contrast,
                });
            }
            if groups.contains(&Group::FilmBase) {
                values.film_base = Some(FilmBase {
                    channels,
                    base: c.base,
                    base_from: c.base_from,
                });
            }
        }
        values
    }

    /// The format a file holding these is written in: 1 (which the stage 2
    /// build reads) unless a conversion or film-base group is held, which
    /// that build could not read (call C18).
    pub fn format(&self) -> u32 {
        match self.conversion.is_some() || self.film_base.is_some() {
            true => PRESET_FORMAT,
            false => PRESET_FORMAT_1,
        }
    }

    /// The groups held.
    pub fn groups(&self) -> Vec<Group> {
        let held = [
            (Group::Conversion, self.conversion.is_some()),
            (Group::FilmBase, self.film_base.is_some()),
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

    /// Whether applying these to a photo would change anything it could
    /// show: on a grey photo only Levels, Curves and toning count among
    /// the tone groups.
    pub fn applies_on(&self, scan_type: ScanType, channels: u8) -> bool {
        let raw = scan_type == ScanType::RawNegative;
        let conversion = raw
            && (self
                .conversion
                .as_ref()
                .is_some_and(|s| s.channels == channels)
                || self
                    .film_base
                    .as_ref()
                    .is_some_and(|b| b.channels == channels));
        let tone = match channels == 1 {
            false => {
                self.balance.is_some()
                    || self.levels.is_some()
                    || self.curves.is_some()
                    || self.saturation.is_some()
                    || self.bw.is_some()
                    || self.toning.is_some()
            }
            true => self.levels.is_some() || self.curves.is_some() || self.toning.is_some(),
        };
        tone || conversion
    }

    pub fn holds_curves(&self) -> bool {
        self.curves.is_some()
    }

    /// Only the Curves of these (call C11), whatever else is held.
    pub fn only_curves(&self) -> GroupValues {
        GroupValues {
            curves: self.curves.clone(),
            master_only: self.master_only,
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
        self.as_tone().validate().map_err(|why| why.to_string())?;
        if let Some(stock) = &self.conversion {
            check_channels(stock.channels)?;
            // The base is the loosest there is (1), so only a white no film
            // could reach is refused here; applying caps it to the roll's.
            Conversion {
                recipe: stock.recipe,
                shadows: stock.shadows,
                highlights: stock.highlights,
                shadow_balance: stock.shadow_balance,
                highlight_balance: stock.highlight_balance,
                exposure: stock.exposure,
                contrast: stock.contrast,
                ..Conversion::default()
            }
            .validate()
            .map_err(|why| why.to_string())?;
        }
        if let Some(film_base) = &self.film_base {
            check_channels(film_base.channels)?;
            // Points that fit any base (the densest allowed reaches further
            // than a white of 0.5), so that only the base itself can fail.
            Conversion {
                base: film_base.base,
                base_from: film_base.base_from,
                shadows: [0.1; 3],
                highlights: [0.5; 3],
                ..Conversion::default()
            }
            .validate()
            .map_err(|why| why.to_string())?;
        }
        Ok(())
    }
}

fn check_channels(channels: u8) -> Result<(), String> {
    match channels {
        1 | 3 => Ok(()),
        _ => Err("the channel count must be 1 or 3".into()),
    }
}

/// Why a conversion group of a preset was left out of an apply, for the top
/// bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skipped {
    /// The photo is a raw negative that has no conversion yet.
    NoConversion,
    /// The photo is not a raw negative.
    NotRawNegative,
    /// The preset was made on a colour negative and the photo is grey, or
    /// the other way round.
    OtherKind,
    /// The film stock was made with another recipe.
    OtherRecipe,
}

impl Skipped {
    pub fn text(self) -> &'static str {
        match self {
            Skipped::NoConversion => {
                "The film stock or film base was left out: this photo has no negative conversion."
            }
            Skipped::NotRawNegative => {
                "The film stock or film base was left out: this photo isn't a raw negative."
            }
            Skipped::OtherKind => {
                "The film stock or film base was left out: it fits only a raw negative of the \
                 same kind (colour or black-and-white)."
            }
            Skipped::OtherRecipe => {
                "The film stock was left out: it was made with another version of the \
                 conversion."
            }
        }
    }
}

/// Puts `groups` into `doc`'s tone, then makes it valid. Film setup, input
/// profile, heals and geometry (turns) are never touched.
///
/// A preset made on a grey scan (`master_only`) never sets the red, green
/// and blue parts of Levels and Curves, on any photo.
///
/// On a `gray` photo what the panels couldn't have made is left alone: the
/// colour-only groups (colour balance, saturation), the black-and-white mix,
/// and the red, green and blue parts of Levels and Curves are skipped, so
/// the document stays one the panels could have produced. Toning still
/// applies; so do the master parts of Levels and Curves, with their switch.
///
/// The conversion's groups go only into a raw negative that has a
/// conversion and has the channel count they were made for; otherwise they
/// are left out and the first reason is returned (the tone groups apply
/// all the same). A film stock sets the points, balances, exposure and
/// contrast, and leaves the base, where it came from, the on switch and
/// the trim. A film base sets the base, as `Preset`, except that one saved
/// as `Estimated` or `Default` stays so.
pub fn apply(groups: &GroupValues, doc: &mut EditDoc, channels: u8) -> Option<Skipped> {
    let skipped = apply_conversion(groups, doc, channels);
    apply_tone(groups, doc, channels);
    skipped
}

fn apply_conversion(groups: &GroupValues, doc: &mut EditDoc, channels: u8) -> Option<Skipped> {
    if groups.conversion.is_none() && groups.film_base.is_none() {
        return None;
    }
    if !doc.is_raw_negative() {
        return Some(Skipped::NotRawNegative);
    }
    let Some(conversion) = doc.conversion.as_mut() else {
        return Some(Skipped::NoConversion);
    };
    let mut skipped = None;
    if let Some(stock) = &groups.conversion {
        if stock.channels != channels {
            skipped = Some(Skipped::OtherKind);
        } else if stock.recipe != conversion.recipe {
            skipped = Some(Skipped::OtherRecipe);
        } else {
            conversion.shadows = stock.shadows;
            conversion.highlights = stock.highlights;
            conversion.shadow_balance = stock.shadow_balance;
            conversion.highlight_balance = stock.highlight_balance;
            conversion.exposure = stock.exposure;
            conversion.contrast = stock.contrast;
        }
    }
    if let Some(film_base) = &groups.film_base {
        if film_base.channels != channels {
            skipped = skipped.or(Some(Skipped::OtherKind));
        } else {
            conversion.base = film_base.base;
            // A copy doesn't make an estimate measured, nor Auto's failure
            // a base (as `BaseFrom::as_rolled`); only a measured source
            // becomes `Preset`.
            conversion.base_from = match film_base.base_from {
                BaseFrom::Estimated | BaseFrom::Default => film_base.base_from,
                _ => BaseFrom::Preset,
            };
        }
    }
    skipped
}

fn apply_tone(groups: &GroupValues, doc: &mut EditDoc, channels: u8) {
    let gray = channels == 1;
    let tone = &mut doc.tone;
    let channels = !gray && !groups.master_only;
    if let Some(levels) = &groups.levels {
        tone.levels.on = levels.on;
        tone.levels.master = levels.master.clone();
        if channels {
            tone.levels.red = levels.red.clone();
            tone.levels.green = levels.green.clone();
            tone.levels.blue = levels.blue.clone();
        }
    }
    if let Some(curves) = &groups.curves {
        tone.curves.on = curves.on;
        tone.curves.master = curves.master.clone();
        if channels {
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
    #[cfg(test)]
    review_acceptance::after_inventory();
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
    // Opened without waiting, and read only if the handle is an ordinary
    // file: a pipe swapped in after the listing must not hold the thread
    // (B-1, S2-A2). Nor is a link followed, as the listing follows none.
    let read = pe_engine::open_without_waiting_or_following(path).and_then(|file| {
        if !file.metadata()?.is_file() {
            return Err(io::Error::other("not an ordinary file"));
        }
        file.take(MAX_PRESET_BYTES + 1).read_to_end(&mut bytes)
    });
    if let Err(err) = read {
        return unusable(&format!("it can't be read ({err})"));
    }
    if bytes.len() as u64 > MAX_PRESET_BYTES {
        return unusable("it is larger than 64 KB");
    }
    // A file saved by some editors starts with a byte order mark.
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return unusable("it is empty");
    }
    let value: serde_json::Value = match serde_json::from_slice(bytes) {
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
    let preset: SettingsPreset = match serde_json::from_value(value.clone()) {
        Ok(preset) => preset,
        Err(err) => return unusable(&data_reason(&err.to_string())),
    };
    // Groups are read leniently (every field has a default), so a misspelt
    // setting would be dropped without a word: every key in the file must
    // be one this version writes.
    if let Ok(known) = serde_json::to_value(&preset)
        && let Some(path) = unknown_key(&value, &known, "")
    {
        return unusable(&format!(
            "it holds a setting this version doesn't know ({path})"
        ));
    }
    if !(PRESET_FORMAT_1..=PRESET_FORMAT).contains(&preset.format) {
        return unusable("its format isn't one this version knows");
    }
    // The conversion's groups are format 2's: a first-format file holding
    // one was not written by any version of the app.
    if preset.format < preset.groups.format() {
        return unusable("it holds settings its format doesn't have");
    }
    if preset.name.trim().is_empty() {
        return unusable("it has no name");
    }
    if preset.name.chars().count() > MAX_NAME_CHARS {
        return unusable("its name is longer than 100 characters");
    }
    if let Err(why) = check_name(&preset.name) {
        return unusable(&format!("its name can't be used ({why})"));
    }
    let preset = SettingsPreset {
        file_stem: stem.clone(),
        ..preset
    };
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

/// The first key of the objects in `file` (a null is a group left out) that
/// the preset written back from it does not have, as a path.
fn unknown_key(file: &serde_json::Value, known: &serde_json::Value, at: &str) -> Option<String> {
    let serde_json::Value::Object(file) = file else {
        return None;
    };
    for (key, value) in file {
        let path = match at.is_empty() {
            true => key.clone(),
            false => format!("{at}.{key}"),
        };
        match known.get(key) {
            Some(known) => {
                if let Some(found) = unknown_key(value, known, &path) {
                    return Some(found);
                }
            }
            None if value.is_null() => {}
            None => return Some(path),
        }
    }
    None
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
    // The file is `{name}.json`: 255 bytes is the longest name the Mac's
    // disks hold, and CJK characters and emoji take 3 or 4 bytes each.
    if name.len() + ".json".len() > 255 {
        return Err("That name is too long for a file name. Choose a shorter one.".into());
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

/// The sentence for a copy that failed part-way, on a disk that cannot
/// move a file without replacing: it left an empty `{name}.json`, which
/// the app won't use and never deletes, so the name stays taken.
pub fn name_held_by_empty_file(name: &str, why: &str) -> String {
    format!(
        "The settings couldn't be saved ({why}). The name {name} is now taken by an empty \
         file the app won't use. Choose another name."
    )
}

/// As [`name_held_by_empty_file`], when the copy could not be emptied.
pub fn name_held_by_unfinished_file(name: &str, why: &str) -> String {
    format!(
        "The settings couldn't be saved ({why}). The name {name} is now taken by an unfinished \
         file the app won't use. Choose another name."
    )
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
/// (call C13). Nothing is ever replaced or deleted. A move that is refused
/// (a file arrived at the name first) leaves the temporary file, emptied;
/// a copy that fails part-way on a disk that cannot move leaves an empty
/// `{name}.json` that holds the name for good (the message says so). A
/// temporary file is `.preset-<random>.tmp`, never listed.
pub fn save_preset(folder: &Path, preset: &SettingsPreset) -> Result<PathBuf, String> {
    save_inner(folder, preset, &|| {}, None)
}

/// [`save_preset`], with `between` run after the name has been checked and
/// the temporary file written, just before the move: tests put a file at
/// the name there, as another machine or program could.
#[doc(hidden)]
pub fn save_preset_hooked(
    folder: &Path,
    preset: &SettingsPreset,
    between: &dyn Fn(),
) -> Result<PathBuf, String> {
    save_inner(folder, preset, between, None)
}

/// [`save_preset`] as on a disk that can't move a file without replacing
/// it: the copy-or-refuse way. With `failing`, the copy fails part-way.
#[doc(hidden)]
pub fn save_preset_cant_move(
    folder: &Path,
    preset: &SettingsPreset,
    failing: bool,
) -> Result<PathBuf, String> {
    save_inner(folder, preset, &|| {}, Some(failing))
}

/// [`save_preset_cant_move`] (copying, and not failing), with `between`
/// run as in [`save_preset_hooked`]: tests put another file at the
/// temporary file's name there (S2-A1).
#[doc(hidden)]
pub fn save_preset_cant_move_hooked(
    folder: &Path,
    preset: &SettingsPreset,
    between: &dyn Fn(),
) -> Result<PathBuf, String> {
    save_inner(folder, preset, between, Some(false))
}

/// A name as it is compared for a clash: composed (a Mac writes é as two
/// characters, a keyboard types one) and without regard to case.
fn fold(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

fn save_inner(
    folder: &Path,
    preset: &SettingsPreset,
    between: &dyn Fn(),
    cant_move: Option<bool>,
) -> Result<PathBuf, String> {
    check_name(&preset.name)?;
    if preset.groups.is_empty() {
        return Err("Choose at least one group of settings to save.".into());
    }
    preset
        .groups
        .check()
        .map_err(|why| format!("These settings can't be saved ({why})"))?;
    // The format is the oldest one that can hold the groups (call C18).
    let bytes = serde_json::to_vec_pretty(&SettingsPreset {
        format: preset.groups.format(),
        ..preset.clone()
    })
    .map_err(|_| "The settings couldn't be written.".to_string())?;
    let failed = |err: io::Error| format!("The settings couldn't be saved ({err}).");
    fs::create_dir_all(folder).map_err(failed)?;

    // In use: a file of that name, or a preset that is called that inside
    // its file (a copy made by hand keeps the name it had).
    let file_name = format!("{}.json", preset.name);
    let wanted = fold(&file_name);
    let named = fold(&preset.name);
    let taken = fs::read_dir(folder)
        .map_err(failed)?
        .flatten()
        .any(|entry| fold(&entry.file_name().to_string_lossy()) == wanted)
        || list_presets(folder)
            .iter()
            .flatten()
            .any(|listed| fold(&listed.name) == named);
    if taken {
        return Err(name_in_use(&preset.name));
    }
    let to = folder.join(&file_name);

    let (temp, mut file) = new_temp(folder, ".preset-").map_err(failed)?;
    let written = file.write_all(&bytes).and_then(|()| file.sync_all());
    if let Err(err) = written {
        // Emptied through its own handle and left: nothing here deletes.
        let _ = file.set_len(0);
        return Err(failed(err));
    }
    // The temporary file's own handle is kept to the end (S2-A1): it is
    // emptied, or copied from, through that handle only. Its name is never
    // opened again: another file could have been put at it in between.
    between();
    let moved = match cant_move {
        Some(_) => Err(io::Error::new(io::ErrorKind::Unsupported, "forced")),
        None => move_no_replace(&temp, &to),
    };
    if moved.is_ok() {
        return Ok(to);
    }
    // Not moved: the temporary file is left, but emptied, not full.
    let empty_temp = |file: &File| {
        let _ = file.set_len(0);
    };
    let err = match moved {
        Err(err) if err.kind() == io::ErrorKind::Unsupported => {
            // A folder opens for reading on Unix and fails at the first
            // read: a copy that fails part-way, for the test.
            let copied = if cant_move == Some(true) {
                copy_into_new(folder, &to)
            } else {
                file.rewind()
                    .map_err(|err| NotPlaced {
                        err,
                        left: Left::Nothing,
                    })
                    .and_then(|()| copy_reader_into_new(&mut file, &to))
            };
            empty_temp(&file);
            match copied {
                Ok(()) => return Ok(to),
                Err(NotPlaced {
                    err,
                    left: Left::Nothing,
                }) => err,
                Err(NotPlaced { err, left }) => {
                    let why = err.to_string();
                    return Err(match left {
                        Left::Emptied => name_held_by_empty_file(&preset.name, &why),
                        _ => name_held_by_unfinished_file(&preset.name, &why),
                    });
                }
            }
        }
        Err(err) => {
            empty_temp(&file);
            err
        }
        Ok(_) => return Ok(to),
    };
    match err.kind() {
        io::ErrorKind::AlreadyExists => Err(name_in_use(&preset.name)),
        _ => Err(failed(err)),
    }
}

/// A new file in `folder` with a name nothing else has: `create_new`
/// refuses one that exists. The name starts with `prefix`.
pub(crate) fn new_temp(folder: &Path, prefix: &str) -> io::Result<(PathBuf, File)> {
    let mut last = io::Error::other("no temporary name was free");
    for _ in 0..8 {
        let mut name = OsString::from(prefix);
        name.push(format!("{:016x}", random_u64()));
        name.push(".tmp");
        let path = folder.join(name);
        match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
        {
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
    fn a_label_shows_the_file_only_when_it_is_another_name() {
        let preset = |name: &str, stem: &str| SettingsPreset {
            name: name.into(),
            format: PRESET_FORMAT,
            groups: GroupValues::default(),
            file_stem: stem.into(),
        };
        assert_eq!(
            preset("Portra", "Portra copy").label(),
            "Portra (Portra copy)"
        );
        assert_eq!(preset("Portra", "Portra").label(), "Portra");
        assert_eq!(preset("Portra", "").label(), "Portra");
        // The same name composed another way, or in another case, is the
        // same name.
        assert_eq!(preset("Caf\u{e9}", "Cafe\u{301}").label(), "Caf\u{e9}");
        assert_eq!(preset("Portra", "PORTRA").label(), "Portra");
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

#[cfg(test)]
#[path = "settings_presets/review_acceptance.rs"]
mod review_acceptance;
