//! Independent review regression. Unix FIFO opening is bounded by a child
//! process so a broken reader cannot hang the suite or its cleanup.
#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CHILD_FOLDER: &str = "PE_REVIEW_EXPORT_PRESET_FOLDER";

#[test]
fn export_preset_listing_refuses_a_pipe_without_waiting_for_a_writer() {
    let dir = tempfile::tempdir().unwrap();
    let pipe = dir.path().join("Not-a-preset.json");
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "export_preset_pipe_child",
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD_FOLDER, dir.path())
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "preset reader child failed: {status}");
            break;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!(
                "export preset listing waited for a FIFO writer for 3 seconds; its worker holds export_preset_io throughout the read"
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "child helper; run through the bounded parent"]
fn export_preset_pipe_child() {
    let Some(folder) = std::env::var_os(CHILD_FOLDER) else {
        return;
    };
    let presets = pe_app::export::presets::load_presets(std::path::Path::new(&folder));
    assert_eq!(presets.len(), 3, "a pipe is not a usable user preset");
    assert!(presets.iter().all(|preset| preset.builtin));
}
