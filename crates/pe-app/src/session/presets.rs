//! Saved settings in the session (Task 18): the list of presets and the
//! save, with a token on each so a reply that has been overtaken is
//! ignored; applying settings and copying from the previous photo, each
//! one undo step; and the memory of the previous photo.
//!
//! No file is touched here: listing and saving run on the worker.

use super::{OpenPhoto, Refusal, Session};
use crate::settings_presets::{
    COPY_NAME, CURVE_PRESET_NAME, Group, GroupValues, Listed, PRESET_FORMAT, SettingsPreset, apply,
};
use crate::worker::Job;
use pe_engine::Tone;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The last other photo whose tone was edited, as it was when it was left
/// (B10). Kept in the session only: nothing is stored with the photos.
#[derive(Clone, Debug, PartialEq)]
pub struct PreviousPhoto {
    pub scan: PathBuf,
    pub tone: Tone,
    /// It was a grey scan: it has nothing to give the colour-only groups.
    pub gray: bool,
}

impl PreviousPhoto {
    /// The photo as it is now, if its tone was edited while open at some
    /// time in this session (`edited`, kept by `Session::change`) and
    /// there is anything in its tone to copy. A photo only looked at, or
    /// only rotated, with tone saved in an earlier session, is not "the
    /// last photo edited in this session" (design 5.4). The tone is that
    /// of the version whose tone was edited last (the open one if that
    /// version has since gone).
    pub(super) fn of(photo: &OpenPhoto, edited: &HashMap<PathBuf, usize>) -> Option<PreviousPhoto> {
        let version = *edited.get(&photo.state.scan_path)?;
        let gray = photo.scan.level0.channels == 1;
        let doc = match photo.state.histories.get(version) {
            Some(history) => history.current(),
            None => photo.state.doc(),
        };
        let tone = doc.tone.clone();
        (!tone.is_identity(gray)).then(|| PreviousPhoto {
            scan: photo.state.scan_path.clone(),
            tone,
            gray,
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
        let gray = photo.scan.level0.channels == 1;
        let preset = SettingsPreset {
            name,
            format: PRESET_FORMAT,
            groups: GroupValues::from_tone(&photo.state.doc().tone, groups, gray),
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
        let gray = self
            .open
            .as_ref()
            .is_some_and(|photo| photo.scan.level0.channels == 1);
        self.change(now, |state| {
            state.end_drag();
            state.edit_dragging(name, |doc| apply(&groups, doc, gray));
            state.end_drag();
        });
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
        let values = GroupValues::from_tone(&previous.tone, groups, previous.gray);
        self.apply_settings(now, COPY_NAME, values);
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
