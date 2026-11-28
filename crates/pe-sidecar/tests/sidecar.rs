#![allow(clippy::unwrap_used)]

use base64::Engine as _;
use pe_engine::{EditDoc, Fingerprint, InputProfileChoice, MAX_CURVE_POINTS, Tone};
use pe_sidecar::{
    FORMAT_VERSION, Loaded, MAX_EDIT_JSON_BYTES, MAX_PREVIEW_BYTES, MAX_ZIP_ENTRIES, SaveStep,
    Sidecar, SidecarError, fallback_path, find_orphan, load, load_main_only, load_preview, matches,
    save, save_failing_after_backup_kept_aside, save_failing_at, set_aside, sidecar_path,
};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const GARBAGE: &[u8] = b"this is not a sidecar at all";
const ALL_STEPS: [SaveStep; 5] = [
    SaveStep::WriteTemp,
    SaveStep::KeepAside,
    SaveStep::CopyBackup,
    SaveStep::ReplaceBackup,
    SaveStep::ReplaceMain,
];

fn fp() -> Fingerprint {
    Fingerprint {
        file_len: 1000,
        width: 10,
        height: 20,
        sample_hash: "abc123".into(),
    }
}

/// A new set of edits, with a lineage of its own.
fn fresh() -> Sidecar {
    Sidecar::new(fp(), EditDoc::default())
}

/// The next save of the same lineage, with different content.
fn next(prev: &Sidecar) -> Sidecar {
    let mut s = prev.clone();
    s.save_count += 1;
    let g = &mut s.versions[0].doc.geometry;
    g.quarter_turns = (g.quarter_turns + 1) % 4;
    s
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

fn bak(p: &Path) -> PathBuf {
    with_suffix(p, ".bak")
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn tmp_files(dir: &Path) -> Vec<String> {
    names_in(dir)
        .into_iter()
        .filter(|n| n.ends_with(".tmp"))
        .collect()
}

/// Names of the kept copies of main files, and of kept copies of backups.
fn kept(dir: &Path) -> (Vec<String>, Vec<String>) {
    let all: Vec<String> = names_in(dir)
        .into_iter()
        .filter(|n| n.contains(".replaced"))
        .collect();
    let baks = all
        .iter()
        .filter(|n| n.ends_with(".bak"))
        .cloned()
        .collect();
    let mains = all.into_iter().filter(|n| !n.ends_with(".bak")).collect();
    (mains, baks)
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Ok(Sidecar),
    Recovered(Sidecar),
    TooNew,
    Corrupt,
    LastVersion,
    Os(ErrorKind),
}

fn outcome(p: &Path) -> Outcome {
    match load(p) {
        Ok(Loaded::Ok(s)) => Outcome::Ok(s),
        Ok(Loaded::RecoveredFromBackup(s)) => Outcome::Recovered(s),
        Err(SidecarError::TooNew) => Outcome::TooNew,
        Err(SidecarError::Corrupt) => Outcome::Corrupt,
        Err(SidecarError::LastVersion) => Outcome::LastVersion,
        Err(SidecarError::Os(e)) => Outcome::Os(e.kind()),
    }
}

fn zip_with(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        w.start_file(*name, opts).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn edit_json(s: &Sidecar) -> Vec<u8> {
    serde_json::to_vec(s).unwrap()
}

/// A temp folder and a sidecar path in it.
fn place() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Roll 14_19.tif.pedit");
    (dir, path)
}

#[test]
fn roundtrip_with_preview() {
    let (_dir, path) = place();
    let mut s = fresh();
    s.scan_modified_ms = Some(1_700_000_000_000);
    s.scan_full_hash = Some("ff00".into());
    s.export_meta.film_stock = Some("Provia 100F".into());
    s.add_version("B&W");
    let preview = vec![0xFFu8, 0xD8, 1, 2, 3, 0xFF, 0xD9];
    save(&path, &s, Some(&preview)).unwrap();
    assert_eq!(load(&path).unwrap(), Loaded::Ok(s.clone()));
    assert_eq!(load_main_only(&path).unwrap(), s);
    assert_eq!(load_preview(&path), Some(preview));

    // Without a preview there is none to read; a missing file has none either.
    save(&path, &next(&s), None).unwrap();
    assert_eq!(load_preview(&path), None);
    assert_eq!(load_preview(&with_suffix(&path, ".nope")), None);

    // The container holds the reserved folder for stage 4.
    let mut archive = zip::ZipArchive::new(fs::File::open(&path).unwrap()).unwrap();
    assert!(archive.by_name("heals/").is_ok());
    assert!(archive.by_name("edit.json").is_ok());
}

#[test]
fn path_is_scan_name_plus_pedit() {
    assert_eq!(
        sidecar_path(Path::new("a/Roll 14_19.tif")),
        Path::new("a/Roll 14_19.tif.pedit")
    );
}

#[test]
fn sidecar_path_handles_unicode_and_parens() {
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "10 - Fujichrome Provia - RR_14 - Copy (2).tif",
        "Søup — été.tif",
    ] {
        let scan = dir.path().join(name);
        let path = sidecar_path(&scan);
        assert_eq!(
            path.file_name().unwrap().to_str().unwrap(),
            format!("{name}.pedit")
        );
        let a = fresh();
        let b = next(&a);
        save(&path, &a, Some(b"jpeg")).unwrap();
        assert_eq!(outcome(&path), Outcome::Ok(a.clone()));
        save(&path, &b, None).unwrap();
        assert_eq!(outcome(&path), Outcome::Ok(b));
        assert_eq!(load_main_only(&bak(&path)).unwrap(), a);
        assert!(tmp_files(dir.path()).is_empty());
    }
}

#[test]
fn second_save_creates_bak() {
    let (_dir, path) = place();
    let a = fresh();
    let b = next(&a);
    save(&path, &a, None).unwrap();
    assert!(!bak(&path).exists());
    let first_bytes = fs::read(&path).unwrap();
    save(&path, &b, None).unwrap();
    assert_eq!(fs::read(bak(&path)).unwrap(), first_bytes);
    assert_eq!(load_main_only(&bak(&path)).unwrap(), a);
    assert_eq!(outcome(&path), Outcome::Ok(b));
}

#[test]
fn corrupt_main_recovers_from_bak() {
    let (_dir, path) = place();
    let a = fresh();
    save(&path, &a, None).unwrap();
    save(&path, &next(&a), None).unwrap();
    fs::write(&path, GARBAGE).unwrap();
    assert_eq!(outcome(&path), Outcome::Recovered(a));
}

#[test]
fn corrupt_without_bak_is_error() {
    let (_dir, path) = place();
    save(&path, &fresh(), None).unwrap();
    fs::write(&path, GARBAGE).unwrap();
    assert!(matches!(load(&path), Err(SidecarError::Corrupt)));
    // An empty file and a cut-off file are damaged too, not I/O errors.
    fs::write(&path, b"").unwrap();
    assert!(matches!(load(&path), Err(SidecarError::Corrupt)));
    let (_dir2, other) = place();
    save(&other, &fresh(), Some(&[7u8; 4000])).unwrap();
    let whole = fs::read(&other).unwrap();
    fs::write(&path, &whole[..whole.len() / 2]).unwrap();
    assert!(matches!(load(&path), Err(SidecarError::Corrupt)));
    // And a damaged backup does not help.
    fs::write(bak(&path), GARBAGE).unwrap();
    assert!(matches!(load(&path), Err(SidecarError::Corrupt)));
}

#[cfg(windows)]
fn hold_without_sharing(p: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(p)
        .unwrap()
}

#[test]
fn failed_save_leaves_previous_sidecar_intact() {
    let (dir, path) = place();
    let a = fresh();
    save(&path, &a, None).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(save_failing_at(&path, &next(&a), None, SaveStep::WriteTemp).is_err());
    assert_eq!(outcome(&path), Outcome::Ok(a.clone()));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(tmp_files(dir.path()).is_empty());

    // Not run on the Mac: the file is held the way OneDrive or a virus
    // scanner holds it.
    #[cfg(windows)]
    {
        let held = hold_without_sharing(&path);
        assert!(save(&path, &next(&a), None).is_err());
        drop(held);
        assert_eq!(outcome(&path), Outcome::Ok(a));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(tmp_files(dir.path()).is_empty());
    }
}

#[test]
fn save_after_recovery_keeps_the_good_backup() {
    let (dir, path) = place();
    let a = fresh();
    let b = next(&a);
    let c = next(&b);
    save(&path, &a, None).unwrap();
    save(&path, &b, None).unwrap();
    let bak_a = fs::read(bak(&path)).unwrap();
    fs::write(&path, GARBAGE).unwrap();
    assert_eq!(outcome(&path), Outcome::Recovered(a.clone()));

    assert!(save_failing_at(&path, &c, None, SaveStep::ReplaceMain).is_err());
    assert_eq!(fs::read(bak(&path)).unwrap(), bak_a);
    assert_eq!(outcome(&path), Outcome::Recovered(a.clone()));
    assert!(tmp_files(dir.path()).is_empty());

    save(&path, &c, None).unwrap();
    assert_eq!(outcome(&path), Outcome::Ok(c));
    assert_eq!(fs::read(bak(&path)).unwrap(), bak_a);
    assert_eq!(load_main_only(&bak(&path)).unwrap(), a);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Start {
    Nothing,
    ValidWithBackup,
    GarbageWithBackup,
    OtherLineage,
    GarbageWithOtherLineageBackup,
}

/// Sets up a starting state and returns the sidecar a save will try to write.
fn arrange(start: Start, path: &Path) -> Sidecar {
    if start == Start::Nothing {
        return fresh();
    }
    let a = fresh();
    let b = next(&a);
    save(path, &a, None).unwrap();
    save(path, &b, None).unwrap();
    if matches!(
        start,
        Start::GarbageWithBackup | Start::GarbageWithOtherLineageBackup
    ) {
        fs::write(path, GARBAGE).unwrap();
    }
    match start {
        Start::ValidWithBackup | Start::GarbageWithBackup => next(&b),
        _ => fresh(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    At(SaveStep),
    AfterBackupKeptAside,
}

fn save_with_fault(path: &Path, s: &Sidecar, fault: Fault) -> Result<(), SidecarError> {
    match fault {
        Fault::At(step) => save_failing_at(path, s, Some(b"preview"), step),
        Fault::AfterBackupKeptAside => {
            save_failing_after_backup_kept_aside(path, s, Some(b"preview"))
        }
    }
}

#[test]
fn fault_at_every_step_never_loses_the_last_good_copy() {
    let mut faults: Vec<Fault> = ALL_STEPS.iter().map(|s| Fault::At(*s)).collect();
    faults.push(Fault::AfterBackupKeptAside);
    for start in [
        Start::Nothing,
        Start::ValidWithBackup,
        Start::GarbageWithBackup,
        Start::OtherLineage,
        Start::GarbageWithOtherLineageBackup,
    ] {
        for &fault in &faults {
            let case = format!("{start:?}, {fault:?}");
            let (dir, path) = place();
            let new = arrange(start, &path);
            let before = outcome(&path);
            let main_before = fs::read(&path).ok();
            let bak_before = fs::read(bak(&path)).ok();
            match start {
                Start::Nothing => assert_eq!(before, Outcome::Os(ErrorKind::NotFound)),
                Start::ValidWithBackup | Start::OtherLineage => {
                    assert!(matches!(before, Outcome::Ok(_)), "{case}")
                }
                _ => assert!(matches!(before, Outcome::Recovered(_)), "{case}"),
            }

            // Twice: a retry after a failure must be as safe as the first try.
            for _ in 0..2 {
                assert!(save_with_fault(&path, &new, fault).is_err(), "{case}");
                assert_eq!(outcome(&path), before, "{case}");
                assert!(tmp_files(dir.path()).is_empty(), "{case}");
                // The main file is never touched before the last step.
                assert_eq!(fs::read(&path).ok(), main_before, "{case}");
                let bak_now = fs::read(bak(&path)).ok();
                if fault == Fault::At(SaveStep::ReplaceMain) && start == Start::ValidWithBackup {
                    // The backup step has run: it holds a copy of the main file.
                    assert_eq!(bak_now, main_before, "{case}");
                } else {
                    assert_eq!(bak_now, bak_before, "{case}");
                }
            }

            save(&path, &new, Some(b"preview")).unwrap();
            assert_eq!(outcome(&path), Outcome::Ok(new), "{case}");
            assert!(tmp_files(dir.path()).is_empty(), "{case}");
        }
    }
}

#[test]
fn foreign_tmp_files_are_left_alone() {
    let (_dir, path) = place();
    let t1 = with_suffix(&path, ".tmp");
    let t2 = with_suffix(&path, ".bak.tmp");
    fs::write(&t1, b"someone else's").unwrap();
    fs::write(&t2, b"also not ours").unwrap();
    // Names in our own pattern, old, from another run or another machine.
    let two_days_ago = SystemTime::now() - Duration::from_secs(2 * 24 * 3600);
    let t3 = with_suffix(&path, ".0123456789abcdef.tmp");
    let t4 = with_suffix(&path, ".bak.0123456789abcdef.tmp");
    for p in [&t3, &t4] {
        fs::write(p, b"another run's").unwrap();
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(two_days_ago)
            .unwrap();
    }
    let a = fresh();
    save(&path, &a, None).unwrap();
    save(&path, &next(&a), None).unwrap();
    assert!(save_failing_at(&path, &next(&next(&a)), None, SaveStep::ReplaceMain).is_err());
    assert!(matches!(load(&path), Ok(Loaded::Ok(_))));
    assert_eq!(fs::read(&t3).unwrap(), b"another run's");
    assert_eq!(fs::read(&t4).unwrap(), b"another run's");
    assert_eq!(fs::read(&t1).unwrap(), b"someone else's");
    assert_eq!(fs::read(&t2).unwrap(), b"also not ours");
}

/// Overwrites the uncompressed size of the only entry, in its local header
/// and in the directory, so the headers claim a small file.
fn lie_about_size(zip: &mut [u8], claimed: u32) {
    assert_eq!(&zip[..4], b"PK\x03\x04");
    zip[22..26].copy_from_slice(&claimed.to_le_bytes());
    let central = zip
        .windows(4)
        .rposition(|w| w == b"PK\x01\x02")
        .expect("central directory");
    zip[central + 24..central + 28].copy_from_slice(&claimed.to_le_bytes());
}

#[test]
fn oversized_sidecar_entries_are_refused() {
    let (_dir, path) = place();
    let good = edit_json(&fresh());

    // 17 MiB of spaces around valid JSON: a few KB compressed.
    let pad = vec![b' '; (17 << 20) / 2];
    let mut big = pad.clone();
    big.extend_from_slice(&good);
    big.extend_from_slice(&pad);
    assert!(big.len() as u64 > MAX_EDIT_JSON_BYTES);
    let mut zipped = zip_with(&[("edit.json", &big)]);
    assert!(zipped.len() < 200_000);
    fs::write(&path, &zipped).unwrap();
    assert!(matches!(load(&path), Err(SidecarError::Corrupt)));
    assert!(matches!(load_main_only(&path), Err(SidecarError::Corrupt)));

    // The same file with headers that claim 100 bytes is refused as well
    // (by the zip reader, which stops at the size the header declared; the
    // limit on what is read stands behind it).
    lie_about_size(&mut zipped, 100);
    fs::write(&path, &zipped).unwrap();
    assert!(matches!(load(&path), Err(SidecarError::Corrupt)));

    // Just under the limit is fine.
    let pad = vec![b' '; (MAX_EDIT_JSON_BYTES as usize - good.len()) / 2];
    let mut fits = pad.clone();
    fits.extend_from_slice(&good);
    fits.extend_from_slice(&pad);
    fs::write(&path, zip_with(&[("edit.json", &fits)])).unwrap();
    assert!(matches!(load(&path), Ok(Loaded::Ok(_))));

    // A directory with too many entries.
    let many = |count: usize| {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        w.start_file("edit.json", opts).unwrap();
        w.write_all(&good).unwrap();
        for i in 1..count {
            w.start_file(format!("heals/{i}"), opts).unwrap();
        }
        w.finish().unwrap().into_inner()
    };
    fs::write(&path, many(MAX_ZIP_ENTRIES + 1)).unwrap();
    assert!(matches!(load(&path), Err(SidecarError::Corrupt)));
    // A large directory within the limit still loads.
    fs::write(&path, many(70_000)).unwrap();
    assert!(matches!(load(&path), Ok(Loaded::Ok(_))));

    // A preview that is too large is ignored; the edits still load.
    let mut noise = vec![0u8; 5 << 20];
    let mut x = 0x2545_F491u32;
    for b in &mut noise {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *b = x as u8;
    }
    assert!(noise.len() as u64 > MAX_PREVIEW_BYTES);
    fs::write(
        &path,
        zip_with(&[("edit.json", &good), ("preview.jpg", &noise)]),
    )
    .unwrap();
    assert!(matches!(load(&path), Ok(Loaded::Ok(_))));
    assert_eq!(load_preview(&path), None);
    // One that fits is returned.
    fs::write(
        &path,
        zip_with(&[("edit.json", &good), ("preview.jpg", &noise[..1 << 20])]),
    )
    .unwrap();
    assert_eq!(load_preview(&path).unwrap(), &noise[..1 << 20]);
}

#[test]
fn invalid_contents_are_refused() {
    let base = r#"{"format_version":1,
        "fingerprint":{"file_len":1000,"width":10,"height":20,"sample_hash":"abc123"},
        "lineage":"0123456789abcdef","export_meta":{},"#;
    let v = |turns: u32| {
        format!(r#"{{"name":"Version 1","doc":{{"geometry":{{"quarter_turns":{turns}}}}}}}"#)
    };
    let cases: Vec<(&str, String)> = vec![
        (
            "no versions",
            format!(r#"{base}"versions":[],"current":0}}"#),
        ),
        (
            "current out of range",
            format!(r#"{base}"versions":[{},{}],"current":3}}"#, v(0), v(1)),
        ),
        (
            "seven quarter turns",
            format!(r#"{base}"versions":[{}],"current":0}}"#, v(7)),
        ),
        (
            "profile is not base64",
            format!(
                r#"{base}"versions":[{{"name":"Version 1","doc":{{"input_profile":
                {{"Custom":{{"name":"mine","icc_base64":"***not base64***"}}}}}}}}],"current":0}}"#
            ),
        ),
        (
            "profile is not a profile",
            format!(
                r#"{base}"versions":[{{"name":"Version 1","doc":{{"input_profile":
                {{"Custom":{{"name":"mine","icc_base64":"aGVsbG8gd29ybGQ="}}}}}}}}],"current":0}}"#
            ),
        ),
        (
            "empty version name",
            format!(r#"{base}"versions":[{{"name":"","doc":{{}}}}],"current":0}}"#),
        ),
        (
            "version name too long",
            format!(
                r#"{base}"versions":[{{"name":"{}","doc":{{}}}}],"current":0}}"#,
                "é".repeat(201)
            ),
        ),
        ("not json", "{ this is not json".to_string()),
        (
            "format version zero",
            format!(r#"{base}"versions":[{}],"current":0}}"#, v(0))
                .replace(r#""format_version":1"#, r#""format_version":0"#),
        ),
    ];
    // The pattern itself is sound: a valid body in the same shape loads.
    {
        let (_dir, path) = place();
        let ok = format!(r#"{base}"versions":[{},{}],"current":1}}"#, v(0), v(3));
        fs::write(&path, zip_with(&[("edit.json", ok.as_bytes())])).unwrap();
        let s = load_main_only(&path).unwrap();
        assert_eq!(s.current, 1);
        assert_eq!(s.versions[1].doc.geometry.quarter_turns, 3);
        // 200 characters (not bytes) is still a legal name.
        let ok = format!(
            r#"{base}"versions":[{{"name":"{}","doc":{{}}}}],"current":0}}"#,
            "é".repeat(200)
        );
        fs::write(&path, zip_with(&[("edit.json", ok.as_bytes())])).unwrap();
        assert!(load_main_only(&path).is_ok());
    }
    for (what, json) in cases {
        let (_dir, path) = place();
        fs::write(&path, zip_with(&[("edit.json", json.as_bytes())])).unwrap();
        assert!(matches!(load(&path), Err(SidecarError::Corrupt)), "{what}");
        assert!(
            matches!(load_main_only(&path), Err(SidecarError::Corrupt)),
            "{what}"
        );

        // With a valid backup, that is what loads.
        let good = fresh();
        let (_dir2, elsewhere) = place();
        save(&elsewhere, &good, None).unwrap();
        fs::copy(&elsewhere, bak(&path)).unwrap();
        assert_eq!(outcome(&path), Outcome::Recovered(good), "{what}");
    }

    // A zip with no edit.json at all.
    let (_dir, path) = place();
    fs::write(&path, zip_with(&[("other.txt", b"hello")])).unwrap();
    assert!(matches!(load(&path), Err(SidecarError::Corrupt)));
}

#[test]
fn validate_states_the_rules() {
    let good = fresh();
    assert!(good.validate().is_ok());

    let mut s = good.clone();
    s.versions.clear();
    assert!(s.validate().is_err());

    let mut s = good.clone();
    s.current = 1;
    assert!(s.validate().is_err());

    let mut s = good.clone();
    let one = s.versions[0].clone();
    s.versions = vec![one; 1001];
    assert!(s.validate().is_err());
    s.versions.truncate(1000);
    assert!(s.validate().is_ok());

    let mut s = good.clone();
    s.versions[0].doc.geometry.quarter_turns = 4;
    assert!(s.validate().is_err());

    // A real profile, stored by value, is accepted and survives a round trip.
    let icc = pe_color::IccProfile::srgb();
    let mut s = good.clone();
    s.versions[0].doc.input_profile = InputProfileChoice::Custom {
        name: "sRGB copy".into(),
        icc_base64: base64::engine::general_purpose::STANDARD
            .encode(icc.bytes())
            .into(),
    };
    assert!(s.validate().is_ok());
    let (_dir, path) = place();
    save(&path, &s, None).unwrap();
    assert_eq!(outcome(&path), Outcome::Ok(s));
}

#[test]
fn invalid_sidecar_is_never_written() {
    let (dir, path) = place();
    let a = fresh();
    save(&path, &a, None).unwrap();
    let bytes = fs::read(&path).unwrap();
    let mut bad = next(&a);
    bad.versions.clear();
    assert!(save(&path, &bad, None).is_err());
    let mut newer = next(&a);
    newer.format_version = FORMAT_VERSION + 1;
    assert!(save(&path, &newer, None).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(names_in(dir.path()), vec!["Roll 14_19.tif.pedit"]);
}

#[test]
fn old_sidecar_without_scan_stamp_loads() {
    let (_dir, path) = place();
    let json = r#"{"format_version":1,
        "fingerprint":{"file_len":1000,"width":10,"height":20,"sample_hash":"abc123"},
        "versions":[{"name":"Version 1","doc":{}}],"current":0,"export_meta":{}}"#;
    fs::write(&path, zip_with(&[("edit.json", json.as_bytes())])).unwrap();
    let Loaded::Ok(s) = load(&path).unwrap() else {
        panic!("not a plain load")
    };
    assert_eq!(s.scan_modified_ms, None);
    assert_eq!(s.scan_full_hash, None);
    assert_eq!(s.save_count, 0);
    assert_eq!(s.lineage, "");
    assert!(s.supersedes.is_empty());
    assert_eq!(s.fingerprint, fp());
    assert_eq!(s.current_doc(), &EditDoc::default());

    // Saving it again (same, empty, lineage) is an ordinary save.
    save(&path, &next(&s), None).unwrap();
    assert!(bak(&path).exists());
    assert!(kept(path.parent().unwrap()).0.is_empty());
}

#[test]
fn newer_format_is_never_bypassed() {
    let (dir, path) = place();
    let a = fresh();
    save(&path, &a, None).unwrap();
    fs::rename(&path, bak(&path)).unwrap();
    let newer = zip_with(&[(
        "edit.json",
        br#"{"format_version":999,"layers":["something this version has never heard of"]}"#,
    )]);
    fs::write(&path, &newer).unwrap();
    let bak_bytes = fs::read(bak(&path)).unwrap();

    assert!(matches!(load(&path), Err(SidecarError::TooNew)));
    assert!(matches!(load_main_only(&path), Err(SidecarError::TooNew)));
    assert!(matches!(
        save(&path, &next(&a), None),
        Err(SidecarError::TooNew)
    ));
    assert!(matches!(
        save(&path, &fresh(), None),
        Err(SidecarError::TooNew)
    ));
    assert_eq!(fs::read(&path).unwrap(), newer);
    assert_eq!(fs::read(bak(&path)).unwrap(), bak_bytes);
    assert_eq!(names_in(dir.path()).len(), 2);

    // A newer backup behind a damaged main file is reported as newer too.
    fs::write(bak(&path), &newer).unwrap();
    fs::write(&path, GARBAGE).unwrap();
    assert!(matches!(load(&path), Err(SidecarError::TooNew)));
}

#[test]
fn unreadable_is_not_missing_or_damaged() {
    let (dir, path) = place();
    let a = fresh();
    let b = next(&a);
    save(&path, &a, None).unwrap();
    save(&path, &b, None).unwrap();
    let main_bytes = fs::read(&path).unwrap();
    let bak_bytes = fs::read(bak(&path)).unwrap();

    // Not run on the Mac.
    #[cfg(windows)]
    {
        let held = hold_without_sharing(&path);
        assert!(matches!(load(&path), Err(SidecarError::Os(_))));
        assert!(matches!(
            save(&path, &next(&b), None),
            Err(SidecarError::Os(_))
        ));
        assert!(save(&path, &fresh(), None).is_err());
        drop(held);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&path).is_ok() {
            // Running as root: permissions do not stop us, so there is
            // nothing to test.
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            eprintln!("skipped: this user can read files without permission");
            return;
        }
        match load(&path) {
            Err(SidecarError::Os(e)) => assert_eq!(e.kind(), ErrorKind::PermissionDenied),
            other => panic!("expected an I/O error, got {other:?}"),
        }
        assert!(matches!(load_main_only(&path), Err(SidecarError::Os(_))));
        assert!(matches!(
            save(&path, &next(&b), None),
            Err(SidecarError::Os(_))
        ));
        assert!(save(&path, &fresh(), None).is_err());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    }

    assert_eq!(fs::read(&path).unwrap(), main_bytes);
    assert_eq!(fs::read(bak(&path)).unwrap(), bak_bytes);
    assert_eq!(names_in(dir.path()).len(), 2);
    assert_eq!(outcome(&path), Outcome::Ok(b));
}

#[test]
fn fallback_path_depends_on_the_scan_path() {
    let data = Path::new("data");
    let one = fallback_path(data, Path::new("a/Roll 14_19.tif"), &fp());
    let two = fallback_path(data, Path::new("b/Roll 14_19.tif"), &fp());
    assert_ne!(one, two);
    assert_eq!(
        one,
        fallback_path(data, Path::new("a/Roll 14_19.tif"), &fp())
    );
    let mut other = fp();
    other.sample_hash = "different".into();
    assert_ne!(
        one,
        fallback_path(data, Path::new("a/Roll 14_19.tif"), &other)
    );
    assert_eq!(one.parent().unwrap(), data);
    assert!(one.to_str().unwrap().ends_with(".pedit"));

    // It is a usable file name whatever the scan is called.
    let dir = tempfile::tempdir().unwrap();
    let long = format!("{} — été (2).tif", "x".repeat(240));
    let p = fallback_path(dir.path(), &Path::new("scans").join(long), &fp());
    let s = fresh();
    save(&p, &s, None).unwrap();
    save(&p, &next(&s), None).unwrap();
    assert!(matches!(load(&p), Ok(Loaded::Ok(_))));
}

#[test]
fn set_aside_takes_the_backup_too() {
    let (dir, path) = place();
    let a = fresh();
    save(&path, &a, None).unwrap();
    save(&path, &next(&a), None).unwrap();
    let main_bytes = fs::read(&path).unwrap();
    let bak_bytes = fs::read(bak(&path)).unwrap();

    let kept_as = set_aside(&path).unwrap().unwrap();
    assert_eq!(kept_as, with_suffix(&path, ".replaced"));
    assert!(!path.exists());
    assert!(!bak(&path).exists());
    assert_eq!(fs::read(&kept_as).unwrap(), main_bytes);
    assert_eq!(
        fs::read(with_suffix(&path, ".replaced.bak")).unwrap(),
        bak_bytes
    );
    assert_eq!(outcome(&path), Outcome::Os(ErrorKind::NotFound));
    assert_eq!(names_in(dir.path()).len(), 2);
}

#[test]
fn lost_main_recovers_from_backup() {
    let (_dir, path) = place();
    assert_eq!(outcome(&path), Outcome::Os(ErrorKind::NotFound));
    assert!(matches!(
        load_main_only(&path),
        Err(SidecarError::Os(e)) if e.kind() == ErrorKind::NotFound
    ));
    let a = fresh();
    let b = next(&a);
    save(&path, &a, None).unwrap();
    save(&path, &b, None).unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(outcome(&path), Outcome::Recovered(a.clone()));
    assert!(matches!(
        load_main_only(&path),
        Err(SidecarError::Os(e)) if e.kind() == ErrorKind::NotFound
    ));

    // The next save writes a new main file and leaves that backup alone.
    let bak_bytes = fs::read(bak(&path)).unwrap();
    let c = next(&b);
    save(&path, &c, None).unwrap();
    assert_eq!(outcome(&path), Outcome::Ok(c));
    assert_eq!(fs::read(bak(&path)).unwrap(), bak_bytes);

    fs::remove_file(&path).unwrap();
    fs::remove_file(bak(&path)).unwrap();
    assert_eq!(outcome(&path), Outcome::Os(ErrorKind::NotFound));
}

#[test]
fn other_lineage_is_kept_aside_once() {
    let (dir, path) = place();
    let x1 = fresh();
    save(&path, &x1, None).unwrap();
    save(&path, &next(&x1), None).unwrap();
    let main_x = fs::read(&path).unwrap();
    let bak_x = fs::read(bak(&path)).unwrap();

    let y = fresh();
    save(&path, &y, None).unwrap();
    assert_eq!(fs::read(with_suffix(&path, ".replaced")).unwrap(), main_x);
    assert_eq!(
        fs::read(with_suffix(&path, ".replaced.bak")).unwrap(),
        bak_x
    );
    assert_eq!(outcome(&path), Outcome::Ok(y.clone()));
    assert_eq!(fs::read(bak(&path)).unwrap(), bak_x);
    let main_y = fs::read(&path).unwrap();

    let y2 = next(&y);
    save(&path, &y2, None).unwrap();
    assert_eq!(outcome(&path), Outcome::Ok(y2));
    let (mains, baks) = kept(dir.path());
    assert_eq!(mains, vec!["Roll 14_19.tif.pedit.replaced"]);
    assert_eq!(baks, vec!["Roll 14_19.tif.pedit.replaced.bak"]);
    assert_eq!(fs::read(bak(&path)).unwrap(), main_y);
    assert_eq!(load_main_only(&bak(&path)).unwrap(), y);
    assert_eq!(fs::read(with_suffix(&path, ".replaced")).unwrap(), main_x);
    assert!(tmp_files(dir.path()).is_empty());

    // A damaged main file is kept the same way.
    let (dir, path) = place();
    save(&path, &x1, None).unwrap();
    fs::write(&path, GARBAGE).unwrap();
    save(&path, &y, None).unwrap();
    assert_eq!(fs::read(with_suffix(&path, ".replaced")).unwrap(), GARBAGE);
    assert_eq!(outcome(&path), Outcome::Ok(y));
    // There was no backup, and the damaged file did not become one.
    assert_eq!(
        names_in(dir.path()),
        vec!["Roll 14_19.tif.pedit", "Roll 14_19.tif.pedit.replaced"]
    );
}

#[test]
fn recovered_backup_is_not_moved_aside() {
    for step in [SaveStep::ReplaceMain, SaveStep::KeepAside] {
        let (dir, path) = place();
        let x1 = fresh();
        let x2 = next(&x1);
        save(&path, &x1, None).unwrap();
        save(&path, &x2, None).unwrap();
        fs::write(&path, GARBAGE).unwrap();
        let bak_bytes = fs::read(bak(&path)).unwrap();

        assert!(save_failing_at(&path, &next(&x2), None, step).is_err());
        assert_eq!(fs::read(bak(&path)).unwrap(), bak_bytes, "{step:?}");
        assert_eq!(
            fs::read(with_suffix(&path, ".replaced")).unwrap(),
            GARBAGE,
            "{step:?}"
        );
        assert_eq!(outcome(&path), Outcome::Recovered(x1.clone()), "{step:?}");
        // The backup is of the lineage being saved: no copy of it is kept.
        assert!(kept(dir.path()).1.is_empty(), "{step:?}");
        assert_eq!(fs::read(&path).unwrap(), GARBAGE, "{step:?}");
    }
}

#[test]
fn retried_save_does_not_multiply_copies() {
    let (dir, path) = place();
    let x1 = fresh();
    save(&path, &x1, None).unwrap();
    save(&path, &next(&x1), None).unwrap();
    let y = fresh();
    for _ in 0..5 {
        assert!(save_failing_at(&path, &y, None, SaveStep::ReplaceMain).is_err());
    }
    save(&path, &y, None).unwrap();
    let (mains, baks) = kept(dir.path());
    assert_eq!(mains.len(), 1, "{mains:?}");
    assert_eq!(baks.len(), 1, "{baks:?}");
    assert_eq!(outcome(&path), Outcome::Ok(y));
}

#[test]
fn start_again_over_a_damaged_file_stays_recoverable() {
    for fault in [
        Fault::AfterBackupKeptAside,
        Fault::At(SaveStep::ReplaceMain),
    ] {
        let (dir, path) = place();
        let a = fresh();
        let b = next(&a);
        save(&path, &a, None).unwrap();
        save(&path, &b, None).unwrap();
        fs::write(&path, GARBAGE).unwrap();
        assert_eq!(outcome(&path), Outcome::Recovered(a.clone()));
        let bak_a = fs::read(bak(&path)).unwrap();

        let y = fresh();
        for attempt in 0..3 {
            let case = format!("{fault:?}, attempt {attempt}");
            assert!(save_with_fault(&path, &y, fault).is_err(), "{case}");
            assert_eq!(fs::read(bak(&path)).unwrap(), bak_a, "{case}");
            assert_eq!(outcome(&path), Outcome::Recovered(a.clone()), "{case}");
            let (mains, baks) = kept(dir.path());
            assert_eq!(mains, vec!["Roll 14_19.tif.pedit.replaced"], "{case}");
            assert_eq!(baks, vec!["Roll 14_19.tif.pedit.replaced.bak"], "{case}");
            assert!(tmp_files(dir.path()).is_empty(), "{case}");
        }

        save(&path, &y, None).unwrap();
        assert_eq!(outcome(&path), Outcome::Ok(y.clone()));
        assert_eq!(fs::read(with_suffix(&path, ".replaced")).unwrap(), GARBAGE);
        assert_eq!(
            fs::read(with_suffix(&path, ".replaced.bak")).unwrap(),
            bak_a
        );
        assert_eq!(
            load_main_only(&with_suffix(&path, ".replaced.bak")).unwrap(),
            a
        );
        // For this one save the canonical backup still holds the old edits.
        assert_eq!(fs::read(bak(&path)).unwrap(), bak_a);

        let y2 = next(&y);
        save(&path, &y2, None).unwrap();
        assert_eq!(outcome(&path), Outcome::Ok(y2));
        assert_eq!(load_main_only(&bak(&path)).unwrap(), y);
        let (mains, baks) = kept(dir.path());
        assert_eq!((mains.len(), baks.len()), (1, 1));
    }
}

#[test]
fn same_lineage_is_never_kept_aside() {
    let (dir, path) = place();
    let mut s = fresh();
    for _ in 0..10 {
        save(&path, &s, Some(b"p")).unwrap();
        let (mains, baks) = kept(dir.path());
        assert!(mains.is_empty() && baks.is_empty());
        s = next(&s);
    }
    assert_eq!(names_in(dir.path()).len(), 2);
}

#[test]
fn main_only_does_not_see_the_backup() {
    let (_dir, path) = place();
    let a = fresh();
    save(&path, &a, None).unwrap();
    save(&path, &next(&a), None).unwrap();
    fs::write(&path, GARBAGE).unwrap();
    assert_eq!(outcome(&path), Outcome::Recovered(a));
    assert!(matches!(load_main_only(&path), Err(SidecarError::Corrupt)));
}

#[test]
fn set_aside_never_overwrites() {
    let (dir, path) = place();
    assert_eq!(set_aside(&path).unwrap(), None);

    let a = fresh();
    save(&path, &a, None).unwrap();
    save(&path, &next(&a), None).unwrap();
    let main_bytes = fs::read(&path).unwrap();
    let bak_bytes = fs::read(bak(&path)).unwrap();
    fs::write(with_suffix(&path, ".replaced"), b"older main").unwrap();
    fs::write(with_suffix(&path, ".replaced.bak"), b"older backup").unwrap();

    let kept_as = set_aside(&path).unwrap().unwrap();
    assert_eq!(kept_as, with_suffix(&path, ".replaced.2"));
    assert_eq!(fs::read(&kept_as).unwrap(), main_bytes);
    assert_eq!(
        fs::read(with_suffix(&path, ".replaced.2.bak")).unwrap(),
        bak_bytes
    );
    assert_eq!(
        fs::read(with_suffix(&path, ".replaced")).unwrap(),
        b"older main"
    );
    assert_eq!(
        fs::read(with_suffix(&path, ".replaced.bak")).unwrap(),
        b"older backup"
    );
    assert!(!path.exists() && !bak(&path).exists());

    // A third time, with only a main file, takes the next free name.
    save(&path, &a, None).unwrap();
    assert_eq!(
        set_aside(&path).unwrap().unwrap(),
        with_suffix(&path, ".replaced.3")
    );
    assert_eq!(names_in(dir.path()).len(), 5);
    assert_eq!(set_aside(&path).unwrap(), None);
}

#[test]
fn versions() {
    let mut s = fresh();
    assert_eq!(s.versions.len(), 1);
    assert_eq!(s.versions[0].name, "Version 1");
    assert_eq!(s.format_version, FORMAT_VERSION);
    assert!(!s.lineage.is_empty());
    assert_ne!(s.lineage, fresh().lineage);
    assert!(matches!(
        s.delete_version(0),
        Err(SidecarError::LastVersion)
    ));

    let i = s.add_version("B&W");
    assert_eq!(i, 1);
    assert_eq!(s.versions.len(), 2);
    assert_eq!(s.current, 1);
    assert_eq!(s.versions[1].name, "B&W");
    assert_eq!(s.versions[0].doc, s.versions[1].doc);

    s.versions[1].doc.geometry = s.versions[1].doc.geometry.rotate_cw();
    assert_eq!(s.versions[0].doc, EditDoc::default());
    assert_eq!(s.current_doc().geometry.quarter_turns, 1);

    s.rename_version(0, "Colour");
    assert_eq!(s.versions[0].name, "Colour");
    s.rename_version(9, "nowhere");

    s.delete_version(1).unwrap();
    assert_eq!(s.versions.len(), 1);
    assert_eq!(s.current, 0);
    assert_eq!(s.current_doc(), &EditDoc::default());
    assert!(s.validate().is_ok());

    // Deleting an earlier version keeps the same one current.
    s.add_version("two");
    s.add_version("three");
    s.delete_version(0).unwrap();
    assert_eq!(s.current, 1);
    assert_eq!(s.versions[s.current].name, "three");
    assert!(s.delete_version(7).is_ok());
    assert_eq!(s.versions.len(), 2);
}

#[test]
fn fingerprint_mismatch_is_reported() {
    let s = fresh();
    assert!(matches(&s, &fp()));
    let mut other = fp();
    other.sample_hash = "something else".into();
    assert!(!matches(&s, &other));
    let mut other = fp();
    other.file_len += 1;
    assert!(!matches(&s, &other));
}

#[test]
fn orphan_is_found_by_fingerprint() {
    let dir = tempfile::tempdir().unwrap();
    let old = sidecar_path(&dir.path().join("old.tif"));
    save(&old, &fresh(), None).unwrap();
    fs::write(dir.path().join("new.tif"), b"scan").unwrap();
    // Things that are not candidates.
    fs::write(dir.path().join("junk.tif.pedit"), GARBAGE).unwrap();
    let mut different = fp();
    different.sample_hash = "different".into();
    save(
        &sidecar_path(&dir.path().join("gone.tif")),
        &Sidecar::new(different.clone(), EditDoc::default()),
        None,
    )
    .unwrap();

    assert_eq!(find_orphan(dir.path(), &fp()), Some(old.clone()));
    assert_eq!(
        find_orphan(dir.path(), &different),
        Some(sidecar_path(&dir.path().join("gone.tif")))
    );

    fs::write(dir.path().join("old.tif"), b"still here").unwrap();
    assert_eq!(find_orphan(dir.path(), &fp()), None);
    assert_eq!(find_orphan(&dir.path().join("no such folder"), &fp()), None);
}

#[test]
fn old_leftover_temps_are_left_alone_by_load() {
    let (dir, path) = place();
    save(&path, &fresh(), None).unwrap();
    let two_days_ago = SystemTime::now() - Duration::from_secs(2 * 24 * 3600);
    let age = |p: &Path| {
        fs::write(p, b"left over").unwrap();
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(two_days_ago)
            .unwrap();
    };
    let old_main = with_suffix(&path, ".0123456789abcdef.tmp");
    let old_bak = with_suffix(&path, ".bak.0123456789abcdef.tmp");
    let foreign = with_suffix(&path, ".tmp");
    let foreign_2 = with_suffix(&path, ".notes.tmp");
    let other_sidecar = dir.path().join("Other.tif.pedit.0123456789abcdef.tmp");
    for p in [&old_main, &old_bak, &foreign, &foreign_2, &other_sidecar] {
        age(p);
    }
    let recent = with_suffix(&path, ".fedcba9876543210.tmp");
    fs::write(&recent, b"maybe in use").unwrap();

    assert!(matches!(load(&path), Ok(Loaded::Ok(_))));
    // The app deletes nothing it did not make this run (S2-B2 rule).
    assert_eq!(fs::read(&old_main).unwrap(), b"left over");
    assert_eq!(fs::read(&old_bak).unwrap(), b"left over");
    assert!(recent.exists());
    assert!(foreign.exists());
    assert!(foreign_2.exists());
    assert!(other_sidecar.exists());
}

/// Beyond the plan: with the main file lost, the backup is the only copy of
/// the old edits. Starting again must keep it aside too, or the second save
/// of the new edits would replace it for good.
#[test]
fn lost_main_then_start_again_keeps_the_old_backup() {
    let (dir, path) = place();
    let a = fresh();
    save(&path, &a, None).unwrap();
    save(&path, &next(&a), None).unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(outcome(&path), Outcome::Recovered(a.clone()));
    let bak_a = fs::read(bak(&path)).unwrap();

    let y = fresh();
    for _ in 0..3 {
        assert!(save_failing_at(&path, &y, None, SaveStep::ReplaceMain).is_err());
        assert_eq!(outcome(&path), Outcome::Recovered(a.clone()));
    }
    save(&path, &y, None).unwrap();
    save(&path, &next(&y), None).unwrap();
    assert_eq!(load_main_only(&bak(&path)).unwrap(), y);

    let (mains, baks) = kept(dir.path());
    assert!(mains.is_empty(), "{mains:?}");
    assert_eq!(baks, vec!["Roll 14_19.tif.pedit.replaced.bak"]);
    assert_eq!(
        fs::read(with_suffix(&path, ".replaced.bak")).unwrap(),
        bak_a
    );
    assert!(tmp_files(dir.path()).is_empty());
}

/// From the independent read: the backup is protected by the same rule as
/// the main file. One written by a newer version is never replaced.
#[test]
fn newer_backup_is_never_replaced() {
    let newer = zip_with(&[("edit.json", br#"{"format_version":999}"#)]);
    let a = fresh();
    // No main file, a damaged one, and a good one of the same edits.
    for main in [None, Some(GARBAGE.to_vec()), Some(Vec::new())] {
        let (dir, path) = place();
        match &main {
            None => {}
            Some(bytes) if bytes.is_empty() => save(&path, &a, None).unwrap(),
            Some(bytes) => fs::write(&path, bytes).unwrap(),
        }
        fs::write(bak(&path), &newer).unwrap();
        let main_before = fs::read(&path).ok();
        let names = names_in(dir.path());

        for s in [next(&a), fresh()] {
            assert!(matches!(save(&path, &s, None), Err(SidecarError::TooNew)));
        }
        assert_eq!(fs::read(bak(&path)).unwrap(), newer);
        assert_eq!(fs::read(&path).ok(), main_before);
        assert_eq!(names_in(dir.path()), names);
    }
}

/// A backup that is there but cannot be read may be the only copy of some
/// edits: no save replaces it.
#[cfg(unix)]
#[test]
fn unreadable_backup_is_never_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, path) = place();
    let a = fresh();
    save(&path, &a, None).unwrap();
    save(&path, &next(&a), None).unwrap();
    fs::remove_file(&path).unwrap();
    let bak_bytes = fs::read(bak(&path)).unwrap();
    fs::set_permissions(bak(&path), fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(bak(&path)).is_ok() {
        eprintln!("skipped: this user can read files without permission");
        return;
    }

    for s in [next(&next(&a)), fresh()] {
        assert!(matches!(save(&path, &s, None), Err(SidecarError::Os(_))));
    }
    assert!(!path.exists());
    assert_eq!(names_in(dir.path()).len(), 1);
    fs::set_permissions(bak(&path), fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(fs::read(bak(&path)).unwrap(), bak_bytes);
    assert_eq!(outcome(&path), Outcome::Recovered(a));
}

/// A real failure, not an injected one: the folder cannot be written.
#[cfg(unix)]
#[test]
fn read_only_folder_fails_cleanly() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, path) = place();
    let a = fresh();
    save(&path, &a, None).unwrap();
    let before = names_in(dir.path());
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let result = save(&path, &next(&a), None);
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
    if result.is_ok() {
        eprintln!("skipped: this user can write without permission");
        return;
    }
    assert!(matches!(result, Err(SidecarError::Os(_))));
    assert_eq!(names_in(dir.path()), before);
    assert_eq!(outcome(&path), Outcome::Ok(a));
}

/// A small file with a great many values this version does not know loads
/// without their being held in memory, and names are made to fit the rules.
#[test]
fn unknown_fields_are_skipped_and_names_are_kept_valid() {
    let (_dir, path) = place();
    let good = String::from_utf8(edit_json(&fresh())).unwrap();
    let padded = format!(r#"{{"x":[{}0],{}"#, "0,".repeat(1_000_000), &good[1..]);
    fs::write(&path, zip_with(&[("edit.json", padded.as_bytes())])).unwrap();
    assert!(matches!(load(&path), Ok(Loaded::Ok(_))));

    let mut s = fresh();
    assert_eq!(s.add_version("   "), 1);
    assert_eq!(s.versions[1].name, "Version 2");
    s.rename_version(1, "");
    assert_eq!(s.versions[1].name, "Version 2");
    s.rename_version(1, &"é".repeat(300));
    assert_eq!(s.versions[1].name.chars().count(), 200);
    assert!(s.validate().is_ok());
    while s.versions.len() < 1000 {
        s.add_version("more");
    }
    let current = s.current;
    assert_eq!(s.add_version("one too many"), current);
    assert_eq!(s.versions.len(), 1000);
    assert!(s.validate().is_ok());
    s.current = 5000;
    assert_eq!(s.current_doc(), &EditDoc::default());
}

#[test]
fn a_save_count_above_the_limit_is_damaged_and_never_written() {
    let mut s = fresh();
    s.save_count = pe_sidecar::MAX_SAVE_COUNT;
    assert!(s.validate().is_ok());
    s.save_count += 1;
    assert!(matches!(s.validate(), Err(SidecarError::Corrupt)));

    // Read: damaged.
    let (_dir, path) = place();
    fs::write(&path, zip_with(&[("edit.json", &edit_json(&s))])).unwrap();
    assert!(matches!(load(&path), Err(SidecarError::Corrupt)));
    // Written: refused, and nothing is put on disk.
    let (_dir, path) = place();
    assert!(save(&path, &s, None).is_err());
    assert!(!path.exists());
}

#[test]
fn fits_in_file_agrees_with_what_a_save_accepts() {
    let mut s = fresh();
    assert!(s.fits_in_file());
    let mut bytes = pe_color::IccProfile::srgb().bytes().to_vec();
    bytes.resize(13 << 20, 0);
    s.versions[0].doc.input_profile = InputProfileChoice::Custom {
        name: "big".into(),
        icc_base64: base64::engine::general_purpose::STANDARD
            .encode(&bytes)
            .into(),
    };
    assert!(s.validate().is_ok(), "valid, only too large");
    assert!(!s.fits_in_file());
    let (_dir, path) = place();
    assert!(save(&path, &s, None).is_err());
}

#[test]
fn a_profile_used_by_several_versions_is_one_copy_once_loaded() {
    let mut s = fresh();
    let profile =
        base64::engine::general_purpose::STANDARD.encode(pe_color::IccProfile::adobe_rgb().bytes());
    s.versions[0].doc.input_profile = InputProfileChoice::Custom {
        name: "adobe".into(),
        icc_base64: profile.into(),
    };
    for i in 2..=5 {
        s.add_version(&format!("Version {i}"));
    }
    let (_dir, path) = place();
    save(&path, &s, None).unwrap();
    let Ok(Loaded::Ok(loaded)) = load(&path) else {
        panic!("did not load")
    };
    let ptrs: Vec<*const u8> = loaded
        .versions
        .iter()
        .map(|v| match &v.doc.input_profile {
            InputProfileChoice::Custom { icc_base64, .. } => icc_base64.as_ptr(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(ptrs.len(), 5);
    assert!(ptrs.iter().all(|p| *p == ptrs[0]));
    assert_eq!(loaded, s, "sharing changes nothing that is stored");
}

// ------------------------------------------------- format 2: profile table

fn custom(name: &str, profile: &pe_color::IccProfile) -> InputProfileChoice {
    InputProfileChoice::Custom {
        name: name.into(),
        icc_base64: base64::engine::general_purpose::STANDARD
            .encode(profile.bytes())
            .into(),
    }
}

fn profile_text(choice: &InputProfileChoice) -> String {
    match choice {
        InputProfileChoice::Custom { icc_base64, .. } => icc_base64.to_string(),
        other => panic!("{other:?}"),
    }
}

/// Five versions: Adobe RGB, Adobe RGB, sRGB, none, sRGB.
fn five_versions() -> Sidecar {
    let mut s = fresh();
    s.versions[0].doc.input_profile = custom("adobe", &pe_color::IccProfile::adobe_rgb());
    s.add_version("Two");
    s.add_version("Three");
    s.versions[2].doc.input_profile = custom("srgb", &pe_color::IccProfile::srgb());
    s.add_version("Four");
    s.versions[3].doc.input_profile = InputProfileChoice::Auto;
    s.add_version("Five");
    s.versions[4].doc.input_profile = custom("srgb", &pe_color::IccProfile::srgb());
    s
}

#[test]
fn each_distinct_profile_is_stored_once() {
    let s = five_versions();
    let json = String::from_utf8(edit_json(&s)).unwrap();
    let adobe = profile_text(&s.versions[0].doc.input_profile);
    let srgb = profile_text(&s.versions[2].doc.input_profile);
    assert_eq!(json.matches(adobe.as_str()).count(), 1);
    assert_eq!(json.matches(srgb.as_str()).count(), 1);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["format_version"], 4);
    assert_eq!(value["profiles"].as_array().unwrap().len(), 2);

    let (_dir, path) = place();
    save(&path, &s, None).unwrap();
    assert_eq!(outcome(&path), Outcome::Ok(s));
}

#[test]
fn many_versions_of_one_large_profile_now_fit() {
    // Twelve copies of a 1 MiB profile were over the 16 MiB limit when
    // each version held its own.
    let mut s = fresh();
    let mut bytes = pe_color::IccProfile::srgb().bytes().to_vec();
    bytes.resize(1 << 20, 0);
    s.versions[0].doc.input_profile = InputProfileChoice::Custom {
        name: "medium".into(),
        icc_base64: base64::engine::general_purpose::STANDARD
            .encode(&bytes)
            .into(),
    };
    for i in 2..=12 {
        s.add_version(&format!("Version {i}"));
    }
    assert!(s.fits_in_file());
    let (_dir, path) = place();
    save(&path, &s, None).unwrap();
    assert_eq!(outcome(&path), Outcome::Ok(s));
}

/// `s` as format 1 wrote it: each version holds its own profile.
fn version_1_json(s: &Sidecar) -> Vec<u8> {
    let versions: Vec<serde_json::Value> = s
        .versions
        .iter()
        .map(|v| serde_json::json!({ "name": v.name, "doc": v.doc }))
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "format_version": 1,
        "fingerprint": s.fingerprint,
        "scan_modified_ms": s.scan_modified_ms,
        "scan_full_hash": s.scan_full_hash,
        "save_count": s.save_count,
        "lineage": s.lineage,
        "supersedes": s.supersedes,
        "versions": versions,
        "current": s.current,
        "export_meta": s.export_meta,
    }))
    .unwrap()
}

#[test]
fn a_format_1_file_still_loads_and_is_saved_as_format_4() {
    let s = five_versions();
    let old = version_1_json(&s);
    // Format 1 really did hold a copy per version.
    let adobe = profile_text(&s.versions[0].doc.input_profile);
    assert_eq!(
        String::from_utf8_lossy(&old)
            .matches(adobe.as_str())
            .count(),
        2
    );
    let (_dir, path) = place();
    fs::write(&path, zip_with(&[("edit.json", &old)])).unwrap();
    let Outcome::Ok(loaded) = outcome(&path) else {
        panic!("a format 1 file did not load")
    };
    assert_eq!(loaded, s);
    assert_eq!(loaded.format_version, FORMAT_VERSION);

    save(&path, &next(&loaded), None).unwrap();
    assert_eq!(outcome(&path), Outcome::Ok(next(&s)));
    // The backup is the format 1 file, still readable.
    let Ok(Loaded::Ok(from_bak)) = load(&bak(&path)) else {
        panic!("the format 1 backup did not load")
    };
    assert_eq!(from_bak, s);
}

/// `s` stored in the current format, then changed by `damage` before it is written.
fn plant_damaged(s: &Sidecar, damage: impl FnOnce(&mut serde_json::Value)) -> Outcome {
    plant_damaged_as(FORMAT_VERSION, s, damage)
}

/// `s` stored as format 2, 3 or 4, then changed by `damage` before it is
/// written. Format 2 is format 3 without the tone settings.
fn plant_damaged_as(
    format: u32,
    s: &Sidecar,
    damage: impl FnOnce(&mut serde_json::Value),
) -> Outcome {
    let mut value: serde_json::Value = serde_json::from_slice(&edit_json(s)).unwrap();
    assert!((2..=4).contains(&format));
    if format == 3 {
        value["format_version"] = 3.into();
    }
    if format == 2 {
        value["format_version"] = 2.into();
        for version in value["versions"].as_array_mut().unwrap() {
            version["doc"]
                .as_object_mut()
                .unwrap()
                .remove("tone")
                .unwrap();
        }
    }
    damage(&mut value);
    let (_dir, path) = place();
    fs::write(
        &path,
        zip_with(&[("edit.json", &serde_json::to_vec(&value).unwrap())]),
    )
    .unwrap();
    outcome(&path)
}

type Damage = Box<dyn FnOnce(&mut serde_json::Value)>;

#[test]
fn a_damaged_profile_table_is_refused() {
    let s = five_versions();
    // Formats 2 and 3 are read through `migrate`, format 4 directly: all
    // keep every check.
    for format in [2, 3, 4] {
        // The undamaged file loads, so each refusal below is the damage's.
        assert_eq!(
            plant_damaged_as(format, &s, |_| {}),
            Outcome::Ok(s.clone()),
            "format {format}"
        );
        for (what, damage) in profile_table_damage() {
            assert_eq!(
                plant_damaged_as(format, &s, damage),
                Outcome::Corrupt,
                "format {format}: {what}"
            );
        }
    }
}

/// Every way the profile table can be damaged.
fn profile_table_damage() -> Vec<(&'static str, Damage)> {
    vec![
        (
            "a reference past the end of the table",
            Box::new(|v| v["versions"][0]["profile"] = 7.into()),
        ),
        (
            "a profile no version uses",
            Box::new(|v| {
                let extra = v["profiles"][0].clone();
                v["profiles"].as_array_mut().unwrap().push(extra);
            }),
        ),
        (
            "a custom profile with no reference",
            Box::new(|v| {
                v["versions"][0].as_object_mut().unwrap().remove("profile");
            }),
        ),
        (
            "a reference from a version with no custom profile",
            Box::new(|v| v["versions"][3]["profile"] = 0.into()),
        ),
        (
            "a profile held in the version as well as the table",
            Box::new(|v| {
                let text = v["profiles"][0].clone();
                v["versions"][0]["doc"]["input_profile"]["Custom"]["icc_base64"] = text;
            }),
        ),
        (
            "a table entry that is not a profile",
            Box::new(|v| v["profiles"][0] = "bm90IGEgcHJvZmlsZQ==".into()),
        ),
        (
            // IH-14: every version still finds its profile, but the table
            // holds one profile twice.
            "the same profile twice in the table",
            Box::new(|v| {
                let again = v["profiles"][0].clone();
                let table = v["profiles"].as_array_mut().unwrap();
                table.push(again);
                let place = table.len() - 1;
                v["versions"][1]["profile"] = place.into();
            }),
        ),
        (
            "more replaced lineages than the format allows",
            Box::new(|v| {
                v["supersedes"] = (0..=pe_sidecar::MAX_SUPERSEDES)
                    .map(|i| serde_json::Value::from(format!("l{i}")))
                    .collect();
            }),
        ),
    ]
}

// ---------------------------------------------------- the container check (R5-M3)

/// The end-of-directory record's place: the last 22 bytes of a container
/// with no comment.
fn eocd(bytes: &[u8]) -> usize {
    bytes.len() - 22
}

#[test]
fn a_saved_container_passes_the_check() {
    let (_dir, path) = place();
    save(&path, &fresh(), Some(b"jpeg")).unwrap();
    assert!(pe_sidecar::container_is_acceptable(
        &fs::read(&path).unwrap()
    ));
    let built = zip_with(&[("edit.json", b"{}"), ("heals/", b""), ("preview.jpg", b"x")]);
    assert!(pe_sidecar::container_is_acceptable(&built));
}

#[test]
fn a_container_whose_count_does_not_match_its_records_is_refused() {
    let good = zip_with(&[("edit.json", b"{}"), ("a", b"1"), ("b", b"2")]);
    assert!(pe_sidecar::container_is_acceptable(&good));
    // The end record claims fewer, then more, entries than there are.
    for claimed in [1u16, 2, 4] {
        let mut forged = good.clone();
        let at = eocd(&forged);
        forged[at + 8..at + 10].copy_from_slice(&claimed.to_le_bytes());
        forged[at + 10..at + 12].copy_from_slice(&claimed.to_le_bytes());
        assert!(!pe_sidecar::container_is_acceptable(&forged), "{claimed}");
    }
    // Entries on this disk and in all differ.
    let mut forged = good.clone();
    let at = eocd(&forged);
    forged[at + 8..at + 10].copy_from_slice(&2u16.to_le_bytes());
    assert!(!pe_sidecar::container_is_acceptable(&forged));
    // The directory's size or place disagree with where it ends.
    for field in [12, 16] {
        let mut forged = good.clone();
        let at = eocd(&forged);
        let v = u32::from_le_bytes(forged[at + field..at + field + 4].try_into().unwrap());
        forged[at + field..at + field + 4].copy_from_slice(&(v - 1).to_le_bytes());
        assert!(
            !pe_sidecar::container_is_acceptable(&forged),
            "field {field}"
        );
    }
}

#[test]
fn a_container_with_one_name_twice_is_refused() {
    // Two entries whose names differ in one letter, then made the same in
    // both the local and the central headers.
    let mut bytes = zip_with(&[("edit.json", b"{}"), ("edit.jsoo", b"{}")]);
    assert!(pe_sidecar::container_is_acceptable(&bytes));
    let from = b"edit.jsoo";
    let mut at = 0;
    while let Some(found) = bytes[at..].windows(from.len()).position(|w| w == from) {
        bytes[at + found..at + found + from.len()].copy_from_slice(b"edit.json");
        at += found + from.len();
    }
    assert!(!pe_sidecar::container_is_acceptable(&bytes));
    let (_dir, path) = place();
    fs::write(&path, &bytes).unwrap();
    assert!(matches!(load_main_only(&path), Err(SidecarError::Corrupt)));
    assert!(load_preview(&path).is_none());
}

#[test]
fn a_container_with_an_overlong_name_is_refused() {
    let long = "n".repeat(pe_sidecar::MAX_ENTRY_NAME_BYTES + 1);
    let fits = "n".repeat(pe_sidecar::MAX_ENTRY_NAME_BYTES);
    assert!(!pe_sidecar::container_is_acceptable(&zip_with(&[(
        &long, b""
    )])));
    assert!(pe_sidecar::container_is_acceptable(&zip_with(&[(
        &fits, b""
    )])));
}

#[test]
fn a_central_directory_over_its_budget_is_refused() {
    // Few entries, each with a long comment: under the entry limit, over
    // the directory's budget.
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::FullFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .with_file_comment("c".repeat(0xFFFF));
    let entries = (pe_sidecar::MAX_CENTRAL_DIRECTORY_BYTES / 0xFFFF + 2) as usize;
    for i in 0..entries {
        w.start_file(format!("e{i}"), opts.clone()).unwrap();
    }
    let bytes = w.finish().unwrap().into_inner();
    assert!(entries < pe_sidecar::MAX_ZIP_ENTRIES);
    assert!(!pe_sidecar::container_is_acceptable(&bytes));
}

#[test]
fn a_large_zip64_container_within_the_limits_passes() {
    // Past 65,535 entries the writer uses ZIP64; such a container, within
    // the entry limit, is accepted.
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for i in 0..70_000 {
        w.start_file(format!("heals/{i:032x}.png"), opts).unwrap();
    }
    let bytes = w.finish().unwrap().into_inner();
    let at = eocd(&bytes);
    assert_eq!(&bytes[at + 10..at + 12], &[0xFF, 0xFF], "not ZIP64");
    assert!(pe_sidecar::container_is_acceptable(&bytes));
}

#[test]
fn a_container_with_trailing_bytes_or_none_is_refused() {
    let good = zip_with(&[("edit.json", b"{}")]);
    let mut trailing = good.clone();
    trailing.extend_from_slice(b"junk");
    assert!(!pe_sidecar::container_is_acceptable(&trailing));
    assert!(!pe_sidecar::container_is_acceptable(b""));
    assert!(!pe_sidecar::container_is_acceptable(
        &good[..good.len() - 1]
    ));
}

// ---------------------------------------------------- a fixed format 1 file (IH-14)

#[test]
fn a_format_1_file_written_by_the_format_1_code_loads_and_saves_as_format_4() {
    // `tests/data/format1_custom_profile.pedit` was written by the code at
    // `6342870`, the commit before format 2, not by today's serialiser:
    // three versions (Adobe RGB from a file turned once; the same, turned
    // twice; a copy of that with Auto), the second current, save count 7, a
    // fixed lineage. In
    // format 1 each version holds its own copy of the profile.
    let (_dir, path) = place();
    fs::copy("tests/data/format1_custom_profile.pedit", &path).unwrap();
    let s = load_main_only(&path).unwrap();
    assert_eq!(s.format_version, pe_sidecar::FORMAT_VERSION);
    assert_eq!(s.save_count, 7);
    assert_eq!(s.lineage, "0123456789abcdef0123456789abcdef");
    assert_eq!(s.fingerprint.sample_hash, "f0rmat1f1xture");
    assert_eq!(s.current, 1);
    let names: Vec<&str> = s.versions.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["Version 1", "Second", "No profile"]);
    let turns: Vec<u8> = s
        .versions
        .iter()
        .map(|v| v.doc.geometry.quarter_turns)
        .collect();
    assert_eq!(turns, [1, 2, 2]);
    let adobe =
        base64::engine::general_purpose::STANDARD.encode(pe_color::IccProfile::adobe_rgb().bytes());
    for v in &s.versions[..2] {
        match &v.doc.input_profile {
            InputProfileChoice::Custom { name, icc_base64 } => {
                assert_eq!(name, "Adobe RGB (file)");
                assert_eq!(&**icc_base64, adobe);
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(s.versions[2].doc.input_profile, InputProfileChoice::Auto);

    // Format 1 had no tone.
    assert!(s.versions.iter().all(|v| v.doc.tone == Tone::default()));

    // Saved again, it is format 4, with the profile once in the table.
    save(&path, &s, None).unwrap();
    let saved = fs::read(&path).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(saved)).unwrap();
    let mut json = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("edit.json").unwrap(), &mut json).unwrap();
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["format_version"], 4);
    assert_eq!(value["profiles"].as_array().unwrap().len(), 1);
    assert_eq!(load_main_only(&path).unwrap(), s);
}

// ------------------------------------------------------------------ format 3: tone

/// The `edit.json` of the file at `path`, as JSON.
fn stored_json(path: &Path) -> serde_json::Value {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut json = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("edit.json").unwrap(), &mut json).unwrap();
    serde_json::from_str(&json).unwrap()
}

#[test]
fn a_format_2_file_written_by_the_stage_1_code_opens_and_saves_as_format_4() {
    // `tests/data/format2_stage1.pedit` was written by the stage 1 code (the
    // stage 1 merge, `1266056`), not by today's serialiser: two versions
    // ("Version 1": Adobe RGB from a file, turned once; "Second": sRGB,
    // turned three times), the first current, save count 11, a fixed
    // lineage. Format 2 has no tone.
    let (_dir, path) = place();
    fs::copy("tests/data/format2_stage1.pedit", &path).unwrap();
    assert_eq!(stored_json(&path)["format_version"], 2);
    let Outcome::Ok(s) = outcome(&path) else {
        panic!("the stage 1 file did not open")
    };
    assert_eq!(s.format_version, FORMAT_VERSION);
    assert_eq!(FORMAT_VERSION, 4);
    assert_eq!(s.save_count, 11);
    assert_eq!(s.lineage, "fedcba9876543210fedcba9876543210");
    assert_eq!(s.fingerprint.sample_hash, "f0rmat2f1xture");
    assert_eq!(s.current, 0);
    let names: Vec<&str> = s.versions.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names, ["Version 1", "Second"]);
    let turns: Vec<u8> = s
        .versions
        .iter()
        .map(|v| v.doc.geometry.quarter_turns)
        .collect();
    assert_eq!(turns, [1, 3]);
    let adobe =
        base64::engine::general_purpose::STANDARD.encode(pe_color::IccProfile::adobe_rgb().bytes());
    match &s.versions[0].doc.input_profile {
        InputProfileChoice::Custom { name, icc_base64 } => {
            assert_eq!(name, "Adobe RGB (file)");
            assert_eq!(&**icc_base64, adobe);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(s.versions[1].doc.input_profile, InputProfileChoice::Srgb);
    assert!(s.versions.iter().all(|v| v.doc.tone == Tone::default()));

    // Saved once: the file says 4 and loads as it was; the backup is the
    // stage 1 file, which still opens.
    save(&path, &s, None).unwrap();
    let value = stored_json(&path);
    assert_eq!(value["format_version"], 4);
    assert_eq!(value["profiles"].as_array().unwrap().len(), 1);
    assert!(value["versions"][0]["doc"]["tone"].is_object());
    assert_eq!(load_main_only(&path).unwrap(), s);
    assert_eq!(stored_json(&bak(&path))["format_version"], 2);
    assert_eq!(load_main_only(&bak(&path)).unwrap(), s);

    // Saved again: the backup is now format 4 too.
    let second = next(&s);
    save(&path, &second, None).unwrap();
    assert_eq!(stored_json(&path)["format_version"], 4);
    assert_eq!(stored_json(&bak(&path))["format_version"], 4);
    assert_eq!(load_main_only(&path).unwrap(), second);
    assert_eq!(load_main_only(&bak(&path)).unwrap(), s);
}

#[test]
fn format_5_is_too_new() {
    assert_eq!(FORMAT_VERSION, 4);
    let s = fresh();
    let mut value: serde_json::Value = serde_json::from_slice(&edit_json(&s)).unwrap();
    for (format, want) in [
        (4, Outcome::Ok(s.clone())),
        (5, Outcome::TooNew),
        (6, Outcome::TooNew),
    ] {
        value["format_version"] = format.into();
        let (_dir, path) = place();
        fs::write(
            &path,
            zip_with(&[("edit.json", &serde_json::to_vec(&value).unwrap())]),
        )
        .unwrap();
        assert_eq!(outcome(&path), want, "format {format}");
        if format > 4 {
            assert!(matches!(load_main_only(&path), Err(SidecarError::TooNew)));
        }
    }
}

/// A file of format 3 whose `which` version (of two) holds `tone`.
fn with_stored_tone(which: usize, tone: serde_json::Value) -> Outcome {
    let mut s = fresh();
    s.add_version("Two");
    s.current = 0;
    plant_damaged(&s, |value| {
        value["format_version"] = 3.into();
        value["versions"][which]["doc"]["tone"] = tone;
    })
}

#[test]
fn tone_values_out_of_range_make_the_file_corrupt() {
    use serde_json::json;
    // A tone that keeps the rules is read as it was written.
    let Outcome::Ok(s) = with_stored_tone(1, json!({ "levels": { "master": { "gamma": 2 } } }))
    else {
        panic!("a valid tone was refused")
    };
    assert_eq!(s.versions[1].doc.tone.levels.master.gamma, 2.0);
    assert_eq!(s.versions[0].doc.tone, Tone::default());

    for (why, tone) in [
        ("gamma 0", json!({ "levels": { "master": { "gamma": 0 } } })),
        (
            "gamma not a number",
            json!({ "levels": { "master": { "gamma": null } } }),
        ),
        (
            "input black above input white",
            json!({ "levels": { "red": { "in_black": 0.8, "in_white": 0.2 } } }),
        ),
        (
            "input black 1/255 below input white",
            json!({ "levels": { "blue": { "in_black": 0.5, "in_white": 0.5 + 1.0 / 255.0 } } }),
        ),
        (
            "output white above 1",
            json!({ "levels": { "green": { "out_white": 1.5 } } }),
        ),
        (
            "strength 1e30",
            json!({ "toning": { "highlights": { "strength": 1e30 } } }),
        ),
        (
            "hue 360",
            json!({ "toning": { "shadows": { "hue": 360 } } }),
        ),
        ("toning balance", json!({ "toning": { "balance": -101 } })),
        ("temperature", json!({ "balance": { "temperature": 101 } })),
        ("tint", json!({ "balance": { "tint": -1e30 } })),
        (
            "saturation",
            json!({ "saturation": { "saturation": 100.5 } }),
        ),
        ("vibrance", json!({ "saturation": { "vibrance": -150 } })),
        ("mix", json!({ "bw": { "green": 301 } })),
        (
            "one point",
            json!({ "curves": { "master": { "points": [[0.5, 0.5]] } } }),
        ),
        (
            "points out of order",
            json!({ "curves": { "blue": { "points": [[1, 1], [0, 0]] } } }),
        ),
        (
            "points too close",
            json!({ "curves": { "green": { "points": [[0, 0], [0.5, 0.5], [0.501, 0.6], [1, 1]] } } }),
        ),
        (
            "a point off the graph",
            json!({ "curves": { "red": { "points": [[0, 0], [0.5, 1.5], [1, 1]] } } }),
        ),
        (
            "a point of three",
            json!({ "curves": { "red": { "points": [[0, 0, 0], [1, 1]] } } }),
        ),
        ("not a tone", json!(5)),
    ] {
        for which in [0, 1] {
            assert_eq!(
                with_stored_tone(which, tone.clone()),
                Outcome::Corrupt,
                "{why} in {which}"
            );
        }
    }
}

#[test]
fn long_curve_lists_make_the_file_corrupt() {
    let points = |count: usize| -> serde_json::Value {
        (0..count)
            .map(|i| serde_json::json!([i as f64 / (count - 1) as f64, 0.5]))
            .collect()
    };
    let Outcome::Ok(s) = with_stored_tone(
        0,
        serde_json::json!({ "curves": { "red": { "points": points(MAX_CURVE_POINTS) } } }),
    ) else {
        panic!("16 points were refused")
    };
    assert_eq!(
        s.versions[0].doc.tone.curves.red.points.len(),
        MAX_CURVE_POINTS
    );

    for count in [MAX_CURVE_POINTS + 1, 1000, 100_000] {
        let tone = serde_json::json!({ "curves": { "master": { "points": points(count) } } });
        assert_eq!(
            with_stored_tone(1, tone),
            Outcome::Corrupt,
            "{count} points"
        );
    }
}

#[test]
fn a_tone_saves_and_loads_as_it_was() {
    let mut s = fresh();
    let tone = &mut s.versions[0].doc.tone;
    tone.levels.master.in_black = 10.0 / 255.0;
    tone.levels.master.in_white = 12.0 / 255.0;
    tone.levels.master.gamma = 9.99;
    tone.curves.master.points = vec![
        [0.0, 0.0],
        [3.0 / 255.0, 1.0],
        [4.0 / 255.0, 0.0],
        [1.0, 1.0],
    ];
    tone.toning.on = true;
    tone.toning.highlights.hue = 359.9;
    let (_dir, path) = place();
    save(&path, &s, None).unwrap();
    assert_eq!(outcome(&path), Outcome::Ok(s.clone()));

    // A tone that breaks the rules is never written.
    let mut bad = next(&s);
    bad.versions[0].doc.tone.levels.red.gamma = f32::NAN;
    assert!(matches!(bad.validate(), Err(SidecarError::Corrupt)));
    assert!(save(&path, &bad, None).is_err());
    assert_eq!(outcome(&path), Outcome::Ok(s));
}
