//! The edits files are hidden (Ste, 28 November: "I just don't like the mess
//! of seeing all the files"). Every file of the edits family is made hidden
//! as it is made, and a folder's visible ones (copied in from Google Drive,
//! or saved before this change) are hidden when the folder is listed.
//! Hiding uses each system's own mark (the hidden attribute on Windows, the
//! Finder's hidden flag on the Mac); the names do not change.

#![allow(clippy::unwrap_used)]

use pe_engine::{EditDoc, Fingerprint};
use pe_sidecar::{
    Sidecar, hide_edits_files_in, is_edits_file_name, is_hidden, save, set_aside, sidecar_path,
};
use std::fs;
use std::path::{Path, PathBuf};

fn fp() -> Fingerprint {
    Fingerprint {
        file_len: 1000,
        width: 10,
        height: 20,
        sample_hash: "abc123".into(),
    }
}

fn fresh() -> Sidecar {
    Sidecar::new(fp(), EditDoc::default())
}

fn next(prev: &Sidecar) -> Sidecar {
    let mut s = prev.clone();
    s.save_count += 1;
    s
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Whether this system has a hidden mark that the program sets.
const HIDES: bool = cfg!(any(windows, target_os = "macos"));

#[test]
fn the_names_of_the_edits_family_are_known() {
    for name in [
        "Lots.tif.pedit",
        "Lots.tif.pedit.bak",
        "Lots.tif.pedit.replaced",
        "Lots.tif.pedit.replaced.2",
        "Lots.tif.pedit.replaced.bak",
        "Lots.tif.pedit.replaced.17.bak",
        "Lots.tif.pedit.0123456789abcdef.tmp",
        "Lots.tif.pedit.bak.0123456789abcdef.tmp",
        "Roll 14_19 - Copy (2).TIF.pedit",
    ] {
        assert!(is_edits_file_name(name), "{name}");
    }
    for name in [
        "Lots.tif",
        "Lots.pedit.tif",
        "notes.pedit.txt",
        "Lots.tif.pedit.old",
        "Lots.tif.pedit.replaced.x",
        "Lots.tif.pedit.replaced.2.bak.bak",
        "Lots.tif.pedit.0123.tmp",
        "Lots.tif.pedit.0123456789abcdeg.tmp",
        "Lots.tif.peditx",
        "pedit",
        ".pedit",
        "Exports",
    ] {
        assert!(!is_edits_file_name(name), "{name}");
    }
}

#[test]
fn a_saved_sidecar_and_its_backup_are_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let path = sidecar_path(&dir.path().join("Lots.tif"));
    let first = fresh();
    save(&path, &first, None).unwrap();
    assert_eq!(is_hidden(&path).unwrap(), HIDES);
    // A save over a hidden sidecar works, and keeps both hidden.
    let second = next(&first);
    save(&path, &second, None).unwrap();
    save(&path, &next(&second), None).unwrap();
    assert_eq!(is_hidden(&path).unwrap(), HIDES);
    assert_eq!(is_hidden(&with_suffix(&path, ".bak")).unwrap(), HIDES);
    assert_eq!(pe_sidecar::load_main_only(&path).unwrap().save_count, 2);
}

#[test]
fn a_kept_aside_copy_is_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let path = sidecar_path(&dir.path().join("Lots.tif"));
    // Something that is not ours at the sidecar's name, visible.
    fs::write(&path, b"not a sidecar").unwrap();
    save(&path, &fresh(), None).unwrap();
    let kept = with_suffix(&path, ".replaced");
    assert_eq!(fs::read(&kept).unwrap(), b"not a sidecar");
    assert_eq!(is_hidden(&kept).unwrap(), HIDES);
    assert_eq!(is_hidden(&path).unwrap(), HIDES);
}

#[test]
fn a_sidecar_set_aside_stays_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let path = sidecar_path(&dir.path().join("Lots.tif"));
    let first = fresh();
    save(&path, &first, None).unwrap();
    save(&path, &next(&first), None).unwrap();
    let name = set_aside(&path).unwrap().unwrap();
    assert_eq!(is_hidden(&name).unwrap(), HIDES);
    assert_eq!(is_hidden(&with_suffix(&name, ".bak")).unwrap(), HIDES);
}

#[test]
fn listing_a_folder_hides_its_visible_edits_files_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let ours = [
        "Lots.tif.pedit",
        "Lots.tif.pedit.bak",
        "Lots.tif.pedit.replaced.2.bak",
        "Lots.tif.pedit.0123456789abcdef.tmp",
    ];
    let others = ["Lots.tif", "Lots.pedit.tif", "notes.pedit.txt"];
    for name in ours.iter().chain(&others) {
        fs::write(dir.path().join(name), name.as_bytes()).unwrap();
    }
    // A folder with an edits file's name is not touched.
    fs::create_dir(dir.path().join("Few.tif.pedit")).unwrap();
    let before: Vec<_> = ours
        .iter()
        .map(|name| {
            fs::metadata(dir.path().join(name))
                .unwrap()
                .modified()
                .unwrap()
        })
        .collect();

    hide_edits_files_in(dir.path());

    for (name, modified) in ours.iter().zip(before) {
        let path = dir.path().join(name);
        assert_eq!(is_hidden(&path).unwrap(), HIDES, "{name}");
        // Hiding changes nothing else about the file.
        assert_eq!(fs::read(&path).unwrap(), name.as_bytes(), "{name}");
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
    }
    for name in others {
        assert!(!is_hidden(&dir.path().join(name)).unwrap(), "{name}");
    }
    assert!(!is_hidden(&dir.path().join("Few.tif.pedit")).unwrap());
    // Asked again, nothing changes and nothing fails.
    hide_edits_files_in(dir.path());
    assert_eq!(is_hidden(&dir.path().join(ours[0])).unwrap(), HIDES);
}

#[test]
fn a_folder_that_is_not_there_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    hide_edits_files_in(&dir.path().join("gone"));
}

/// A link with an edits file's name is not followed: what it points to (a
/// file the program did not make) is never hidden.
#[test]
fn a_link_named_like_an_edits_file_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("someone else's file.txt");
    fs::write(&target, b"theirs").unwrap();
    let link = dir.path().join("Lots.tif.pedit");
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&target, &link);
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&target, &link);
    if let Err(err) = made {
        // Windows makes links only with Developer Mode or as administrator.
        println!("skipped: could not make a link here ({err})");
        return;
    }
    hide_edits_files_in(dir.path());
    assert!(!is_hidden(&target).unwrap());
}
