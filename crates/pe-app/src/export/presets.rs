//! Export presets (plan, Task 16): three built in, and the user's own as
//! JSON files in `Documents/PhotoEditor/Export Presets/`. A preset holds
//! what to export only, never the photo's details.

use crate::settings_presets::new_temp;
use pe_engine::{ExportFormat, ExportSize, ExportSpec, OutputProfile, validate_spec};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;

/// More than any preset needs; a larger file is not one.
const MAX_PRESET_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExportPreset {
    pub name: String,
    pub spec: ExportSpec,
    /// Added to the file name, before the extension.
    pub suffix: String,
    pub builtin: bool,
}

pub fn builtin_presets() -> Vec<ExportPreset> {
    let builtin = |name: &str, format, size, profile, suffix: &str| ExportPreset {
        name: name.into(),
        spec: ExportSpec {
            format,
            size,
            profile,
        },
        suffix: suffix.into(),
        builtin: true,
    };
    vec![
        builtin(
            "TIFF 16-bit (print / archive)",
            ExportFormat::Tiff {
                sixteen_bit: true,
                lzw: true,
            },
            ExportSize::Original,
            OutputProfile::Source,
            "",
        ),
        builtin(
            "JPEG (web / phone)",
            ExportFormat::Jpeg { quality: 90 },
            ExportSize::LongEdgePx(2048),
            OutputProfile::Srgb,
            "",
        ),
        builtin(
            "For cyanoneg",
            ExportFormat::Tiff {
                sixteen_bit: true,
                lzw: false,
            },
            ExportSize::Print {
                long_edge_mm: 200.0,
                ppi: 360.0,
            },
            OutputProfile::Srgb,
            "_cyanoneg",
        ),
    ]
}

fn is_builtin_name(name: &str) -> bool {
    builtin_presets()
        .iter()
        .any(|b| b.name.eq_ignore_ascii_case(name.trim()))
}

/// Characters a file name can't hold, as `_`.
fn safe_name(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect()
}

/// Opened without waiting, and refused unless the opened handle is an
/// ordinary file (S2-L1): a pipe named `.json` would otherwise wait for a
/// writer for ever while the worker holds `export_preset_io`. Links are
/// still followed, as before.
fn read_preset(path: &Path) -> Option<ExportPreset> {
    let file = pe_engine::open_without_waiting(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut json = Vec::new();
    file.take(MAX_PRESET_BYTES + 1)
        .read_to_end(&mut json)
        .ok()?;
    if json.len() as u64 > MAX_PRESET_BYTES {
        return None;
    }
    let mut preset: ExportPreset = serde_json::from_slice(&json).ok()?;
    validate_spec(&preset.spec).ok()?;
    if preset.name.trim().is_empty() || is_builtin_name(&preset.name) {
        return None;
    }
    preset.builtin = false;
    Some(preset)
}

/// The built-ins, then the user's presets by name. A file that isn't a
/// valid preset is left out.
pub fn load_presets(dir: &Path) -> Vec<ExportPreset> {
    let mut user: Vec<ExportPreset> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                })
                .filter_map(|p| read_preset(&p))
                .collect()
        })
        .unwrap_or_default();
    user.sort_by_key(|p| p.name.to_lowercase());
    let mut all = builtin_presets();
    all.extend(user);
    all
}

/// Saves a user preset. A built-in's name, or a spec that fails
/// `validate_spec`, is an error.
pub fn save_preset(dir: &Path, p: &ExportPreset) -> io::Result<()> {
    let refuse = |why: &str| io::Error::new(io::ErrorKind::InvalidInput, why.to_string());
    if p.name.trim().is_empty() {
        return Err(refuse("a preset needs a name"));
    }
    if is_builtin_name(&p.name) {
        return Err(refuse("that is the name of a built-in preset"));
    }
    validate_spec(&p.spec).map_err(|err| refuse(&err.to_string()))?;
    let preset = ExportPreset {
        builtin: false,
        ..p.clone()
    };
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.json", safe_name(p.name.trim())));
    let json = serde_json::to_vec_pretty(&preset).map_err(io::Error::from)?;
    // Written whole under a new name that is ours alone (`create_new`), so
    // two saves at once can't touch each other's file, and then renamed.
    // If the save fails nothing is deleted by name: our own file is
    // emptied through the handle that made it and left, since another
    // file could have been put at its name meanwhile.
    let (temp, mut file) = new_temp(dir, ".export-preset-")?;
    if let Err(err) = file.write_all(&json) {
        let _ = file.set_len(0);
        return Err(err);
    }
    fs::rename(&temp, &path).inspect_err(|_| {
        let _ = file.set_len(0);
    })
}

/// `<scan stem>[ - <version>]<suffix>.<tif|jpg>`: the version's name only
/// when there is more than one, with characters files can't hold made `_`.
pub fn default_filename(
    scan: &Path,
    version_name: &str,
    version_count: usize,
    p: &ExportPreset,
) -> String {
    let stem = scan
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let version = if version_count > 1 {
        format!(" - {}", safe_name(version_name))
    } else {
        String::new()
    };
    let ext = match p.spec.format {
        ExportFormat::Tiff { .. } => "tif",
        ExportFormat::Jpeg { .. } => "jpg",
    };
    format!("{stem}{version}{}.{ext}", safe_name(&p.suffix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn builtin_values() {
        let b = builtin_presets();
        assert_eq!(b.len(), 3);
        assert!(b.iter().all(|p| p.builtin));
        assert_eq!(b[0].name, "TIFF 16-bit (print / archive)");
        assert_eq!(
            b[0].spec,
            ExportSpec {
                format: ExportFormat::Tiff {
                    sixteen_bit: true,
                    lzw: true
                },
                size: ExportSize::Original,
                profile: OutputProfile::Source,
            }
        );
        assert_eq!(b[0].suffix, "");
        assert_eq!(b[1].name, "JPEG (web / phone)");
        assert_eq!(
            b[1].spec,
            ExportSpec {
                format: ExportFormat::Jpeg { quality: 90 },
                size: ExportSize::LongEdgePx(2048),
                profile: OutputProfile::Srgb,
            }
        );
        assert_eq!(b[1].suffix, "");
        assert_eq!(b[2].name, "For cyanoneg");
        assert_eq!(
            b[2].spec,
            ExportSpec {
                format: ExportFormat::Tiff {
                    sixteen_bit: true,
                    lzw: false
                },
                size: ExportSize::Print {
                    long_edge_mm: 200.0,
                    ppi: 360.0
                },
                profile: OutputProfile::Srgb,
            }
        );
        assert_eq!(b[2].suffix, "_cyanoneg");
    }

    fn user(name: &str, size: ExportSize) -> ExportPreset {
        ExportPreset {
            name: name.into(),
            spec: ExportSpec {
                format: ExportFormat::Jpeg { quality: 80 },
                size,
                profile: OutputProfile::Srgb,
            },
            suffix: "_web".into(),
            builtin: false,
        }
    }

    #[test]
    fn user_presets_roundtrip_and_sort() {
        let dir = tempfile::tempdir().unwrap();
        let zebra = user("Zebra", ExportSize::LongEdgePx(1000));
        let apple = user("apple", ExportSize::LongEdgePx(1600));
        save_preset(dir.path(), &zebra).unwrap();
        save_preset(dir.path(), &apple).unwrap();
        let all = load_presets(dir.path());
        assert_eq!(all.len(), 5);
        assert!(all[..3].iter().all(|p| p.builtin));
        assert_eq!(all[3], apple);
        assert_eq!(all[4], zebra);
        // Saving again under the same name replaces it.
        let smaller = user("apple", ExportSize::LongEdgePx(800));
        save_preset(dir.path(), &smaller).unwrap();
        assert_eq!(load_presets(dir.path())[3], smaller);
        // No folder yet: the built-ins.
        assert_eq!(load_presets(&dir.path().join("none")).len(), 3);
    }

    #[test]
    fn a_failed_save_deletes_nothing_it_did_not_make() {
        let dir = tempfile::tempdir().unwrap();
        // The rename can't succeed: a folder is where the file should go.
        fs::create_dir(dir.path().join("Web.json")).unwrap();
        // Files someone else put beside it, one at the name the temporary
        // file used to have.
        let theirs = [
            dir.path().join("Web.json.tmp"),
            dir.path().join(".export-preset-someone-else.tmp"),
        ];
        for t in &theirs {
            fs::write(t, b"not ours").unwrap();
        }
        assert!(save_preset(dir.path(), &user("Web", ExportSize::Original)).is_err());
        for t in &theirs {
            assert_eq!(fs::read(t).unwrap(), b"not ours", "{}", t.display());
        }
        // Our own file is left, but emptied: no full copy lies about.
        let ours: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.path() != dir.path().join("Web.json") && !theirs.contains(&e.path()))
            .collect();
        assert_eq!(ours.len(), 1, "{ours:?}");
        assert_eq!(ours[0].metadata().unwrap().len(), 0);
    }

    #[test]
    fn builtin_names_cannot_be_saved_over() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["For cyanoneg", "for CYANONEG", "JPEG (web / phone)"] {
            assert!(save_preset(dir.path(), &user(name, ExportSize::Original)).is_err());
        }
        assert_eq!(load_presets(dir.path()).len(), 3);
    }

    #[test]
    fn malformed_presets_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        save_preset(dir.path(), &user("Good", ExportSize::LongEdgePx(1200))).unwrap();
        assert!(save_preset(dir.path(), &user("Zero", ExportSize::LongEdgePx(0))).is_err());
        let write = |name: &str, json: &str| fs::write(dir.path().join(name), json).unwrap();
        write(
            "zero.json",
            r#"{"name":"Zero","spec":{"format":{"Jpeg":{"quality":80}},"size":{"LongEdgePx":0},"profile":"Srgb"},"suffix":"","builtin":false}"#,
        );
        write(
            "negative.json",
            r#"{"name":"Negative","spec":{"format":{"Tiff":{"sixteen_bit":true,"lzw":true}},"size":{"Print":{"long_edge_mm":200.0,"ppi":-360.0}},"profile":"Srgb"},"suffix":"","builtin":false}"#,
        );
        write(
            "quality.json",
            r#"{"name":"Quality","spec":{"format":{"Jpeg":{"quality":0}},"size":"Original","profile":"Srgb"},"suffix":"","builtin":false}"#,
        );
        write("garbage.json", "this is not json");
        // A file claiming to be a built-in is a user preset, under its name.
        write(
            "sneaky.json",
            r#"{"name":"For cyanoneg","spec":{"format":{"Jpeg":{"quality":80}},"size":"Original","profile":"Srgb"},"suffix":"","builtin":true}"#,
        );
        let names: Vec<String> = load_presets(dir.path())
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(
            names,
            [
                "TIFF 16-bit (print / archive)",
                "JPEG (web / phone)",
                "For cyanoneg",
                "Good"
            ]
        );
    }

    #[test]
    fn default_filename_cases() {
        let scan = Path::new("/scans/Roll 14_19.tif");
        let b = builtin_presets();
        assert_eq!(
            default_filename(scan, "Version 1", 1, &b[0]),
            "Roll 14_19.tif"
        );
        assert_eq!(
            default_filename(scan, "Version 1", 1, &b[2]),
            "Roll 14_19_cyanoneg.tif"
        );
        assert_eq!(
            default_filename(scan, "B&W", 2, &b[1]),
            "Roll 14_19 - B&W.jpg"
        );
        assert_eq!(
            default_filename(scan, "a/b:c", 2, &b[0]),
            "Roll 14_19 - a_b_c.tif"
        );
        assert_eq!(
            default_filename(scan, "x*?\"<>|\\\u{7}y", 3, &b[0]),
            "Roll 14_19 - x________y.tif"
        );
    }
}
