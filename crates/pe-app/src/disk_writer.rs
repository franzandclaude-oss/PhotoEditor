//! The real writer behind the save queue: one whole save, start to finish,
//! on the queue's own thread.
//!
//! 1. **Baseline.** If the request does not yet know the scan's whole-file
//!    hash, the scan is hashed here, and only if it is still the file that
//!    was loaded. The hash goes into the sidecar.
//! 2. **Preview.** The small picture stored in the sidecar is made here,
//!    not beforehand. If it cannot be made the edits are saved without it:
//!    a preview never delays or stops a save.
//! 3. **Write.** Beside the scan; or, if the scan's folder cannot be
//!    written to, the *same* request goes to the app's own folder. After a
//!    save beside the scan, an older file in the app's folder is renamed
//!    (never deleted).

use crate::save_queue::{Baseline, PreviewSource, SaveFailure, SaveRequest, Saved, SidecarWriter};
use pe_color::IccProfile;
use pe_engine::{Develop, EditDoc, EngineError, hash_source, render_preview};
use pe_io::{JpegWriteOpts, write_jpeg};
use pe_sidecar::{Sidecar, SidecarError, fallback_path, set_aside, sidecar_path};
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The longer side of the stored preview.
const PREVIEW_EDGE: u32 = 256;
const PREVIEW_QUALITY: u8 = 80;

/// The steps of a save, for test hooks.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskStep {
    Baseline,
    Preview,
    Write,
}

type StepHook = dyn Fn(DiskStep, &SaveRequest) -> Result<(), String> + Send + Sync;
type FolderHook = dyn Fn(&Path) -> bool + Send + Sync;

/// Places where a test can step into a save. Not for use by the app.
#[doc(hidden)]
#[derive(Clone, Default)]
pub struct DiskHooks {
    /// Called as each step begins. May block. `Err` makes the step fail
    /// with that text (for `Preview`: the preview is left out).
    pub at: Option<Arc<StepHook>>,
    /// True: creating a file in this folder is refused, as it is in a
    /// folder that cannot be written to.
    pub folder_denied: Option<Arc<FolderHook>>,
}

impl fmt::Debug for DiskHooks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiskHooks").finish_non_exhaustive()
    }
}

/// See the module's description.
#[derive(Debug, Default)]
pub struct DiskWriter {
    hooks: DiskHooks,
}

impl DiskWriter {
    pub fn new() -> Self {
        Self::default()
    }

    #[doc(hidden)]
    pub fn with_hooks(hooks: DiskHooks) -> Self {
        DiskWriter { hooks }
    }

    fn step(&self, step: DiskStep, req: &SaveRequest) -> Result<(), String> {
        match &self.hooks.at {
            Some(at) => at(step, req),
            None => Ok(()),
        }
    }
}

fn other(err: impl fmt::Display) -> SaveFailure {
    SaveFailure::Other(err.to_string())
}

/// The scan's whole-file hash: the one the request knows, or worked out
/// now from the file, provided it is still the file that was loaded.
fn baseline(req: &SaveRequest) -> Result<String, SaveFailure> {
    match req.baseline {
        Baseline::Known => req
            .sidecar
            .scan_full_hash
            .clone()
            .ok_or_else(|| other("These edits have no record of which scan they belong to.")),
        Baseline::Compute { expected } => {
            match hash_source(&req.scan, expected, &AtomicBool::new(false)) {
                Ok(Some(hash)) => Ok(hash),
                Ok(None) => Err(other(EngineError::Cancelled)),
                Err(EngineError::SourceChanged) => Err(SaveFailure::SourceChanged),
                Err(err) => Err(other(err)),
            }
        }
    }
}

/// The small JPEG stored in the sidecar. `None` if it cannot be made.
fn preview_jpeg(source: &PreviewSource, doc: &EditDoc) -> Option<Vec<u8>> {
    // A raw negative's preview is of its scanner values through the
    // conversion; the input profile is not looked at for it.
    let develop = Develop::build(doc, source.level.channels);
    let (width, height, rgb) = render_preview(
        &source.level,
        source.at,
        &source.input,
        doc,
        &develop,
        PREVIEW_EDGE,
    )
    .ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    let opts = JpegWriteOpts {
        width,
        height,
        quality: PREVIEW_QUALITY,
        icc: IccProfile::srgb().bytes().to_vec(),
        ppi: None,
        meta: None,
    };
    let mut jpeg = Vec::new();
    write_jpeg(&mut jpeg, opts, &rgb).ok()?;
    Some(jpeg)
}

/// Whether a file can be created in `folder` right now: by creating one.
/// Asked only after a save there has been refused, to tell "this folder
/// cannot be written to" from "that one file may not be replaced".
fn folder_refuses_new_files(folder: &Path) -> bool {
    static PROBES: AtomicU64 = AtomicU64::new(0);
    let name = format!(
        ".photoeditor-{}-{}.probe",
        std::process::id(),
        PROBES.fetch_add(1, Ordering::Relaxed)
    );
    let probe = folder.join(name);
    // Made hidden, like the edits files beside it, for the moment it is there.
    match pe_sidecar::create_new_hidden(&probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            false
        }
        Err(err) => refused(&err),
    }
}

fn refused(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem
    )
}

impl SidecarWriter for DiskWriter {
    fn write(&mut self, req: &SaveRequest) -> Result<Saved, SaveFailure> {
        let mut sidecar: Sidecar = req.sidecar.clone();

        self.step(DiskStep::Baseline, req).map_err(other)?;
        let full_hash = baseline(req)?;
        sidecar.scan_full_hash = Some(full_hash.clone());

        // Whatever goes wrong here, the edits are still saved.
        let preview = self
            .step(DiskStep::Preview, req)
            .ok()
            .and(req.preview.as_ref())
            .and_then(|source| preview_jpeg(source, sidecar.current_doc()));

        self.step(DiskStep::Write, req).map_err(other)?;
        let beside = sidecar_path(&req.scan);
        let in_fallback = fallback_path(&req.fallback_dir, &req.scan, &sidecar.fingerprint);
        let folder = match req.scan.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let denied = self
            .hooks
            .folder_denied
            .as_ref()
            .is_some_and(|denied| denied(folder));

        let beside_result = match denied {
            true => Err(SidecarError::Os(ErrorKind::PermissionDenied.into())),
            false => pe_sidecar::save(&beside, &sidecar, preview.as_deref()),
        };
        let (path, in_fallback) = match beside_result {
            Ok(()) => {
                // Edits kept in the app's folder while this one could not
                // be written are now out of date. Renamed, never deleted;
                // if even that fails, `choose_edits` still prefers this
                // save, which has the higher count.
                let _ = set_aside(&in_fallback);
                (beside, false)
            }
            Err(SidecarError::Os(err))
                if denied || (refused(&err) && folder_refuses_new_files(folder)) =>
            {
                // The same request, in the app's own folder: one logical
                // save, one answer.
                fs::create_dir_all(&req.fallback_dir).map_err(other)?;
                pe_sidecar::save(&in_fallback, &sidecar, preview.as_deref()).map_err(other)?;
                (in_fallback, true)
            }
            // Anything else, including a file here that may not be replaced
            // (from a newer version, or unreadable), is a failure: such a
            // file is never bypassed.
            Err(err) => return Err(other(err)),
        };
        Ok(Saved {
            path,
            in_fallback,
            full_hash,
            written: Arc::new(sidecar),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_engine::{
        Linearizer, Progress, Scan, ScanMemory, SourceFile, load_scan, scan_bytes_needed,
    };
    use pe_sidecar::{Loaded, load, load_preview};
    use pe_testkit::{Chan, Depth, Endian, PageSpec, write_tiff};
    use std::path::PathBuf;

    struct Fixture {
        dir: tempfile::TempDir,
        scan_path: PathBuf,
        scan: Scan,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let scans = dir.path().join("scans");
        fs::create_dir(&scans).unwrap();
        let scan_path = scans.join("frame.tif");
        let page = PageSpec::new(700, 500, Depth::U8, Chan::Rgb);
        fs::write(&scan_path, write_tiff(&[page], Endian::Little)).unwrap();

        let mut src = SourceFile::open(&scan_path).unwrap();
        let opened = src.stamp().unwrap();
        let header = src.header().unwrap();
        let grant = ScanMemory::new(1 << 30)
            .reserve(scan_bytes_needed(&header).unwrap())
            .unwrap();
        let cancel = AtomicBool::new(false);
        let progress = Progress {
            report: &|_| {},
            cancel: &cancel,
        };
        let scan = load_scan(
            &mut src,
            opened,
            &Linearizer::identity(),
            0,
            grant,
            &progress,
        )
        .unwrap();
        Fixture {
            dir,
            scan_path,
            scan,
        }
    }

    impl Fixture {
        fn request(&self) -> SaveRequest {
            let mut doc = EditDoc::default();
            doc.geometry = doc.geometry.rotate_cw();
            let mut sidecar = Sidecar::new(self.scan.fingerprint.clone(), doc);
            sidecar.scan_modified_ms = self.scan.source.modified_ms;
            sidecar.save_count = 1;
            SaveRequest {
                scan: self.scan_path.clone(),
                photo: 1,
                revision: 1,
                sidecar,
                baseline: Baseline::Compute {
                    expected: self.scan.source,
                },
                preview: Some(PreviewSource {
                    level: self.scan.smallest_level(),
                    at: self.scan.smallest_level_at(),
                    input: IccProfile::srgb(),
                }),
                fallback_dir: self.dir.path().join("app-data"),
            }
        }

        fn beside(&self) -> PathBuf {
            sidecar_path(&self.scan_path)
        }

        fn in_fallback(&self) -> PathBuf {
            fallback_path(
                &self.dir.path().join("app-data"),
                &self.scan_path,
                &self.scan.fingerprint,
            )
        }
    }

    fn loaded(path: &Path) -> Sidecar {
        match load(path).unwrap() {
            Loaded::Ok(sidecar) => sidecar,
            Loaded::RecoveredFromBackup(_) => panic!("only the backup could be read"),
        }
    }

    #[test]
    fn saves_beside_the_scan_with_a_baseline_and_a_preview() {
        let f = fixture();
        let request = f.request();
        let expected_hash = hash_source(&f.scan_path, f.scan.source, &AtomicBool::new(false))
            .unwrap()
            .unwrap();

        let saved = DiskWriter::new().write(&request).unwrap();

        assert_eq!(saved.path, f.beside());
        assert!(!saved.in_fallback);
        assert_eq!(saved.full_hash, expected_hash);
        // What comes back is exactly what is on disk.
        let on_disk = loaded(&f.beside());
        assert_eq!(on_disk, *saved.written);
        assert_eq!(on_disk.scan_full_hash, Some(expected_hash));
        assert_eq!(on_disk.versions, request.sidecar.versions);
        // The preview is the turned picture, 256 px on its longer side.
        let jpeg = load_preview(&f.beside()).unwrap();
        assert_eq!(&jpeg[..2], [0xff, 0xd8]);
        assert!(!f.in_fallback().exists());
    }

    #[test]
    fn a_preview_that_cannot_be_made_does_not_stop_the_save() {
        let f = fixture();
        let mut unusable = f.request();
        // A grey profile for colour pixels.
        unusable.preview.as_mut().unwrap().input = IccProfile::gray_gamma22();
        let mut none = f.request();
        none.preview = None;
        let refused = DiskWriter::with_hooks(DiskHooks {
            at: Some(Arc::new(|step, _| match step {
                DiskStep::Preview => Err("no preview today".into()),
                _ => Ok(()),
            })),
            ..DiskHooks::default()
        });

        for (mut writer, request) in [
            (DiskWriter::new(), unusable),
            (DiskWriter::new(), none),
            (refused, f.request()),
        ] {
            let _ = fs::remove_file(f.beside());
            writer.write(&request).unwrap();
            assert_eq!(loaded(&f.beside()).versions, request.sidecar.versions);
            assert_eq!(load_preview(&f.beside()), None);
        }
    }

    #[test]
    fn a_scan_that_has_changed_is_not_saved_for() {
        let f = fixture();
        let mut request = f.request();
        let mut bytes = fs::read(&f.scan_path).unwrap();
        bytes.extend_from_slice(b"more");
        fs::write(&f.scan_path, bytes).unwrap();

        let result = DiskWriter::new().write(&request);
        assert_eq!(result.unwrap_err(), SaveFailure::SourceChanged);
        assert!(!f.beside().exists());
        assert!(!f.in_fallback().exists());

        // A request that claims to know the hash but carries none.
        request.baseline = Baseline::Known;
        assert!(matches!(
            DiskWriter::new().write(&request),
            Err(SaveFailure::Other(_))
        ));
        assert!(!f.beside().exists());
    }

    #[test]
    fn a_failed_step_writes_nothing() {
        let f = fixture();
        for failing in [DiskStep::Baseline, DiskStep::Write] {
            let mut writer = DiskWriter::with_hooks(DiskHooks {
                at: Some(Arc::new(move |step, _| match step == failing {
                    true => Err("made to fail".into()),
                    false => Ok(()),
                })),
                ..DiskHooks::default()
            });
            assert_eq!(
                writer.write(&f.request()).unwrap_err(),
                SaveFailure::Other("made to fail".into())
            );
            assert!(!f.beside().exists());
        }
    }

    #[test]
    fn an_unwritable_folder_is_one_save_in_the_apps_folder() {
        let f = fixture();
        let scans = f.scan_path.parent().unwrap().to_path_buf();
        let denied = Arc::new(AtomicBool::new(true));
        let mut writer = DiskWriter::with_hooks(DiskHooks {
            folder_denied: Some({
                let denied = Arc::clone(&denied);
                Arc::new(move |folder| folder == scans && denied.load(Ordering::SeqCst))
            }),
            ..DiskHooks::default()
        });

        let saved = writer.write(&f.request()).unwrap();

        assert!(saved.in_fallback);
        assert_eq!(saved.path, f.in_fallback());
        assert!(!f.beside().exists());
        assert_eq!(loaded(&f.in_fallback()), *saved.written);

        // The folder can be written to again: back beside the scan, and
        // the copy in the app's folder is renamed, not deleted.
        denied.store(false, Ordering::SeqCst);
        let mut later = f.request();
        later.sidecar.lineage = saved.written.lineage.clone();
        later.sidecar.save_count = 2;
        let saved = writer.write(&later).unwrap();

        assert!(!saved.in_fallback);
        assert_eq!(loaded(&f.beside()).save_count, 2);
        assert!(!f.in_fallback().exists());
        let mut replaced = f.in_fallback().into_os_string();
        replaced.push(".replaced");
        assert_eq!(loaded(Path::new(&replaced)).save_count, 1);
    }

    #[test]
    fn a_file_that_may_not_be_replaced_is_not_bypassed() {
        let f = fixture();
        // Not a sidecar at all in the place of the backup, and something
        // that cannot be read as the main file: a folder of that name.
        fs::create_dir(f.beside()).unwrap();

        let result = DiskWriter::new().write(&f.request());

        assert!(matches!(result, Err(SaveFailure::Other(_))), "{result:?}");
        assert!(f.beside().is_dir());
        assert!(!f.in_fallback().exists(), "the edits went somewhere else");
    }
}
