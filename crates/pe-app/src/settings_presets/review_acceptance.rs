//! Review-only checks. A thread-local hook pauses the real listing after
//! its name-based inventory and before its first read; no I/O is mocked.
#![allow(clippy::unwrap_used)]
#[cfg(unix)]
use super::*;
use std::cell::RefCell;
thread_local! {
    static AFTER_INVENTORY: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
}
pub(super) fn after_inventory() {
    AFTER_INVENTORY.with(|slot| {
        if let Some(hook) = slot.borrow_mut().take() {
            hook();
        }
    });
}

#[cfg(unix)]
#[test]
fn listing_does_not_wait_if_an_inventoried_file_becomes_a_pipe() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let owned = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "settings_presets::review_acceptance::fifo_listing_child",
            "--nocapture",
        ])
        .env("PE_REVIEW_PRESET_PIPE_DIR", owned.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            let output = child.wait_with_output().unwrap();
            assert!(
                status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            let output = child.wait_with_output().unwrap();
            panic!(
                "Preset listing blocked after a regular file became a FIFO; child killed. {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
#[test]
#[ignore = "child helper; bounded by its parent, does nothing alone"]
fn fifo_listing_child() {
    let Some(dir) = std::env::var_os("PE_REVIEW_PRESET_PIPE_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let path = dir.join("valid.json");
    let preset = SettingsPreset {
        name: "valid".into(),
        format: PRESET_FORMAT,
        groups: GroupValues {
            levels: Some(Levels::default()),
            ..Default::default()
        },
        file_stem: String::new(),
    };
    fs::write(&path, serde_json::to_vec(&preset).unwrap()).unwrap();
    assert!(
        read_preset_file(&path).is_ok(),
        "control: initially a valid ordinary preset"
    );
    AFTER_INVENTORY.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(move || {
            fs::rename(&path, dir.join("original-preset.kept")).unwrap();
            assert!(
                std::process::Command::new("mkfifo")
                    .arg(&path)
                    .status()
                    .unwrap()
                    .success()
            );
            eprintln!("inventory completed on regular file; FIFO substituted before actual read");
        }));
    });
    let listed = list_presets(Path::new(
        &std::env::var_os("PE_REVIEW_PRESET_PIPE_DIR").unwrap(),
    ));
    assert!(
        listed.iter().all(Result::is_err),
        "must reject the substituted special file"
    );
}
