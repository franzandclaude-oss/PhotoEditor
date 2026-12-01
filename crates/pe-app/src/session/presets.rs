//! Saved settings in the session (Task 18): the list of presets and the
//! save, with a token on each so a reply that has been overtaken is
//! ignored; applying settings and copying from the previous photo, each
//! one undo step; and the memory of the previous photo.
//!
//! No file is touched here: listing and saving run on the worker.

use super::{OpenPhoto, Refusal, Session};
use crate::settings_presets::{
    COPY_NAME, CURVE_PRESET_NAME, Group, GroupValues, Listed, SettingsPreset, Skipped, apply,
};
use crate::worker::Job;
use pe_engine::{Conversion, Tone};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The last other photo whose tone was edited, as it was when it was left
/// (B10). Kept in the session only: nothing is stored with the photos.
#[derive(Clone, Debug, PartialEq)]
pub struct PreviousPhoto {
    pub scan: PathBuf,
    pub tone: Tone,
    /// The scan's channel count: a grey scan (one channel) has nothing to
    /// give the colour-only groups, and a conversion copies only between
    /// scans with the same count.
    pub channels: u8,
    /// It was a raw negative.
    pub raw_negative: bool,
    /// Its conversion, when it was a raw negative and had one.
    pub conversion: Option<Conversion>,
}

impl PreviousPhoto {
    /// It was a grey scan.
    pub fn gray(&self) -> bool {
        self.channels == 1
    }

    /// The photo as it is now, if its tone was edited while open at some
    /// time in this session (`edited`, kept by `Session::change`) and
    /// there is anything in its tone to copy. A photo only looked at, or
    /// only rotated, with tone saved in an earlier session, is not "the
    /// last photo edited in this session" (design 5.4). The tone is that
    /// of the version whose tone was edited last (the open one if that
    /// version has since gone).
    pub(super) fn of(photo: &OpenPhoto, edited: &HashMap<PathBuf, usize>) -> Option<PreviousPhoto> {
        let version = *edited.get(&photo.state.scan_path)?;
        let channels = photo.scan.level0.channels;
        let gray = channels == 1;
        let doc = match photo.state.histories.get(version) {
            Some(history) => history.current(),
            None => photo.state.doc(),
        };
        let tone = doc.tone.clone();
        let raw_negative = doc.is_raw_negative();
        let conversion = doc.conversion.clone().filter(|_| raw_negative);
        // Something to copy: a tone that isn't the identity, or a
        // conversion (a photo only converted has an identity tone).
        (!tone.is_identity(gray) || conversion.is_some()).then(|| PreviousPhoto {
            scan: photo.state.scan_path.clone(),
            tone,
            channels,
            raw_negative,
            conversion,
        })
    }
}

/// What the session keeps about saved settings.
#[derive(Default)]
pub(super) struct Presets {
    next_token: u64,
    /// The newest listing asked for, until its reply comes.
    list_token: Option<u64>,
    /// A listing was wanted while one was on its way: ask again when it
    /// lands.
    list_again: bool,
    /// The listing last taken in.
    listed: Option<Vec<Listed>>,
    /// How many saves have been asked for: the newest one's token.
    saves_asked: u64,
    /// The newest save asked for, until its reply comes.
    save_token: Option<u64>,
    /// How the last save ended, and which save (its token).
    saved: Option<(u64, Result<PathBuf, String>)>,
    /// How many replies have come back, used or not.
    pub(super) replies: u64,
    pub(super) previous: Option<PreviousPhoto>,
    /// The scans whose tone was edited while open at some time in this
    /// session, each with the version edited last.
    pub(super) edited: HashMap<PathBuf, usize>,
    /// The photo that was let go to make room for a load, until it lands.
    pub(super) released: Option<PreviousPhoto>,
}

/// Saved settings, for drawing.
#[derive(Debug)]
pub struct PresetsView<'a> {
    /// The last listing, if one has come. Newest first asked, never an
    /// older one.
    pub listed: Option<&'a [Listed]>,
    /// A listing has been asked for and has not come.
    pub listing: bool,
    /// A save has been asked for and has not come.
    pub saving: bool,
    /// How many saves have been asked for so far. A window that asks for
    /// one waits for the result with the next number.
    pub saves_asked: u64,
    /// How the last save ended and which save it was (its number, as
    /// counted by `saves_asked`), until the next one is asked for.
    pub saved: Option<(u64, &'a Result<PathBuf, String>)>,
    /// The photo *Copy from previous photo* would copy from: not the open
    /// photo itself.
    pub previous: Option<&'a PreviousPhoto>,
}

impl Session {
    /// Asks the worker for the list of saved settings.
    /// One at a time: a listing asked for while another is on its way is
    /// made when that one lands.
    pub(super) fn list_presets(&mut self) {
        if self.presets.list_token.is_some() {
            self.presets.list_again = true;
            return;
        }
        let token = self.next_preset_token();
        self.presets.list_token = Some(token);
        self.worker.submit(Job::ListPresets { token });
    }

    fn next_preset_token(&mut self) -> u64 {
        self.presets.next_token += 1;
        self.presets.next_token
    }

    /// Saves the `groups` of the open photo's tone under `name`.
    pub(super) fn save_preset(&mut self, name: String, groups: &[Group]) {
        let Some(photo) = &self.open else {
            self.refusal = Some(Refusal::NotNow);
            return;
        };
        let values = GroupValues::from_doc(photo.state.doc(), groups, photo.scan.level0.channels);
        let preset = SettingsPreset {
            name,
            format: values.format(),
            groups: values,
            file_stem: String::new(),
        };
        self.presets.saves_asked += 1;
        let token = self.presets.saves_asked;
        self.presets.save_token = Some(token);
        self.presets.saved = None;
        self.worker.submit(Job::SavePreset { token, preset });
    }

    /// The listing asked for with `token`, if it is the newest.
    pub(super) fn presets_listed(&mut self, token: u64, presets: Vec<Listed>) {
        self.presets.replies += 1;
        if self.presets.list_token == Some(token) {
            self.presets.list_token = None;
            self.presets.listed = Some(presets);
            if std::mem::take(&mut self.presets.list_again) {
                self.list_presets();
            }
        }
    }

    /// The save asked for with `token`, if it is the newest. A save that
    /// was made puts the new preset in the list.
    pub(super) fn preset_saved(&mut self, token: u64, result: Result<PathBuf, String>) {
        self.presets.replies += 1;
        if self.presets.save_token == Some(token) {
            self.presets.save_token = None;
            let made = result.is_ok();
            self.presets.saved = Some((token, result));
            if made {
                self.list_presets();
            }
        }
    }

    /// Tests: how many replies about saved settings have come back,
    /// whether or not they were used. A checkpoint for showing that a late
    /// one was ignored.
    #[doc(hidden)]
    pub fn preset_replies(&self) -> u64 {
        self.presets.replies
    }

    /// Puts `groups` into the open photo as one undo step under `name`.
    pub(super) fn apply_settings(&mut self, now: Instant, name: &'static str, groups: GroupValues) {
        self.apply_settings_with(now, name, groups, None);
    }

    /// [`Session::apply_settings`], and the `whole` conversion put in as it
    /// is (base and where it came from as they were) in the same step. A
    /// group of the conversion that did not fit the photo is left out and
    /// the top bar says so.
    fn apply_settings_with(
        &mut self,
        now: Instant,
        name: &'static str,
        groups: GroupValues,
        whole: Option<Conversion>,
    ) {
        let channels = self
            .open
            .as_ref()
            .map_or(3, |photo| photo.scan.level0.channels);
        let mut skipped = None;
        self.change(now, |state| {
            state.end_drag();
            state.edit_dragging(name, |doc| {
                skipped = apply(&groups, doc, channels);
                if let Some(whole) = whole {
                    doc.conversion = Some(whole);
                }
            });
            state.end_drag();
        });
        if let Some(why) = skipped {
            self.refusal = Some(Refusal::Preset(why.text()));
        }
    }

    /// The Curves menu: only the curves of a preset (call C11).
    pub(super) fn apply_curve_preset(&mut self, now: Instant, groups: GroupValues) {
        self.apply_settings(now, CURVE_PRESET_NAME, groups.only_curves());
    }

    /// The `groups` of the previous photo's tone, as one undo step.
    pub(super) fn copy_from_previous(&mut self, now: Instant, groups: &[Group]) {
        let Some(previous) = self.previous_for_open().cloned() else {
            self.refusal = Some(Refusal::NotNow);
            return;
        };
        let values = GroupValues::from_tone(&previous.tone, groups, previous.gray());
        // The whole conversion goes with the tone when both photos are raw
        // negatives of one channel count (design 5.4: the one-conversion-
        // per-roll case), never the trim, which is not in it.
        let whole = match groups.contains(&Group::Conversion) {
            false => None,
            true => {
                let open = self.open.as_ref().map(|photo| {
                    (
                        photo.state.doc().is_raw_negative(),
                        photo.scan.level0.channels,
                    )
                });
                let fits = open.is_some_and(|(raw, channels)| {
                    raw && previous.raw_negative && channels == previous.channels
                });
                match (fits, previous.conversion.clone()) {
                    (true, Some(conversion)) => Some(conversion),
                    _ => {
                        // The window offers this only when it fits; an
                        // action sent anyway is told why not.
                        let why = match open {
                            Some((true, _)) if previous.raw_negative => Skipped::OtherKind,
                            _ => Skipped::NotRawNegative,
                        };
                        self.refusal = Some(Refusal::Preset(why.text()));
                        None
                    }
                }
            }
        };
        self.apply_settings_with(now, COPY_NAME, values, whole);
    }

    /// The previous photo, unless it is the one open now.
    pub(super) fn previous_for_open(&self) -> Option<&PreviousPhoto> {
        let open = self
            .open
            .as_ref()
            .map(|photo| photo.state.scan_path.as_path());
        self.presets
            .previous
            .as_ref()
            .filter(|previous| Some(previous.scan.as_path()) != open)
    }

    /// A different scan is replacing the one that was open: the one that
    /// goes is remembered if its tone was edited. A reload of the same
    /// scan is not a different one, and says nothing about the previous.
    pub(super) fn remember_outgoing(&mut self, outgoing: Option<PreviousPhoto>, incoming: &Path) {
        if let Some(outgoing) = outgoing
            && outgoing.scan != incoming
        {
            self.presets.previous = Some(outgoing);
        }
    }

    pub(super) fn presets_view(&self) -> PresetsView<'_> {
        PresetsView {
            listed: self.presets.listed.as_deref(),
            listing: self.presets.list_token.is_some(),
            saving: self.presets.save_token.is_some(),
            saves_asked: self.presets.saves_asked,
            saved: self
                .presets
                .saved
                .as_ref()
                .map(|(token, result)| (*token, result)),
            previous: self.previous_for_open(),
        }
    }
}
