#![allow(clippy::unwrap_used)]
// Every test here uses a FIFO, which only Unix has; on Windows the file is empty.
#![cfg(unix)]
mod common;

use common::{MIB, load, write_file};
use pe_color::IccProfile;
use pe_engine::{DestinationNow, Linearizer, ScanMemory, destination_now};
use pe_testkit::{Chan, Depth, Endian, PageSpec, write_tiff};

// Child isolation ensures a blocked FIFO open cannot hang the review suite.
#[cfg(unix)]
#[test]
fn destination_checks_refuse_a_fifo_without_waiting_for_a_writer() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    let owned = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "fifo_destination_child",
            "--nocapture",
        ])
        .env("PE_REVIEW_FIFO_DIR", owned.path())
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
                "destination_now blocked on a FIFO instead of refusing it; child killed. {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
#[test]
#[ignore = "child helper; run only through the bounded parent test"]
fn fifo_destination_child() {
    let dir = std::path::PathBuf::from(std::env::var_os("PE_REVIEW_FIFO_DIR").unwrap());
    let mut page = PageSpec::new(8, 8, Depth::U8, Chan::Rgb);
    page.icc = Some(IccProfile::srgb().bytes().to_vec());
    let path = write_file(&dir, "scan.tif", &write_tiff(&[page], Endian::Little));
    let scan = load(&path, &ScanMemory::new(64 * MIB), &Linearizer::identity()).unwrap();
    let dest = dir.join("export.tif");
    let made = std::process::Command::new("mkfifo")
        .arg(&dest)
        .status()
        .unwrap();
    assert!(made.success());
    eprintln!("entering destination_now for FIFO");
    let got = destination_now(&dest, &scan);
    assert!(matches!(got, DestinationNow::Unusable(_)), "{got:?}");
}
