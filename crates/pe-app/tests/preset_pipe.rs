//! B-1: reading a pipe named like a preset must never wait for a writer.

#[cfg(unix)]
#[test]
fn reading_a_pipe_named_like_a_preset_never_waits() {
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("p.json");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let at = path.clone();
    std::thread::spawn(move || {
        let read = pe_app::settings_presets::read_preset_file(&at);
        let _ = tx.send(read.is_err());
    });
    let answered = rx.recv_timeout(Duration::from_secs(2));
    // Let the thread go, whatever happened.
    // (Read and write, so this open does not itself wait for a reader.)
    let _ = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path);
    assert!(answered.is_ok(), "the read of a pipe waited");
    assert!(answered.unwrap(), "a pipe is refused");
}
