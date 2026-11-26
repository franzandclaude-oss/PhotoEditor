//! S2-A1: a preset save works on its temporary file through the handle it
//! made, never by opening the temporary file's name again. A file put at
//! that name in between (a link, or an ordinary file) is never emptied,
//! and never copied into the preset. On both systems.

#![allow(clippy::unwrap_used)]

use pe_app::settings_presets::{
    GroupValues, PRESET_FORMAT, SettingsPreset, name_in_use, read_preset_file,
    save_preset_cant_move_hooked, save_preset_hooked,
};
use pe_engine::Levels;
use std::fs;
use std::path::{Path, PathBuf};

fn preset() -> SettingsPreset {
    SettingsPreset {
        name: "mine".into(),
        format: PRESET_FORMAT,
        groups: GroupValues {
            levels: Some(Levels::default()),
            ..Default::default()
        },
        file_stem: String::new(),
    }
}

/// The save's temporary file, moved aside to `held.tmp` (kept, not
/// deleted), and an ordinary file of someone else's put at its name.
fn swap_temp(presets: &Path, other: &[u8]) -> PathBuf {
    let temp = fs::read_dir(presets)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "tmp"))
        .unwrap();
    fs::rename(&temp, presets.join("held.tmp")).unwrap();
    fs::write(&temp, other).unwrap();
    temp
}

#[test]
fn a_refused_move_never_empties_a_file_put_at_the_temporary_name() {
    let root = tempfile::tempdir().unwrap();
    let presets = root.path().join("Presets");
    fs::create_dir(&presets).unwrap();
    let swapped = std::cell::RefCell::new(None);
    let result = save_preset_hooked(&presets, &preset(), &|| {
        *swapped.borrow_mut() = Some(swap_temp(&presets, b"someone else's"));
        fs::write(presets.join("mine.json"), b"another preset").unwrap();
    });
    assert_eq!(
        result.unwrap_err(),
        name_in_use("mine"),
        "the name was taken first"
    );
    let swapped = swapped.into_inner().unwrap();
    assert_eq!(fs::read(&swapped).unwrap(), b"someone else's");
    assert_eq!(
        fs::read(presets.join("mine.json")).unwrap(),
        b"another preset"
    );
    // The save's own temporary file is the one emptied.
    assert_eq!(fs::read(presets.join("held.tmp")).unwrap(), b"");
}

#[test]
fn a_copy_reads_the_save_s_own_temporary_file_not_one_put_at_its_name() {
    let root = tempfile::tempdir().unwrap();
    let presets = root.path().join("Presets");
    fs::create_dir(&presets).unwrap();
    let swapped = std::cell::RefCell::new(None);
    let saved = save_preset_cant_move_hooked(&presets, &preset(), &|| {
        *swapped.borrow_mut() = Some(swap_temp(&presets, b"someone else's"));
    })
    .unwrap();
    let swapped = swapped.into_inner().unwrap();
    assert_eq!(fs::read(&swapped).unwrap(), b"someone else's");
    let read = read_preset_file(&saved).unwrap();
    assert_eq!(read.name, "mine");
    // Copied, then the save's own temporary file emptied and left.
    assert_eq!(fs::read(presets.join("held.tmp")).unwrap(), b"");
}

#[cfg(unix)]
#[test]
fn a_copy_never_follows_a_link_put_at_the_temporary_name() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let presets = root.path().join("Presets");
    fs::create_dir(&presets).unwrap();
    let scan = root.path().join("scan.tif");
    fs::write(&scan, b"a scan's bytes").unwrap();
    let saved = save_preset_cant_move_hooked(&presets, &preset(), &|| {
        let temp = swap_temp(&presets, b"");
        fs::remove_file(&temp).unwrap();
        symlink(&scan, &temp).unwrap();
    })
    .unwrap();
    assert_eq!(fs::read(&scan).unwrap(), b"a scan's bytes");
    assert_eq!(read_preset_file(&saved).unwrap().name, "mine");
}

/// S2-A2: a link put at a preset's name after the listing is refused, not
/// followed, as the listing itself follows none.
#[cfg(unix)]
#[test]
fn reading_a_preset_never_follows_a_link() {
    use pe_app::settings_presets::save_preset;
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let presets = root.path().join("Presets");
    let real = save_preset(&presets, &preset()).unwrap();
    assert!(read_preset_file(&real).is_ok());
    let link = presets.join("linked.json");
    symlink(&real, &link).unwrap();
    assert!(read_preset_file(&link).is_err(), "a link was followed");
}
