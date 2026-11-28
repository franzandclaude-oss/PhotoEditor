//! Saved settings, copy from the previous photo and curve presets
//! (Task 18): the files (R-C8, C13), applying as one undo step, the grey
//! photo, the previous photo (B10) and replies that have been overtaken.
#![allow(clippy::unwrap_used)]
mod common;
use common::*;
use pe_app::photo_state::Resolution;
use pe_app::session::{Action, Refusal};
use pe_app::settings_presets::{
    Group, GroupValues, Listed, PRESET_FORMAT, SettingsPreset, preset_folder,
};
use pe_app::worker::{Job, JobKind};
use pe_engine::{EditDoc, InputProfileChoice, Tone};
use pe_testkit::Chan;
use std::fs;
use std::path::{Path, PathBuf};

fn folder(w: &World) -> PathBuf {
    preset_folder(&w.dirs())
}

/// A tone with something in every group, and in every channel.
fn busy_tone() -> Tone {
    let mut tone = Tone::default();
    tone.balance.temperature = 30.0;
    tone.balance.tint = -10.0;
    tone.levels.master.gamma = 1.4;
    tone.levels.red.in_black = 0.1;
    tone.curves.master.points = vec![[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]];
    tone.curves.red.points = vec![[0.0, 0.1], [1.0, 1.0]];
    tone.saturation.saturation = 25.0;
    tone.bw.on = true;
    tone.bw.red = 40.0;
    tone.toning.on = true;
    tone.toning.highlights.strength = 30.0;
    tone
}

fn set_tone(w: &mut World, tone: Tone) {
    w.act(Action::Edit(Box::new(move |doc: &mut EditDoc| {
        doc.tone = tone;
    })));
}

fn tone_of(w: &World) -> Tone {
    w.state().doc().tone.clone()
}

/// Asks for the list and waits for its answer.
fn list(w: &mut World) -> Vec<Listed> {
    w.act(Action::ListPresets);
    w.settle("the list of presets", |w| !w.session.view().presets.listing);
    w.session.view().presets.listed.unwrap().to_vec()
}

/// Saves the groups of the open photo's tone and waits for the answer.
fn save(w: &mut World, name: &str, groups: &[Group]) -> Result<PathBuf, String> {
    w.act(Action::SavePreset {
        name: name.into(),
        groups: groups.to_vec(),
    });
    w.settle("the save", |w| !w.session.view().presets.saving);
    w.session
        .view()
        .presets
        .saved
        .map(|(_, r)| r.clone())
        .unwrap()
}

/// Puts a preset in the folder by hand, as another machine's would be.
fn put(w: &World, file: &str, groups: GroupValues) {
    let preset = SettingsPreset {
        name: file.trim_end_matches(".json").into(),
        format: PRESET_FORMAT,
        groups,
        file_stem: String::new(),
    };
    put_json(w, file, serde_json::to_vec_pretty(&preset).unwrap());
}

fn put_json(w: &World, file: &str, bytes: Vec<u8>) {
    fs::create_dir_all(folder(w)).unwrap();
    fs::write(folder(w).join(file), bytes).unwrap();
}

/// Every name in the folder with its bytes (a folder has none).
fn contents(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut all: Vec<_> = read
        .map(|entry| {
            let path = entry.unwrap().path();
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                fs::read(&path).unwrap_or_default(),
            )
        })
        .collect();
    all.sort();
    all
}

fn open_one() -> (World, PathBuf) {
    let mut w = World::new();
    let a = w.scan("a.tif", 40, 30);
    w.open(&a);
    (w, a)
}

// ------------------------------------------------------------ the files

#[test]
fn save_then_load_round_trips() {
    let (mut w, _) = open_one();
    let tone = busy_tone();
    set_tone(&mut w, tone.clone());
    let path = save(&mut w, "Portra 400", &Group::ALL).unwrap();
    assert_eq!(path, folder(&w).join("Portra 400.json"));

    let listed = list(&mut w);
    assert_eq!(listed.len(), 1);
    let preset = listed[0].clone().unwrap();
    assert_eq!(preset.name, "Portra 400");
    assert_eq!(preset.format, PRESET_FORMAT);
    assert_eq!(
        preset.groups,
        GroupValues::from_tone(&tone, &Group::ALL, false)
    );
    assert_eq!(preset.groups.groups(), Group::ALL.to_vec());

    // Only the groups ticked go in.
    save(&mut w, "Curves only", &[Group::Curves]).unwrap();
    let listed = list(&mut w);
    let only = listed
        .iter()
        .flatten()
        .find(|p| p.name == "Curves only")
        .unwrap();
    assert_eq!(only.groups.groups(), vec![Group::Curves]);
}

#[test]
fn bad_preset_files_are_refused() {
    let (mut w, _) = open_one();
    let good = SettingsPreset {
        name: "good".into(),
        format: PRESET_FORMAT,
        groups: GroupValues::from_tone(&busy_tone(), &Group::ALL, false),
        file_stem: String::new(),
    };
    let json = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut value = serde_json::to_value(&good).unwrap();
        edit(&mut value);
        serde_json::to_vec(&value).unwrap()
    };
    put(&w, "good.json", good.groups.clone());
    put_json(&w, "empty.json", Vec::new());
    put_json(&w, "ten_megabytes.json", vec![b' '; 10 << 20]);
    put_json(&w, "not_json.json", b"this is not json".to_vec());
    put_json(
        &w,
        "unknown_group.json",
        json(&|v| v["groups"]["sharpening"] = serde_json::json!({"amount": 5})),
    );
    put_json(
        &w,
        "newer.json",
        json(&|v| {
            v["format"] = serde_json::json!(PRESET_FORMAT + 1);
            v["groups"]["something_new"] = serde_json::json!(true);
        }),
    );
    put_json(
        &w,
        "out_of_range.json",
        json(&|v| v["groups"]["balance"]["temperature"] = serde_json::json!(500.0)),
    );
    let points = |n: usize| {
        let points: Vec<[f32; 2]> = (0..n).map(|i| [i as f32 / n as f32, 0.5]).collect();
        json(&|v| v["groups"]["curves"]["master"]["points"] = serde_json::json!(points))
    };
    put_json(&w, "ten_thousand_points.json", points(10_000));
    // Small enough to be read, but a curve may have 16 points.
    put_json(&w, "seventeen_points.json", points(17));
    // A folder with a preset's name, and a link to a good file.
    fs::create_dir_all(folder(&w).join("x.json")).unwrap();
    let linked = link(&folder(&w).join("good.json"), &folder(&w).join("link.json"));

    let listed = list(&mut w);
    let reason = |name: &str| {
        let found = listed.iter().find(|l| match l {
            Ok(p) => p.name == name,
            Err((n, _)) => n == name,
        });
        match found {
            Some(Err((_, why))) => why.clone(),
            other => panic!("{name} should be unusable, got {other:?}"),
        }
    };
    for bad in [
        "empty",
        "ten_megabytes",
        "not_json",
        "unknown_group",
        "newer",
        "out_of_range",
        "ten_thousand_points",
        "seventeen_points",
    ] {
        assert!(!reason(bad).is_empty(), "{bad} has no reason");
    }
    assert_eq!(reason("newer"), "made by a newer version of the app");
    assert!(reason("out_of_range").contains("temperature"));
    // Only the good one is usable; the folder and the link aren't read.
    let usable: Vec<_> = listed.iter().flatten().map(|p| p.name.clone()).collect();
    assert_eq!(usable, ["good"]);
    let names: Vec<_> = listed
        .iter()
        .map(|l| match l {
            Ok(p) => p.name.clone(),
            Err((n, _)) => n.clone(),
        })
        .collect();
    assert!(!names.iter().any(|n| n == "x" || n == "link"), "{names:?}");
    let _ = linked;
}

/// Makes a link where the system lets this user; whether it did.
#[cfg(unix)]
fn link(to: &Path, at: &Path) -> bool {
    std::os::unix::fs::symlink(to, at).unwrap();
    true
}

/// A PC without Developer Mode refuses to make links: then that part of
/// the test is left out, not failed.
#[cfg(windows)]
fn link(to: &Path, at: &Path) -> bool {
    std::os::windows::fs::symlink_file(to, at).is_ok()
}

#[test]
fn at_most_500_files_are_read_and_names_are_limited() {
    let (mut w, _) = open_one();
    let groups = GroupValues::from_tone(&busy_tone(), &[Group::Levels], false);
    for i in 0..520 {
        put(&w, &format!("p{i:03}.json"), groups.clone());
    }
    assert_eq!(list(&mut w).len(), 500);

    let (mut w, _) = open_one();
    put(&w, &format!("{}.json", "n".repeat(101)), groups.clone());
    let listed = list(&mut w);
    assert_eq!(listed.len(), 1);
    assert!(listed[0].is_err());
}

#[test]
fn a_name_in_use_is_refused_in_any_case() {
    let (mut w, _) = open_one();
    set_tone(&mut w, busy_tone());
    save(&mut w, "Portra", &[Group::Levels]).unwrap();
    let before = contents(&folder(&w));
    for name in ["Portra", "PORTRA", "portra", "pOrTrA"] {
        let got = save(&mut w, name, &[Group::Curves]);
        assert_eq!(
            got,
            Err(format!(
                "A preset called {name} already exists. Choose another name."
            ))
        );
    }
    assert_eq!(contents(&folder(&w)), before);
}

#[test]
fn windows_reserved_names_are_refused() {
    let (mut w, _) = open_one();
    set_tone(&mut w, busy_tone());
    for name in [
        "CON",
        "con",
        "NUL",
        "Prn",
        "AUX",
        "COM1",
        "com9",
        "LPT1",
        "Lpt9",
        "NUL.txt",
        "trailing.",
        "trailing ",
        "a/b",
        "a:b",
    ] {
        let got = save(&mut w, name, &[Group::Levels]);
        assert!(got.is_err(), "{name:?} was saved");
    }
    assert_eq!(contents(&folder(&w)), Vec::new());
    // A name that only looks like one is fine.
    save(&mut w, "COM10", &[Group::Levels]).unwrap();
    save(&mut w, "console", &[Group::Levels]).unwrap();
}

#[test]
fn saving_never_replaces_or_deletes() {
    let (mut w, _) = open_one();
    set_tone(&mut w, busy_tone());
    // Files that were there before: a hand-made preset, and things that
    // are not presets at all.
    put(
        &w,
        "kept.json",
        GroupValues::from_tone(&busy_tone(), &[Group::Saturation], false),
    );
    fs::write(folder(&w).join("notes.txt"), b"mine").unwrap();
    fs::write(folder(&w).join("bad.json"), b"nonsense").unwrap();
    let before = contents(&folder(&w));

    // A refused save leaves everything as it was, with no leftovers.
    assert!(save(&mut w, "kept", &[Group::Levels]).is_err());
    assert!(save(&mut w, "BAD", &[Group::Levels]).is_err());
    assert!(save(&mut w, "notes.txt", &[Group::Levels]).is_ok());
    let mut after = contents(&folder(&w));
    let added = after
        .iter()
        .position(|(n, _)| n == "notes.txt.json")
        .unwrap();
    after.remove(added);
    assert_eq!(after, before);

    // A save adds one file and nothing else changes.
    save(&mut w, "new", &[Group::Levels]).unwrap();
    let names: Vec<_> = contents(&folder(&w)).into_iter().map(|(n, _)| n).collect();
    assert_eq!(
        names,
        [
            "bad.json",
            "kept.json",
            "new.json",
            "notes.txt",
            "notes.txt.json"
        ]
    );
    for (name, bytes) in &before {
        let now = fs::read(folder(&w).join(name)).unwrap();
        assert_eq!(&now, bytes, "{name} changed");
    }
    // Nothing nothing nothing: no temporary file is left.
    assert!(names.iter().all(|n| !n.ends_with(".tmp")));
}

#[test]
fn saving_with_nothing_ticked_is_refused() {
    let (mut w, _) = open_one();
    assert!(save(&mut w, "empty", &[]).is_err());
    assert_eq!(contents(&folder(&w)), Vec::new());
}

// ------------------------------------------------------------- applying

fn preset_of(tone: &Tone, groups: &[Group], gray: bool) -> GroupValues {
    GroupValues::from_tone(tone, groups, gray)
}

#[test]
fn apply_is_one_undo_step() {
    let (mut w, _) = open_one();
    let before = w.state().doc().clone();
    w.act(Action::ApplySettings(preset_of(
        &busy_tone(),
        &Group::ALL,
        false,
    )));
    assert_eq!(tone_of(&w), busy_tone());
    assert!(w.state().can_undo());
    w.act(Action::Undo);
    assert_eq!(*w.state().doc(), before);
    assert!(!w.state().can_undo(), "more than one step");
    w.act(Action::Redo);
    assert_eq!(tone_of(&w), busy_tone());
}

#[test]
fn apply_leaves_film_profile_and_turns_untouched() {
    let (mut w, _) = open_one();
    w.rotate();
    w.act(Action::Edit(Box::new(|doc: &mut EditDoc| {
        doc.film.souped = !doc.film.souped;
        doc.input_profile = InputProfileChoice::Auto;
    })));
    let (film, profile, geometry) = {
        let doc = w.state().doc();
        (
            doc.film.clone(),
            doc.input_profile.clone(),
            doc.geometry.clone(),
        )
    };
    w.act(Action::ApplySettings(preset_of(
        &busy_tone(),
        &Group::ALL,
        false,
    )));
    let doc = w.state().doc();
    assert_eq!(doc.film, film);
    assert_eq!(doc.input_profile, profile);
    assert_eq!(doc.geometry, geometry);
    assert_eq!(w.turns(), 1);
}

#[test]
fn colour_settings_on_a_grey_photo_apply_what_fits() {
    let mut w = World::new();
    let grey = w.scan_in(&w.scans(), "grey.tif", 41, 31, Chan::Gray);
    w.open(&grey);
    let before = tone_of(&w);
    let values = preset_of(&busy_tone(), &Group::ALL, false);
    w.act(Action::ApplySettings(values));
    let tone = tone_of(&w);
    let busy = busy_tone();
    // Colour-only groups and the black-and-white mix are skipped.
    assert_eq!(tone.balance, before.balance);
    assert_eq!(tone.saturation, before.saturation);
    assert_eq!(tone.bw, before.bw);
    // Toning, and the master parts of Levels and Curves, apply.
    assert_eq!(tone.toning, busy.toning);
    assert_eq!(tone.levels.master, busy.levels.master);
    assert_eq!(tone.curves.master, busy.curves.master);
    // The red, green and blue parts stay as they were: nothing the
    // panels (Master only on grey) could not have made.
    assert_eq!(tone.levels.red, before.levels.red);
    assert_eq!(tone.curves.red, before.curves.red);
    assert!(tone.validate().is_ok());
    assert!(w.state().can_undo());

    // Give the grey photo's hidden red parts a value, as a file or an older
    // edit could have: a save must not carry them.
    let mut hidden = tone_of(&w);
    hidden.levels.red.gamma = 2.0;
    hidden.curves.red.points = vec![[0.0, 0.2], [1.0, 1.0]];
    set_tone(&mut w, hidden);
    // A grey photo saves what a grey photo has: no colour-only group, no
    // black-and-white mix, and the master parts alone.
    let path = save(&mut w, "grey", &Group::ALL).unwrap();
    assert!(path.exists());
    let preset = list(&mut w)[0].clone().unwrap();
    assert_eq!(
        preset.groups.groups(),
        vec![Group::Levels, Group::Curves, Group::BwToning]
    );
    assert!(preset.groups.bw.is_none() && preset.groups.toning.is_some());
    assert_eq!(preset.groups.levels.unwrap().red, before.levels.red);
    assert_eq!(preset.groups.curves.unwrap().red, before.curves.red);
}

#[test]
fn the_curves_menu_applies_only_curves() {
    let (mut w, _) = open_one();
    let before = tone_of(&w);
    let busy = busy_tone();
    w.act(Action::ApplyCurvePreset(preset_of(
        &busy,
        &Group::ALL,
        false,
    )));
    let tone = tone_of(&w);
    assert_eq!(tone.curves, busy.curves);
    assert_eq!(tone.balance, before.balance);
    assert_eq!(tone.levels, before.levels);
    assert_eq!(tone.saturation, before.saturation);
    assert_eq!(tone.bw, before.bw);
    assert_eq!(tone.toning, before.toning);
    w.act(Action::Undo);
    assert_eq!(tone_of(&w), before);
    assert!(!w.state().can_undo());

    // And what "Save curves…" writes holds only Curves.
    set_tone(&mut w, busy);
    save(&mut w, "just curves", &[Group::Curves]).unwrap();
    let preset = list(&mut w)[0].clone().unwrap();
    assert_eq!(preset.groups.groups(), vec![Group::Curves]);
}

// ------------------------------------------------ the previous photo

fn previous_of(w: &World) -> Option<PathBuf> {
    w.session.view().presets.previous.map(|p| p.scan.clone())
}

fn three_photos() -> (World, PathBuf, PathBuf, PathBuf) {
    let w = World::new();
    let a = w.scan("a.tif", 40, 30);
    let b = w.scan("b.tif", 44, 33);
    let c = w.scan("c.tif", 48, 36);
    (w, a, b, c)
}

#[test]
fn copy_from_previous_photo_uses_the_last_other_photo_edited() {
    let (mut w, a, b, c) = three_photos();
    w.open(&a);
    assert_eq!(previous_of(&w), None);
    let busy = busy_tone();
    set_tone(&mut w, busy.clone());

    // B has no previous but A.
    w.open(&b);
    assert_eq!(previous_of(&w), Some(a.clone()));
    let before = tone_of(&w);
    w.act(Action::CopyFromPrevious(vec![
        Group::Saturation,
        Group::Curves,
    ]));
    let tone = tone_of(&w);
    assert_eq!(tone.saturation, busy.saturation);
    assert_eq!(tone.curves, busy.curves);
    // Only the groups ticked.
    assert_eq!(tone.levels, before.levels);
    assert_eq!(tone.balance, before.balance);
    // One undo step.
    w.act(Action::Undo);
    assert_eq!(tone_of(&w), before);
    assert!(!w.state().can_undo());
    w.act(Action::Redo);

    // B has been edited now, so it is the previous photo for C. C is left
    // alone, so D... the next photo still has B, not C.
    w.open(&c);
    assert_eq!(previous_of(&w), Some(b.clone()));
    w.open(&a);
    assert_eq!(previous_of(&w), Some(b.clone()), "C had no edits to copy");

    // The photo open now is never its own previous: A's edits were
    // remembered when it was left, and then B's; open B and A is next.
    w.open(&b);
    assert_eq!(previous_of(&w), Some(a.clone()));
}

#[test]
fn a_photo_is_never_its_own_previous() {
    let (mut w, a, b, _) = three_photos();
    w.open(&a);
    set_tone(&mut w, busy_tone());
    w.open(&b);
    assert_eq!(previous_of(&w), Some(a.clone()));
    // B has no edits, so A is still the previous when A comes back: and A
    // is open, so there is nothing to copy from.
    w.open(&a);
    assert_eq!(previous_of(&w), None);
    let before = tone_of(&w);
    w.act(Action::CopyFromPrevious(vec![Group::Levels]));
    assert_eq!(w.refusal(), Some(Refusal::NotNow));
    assert_eq!(tone_of(&w), before);
}

#[test]
fn a_reload_is_not_a_previous_photo() {
    let (mut w, a, b, _) = three_photos();
    w.open(&a);
    set_tone(&mut w, busy_tone());
    w.open(&b);
    w.act(Action::ApplySettings(preset_of(
        &busy_tone(),
        &[Group::Levels],
        false,
    )));
    assert_eq!(previous_of(&w), Some(a.clone()));

    // B is reloaded with its edits carried over: still the same scan, so
    // nothing changes, and A stays the previous photo.
    w.act(Action::Reload);
    w.settle("the reload", |w| w.is_open(&b));
    assert_eq!(previous_of(&w), Some(a.clone()));
    // Reloading the photo that was previous does not make it its own.
    w.act(Action::Resolve(Resolution::KeepEdits));
    w.open(&a);
    w.act(Action::Reload);
    w.settle("the reload", |w| w.is_open(&a));
    assert_eq!(previous_of(&w), Some(b.clone()));
}

/// B-2: the design says "the last photo edited in this session": a photo
/// that only has tone saved from an earlier session, and was looked at,
/// is not the previous photo.
#[test]
fn a_photo_only_looked_at_is_not_the_last_photo_edited() {
    let (mut w, a, b, c) = three_photos();
    w.open(&b);
    let mut old = Tone::default();
    old.saturation.saturation = 40.0;
    set_tone(&mut w, old);
    w.save();
    w.restart();
    w.open(&a);
    set_tone(&mut w, busy_tone());
    w.open(&b);
    w.open(&c);
    assert_eq!(
        previous_of(&w),
        Some(a),
        "the last photo edited in this session"
    );
}

/// B-2 (check): the previous photo is the last one whose *tone* was edited
/// while open in this session, whatever happened to its versions.
#[test]
fn a_tone_edit_then_a_new_version_still_makes_the_photo_previous() {
    let (mut w, _, b, c) = three_photos();
    w.open(&b);
    set_tone(&mut w, busy_tone());
    w.act(Action::AddVersion("v2".into()));
    w.open(&c);
    assert_eq!(previous_of(&w), Some(b));
}

#[test]
fn a_tone_edit_then_another_version_still_makes_the_photo_previous() {
    let (mut w, _, b, c) = three_photos();
    w.open(&b);
    w.act(Action::AddVersion("v2".into()));
    w.act(Action::SwitchVersion(0));
    set_tone(&mut w, busy_tone());
    w.act(Action::SwitchVersion(1));
    w.open(&c);
    assert_eq!(previous_of(&w), Some(b));
}

#[test]
fn rotating_a_photo_whose_tone_was_saved_earlier_does_not_make_it_previous() {
    let (mut w, a, b, c) = three_photos();
    w.open(&b);
    let mut old = Tone::default();
    old.saturation.saturation = 40.0;
    set_tone(&mut w, old);
    w.save();
    w.restart();
    w.open(&a);
    set_tone(&mut w, busy_tone());
    w.open(&b);
    w.rotate();
    w.open(&c);
    assert_eq!(previous_of(&w), Some(a), "a rotate is not a tone edit");
}

/// B-2: deleting a version moves the later ones down; the version
/// remembered as edited moves with them.
#[test]
fn deleting_an_earlier_version_keeps_the_edited_version_remembered() {
    let (mut w, a, b, c) = three_photos();
    w.open(&a);
    set_tone(&mut w, busy_tone());
    w.open(&b);
    w.act(Action::AddVersion("v2".into()));
    w.act(Action::AddVersion("v3".into()));
    w.act(Action::SwitchVersion(1));
    let mut mine = Tone::default();
    mine.saturation.saturation = 55.0;
    set_tone(&mut w, mine.clone());
    w.act(Action::DeleteVersion(0));
    w.open(&c);
    let previous = w.session.view().presets.previous.cloned();
    assert_eq!(previous.as_ref().map(|p| p.scan.clone()), Some(b));
    assert_eq!(previous.map(|p| p.tone), Some(mine), "v2's tone");
}

// ------------------------------------------------------------- tokens

#[test]
fn a_presets_reply_for_an_old_token_is_ignored() {
    let (mut w, _) = open_one();
    let groups = GroupValues::from_tone(&busy_tone(), &[Group::Levels], false);
    put(&w, "one.json", groups.clone());
    let first = list(&mut w);
    assert_eq!(first.len(), 1);

    // A second preset arrives; a reply to a listing that is not the one
    // asked for last comes back, and is not taken in.
    put(&w, "two.json", groups);
    let replies = w.session.preset_replies();
    w.session.worker().submit(Job::ListPresets { token: 999 });
    w.settle("the stray reply", |w| w.session.preset_replies() > replies);
    assert_eq!(w.session.view().presets.listed.unwrap().len(), 1);
    assert!(!w.session.view().presets.listing);

    // The one asked for is.
    assert_eq!(list(&mut w).len(), 2);

    // The same for a save: a stray result changes nothing shown.
    let replies = w.session.preset_replies();
    let preset = SettingsPreset {
        name: "stray".into(),
        format: PRESET_FORMAT,
        groups: GroupValues::from_tone(&busy_tone(), &[Group::Curves], false),
        file_stem: String::new(),
    };
    w.session
        .worker()
        .submit(Job::SavePreset { token: 999, preset });
    w.settle("the stray save", |w| w.session.preset_replies() > replies);
    assert!(w.session.view().presets.saved.is_none());
    assert_eq!(w.session.view().presets.listed.unwrap().len(), 2);
}

#[test]
fn the_list_is_asked_for_again_after_a_save() {
    let (mut w, _) = open_one();
    set_tone(&mut w, busy_tone());
    assert!(list(&mut w).is_empty());
    save(&mut w, "fresh", &[Group::Levels]).unwrap();
    w.settle("the new list", |w| {
        !w.session.view().presets.listing
            && w.session
                .view()
                .presets
                .listed
                .is_some_and(|l| l.len() == 1)
    });
}

/// One listing at a time: a menu opened again while a listing is on its
/// way does not start another (a slow folder, the shared pool); it is made
/// again when the first lands.
#[test]
fn a_listing_is_never_asked_for_while_one_is_on_its_way() {
    let (mut w, _) = open_one();
    w.jobs.hold(JobKind::ListPresets);
    for _ in 0..3 {
        w.act(Action::ListPresets);
    }
    w.settle("the listing to start", |w| {
        w.jobs.waiting(JobKind::ListPresets) == 1
    });
    w.pump_for(50);
    assert_eq!(
        w.jobs.count(JobKind::ListPresets),
        1,
        "more than one at a time"
    );
    assert!(w.session.view().presets.listing);
    w.jobs.release(JobKind::ListPresets);
    w.settle("the listing and the one asked for after it", |w| {
        w.session.preset_replies() == 2 && !w.session.view().presets.listing
    });
    assert_eq!(w.jobs.count(JobKind::ListPresets), 2);
}

// ------------------------------------------- the check's fixes (Task 18)

use pe_app::settings_presets::save_preset_hooked;

fn small_preset(name: &str) -> SettingsPreset {
    SettingsPreset {
        name: name.into(),
        format: PRESET_FORMAT,
        groups: GroupValues::from_tone(&busy_tone(), &[Group::Levels], false),
        file_stem: String::new(),
    }
}

/// A file arrives at the name after the check, before the move: it is
/// never replaced, and the temporary file is left empty, not full.
#[test]
fn a_file_that_arrives_before_the_move_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let theirs = dir.path().join("Portra.json");
    let arrive = || fs::write(&theirs, b"theirs").unwrap();
    let got = save_preset_hooked(dir.path(), &small_preset("Portra"), &arrive);
    assert_eq!(
        got,
        Err("A preset called Portra already exists. Choose another name.".to_string())
    );
    assert_eq!(fs::read(&theirs).unwrap(), b"theirs");
    for (name, bytes) in contents(dir.path()) {
        if name.ends_with(".tmp") {
            assert!(bytes.is_empty(), "{name} was left full");
        }
    }
}

#[test]
fn a_photo_let_go_for_memory_is_still_the_previous_photo() {
    let budget = rgb_bytes(720, 500) + 3 * 350 * 250 + 64 * 1024;
    let mut w = World::with_budget(budget);
    let a = w.scan("a.tif", 700, 500);
    let b = w.scan("b.tif", 720, 500);
    w.open(&a);
    set_tone(&mut w, busy_tone());
    w.open(&b);
    assert_eq!(previous_of(&w), Some(a));
    w.act(Action::CopyFromPrevious(vec![Group::Levels]));
    assert_eq!(tone_of(&w).levels, busy_tone().levels);
}

/// A preset or previous photo made on a grey scan carries the master
/// parts alone: on a colour photo the red, green and blue parts stay.
#[test]
fn a_grey_previous_photo_gives_a_colour_photo_its_master_parts_only() {
    let mut w = World::new();
    let grey = w.scan_in(&w.scans(), "grey.tif", 41, 31, Chan::Gray);
    let colour = w.scan("colour.tif", 44, 33);
    w.open(&grey);
    let mut tone = Tone::default();
    tone.levels.master.gamma = 1.4;
    tone.curves.master.points = vec![[0.0, 0.0], [0.5, 0.6], [1.0, 1.0]];
    tone.toning.on = true;
    tone.toning.highlights.strength = 30.0;
    set_tone(&mut w, tone.clone());
    w.open(&colour);
    let mut own = Tone::default();
    own.levels.red.in_black = 0.1;
    own.curves.green.points = vec![[0.0, 0.1], [1.0, 1.0]];
    own.balance.temperature = 20.0;
    own.saturation.saturation = 15.0;
    set_tone(&mut w, own.clone());
    w.act(Action::CopyFromPrevious(Group::ALL.to_vec()));
    let got = tone_of(&w);
    assert_eq!(got.levels.master, tone.levels.master);
    assert_eq!(got.curves.master, tone.curves.master);
    assert_eq!(got.toning, tone.toning);
    assert_eq!(got.levels.red, own.levels.red);
    assert_eq!(got.curves.green, own.curves.green);
    assert_eq!(got.balance, own.balance);
    assert_eq!(got.saturation, own.saturation);

    // The same for a preset saved from the grey photo.
    w.open(&grey);
    save(&mut w, "grey look", &Group::ALL).unwrap();
    let preset = list(&mut w)[0].clone().unwrap();
    w.open(&colour);
    w.act(Action::ApplySettings(preset.groups));
    assert_eq!(tone_of(&w).levels.red, own.levels.red);
    assert_eq!(tone_of(&w).curves.green, own.curves.green);
}

#[test]
fn a_setting_this_version_does_not_know_is_refused_at_any_level() {
    let (mut w, _) = open_one();
    put_json(
        &w,
        "typo.json",
        br#"{"name":"typo","format":1,"groups":{"balance":{"temperature":5,"tempreature":40}}}"#
            .to_vec(),
    );
    let listed = list(&mut w);
    match &listed[0] {
        Err((name, why)) => {
            assert_eq!(name, "typo");
            assert!(why.contains("tempreature"), "{why}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_preset_with_a_name_that_cannot_be_one_is_refused() {
    let (mut w, _) = open_one();
    let mut value = serde_json::to_value(small_preset("fine")).unwrap();
    value["name"] = serde_json::json!("two\nlines");
    put_json(&w, "oddname.json", serde_json::to_vec(&value).unwrap());
    let listed = list(&mut w);
    assert!(listed[0].is_err(), "{:?}", listed[0]);
}

#[test]
fn a_preset_for_colour_only_groups_does_nothing_on_a_grey_photo() {
    let colour_only =
        GroupValues::from_tone(&busy_tone(), &[Group::Balance, Group::Saturation], false);
    assert!(colour_only.applies_on(false));
    assert!(!colour_only.applies_on(true));
    let all = GroupValues::from_tone(&busy_tone(), &Group::ALL, false);
    assert!(all.applies_on(true));
}

#[test]
fn a_failed_copy_says_the_name_is_taken() {
    // The message for a copy that failed part-way (a disk that cannot
    // move): the empty file it made holds the name.
    let msg = pe_app::settings_presets::name_held_by_empty_file("Portra", "disk full");
    assert!(
        msg.contains("Portra") && msg.contains("empty file"),
        "{msg}"
    );
}

// ---------------------------------------- the code check's fixes

#[test]
fn a_copy_made_by_hand_is_labelled_by_its_file_and_clashes_by_its_inner_name() {
    let (mut w, _) = open_one();
    set_tone(&mut w, busy_tone());
    save(&mut w, "Portra", &[Group::Levels]).unwrap();
    fs::copy(
        folder(&w).join("Portra.json"),
        folder(&w).join("Portra copy.json"),
    )
    .unwrap();
    let labels: Vec<_> = list(&mut w)
        .iter()
        .map(|l| l.clone().unwrap().label())
        .collect();
    assert_eq!(labels, ["Portra (Portra copy)", "Portra"]);
    // Both names are taken: the file's, and the one inside the copy.
    assert!(save(&mut w, "portra copy", &[Group::Levels]).is_err());
    assert!(save(&mut w, "PORTRA", &[Group::Levels]).is_err());
    // A preset whose file has another name than the one inside it.
    let mut value = serde_json::to_value(small_preset("Inner")).unwrap();
    value["name"] = serde_json::json!("Inner");
    put_json(&w, "outer.json", serde_json::to_vec(&value).unwrap());
    assert_eq!(
        save(&mut w, "inner", &[Group::Levels]),
        Err("A preset called inner already exists. Choose another name.".into())
    );
}

#[test]
fn names_that_differ_only_in_how_they_are_composed_clash() {
    let (mut w, _) = open_one();
    set_tone(&mut w, busy_tone());
    // A Mac writes the accent as a second character.
    let mut value = serde_json::to_value(small_preset("x")).unwrap();
    value["name"] = serde_json::json!("Cafe\u{301}");
    put_json(&w, "mac.json", serde_json::to_vec(&value).unwrap());
    assert!(save(&mut w, "Caf\u{e9}", &[Group::Levels]).is_err());
    assert!(save(&mut w, "CAF\u{c9}", &[Group::Levels]).is_err());
    assert!(save(&mut w, "Cafe", &[Group::Levels]).is_ok());
}

#[test]
fn a_file_with_a_byte_order_mark_is_read() {
    let (mut w, _) = open_one();
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend(serde_json::to_vec(&small_preset("bom")).unwrap());
    put_json(&w, "bom.json", bytes);
    assert!(list(&mut w)[0].is_ok());
}

#[test]
fn a_name_must_fit_a_file_name_in_bytes() {
    let (mut w, _) = open_one();
    set_tone(&mut w, busy_tone());
    // 84 CJK characters are 252 bytes, with ".json" over 255.
    assert!(save(&mut w, &"\u{5199}".repeat(84), &[Group::Levels]).is_err());
    assert!(save(&mut w, &"\u{1F39E}".repeat(70), &[Group::Levels]).is_err());
    assert!(save(&mut w, &"\u{5199}".repeat(80), &[Group::Levels]).is_ok());
}

/// On a disk that can't move a file without replacing it, the bytes are
/// copied into a new file instead; nothing there is replaced.
#[test]
fn the_copy_or_refuse_way_saves_and_never_replaces() {
    use pe_app::settings_presets::save_preset_cant_move;
    let dir = tempfile::tempdir().unwrap();
    let path = save_preset_cant_move(dir.path(), &small_preset("Copied"), false).unwrap();
    assert_eq!(path, dir.path().join("Copied.json"));
    let listed = pe_app::settings_presets::list_presets(dir.path());
    assert_eq!(listed.len(), 1);
    assert!(listed[0].is_ok());
    for (name, bytes) in contents(dir.path()) {
        if name.ends_with(".tmp") {
            assert!(bytes.is_empty(), "{name} was left full");
        }
    }
    let got = save_preset_cant_move(dir.path(), &small_preset("copied"), false);
    assert_eq!(
        got,
        Err("A preset called copied already exists. Choose another name.".into())
    );
}

/// A copy that fails part-way leaves an empty file that holds the name,
/// and says so. (A folder as the source fails at the first read on Unix.)
#[cfg(unix)]
#[test]
fn a_failed_copy_leaves_an_empty_file_and_says_the_name_is_taken() {
    use pe_app::settings_presets::save_preset_cant_move;
    let dir = tempfile::tempdir().unwrap();
    let got = save_preset_cant_move(dir.path(), &small_preset("Held"), true);
    let why = got.unwrap_err();
    assert!(why.contains("Held") && why.contains("empty file"), "{why}");
    assert_eq!(fs::read(dir.path().join("Held.json")).unwrap(), b"");
    let again = save_preset_cant_move(dir.path(), &small_preset("Held"), false);
    assert!(again.unwrap_err().contains("already exists"));
}

#[test]
fn a_copy_that_could_not_be_emptied_says_the_name_is_taken_by_an_unfinished_file() {
    let msg = pe_app::settings_presets::name_held_by_unfinished_file("Portra", "disk full");
    assert!(
        msg.contains("Portra") && msg.contains("unfinished file") && msg.contains("disk full"),
        "{msg}"
    );
}
