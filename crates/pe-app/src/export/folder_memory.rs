//! What the app remembers about a folder of scans: the film they were shot
//! on and the details written into exports. Kept in the app's own settings
//! folder, never in the folder of scans.

use crate::settings_presets::new_temp;
use pe_engine::{Conversion, FilmKind, FilmSetup};
use pe_io::ExportMeta;
use pe_sidecar::retrying;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// More than any remembered folder needs; a larger file is not ours.
const MAX_BYTES: u64 = 1 << 20;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderMemory {
    pub film: Option<FilmSetup>,
    pub meta: ExportMeta,
    /// Where this folder's scans were last exported to.
    pub last_export_folder: Option<PathBuf>,
    /// The roll setting: the conversion stored deliberately for this
    /// folder by *Use for this roll* (stage 3, Task 8, calls C6 and C8).
    /// Written only by that command, never during a drag. A memory written
    /// before it has none; an older build ignores it (no unknown-field
    /// check) and drops it when it writes the memory again.
    #[serde(deserialize_with = "lenient_roll")]
    pub roll: Option<RollSetting>,
}

/// A conversion kept for one roll, and what it was made for. It is used
/// only for a scan of the same film kind, ticks and channel count.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RollSetting {
    pub conversion: Conversion,
    pub film: FilmKind,
    /// Souped, redscale, cross-processed.
    pub ticks: (bool, bool, bool),
    /// 1 or 3.
    pub channels: u8,
}

impl RollSetting {
    /// Whether it is safe to use at all: a valid conversion and a channel
    /// count of 1 or 3.
    pub fn is_valid(&self) -> bool {
        matches!(self.channels, 1 | 3) && self.conversion.validate().is_ok()
    }

    /// Whether it was made for a scan of this film and channel count, with
    /// the same ticks.
    pub fn fits(&self, film: &FilmSetup, channels: u8) -> bool {
        self.film == film.film
            && self.ticks == (film.souped, film.redscale, film.cross_processed)
            && self.channels == channels
    }

    /// Whether its base can stand in for a base Auto cannot find: the same
    /// film kind and channel count (the ticks do not change the film base).
    pub fn base_fits(&self, film: &FilmSetup, channels: u8) -> bool {
        self.film == film.film && self.channels == channels
    }
}

/// A roll setting that can't be read (damaged, or from a newer build) is
/// the same as none: it must never take the film and the export details
/// with it. One that reads but breaks the rules is ignored too.
fn lenient_roll<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<RollSetting>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<Option<RollSetting>>(value)
        .ok()
        .flatten()
        .filter(RollSetting::is_valid))
}

/// One small file per folder of scans, named from the folder's path. The
/// path is first made canonical (the system's own spelling: separators,
/// letter case on Windows, `.` and `..`, links), so one folder is one
/// memory however it was reached; a folder that can't be resolved is named
/// as given.
#[doc(hidden)]
pub fn memory_path(config_dir: &Path, folder: &Path) -> PathBuf {
    let folder = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let hash = blake3::hash(folder.as_os_str().as_encoded_bytes()).to_hex();
    config_dir
        .join("folders")
        .join(format!("{}.json", &hash[..32]))
}

/// What is remembered for `folder`. Nothing remembered, or a file that
/// cannot be read: the defaults.
pub fn load_folder_memory(config_dir: &Path, folder: &Path) -> FolderMemory {
    let read = || -> Option<FolderMemory> {
        let file = fs::File::open(memory_path(config_dir, folder)).ok()?;
        let mut json = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut json).ok()?;
        if json.len() as u64 > MAX_BYTES {
            return None;
        }
        serde_json::from_slice(&json).ok()
    };
    read().unwrap_or_default()
}

/// Remembers `m` for `folder`. The file is written whole under another
/// name and then renamed, so a save that is cut short leaves the old one.
/// The other name is new and ours alone (`create_new`), so two copies of
/// the app saving at once can't touch each other's. Only the rename is
/// tried again while another program (a virus scanner, an indexer) is
/// holding the file, as with the edits file: a held rename leaves the
/// written file as it was.
///
/// If the save fails for good, nothing is deleted by name (S2-A1): our own
/// file is emptied through the handle that made it and left, since another
/// file could have been put at its name meanwhile.
pub fn save_folder_memory(config_dir: &Path, folder: &Path, m: &FolderMemory) -> io::Result<()> {
    let path = memory_path(config_dir, folder);
    let Some(parent) = path.parent() else {
        return Err(io::Error::other("no folder for the memory file"));
    };
    fs::create_dir_all(parent)?;
    let json = serde_json::to_vec_pretty(m).map_err(io::Error::from)?;
    let (temp, mut file) = new_temp(parent, ".memory-")?;
    if let Err(err) = file.write_all(&json) {
        let _ = file.set_len(0);
        return Err(err);
    }
    retrying(|| fs::rename(&temp, &path)).inspect_err(|_| {
        let _ = file.set_len(0);
    })
}

/// The line for the log when remembering `folder` failed for good. The
/// user isn't told: the folder just starts from the defaults next time.
pub fn failure_note(folder: &Path, err: &io::Error) -> String {
    format!("Couldn't remember the film for {}: {err}", folder.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_engine::{FilmKind, ScanType};

    #[test]
    fn one_folder_however_its_path_is_spelled() {
        let config = tempfile::tempdir().unwrap();
        let scans = tempfile::tempdir().unwrap();
        let folder = scans.path().join("goa");
        fs::create_dir(&folder).unwrap();
        let memory = FolderMemory {
            film: Some(FilmSetup {
                scan_type: ScanType::DevelopedPositive,
                film: FilmKind::Slide,
                souped: true,
                ..Default::default()
            }),
            ..FolderMemory::default()
        };
        // Saved under one spelling of the folder...
        let odd = scans.path().join(".").join("goa").join("..").join("goa");
        save_folder_memory(config.path(), &odd, &memory).unwrap();
        // ...found under others.
        assert_eq!(load_folder_memory(config.path(), &folder), memory);
        let mut slash = folder.clone().into_os_string();
        slash.push(std::path::MAIN_SEPARATOR_STR);
        assert_eq!(load_folder_memory(config.path(), Path::new(&slash)), memory);
        #[cfg(windows)]
        {
            let forward = folder.to_string_lossy().replace('\\', "/");
            assert_eq!(
                load_folder_memory(config.path(), Path::new(&forward)),
                memory
            );
            let upper = folder.to_string_lossy().to_uppercase();
            assert_eq!(load_folder_memory(config.path(), Path::new(&upper)), memory);
        }
    }

    #[test]
    fn folder_memory_roundtrip_and_isolated_per_folder() {
        let config = tempfile::tempdir().unwrap();
        let (goa, nepal) = (Path::new("/scans/goa"), Path::new("/scans/nepal"));
        let memory = FolderMemory {
            film: Some(FilmSetup {
                scan_type: ScanType::DevelopedPositive,
                film: FilmKind::Slide,
                souped: true,
                ..Default::default()
            }),
            meta: ExportMeta {
                film_stock: Some("Fujichrome Provia".into()),
                copyright: Some("© someone".into()),
                ..ExportMeta::default()
            },
            last_export_folder: Some(PathBuf::from("/exports/goa")),
            roll: None,
        };

        assert_eq!(
            load_folder_memory(config.path(), goa),
            FolderMemory::default()
        );
        save_folder_memory(config.path(), goa, &memory).unwrap();

        assert_eq!(load_folder_memory(config.path(), goa), memory);
        assert_eq!(
            load_folder_memory(config.path(), nepal),
            FolderMemory::default()
        );
        // Saving again replaces it.
        let plainer = FolderMemory {
            film: None,
            ..memory.clone()
        };
        save_folder_memory(config.path(), goa, &plainer).unwrap();
        assert_eq!(load_folder_memory(config.path(), goa), plainer);
    }

    #[test]
    fn a_damaged_memory_file_is_ignored() {
        let config = tempfile::tempdir().unwrap();
        let folder = Path::new("/scans/goa");
        save_folder_memory(config.path(), folder, &FolderMemory::default()).unwrap();
        fs::write(memory_path(config.path(), folder), b"{ not json").unwrap();

        assert_eq!(
            load_folder_memory(config.path(), folder),
            FolderMemory::default()
        );
    }

    #[test]
    fn an_oversized_memory_file_is_ignored() {
        let config = tempfile::tempdir().unwrap();
        let folder = Path::new("/scans/goa");
        save_folder_memory(config.path(), folder, &FolderMemory::default()).unwrap();
        let padded = format!("{{}}{}", " ".repeat(MAX_BYTES as usize));
        fs::write(memory_path(config.path(), folder), padded).unwrap();

        assert_eq!(
            load_folder_memory(config.path(), folder),
            FolderMemory::default()
        );
    }

    #[test]
    fn a_failed_save_is_an_error_and_is_described() {
        let config = tempfile::tempdir().unwrap();
        let folder = Path::new("/scans/goa");
        // Something that is not a folder where the memory's folder should be.
        fs::write(config.path().join("folders"), b"in the way").unwrap();
        let err = save_folder_memory(config.path(), folder, &FolderMemory::default()).unwrap_err();
        let note = failure_note(folder, &err);
        assert!(note.contains("/scans/goa"), "{note}");
        assert!(note.contains(&err.to_string()), "{note}");
    }

    #[test]
    fn a_failed_save_deletes_nothing_it_did_not_make() {
        let config = tempfile::tempdir().unwrap();
        let folder = Path::new("/scans/goa");
        let path = memory_path(config.path(), folder);
        // The rename can't succeed: a folder is where the file should go.
        fs::create_dir_all(&path).unwrap();
        // Files someone else put beside it, one at the name the temporary
        // file used to have.
        let dir = path.parent().unwrap().to_path_buf();
        let theirs = [
            path.with_extension("json.tmp"),
            dir.join(".memory-someone-else.tmp"),
        ];
        for t in &theirs {
            fs::write(t, b"not ours").unwrap();
        }
        let memory = FolderMemory {
            last_export_folder: Some(PathBuf::from("/exports/goa")),
            ..FolderMemory::default()
        };
        assert!(save_folder_memory(config.path(), folder, &memory).is_err());
        for t in &theirs {
            assert_eq!(fs::read(t).unwrap(), b"not ours", "{}", t.display());
        }
        // Our own file is left, but emptied: no full copy of the memory
        // lies about.
        let ours: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path() != path && !theirs.contains(&e.path()))
            .collect();
        assert_eq!(ours.len(), 1, "{ours:?}");
        assert_eq!(ours[0].metadata().unwrap().len(), 0);
    }

    fn roll() -> RollSetting {
        RollSetting {
            conversion: Conversion::neutral([0.3, 0.15, 0.056], pe_engine::BaseFrom::Border),
            film: FilmKind::ColourNegative,
            ticks: (false, false, false),
            channels: 3,
        }
    }

    fn write_raw(config: &Path, folder: &Path, json: &str) {
        let path = memory_path(config, folder);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, json).unwrap();
    }

    #[test]
    fn a_memory_written_before_the_roll_setting_still_loads() {
        let config = tempfile::tempdir().unwrap();
        let folder = Path::new("/scans/old");
        write_raw(
            config.path(),
            folder,
            r#"{"film":{"film":"Slide","souped":true},"meta":{},"last_export_folder":null}"#,
        );
        let memory = load_folder_memory(config.path(), folder);
        assert_eq!(memory.roll, None);
        assert_eq!(memory.film.map(|f| f.film), Some(FilmKind::Slide));
    }

    #[test]
    fn the_roll_setting_roundtrips() {
        let config = tempfile::tempdir().unwrap();
        let folder = Path::new("/scans/roll");
        let memory = FolderMemory {
            roll: Some(roll()),
            ..FolderMemory::default()
        };
        save_folder_memory(config.path(), folder, &memory).unwrap();
        assert_eq!(load_folder_memory(config.path(), folder), memory);
    }

    #[test]
    fn a_roll_setting_that_breaks_the_rules_is_ignored_and_loses_nothing_else() {
        let config = tempfile::tempdir().unwrap();
        for (i, base) in [0.0f32, 1.0e30, f32::INFINITY].into_iter().enumerate() {
            let folder = PathBuf::from(format!("/scans/bad{i}"));
            let mut bad = roll();
            bad.conversion.base = [base; 3];
            let memory = FolderMemory {
                film: Some(FilmSetup::default()),
                roll: Some(bad),
                ..FolderMemory::default()
            };
            save_folder_memory(config.path(), &folder, &memory).unwrap();
            let read = load_folder_memory(config.path(), &folder);
            assert_eq!(read.roll, None, "base {base}");
            assert!(read.film.is_some(), "base {base}: the film is kept");
        }
        // A channel count that is not 1 or 3, and a roll that isn't a roll.
        let folder = Path::new("/scans/odd");
        let mut odd = roll();
        odd.channels = 2;
        let memory = FolderMemory {
            film: Some(FilmSetup::default()),
            roll: Some(odd),
            ..FolderMemory::default()
        };
        save_folder_memory(config.path(), folder, &memory).unwrap();
        assert_eq!(load_folder_memory(config.path(), folder).roll, None);
        write_raw(
            config.path(),
            folder,
            r#"{"film":{"film":"Slide"},"roll":"nonsense"}"#,
        );
        let read = load_folder_memory(config.path(), folder);
        assert_eq!(read.roll, None);
        assert!(read.film.is_some());
    }

    #[test]
    fn a_roll_setting_fits_the_film_ticks_and_channels_it_was_made_for() {
        let setting = roll();
        let film = FilmSetup {
            film: FilmKind::ColourNegative,
            ..FilmSetup::default()
        };
        assert!(setting.fits(&film, 3));
        assert!(!setting.fits(&film, 1));
        let souped = FilmSetup {
            souped: true,
            ..film.clone()
        };
        assert!(!setting.fits(&souped, 3));
        assert!(setting.base_fits(&souped, 3));
        let slide = FilmSetup {
            film: FilmKind::Slide,
            ..film
        };
        assert!(!setting.fits(&slide, 3) && !setting.base_fits(&slide, 3));
    }

    /// A build from before the roll setting (this struct as it was) reads a
    /// memory that holds one: it has no unknown-field check, so the roll is
    /// ignored, and its own file goes on loading.
    #[test]
    fn an_older_build_ignores_the_roll_setting() {
        #[derive(Debug, Default, Deserialize)]
        #[serde(default)]
        struct Stage2Memory {
            film: Option<FilmSetup>,
            meta: ExportMeta,
            last_export_folder: Option<PathBuf>,
        }
        let memory = FolderMemory {
            film: Some(FilmSetup::default()),
            roll: Some(roll()),
            ..FolderMemory::default()
        };
        let json = serde_json::to_vec(&memory).unwrap();
        let old: Stage2Memory = serde_json::from_slice(&json).unwrap();
        assert_eq!(old.film, memory.film);
        assert_eq!(old.meta, memory.meta);
        assert_eq!(old.last_export_folder, None);
    }
}
