//! Format 4 of the edits file: the film ticks, the negative conversion and
//! the trim; and reading formats 1 to 3 into it.

#![allow(clippy::unwrap_used)]

use pe_engine::{BaseFrom, Conversion, EditDoc, FilmKind, ScanType, SourceFile, Tone, hash_source};
use pe_sidecar::{FORMAT_VERSION, Loaded, Sidecar, SidecarError, load, load_main_only, save};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn place() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scan.tif.pedit");
    (dir, path)
}

fn bak(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    PathBuf::from(name)
}

fn zip_with(json: &[u8]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    w.start_file("edit.json", opts).unwrap();
    w.write_all(json).unwrap();
    w.finish().unwrap().into_inner()
}

fn stored_json(path: &Path) -> serde_json::Value {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut json = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("edit.json").unwrap(), &mut json).unwrap();
    serde_json::from_str(&json).unwrap()
}

fn fixture3() -> PathBuf {
    PathBuf::from("tests/data/format3_stage2.pedit")
}

/// The fixture, opened.
fn stage_2_file() -> Sidecar {
    let (_dir, path) = place();
    fs::copy(fixture3(), &path).unwrap();
    load_main_only(&path).unwrap()
}

/// `value` written as the file of a scan, and read.
fn read_json(value: &serde_json::Value) -> Result<Sidecar, SidecarError> {
    let (_dir, path) = place();
    fs::write(&path, zip_with(&serde_json::to_vec(value).unwrap())).unwrap();
    load_main_only(&path)
}

/// The fixture as a format 4 file holding `conversion` in its first version,
/// as JSON, ready to be damaged.
fn format_4_json() -> serde_json::Value {
    let mut s = stage_2_file();
    s.versions[0].doc.conversion = Some(Conversion::default());
    serde_json::to_value(&s).unwrap()
}

/// The tone the stage 2 code wrote into the fixture's two versions.
fn stage_2_tones() -> [Tone; 2] {
    let mut first = Tone::default();
    first.levels.master.in_black = 0.05;
    first.levels.master.in_white = 0.95;
    first.levels.master.gamma = 1.2;
    first.levels.red.out_white = 0.9;
    first.curves.master.points = vec![[0.0, 0.0], [0.25, 0.2], [0.75, 0.8], [1.0, 1.0]];
    first.saturation.saturation = 20.0;
    first.saturation.vibrance = -10.0;
    let mut second = Tone {
        levels: first.levels.clone(),
        ..Tone::default()
    };
    second.curves.master.points = first.curves.master.points.clone();
    second.saturation.vibrance = -10.0;
    second.levels.blue.gamma = 0.8;
    second.curves.blue.points = vec![[0.0, 0.1], [0.5, 0.5], [1.0, 0.9]];
    second.saturation.saturation = -35.0;
    [first, second]
}

#[test]
fn format_4_is_the_current_format() {
    assert_eq!(FORMAT_VERSION, 4);
}

#[test]
fn a_format_3_file_written_by_the_stage_2_code_opens_and_saves_as_format_4() {
    // `tests/data/format3_stage2.pedit` was written by the stage 2 code (main
    // at `71d216e`) by a throwaway test, not by today's serialiser: the scan
    // is `pe_testkit::hdri_raw(160, 128)` (a raw negative), the fingerprint
    // and whole-file hash are that scan's real ones, the lineage is
    // `0123456789abcdef0123456789abcdef` and the save count 7. Two versions,
    // "Version 1" (souped, turned once) and "Second", both with tone set
    // (Levels, Curves points, saturation); the first is current.
    let (_dir, path) = place();
    fs::copy(fixture3(), &path).unwrap();
    assert_eq!(stored_json(&path)["format_version"], 3);
    let s = load_main_only(&path).unwrap();
    assert_eq!(s.format_version, FORMAT_VERSION);
    assert_eq!(s.save_count, 7);
    assert_eq!(s.lineage, "0123456789abcdef0123456789abcdef");
    assert_eq!((s.fingerprint.width, s.fingerprint.height), (160, 128));
    let names: Vec<&str> = s.versions.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["Version 1", "Second"]);
    let tones = stage_2_tones();
    for (i, version) in s.versions.iter().enumerate() {
        let doc = &version.doc;
        assert_eq!(doc.conversion, None, "version {i}");
        assert_eq!(doc.geometry.trim, None, "version {i}");
        assert!(!doc.film.redscale, "version {i}");
        assert!(!doc.film.cross_processed, "version {i}");
        assert_eq!(doc.film.scan_type, ScanType::RawNegative, "version {i}");
        assert_eq!(doc.film.film, FilmKind::ColourNegative, "version {i}");
        assert_eq!(
            doc.tone, tones[i],
            "version {i}: the tone the stage 2 code wrote"
        );
        assert_ne!(doc.tone, Tone::default());
    }
    assert!(s.versions[0].doc.film.souped);
    assert_eq!(s.versions[0].doc.geometry.quarter_turns, 1);

    // The scan it was made for is the one the testkit makes: the app opens
    // the file as a match, not as "fingerprint differs".
    let scan_dir = tempfile::tempdir().unwrap();
    let scan = scan_dir.path().join("scan.tif");
    fs::write(&scan, pe_testkit::hdri_raw(160, 128)).unwrap();
    let mut src = SourceFile::open(&scan).unwrap();
    let stamp = src.stamp().unwrap();
    assert_eq!(src.fingerprint(160, 128).unwrap(), s.fingerprint);
    let hash = hash_source(&scan, stamp, &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    assert_eq!(Some(hash), s.scan_full_hash);

    // Saved once: format 4, and it loads back as it was. The backup is the
    // stage 2 file, which still opens.
    save(&path, &s, None).unwrap();
    let value = stored_json(&path);
    assert_eq!(value["format_version"], 4);
    assert_eq!(
        value["versions"][0]["doc"]["conversion"],
        serde_json::Value::Null
    );
    assert_eq!(load_main_only(&path).unwrap(), s);
    assert_eq!(stored_json(&bak(&path))["format_version"], 3);
    assert_eq!(load_main_only(&bak(&path)).unwrap(), s);
}

#[test]
fn format_1_and_2_files_still_open() {
    for (file, from) in [
        ("tests/data/format1_custom_profile.pedit", 1),
        ("tests/data/format2_stage1.pedit", 2),
    ] {
        let (_dir, path) = place();
        fs::copy(file, &path).unwrap();
        assert_eq!(stored_json(&path)["format_version"], from, "{file}");
        let s = load_main_only(&path).unwrap();
        assert_eq!(s.format_version, FORMAT_VERSION, "{file}");
        for version in &s.versions {
            // Tone default as before; the new fields at their defaults.
            assert_eq!(version.doc.tone, Tone::default(), "{file}");
            assert_eq!(version.doc.conversion, None, "{file}");
            assert_eq!(version.doc.geometry.trim, None, "{file}");
            assert!(!version.doc.film.redscale && !version.doc.film.cross_processed);
        }
        // Saved, it is format 4; the backup is the old file, still readable.
        save(&path, &s, None).unwrap();
        assert_eq!(stored_json(&path)["format_version"], 4, "{file}");
        assert_eq!(load_main_only(&path).unwrap(), s, "{file}");
        assert_eq!(stored_json(&bak(&path))["format_version"], from, "{file}");
        assert_eq!(load_main_only(&bak(&path)).unwrap(), s, "{file}");
        assert!(matches!(load(&path), Ok(Loaded::Ok(_))));
    }
}

#[test]
fn new_fields_in_an_older_file_are_ignored() {
    for format in [3, 2] {
        let mut value = format_4_json();
        value["format_version"] = format.into();
        for version in value["versions"].as_array_mut().unwrap() {
            let doc = version["doc"].as_object_mut().unwrap();
            doc.insert(
                "conversion".into(),
                serde_json::to_value(Conversion::default()).unwrap(),
            );
            doc["geometry"]["trim"] = serde_json::json!({"x0": 0, "y0": 0, "x1": 100, "y1": 100});
            doc["film"]["redscale"] = true.into();
            doc["film"]["cross_processed"] = true.into();
            if format == 2 {
                doc.remove("tone");
            }
        }
        let s = read_json(&value).unwrap();
        assert_eq!(s.format_version, FORMAT_VERSION);
        for version in &s.versions {
            assert_eq!(version.doc.conversion, None, "format {format}");
            assert_eq!(version.doc.geometry.trim, None, "format {format}");
            assert!(!version.doc.film.redscale, "format {format}");
            assert!(!version.doc.film.cross_processed, "format {format}");
        }
        // Tone: kept from format 3, the default in format 2.
        let tones = stage_2_tones();
        assert_eq!(
            s.versions[0].doc.tone,
            if format == 3 {
                tones[0].clone()
            } else {
                Tone::default()
            }
        );
    }
}

type Damage = Box<dyn Fn(&mut serde_json::Value)>;

fn damaging(f: impl Fn(&mut serde_json::Value) + 'static) -> Damage {
    Box::new(f)
}

/// A conversion field of the first version, as JSON.
fn conversion_of(value: &mut serde_json::Value) -> &mut serde_json::Value {
    &mut value["versions"][0]["doc"]["conversion"]
}

#[test]
fn conversion_values_out_of_range_make_the_file_corrupt() {
    use serde_json::json;
    // The undamaged conversion is read as it was written.
    let s = read_json(&format_4_json()).unwrap();
    assert_eq!(s.versions[0].doc.conversion, Some(Conversion::default()));

    let mut cases: Vec<(String, Damage)> = vec![
        (
            "base 0".into(),
            damaging(|v| conversion_of(v)["base"] = json!([0.0, 1.0, 1.0])),
        ),
        (
            "base 2".into(),
            damaging(|v| conversion_of(v)["base"] = json!([1.0, 1.0, 2.0])),
        ),
        (
            "white past the reach".into(),
            damaging(|v| {
                conversion_of(v)["base"] = json!([1.0e-4, 1.0e-4, 1.0e-4]);
                conversion_of(v)["shadows"] = json!([0.1, 0.1, 0.1]);
                conversion_of(v)["highlights"] = json!([1.1179, 1.1179, 1.1179]);
            }),
        ),
        (
            "black above white".into(),
            damaging(|v| {
                conversion_of(v)["shadows"] = json!([3.0, 0.1, 0.1]);
                conversion_of(v)["highlights"] = json!([2.0, 2.0, 2.0]);
            }),
        ),
        (
            "one channel's span under the least".into(),
            damaging(|v| {
                conversion_of(v)["shadows"] = json!([0.1, 0.1, 0.1]);
                conversion_of(v)["highlights"] = json!([2.0, 0.12, 2.0]);
            }),
        ),
        (
            "black over the most".into(),
            damaging(|v| conversion_of(v)["shadows"] = json!([0.1, 4.5, 0.1])),
        ),
        (
            "black below zero with the balance".into(),
            damaging(|v| {
                conversion_of(v)["shadows"] = json!([0.0, 0.0, 0.0]);
                conversion_of(v)["shadow_balance"] = json!([0.0, -100.0, 0.0]);
            }),
        ),
        (
            "balance 1000".into(),
            damaging(|v| conversion_of(v)["shadow_balance"] = json!([0.0, 0.0, 1000.0])),
        ),
        (
            "white balance 1000".into(),
            damaging(|v| conversion_of(v)["highlight_balance"] = json!([1000.0, 0.0, 0.0])),
        ),
        (
            "exposure 1e30".into(),
            damaging(|v| conversion_of(v)["exposure"] = json!(1.0e30)),
        ),
        (
            "contrast -1e30".into(),
            damaging(|v| conversion_of(v)["contrast"] = json!(-1.0e30)),
        ),
        (
            "recipe 0".into(),
            damaging(|v| conversion_of(v)["recipe"] = json!(0)),
        ),
    ];
    // 1e39 is infinity in f32, in each field.
    for field in [
        "base",
        "shadows",
        "highlights",
        "shadow_balance",
        "highlight_balance",
    ] {
        cases.push((
            format!("{field} 1e39"),
            damaging(move |v| {
                conversion_of(v)[field] = serde_json::from_str("[1.0, 1e39, 1.0]").unwrap();
            }),
        ));
    }
    for field in ["exposure", "contrast"] {
        cases.push((
            format!("{field} 1e39"),
            damaging(move |v| {
                conversion_of(v)[field] = serde_json::from_str("1e39").unwrap();
            }),
        ));
    }
    // The same in the second version.
    cases.push((
        "second version".into(),
        damaging(|v| v["versions"][1]["doc"]["conversion"] = json!({"base": [0.0, 1.0, 1.0]})),
    ));
    for (why, damage) in cases {
        let mut value = format_4_json();
        damage(&mut value);
        let (_dir, path) = place();
        fs::write(&path, zip_with(&serde_json::to_vec(&value).unwrap())).unwrap();
        assert!(
            matches!(load_main_only(&path), Err(SidecarError::Corrupt)),
            "{why}: {:?}",
            load_main_only(&path).map(|_| ())
        );
    }
}

#[test]
fn an_empty_conversion_in_a_format_4_file_reads_as_the_default() {
    let mut value = format_4_json();
    value["versions"][0]["doc"]["conversion"] = serde_json::json!({});
    let s = read_json(&value).unwrap();
    assert_eq!(s.versions[0].doc.conversion, Some(Conversion::default()));
    s.validate().unwrap();
    // And it saves and reads back.
    let (_dir, path) = place();
    save(&path, &s, None).unwrap();
    assert_eq!(load_main_only(&path).unwrap(), s);
}

#[test]
fn invalid_new_fields_in_a_format_3_file_are_reset_before_any_check() {
    use serde_json::json;
    // The scan is 160 x 128.
    for (why, field, value) in [
        ("base 0", "conversion", json!({"base": [0.0, 1.0, 1.0]})),
        ("newer recipe", "conversion", json!({"recipe": 2})),
        ("recipe 0", "conversion", json!({"recipe": 0})),
        (
            "white past reach",
            "conversion",
            json!({"base": [1.0e-4, 1.0e-4, 1.0e-4], "highlights": [1.1179, 1.1179, 1.1179]}),
        ),
        (
            "trim past the scan",
            "trim",
            json!({"x0": 0, "y0": 0, "x1": 500, "y1": 500}),
        ),
        (
            "trim of zero size",
            "trim",
            json!({"x0": 5, "y0": 5, "x1": 5, "y1": 5}),
        ),
    ] {
        for version in [0, 1] {
            let mut file = format_4_json();
            file["format_version"] = 3.into();
            let doc = file["versions"][version]["doc"].as_object_mut().unwrap();
            if field == "conversion" {
                doc.insert("conversion".into(), value.clone());
            } else {
                doc["geometry"]["trim"] = value.clone();
            }
            let s = read_json(&file).unwrap_or_else(|e| panic!("{why} (version {version}): {e}"));
            assert_eq!(s.versions[version].doc.conversion, None, "{why}");
            assert_eq!(s.versions[version].doc.geometry.trim, None, "{why}");
        }
    }
}

#[test]
fn a_trim_outside_the_scan_makes_the_file_corrupt() {
    use serde_json::json;
    // The scan is 160 × 128.
    for trim in [
        json!({"x0": 0, "y0": 0, "x1": 160, "y1": 128}),
        json!({"x0": 10, "y0": 10, "x1": 74, "y1": 74}),
    ] {
        let mut value = format_4_json();
        value["versions"][0]["doc"]["geometry"]["trim"] = trim.clone();
        let s = read_json(&value).unwrap();
        assert!(s.versions[0].doc.geometry.trim.is_some(), "{trim}");
    }
    for (why, trim) in [
        (
            "x1 past the width",
            json!({"x0": 0, "y0": 0, "x1": 161, "y1": 128}),
        ),
        (
            "y1 past the height",
            json!({"x0": 0, "y0": 0, "x1": 160, "y1": 129}),
        ),
        ("zero size", json!({"x0": 5, "y0": 5, "x1": 5, "y1": 5})),
        (
            "x0 after x1",
            json!({"x0": 100, "y0": 0, "x1": 20, "y1": 128}),
        ),
        (
            "a side of 63",
            json!({"x0": 0, "y0": 0, "x1": 63, "y1": 128}),
        ),
        (
            "a side of 63 high",
            json!({"x0": 0, "y0": 0, "x1": 160, "y1": 63}),
        ),
        (
            "a very large number",
            json!({"x0": 0, "y0": 0, "x1": 4_294_967_295u64, "y1": 128}),
        ),
    ] {
        for version in [0, 1] {
            let mut value = format_4_json();
            value["versions"][version]["doc"]["geometry"]["trim"] = trim.clone();
            assert!(
                matches!(read_json(&value), Err(SidecarError::Corrupt)),
                "{why} in version {version}"
            );
        }
    }
}

#[test]
fn a_newer_recipe_opens_read_only() {
    use serde_json::json;
    // Recipe 2 is a newer version's conversion: not damaged.
    for version in [0, 1] {
        let mut value = format_4_json();
        value["versions"][version]["doc"]["conversion"] = json!({"recipe": 2});
        assert!(
            matches!(read_json(&value), Err(SidecarError::TooNew)),
            "version {version}"
        );
        // Even where something else in the file is also wrong: only a newer
        // version could know what its rules were.
        value["versions"][1 - version]["doc"]["conversion"] = json!({"base": [0.0, 1.0, 1.0]});
        assert!(matches!(read_json(&value), Err(SidecarError::TooNew)));
    }
    // Recipe 0 is damage.
    let mut value = format_4_json();
    value["versions"][0]["doc"]["conversion"] = json!({"recipe": 0});
    assert!(matches!(read_json(&value), Err(SidecarError::Corrupt)));
    // And saving a newer conversion is refused as too new, not as damaged.
    let mut s = stage_2_file();
    s.versions[0].doc.conversion = Some(Conversion {
        recipe: 2,
        ..Conversion::default()
    });
    let (_dir, path) = place();
    assert!(matches!(save(&path, &s, None), Err(SidecarError::TooNew)));
}

#[test]
fn a_newer_recipe_is_found_before_the_full_read() {
    use serde_json::json;
    // A future file the full read cannot parse is still "made by a newer
    // version", not damaged: it must not fall back to the backup either.
    for (why, conversion) in [
        (
            "an unknown base_from",
            json!({"recipe": 2, "base_from": "Scanner"}),
        ),
        ("recipe 300", json!({"recipe": 300})),
        (
            "a changed field type",
            json!({"recipe": 2, "base": {"red": 1.0}}),
        ),
    ] {
        let mut value = format_4_json();
        value["versions"][1]["doc"]["conversion"] = conversion;
        assert!(
            matches!(read_json(&value), Err(SidecarError::TooNew)),
            "{why}"
        );
    }
    // Recipe 0 stays damaged.
    let mut value = format_4_json();
    value["versions"][0]["doc"]["conversion"] = json!({"recipe": 0});
    assert!(matches!(read_json(&value), Err(SidecarError::Corrupt)));

    // Next to a valid backup, `load` says TooNew and does not recover it.
    let (_dir, path) = place();
    let s = stage_2_file();
    save(&path, &s, None).unwrap();
    let mut next = s.clone();
    next.save_count += 1;
    save(&path, &next, None).unwrap();
    assert!(bak(&path).exists());
    let mut value = format_4_json();
    value["versions"][0]["doc"]["conversion"] = json!({"recipe": 2, "base_from": "Scanner"});
    fs::write(&path, zip_with(&serde_json::to_vec(&value).unwrap())).unwrap();
    assert!(matches!(load(&path), Err(SidecarError::TooNew)));
}

#[test]
fn a_saved_conversion_and_trim_load_back_equal() {
    let mut s = stage_2_file();
    let mut conversion = Conversion::neutral([0.8, 0.6, 0.4], BaseFrom::Border);
    conversion.exposure = 1.5;
    conversion.contrast = -20.0;
    conversion.shadow_balance = [10.0, -5.0, 0.0];
    s.versions[0].doc.conversion = Some(conversion);
    s.versions[0].doc.geometry.trim = Some(pe_engine::Trim {
        x0: 8,
        y0: 4,
        x1: 150,
        y1: 120,
    });
    s.versions[1].doc.film.redscale = true;
    s.versions[1].doc.film.cross_processed = true;
    let (_dir, path) = place();
    save(&path, &s, None).unwrap();
    assert_eq!(load_main_only(&path).unwrap(), s);
    let value = stored_json(&path);
    assert_eq!(value["versions"][0]["doc"]["conversion"]["recipe"], 1);
    assert_eq!(value["versions"][0]["doc"]["geometry"]["trim"]["x1"], 150);
    assert_eq!(value["versions"][1]["doc"]["film"]["redscale"], true);
}

#[test]
fn reachability_survives_saving_and_reopening() {
    // The reviewer's case, and the same near the bound with the white's
    // balance at either end.
    for balance in [0.0_f32, 100.0, -100.0] {
        let mut c = Conversion {
            base: [1.0e-4_f32; 3],
            shadows: [0.1; 3],
            highlights: [1.1179_f32; 3],
            highlight_balance: [balance; 3],
            ..Conversion::default()
        };
        if balance != 0.0 {
            c.highlights =
                [(c.reachable_density(0) + 0.0003 - f64::from(balance) / 100.0 * 0.2) as f32; 3];
        }
        let mut s = stage_2_file();
        s.versions[0].doc.conversion = Some(c.clone());
        let (_dir, path) = place();
        assert!(
            save(&path, &s, None).is_err(),
            "balance {balance}: saved past the reach"
        );
        c.make_valid();
        s.versions[0].doc.conversion = Some(c.clone());
        save(&path, &s, None).unwrap();
        let back = load_main_only(&path).unwrap();
        let loaded = back.versions[0].doc.conversion.clone().unwrap();
        assert_eq!(loaded, c);
        for ch in 0..3 {
            let (lo, hi) = loaded.effective_ends(ch);
            assert!(hi <= loaded.reachable_density(ch));
            // The densest input (a value of V_FLOOR), worked out here from the
            // base, reaches white.
            let d = f64::from(loaded.base[ch]).log10() - pe_engine::V_FLOOR.log10();
            assert!((d - lo) / (hi - lo) >= 1.0 - 1e-12, "channel {ch}");
        }
    }
}

#[test]
fn a_file_with_a_trim_in_a_scan_too_small_for_one_is_still_checked() {
    // The least trim is 64 each way; a 10 × 20 scan can hold none.
    let mut s = Sidecar::new(
        pe_engine::Fingerprint {
            file_len: 1,
            width: 10,
            height: 20,
            sample_hash: "x".into(),
        },
        EditDoc::default(),
    );
    s.versions[0].doc.geometry.trim = Some(pe_engine::Trim {
        x0: 0,
        y0: 0,
        x1: 10,
        y1: 20,
    });
    let (_dir, path) = place();
    assert!(save(&path, &s, None).is_err());
}
