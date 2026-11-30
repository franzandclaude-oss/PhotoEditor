//! The `--debug` readout (plan, Task 17 step 4): how smoothly the window is
//! drawing, how long the last photo took from being asked for to being
//! sharp on screen, how much tile work the worker did or skipped, and how
//! many edits reached the screen in the last second, and whether the fast
//! display path is on (Task 9).

use crate::view::pacing::EditsDrawn;
use pe_engine::{EditDoc, ScanType, ScreenPath};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What the app was started with.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// A scan to open (as "Open with" passes it).
    pub path: Option<PathBuf>,
    /// Show the readout.
    pub debug: bool,
}

/// Reads the arguments after the program's name: `--debug` anywhere, and
/// the first other argument as the scan.
pub fn parse_args(args: impl IntoIterator<Item = OsString>) -> Args {
    let mut parsed = Args::default();
    for arg in args {
        if arg == "--debug" {
            parsed.debug = true;
        } else if parsed.path.is_none() {
            // Made absolute at once, so the strip lists the scan's folder
            // however it was named: a bare "x.tif" has the empty path as
            // its folder. A path that can't be made absolute is kept.
            let path = std::path::PathBuf::from(arg);
            parsed.path = Some(std::path::absolute(&path).unwrap_or(path));
        }
    }
    parsed
}

/// Times a photo from being asked for to the first frame on which every
/// visible tile of it is drawn at the right level.
#[derive(Debug, Default)]
pub struct SharpTimer {
    pending: Option<Pending>,
    last: Option<(PathBuf, Duration)>,
}

#[derive(Debug)]
struct Pending {
    path: PathBuf,
    since: Instant,
    /// The photo on screen when it was asked for, which is not the one
    /// being waited for even if it is the same file.
    shown_then: Option<u64>,
}

impl SharpTimer {
    /// `path` was asked for at `now`, while the photo of `shown` (its
    /// generation) was on screen. A newer request replaces an older one.
    pub fn opened(&mut self, path: PathBuf, now: Instant, shown: Option<u64>) {
        self.pending = Some(Pending {
            path,
            since: now,
            shown_then: shown,
        });
    }

    /// One frame has been drawn: the photo on screen (its file and
    /// generation), whether all its visible tiles are in, and whether it is
    /// drawn with its conversion ([`shows_conversion`]): a raw negative's
    /// time ends at the first sharp frame with the conversion set, never at
    /// a negative or at "Working out…".
    pub fn frame(
        &mut self,
        now: Instant,
        shown: Option<(&Path, u64)>,
        sharp: bool,
        converted: bool,
    ) {
        let Some(pending) = &self.pending else {
            return;
        };
        let Some((path, generation)) = shown else {
            return;
        };
        if sharp && converted && path == pending.path && pending.shown_then != Some(generation) {
            let took = now.saturating_duration_since(pending.since);
            self.last = Some((pending.path.clone(), took));
            self.pending = None;
        }
    }

    /// The last photo timed, and how long it took.
    pub fn last(&self) -> Option<(&Path, Duration)> {
        self.last
            .as_ref()
            .map(|(path, took)| (path.as_path(), *took))
    }

    /// A photo is being waited for.
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }
}

/// Whether the photo of `doc` is drawn as it is meant to be seen: every
/// scan but a raw negative always is; a raw negative once its conversion is
/// set and Auto (`working`) has finished. A conversion switched off
/// (`on: false`) is still set, so it counts as converted.
pub fn shows_conversion(doc: &EditDoc, working: bool) -> bool {
    doc.film.scan_type != ScanType::RawNegative || (doc.conversion.is_some() && !working)
}

/// What the readout keeps from frame to frame.
#[derive(Debug, Default)]
pub struct Readout {
    pub timer: SharpTimer,
    pub rate: FrameRate,
}

/// Frames drawn in the last second, and the longest gap between two of
/// them in that time.
#[derive(Debug, Default)]
pub struct FrameRate {
    frames: VecDeque<Instant>,
}

const WINDOW: Duration = Duration::from_secs(1);

impl FrameRate {
    pub fn tick(&mut self, now: Instant) {
        self.frames.push_back(now);
        // Kept: the last second, and the frame just before it, so the gap
        // into the second is known.
        while self.frames.len() > 2 && self.frames[1] + WINDOW < now {
            self.frames.pop_front();
        }
    }

    fn recent(&self, now: Instant) -> impl Iterator<Item = &Instant> {
        self.frames.iter().filter(move |t| **t + WINDOW >= now)
    }

    /// Frames in the second up to `now`.
    pub fn per_second(&self, now: Instant) -> usize {
        self.recent(now).count()
    }

    /// The longest time between two frames, among the gaps that ended in the
    /// second up to `now`, however long before it they began (R6-M2).
    pub fn longest_gap(&self, now: Instant) -> Duration {
        let frames: Vec<&Instant> = self.frames.iter().collect();
        frames
            .windows(2)
            .filter(|pair| *pair[1] + WINDOW >= now)
            .map(|pair| pair[1].saturating_duration_since(*pair[0]))
            .max()
            .unwrap_or(Duration::ZERO)
    }
}

/// The readout's two lines on edits: those drawn whole (every visible
/// tile), with how many of them at the coarser level; and, apart, those
/// drawn with a part that couldn't be drawn, which never count as drawn
/// (S2-M2-R1).
pub fn edits_lines(edits: EditsDrawn) -> [String; 2] {
    [
        format!(
            "edits drawn: {} in the last second ({} coarser)",
            edits.drawn, edits.coarse
        ),
        format!(
            "edits drawn with a part missing: {} in the last second",
            edits.failed
        ),
    ]
}

/// The readout's line on the fast display path (Task 9): on, or off and
/// why, for the last tile drawn.
pub fn screen_line(path: Option<&ScreenPath>) -> String {
    match path {
        None => "fast display: not known yet (nothing drawn)".to_string(),
        Some(ScreenPath::Fast) => "fast display: on".to_string(),
        Some(ScreenPath::SwitchedOff) => "fast display: off: switched off".to_string(),
        Some(ScreenPath::Refused(why)) => format!("fast display: off: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Args {
        parse_args(list.iter().map(OsString::from))
    }

    /// A scan named on the command line is made absolute (stage 2 open
    /// item, Task 8), so its folder is never the empty path.
    fn here(name: &str) -> Option<PathBuf> {
        Some(std::env::current_dir().unwrap().join(name))
    }

    #[test]
    fn args_take_debug_anywhere_and_the_first_other_as_the_scan() {
        assert_eq!(args(&[]), Args::default());
        assert_eq!(
            args(&["a.tif"]),
            Args {
                path: here("a.tif"),
                debug: false
            }
        );
        let both = Args {
            path: here("a.tif"),
            debug: true,
        };
        assert_eq!(args(&["--debug", "a.tif"]), both);
        assert_eq!(args(&["a.tif", "--debug"]), both);
        assert_eq!(args(&["a.tif", "b.tif"]).path, here("a.tif"));
        assert_eq!(
            args(&["--debug"]),
            Args {
                path: None,
                debug: true
            }
        );
    }

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn sharp_timer_measures_from_request_to_first_sharp_frame() {
        let t0 = Instant::now();
        let mut timer = SharpTimer::default();
        timer.opened("a.tif".into(), t0, None);
        assert!(timer.waiting());
        // Nothing on screen yet, then the photo but blurry.
        timer.frame(t0 + 100 * MS, None, false, true);
        timer.frame(t0 + 200 * MS, Some((Path::new("a.tif"), 1)), false, true);
        assert!(timer.last().is_none());
        timer.frame(t0 + 450 * MS, Some((Path::new("a.tif"), 1)), true, true);
        assert_eq!(timer.last(), Some((Path::new("a.tif"), 450 * MS)));
        assert!(!timer.waiting());
        // Later frames change nothing.
        timer.frame(t0 + 900 * MS, Some((Path::new("a.tif"), 1)), true, true);
        assert_eq!(timer.last(), Some((Path::new("a.tif"), 450 * MS)));
    }

    #[test]
    fn sharp_timer_waits_for_the_new_opening_of_the_same_file() {
        let t0 = Instant::now();
        let mut timer = SharpTimer::default();
        timer.opened("a.tif".into(), t0, Some(4));
        // The old opening is still on screen, and sharp.
        timer.frame(t0 + 10 * MS, Some((Path::new("a.tif"), 4)), true, true);
        assert!(timer.last().is_none());
        timer.frame(t0 + 300 * MS, Some((Path::new("a.tif"), 5)), true, true);
        assert_eq!(timer.last(), Some((Path::new("a.tif"), 300 * MS)));
    }

    #[test]
    fn sharp_timer_ignores_another_photo_and_keeps_the_newest_request() {
        let t0 = Instant::now();
        let mut timer = SharpTimer::default();
        timer.opened("a.tif".into(), t0, None);
        timer.opened("b.tif".into(), t0 + 50 * MS, None);
        timer.frame(t0 + 100 * MS, Some((Path::new("a.tif"), 1)), true, true);
        assert!(timer.last().is_none());
        timer.frame(t0 + 250 * MS, Some((Path::new("b.tif"), 2)), true, true);
        assert_eq!(timer.last(), Some((Path::new("b.tif"), 200 * MS)));
    }

    #[test]
    fn sharp_timer_waits_for_the_converted_frame() {
        let t0 = Instant::now();
        let mut timer = SharpTimer::default();
        timer.opened("n.tif".into(), t0, None);
        // The photo is on screen and sharp, but a raw negative still
        // without its conversion (or Auto still working): not the end.
        timer.frame(t0 + 100 * MS, Some((Path::new("n.tif"), 1)), true, false);
        assert!(timer.last().is_none());
        assert!(timer.waiting());
        // The first sharp frame drawn with the conversion set.
        timer.frame(t0 + 900 * MS, Some((Path::new("n.tif"), 1)), true, true);
        assert_eq!(timer.last(), Some((Path::new("n.tif"), 900 * MS)));
        // Converted but not yet sharp never counts either.
        let mut timer = SharpTimer::default();
        timer.opened("n.tif".into(), t0, None);
        timer.frame(t0 + 100 * MS, Some((Path::new("n.tif"), 1)), false, true);
        assert!(timer.last().is_none());
    }

    #[test]
    fn only_a_raw_negative_without_its_conversion_is_unconverted() {
        use pe_engine::{Conversion, ScanType};
        let mut doc = EditDoc::default();
        // Any other kind of scan has nothing to convert.
        assert!(shows_conversion(&doc, false));
        assert!(shows_conversion(&doc, true));
        doc.film.scan_type = ScanType::RawNegative;
        assert!(!shows_conversion(&doc, false), "no conversion yet");
        doc.conversion = Some(Conversion::default());
        assert!(shows_conversion(&doc, false));
        assert!(!shows_conversion(&doc, true), "Auto is still working");
    }

    #[test]
    fn failed_redraws_have_their_own_line() {
        let lines = edits_lines(EditsDrawn {
            drawn: 31,
            coarse: 12,
            failed: 4,
        });
        assert_eq!(lines[0], "edits drawn: 31 in the last second (12 coarser)");
        assert_eq!(
            lines[1],
            "edits drawn with a part missing: 4 in the last second"
        );
    }

    #[test]
    fn the_screen_line_says_whether_the_fast_path_is_on_and_why_not() {
        use pe_color::Refusal;
        assert_eq!(
            screen_line(None),
            "fast display: not known yet (nothing drawn)"
        );
        assert_eq!(screen_line(Some(&ScreenPath::Fast)), "fast display: on");
        assert_eq!(
            screen_line(Some(&ScreenPath::Refused(Refusal::LookupTables))),
            "fast display: off: the screen's profile uses lookup tables"
        );
        assert_eq!(
            screen_line(Some(&ScreenPath::SwitchedOff)),
            "fast display: off: switched off"
        );
    }

    #[test]
    fn frame_rate_counts_the_last_second() {
        let t0 = Instant::now();
        let mut rate = FrameRate::default();
        assert_eq!(rate.per_second(t0), 0);
        assert_eq!(rate.longest_gap(t0), Duration::ZERO);
        // 30 frames 20 ms apart, then one after a 200 ms stall.
        for i in 0..30 {
            rate.tick(t0 + i * 20 * MS);
        }
        let last = t0 + 29 * 20 * MS + 200 * MS;
        rate.tick(last);
        assert_eq!(rate.per_second(last), 31);
        assert_eq!(rate.longest_gap(last), 200 * MS);
        // Two seconds later, all of them have aged out.
        let later = last + 2000 * MS;
        assert_eq!(rate.per_second(later), 0);
        assert_eq!(rate.longest_gap(later), Duration::ZERO);
    }

    // R6-M2: a gap counts while the frame that ended it is in the window,
    // however long ago the frame before it was.

    #[test]
    fn a_gap_that_began_before_the_second_still_counts() {
        let t0 = Instant::now();
        let mut rate = FrameRate::default();
        for ms in [0, 1200, 1300] {
            rate.tick(t0 + ms * MS);
        }
        assert_eq!(rate.longest_gap(t0 + 1300 * MS), 1200 * MS);
    }

    #[test]
    fn a_gap_whose_end_has_aged_out_no_longer_counts() {
        let t0 = Instant::now();
        let mut rate = FrameRate::default();
        for ms in [0, 1500, 1600] {
            rate.tick(t0 + ms * MS);
        }
        // Read later: the 1.5 s gap ended more than a second ago.
        assert_eq!(rate.longest_gap(t0 + 2550 * MS), 100 * MS);
    }
}
