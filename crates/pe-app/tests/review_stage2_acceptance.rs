//! Additional independent Stage 2 acceptance regressions, temporary files only.
#![allow(clippy::unwrap_used)]
#[cfg(unix)]
#[test]
fn failed_preset_install_never_empties_a_file_substituted_at_its_temp_path() {
    use pe_app::settings_presets::{
        GroupValues, PRESET_FORMAT, SettingsPreset, save_preset_hooked,
    };
    use pe_engine::Levels;
    use std::fs;
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let presets = root.path().join("Presets");
    fs::create_dir(&presets).unwrap();
    let scan = root.path().join("original.tif");
    let bytes = pe_testkit::write_tiff(
        &[pe_testkit::PageSpec::new(
            8,
            8,
            pe_testkit::Depth::U8,
            pe_testkit::Chan::Rgb,
        )],
        pe_testkit::Endian::Little,
    );
    fs::write(&scan, &bytes).unwrap();
    let preset = SettingsPreset {
        name: "mine".into(),
        format: PRESET_FORMAT,
        groups: GroupValues {
            levels: Some(Levels::default()),
            ..Default::default()
        },
        file_stem: String::new(),
    };
    let result = save_preset_hooked(&presets, &preset, &|| {
        // Another actor takes the destination, forcing the save's failure
        // cleanup, and substitutes its temporary pathname with a link.
        // Keep the real temporary instead of deleting it.
        let temp = fs::read_dir(&presets)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|e| e == "tmp"))
            .unwrap();
        fs::rename(&temp, presets.join("held-save.tmp")).unwrap();
        symlink(&scan, &temp).unwrap();
        fs::write(presets.join("mine.json"), b"another actor's preset").unwrap();
    });
    assert!(result.is_err(), "the name was taken concurrently");
    assert_eq!(
        fs::read(presets.join("mine.json")).unwrap(),
        b"another actor's preset"
    );
    let after = fs::read(&scan).unwrap();
    eprintln!(
        "original bytes before: {}, after failed preset save: {}",
        bytes.len(),
        after.len()
    );
    assert_eq!(
        after, bytes,
        "preset failure cleanup followed a substituted temporary pathname and truncated the scan"
    );
}

#[test]
fn curves_black_eyedropper_clips_its_sample_with_a_steep_master() {
    use pe_app::panels::levels::Eyedropper;
    use pe_app::tools::curves_eyedropper;
    use pe_engine::{Tone, ToneStage};
    let mut tone = Tone::default();
    // All points are on the editor's whole 0..255 grid. These are valid
    // endpoint and inner-point settings; the eyedropper gap is not binding.
    tone.curves.master.points = vec![[0.0, 0.0], [1.0 / 255.0, 1.0], [1.0, 1.0]];
    for own in [
        &mut tone.curves.red,
        &mut tone.curves.green,
        &mut tone.curves.blue,
    ] {
        own.points = vec![[0.0, 0.0], [140.0 / 255.0, 1.0]];
    }
    tone.validate().unwrap();
    // A constant patch has the same sample as its 5x5 average.
    let px = [0.2568_f32; 3];
    let trace = ToneStage::new(&tone, 3).unwrap().trace(&px);
    curves_eyedropper(&mut tone.curves, false, Eyedropper::Black, &trace);
    tone.validate().unwrap();
    let stage = ToneStage::new(&tone, 3).unwrap();
    let mut linear = [0.0; 3];
    stage.apply(&px, &mut linear);
    let perceptual = pe_engine::encode::encode_f64(f64::from(linear[0]));
    eprintln!(
        "curves sample={}, input black={}, linear output={}, perceptual output={}, 16-bit perceptual steps={}",
        trace.curves_in[0],
        tone.curves.red.points[0][0],
        linear[0],
        perceptual,
        perceptual * 65535.0
    );
    assert!(
        perceptual <= 1.0 / 65535.0,
        "the black sample misses black by more than one 16-bit step: {perceptual}"
    );
}
