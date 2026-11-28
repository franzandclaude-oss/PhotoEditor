//! Before and after (plan, Task 17): the document the "before" side shows,
//! kept while nothing it depends on changes; which side the view shows;
//! and how the split view is divided.

use eframe::egui::{Event, InputState, Key, Rect, pos2};
use pe_engine::{EditDoc, Tone};
use std::sync::Arc;

/// Which picture a tile belongs to: the edited one, or the one with every
/// tone group off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stream {
    After,
    Before,
}

/// What a frame wants of the before stream (Task 17).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BeforeUse {
    /// Not in use, or put down: nothing is kept.
    #[default]
    Off,
    /// Not shown now (`\` has been let go), but used on this photo: its
    /// tiles, its request and its document are kept, so the next press
    /// shows them at once.
    Kept,
    /// Shown: `\` is held, or the view is split.
    Shown,
}

/// What the before stream is wanted for, given what the view shows and
/// whether it has been shown on this photo (`kept`, which this sets).
pub fn before_use(shown: Shown, kept: &mut bool) -> BeforeUse {
    if shown != Shown::After {
        *kept = true;
    }
    match (shown, *kept) {
        (Shown::After, false) => BeforeUse::Off,
        (Shown::After, true) => BeforeUse::Kept,
        _ => BeforeUse::Shown,
    }
}

/// The document the before side shows: `doc` with every tone group off.
/// The film setup, the input profile and the turns are kept, so the
/// picture differs from the after side only by the tone.
pub fn before_doc(doc: &EditDoc) -> EditDoc {
    EditDoc {
        film: doc.film.clone(),
        input_profile: doc.input_profile.clone(),
        geometry: doc.geometry.clone(),
        tone: Tone::default(),
        ..Default::default()
    }
}

/// The before document, kept as an `Arc` under what it depends on: the
/// photo and its opening, the version, and the film setup, input profile
/// and turns of the document. A tone change is none of those, so a whole
/// tone drag uses the one `Arc` (and the before tiles drawn from it are
/// never drawn again); a change of any of them builds a new one.
#[derive(Default)]
pub struct BeforeCache {
    built: Option<Built>,
    builds: u64,
}

struct Built {
    photo: u64,
    version: usize,
    doc: Arc<EditDoc>,
}

impl BeforeCache {
    /// The before document for `doc`, the document of `version` of the
    /// opening `photo`: the one kept if nothing it shows has changed, else
    /// a new one. (Compared field by field, so a frame clones nothing.)
    pub fn get(&mut self, photo: u64, version: usize, doc: &EditDoc) -> &Arc<EditDoc> {
        let kept = self.built.as_ref().is_some_and(|b| {
            b.photo == photo
                && b.version == version
                && b.doc.film == doc.film
                && b.doc.input_profile == doc.input_profile
                && b.doc.geometry == doc.geometry
        });
        if !kept {
            self.builds += 1;
            self.built = Some(Built {
                photo,
                version,
                doc: Arc::new(before_doc(doc)),
            });
        }
        &self.built.as_ref().expect("just built").doc
    }

    /// How many have been built.
    pub fn builds(&self) -> u64 {
        self.builds
    }

    pub fn clear(&mut self) {
        self.built = None;
    }
}

/// What the whole view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    After,
    /// `\` is held: the before picture, all of the view.
    Before,
    Split,
}

/// The least of the view, in points, that each side of the divider keeps.
const MIN_SIDE: f32 = 48.0;

/// The split view's state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Compare {
    pub split: bool,
    /// Where the divider is, as a fraction of the view's width.
    pub divider: f32,
}

impl Default for Compare {
    fn default() -> Self {
        Compare {
            split: false,
            divider: 0.5,
        }
    }
}

impl Compare {
    /// What the view shows: the before picture while the key is held,
    /// else the split view if it is open, else the after picture.
    pub fn shown(&self, held: bool) -> Shown {
        match (held, self.split) {
            (true, _) => Shown::Before,
            (false, true) => Shown::Split,
            (false, false) => Shown::After,
        }
    }

    /// The least and most the divider may be from `view`'s left edge, so
    /// that both sides stay visible (in a view too narrow for that, the
    /// middle).
    fn limits(view: Rect) -> (f32, f32) {
        let margin = MIN_SIDE.min(view.width() / 2.0);
        (margin, view.width() - margin)
    }

    /// Where the divider is on screen, in `view`.
    pub fn divider_x(&self, view: Rect) -> f32 {
        let (low, high) = Self::limits(view);
        view.min.x + (self.divider * view.width()).clamp(low, high)
    }

    /// The split view is opened or closed. Returns whether the before side
    /// is let go: closed with `\` not held.
    pub fn toggle_split(&mut self, held: bool) -> bool {
        self.split = !self.split;
        !self.split && !held
    }

    /// The divider is dragged to `x`.
    pub fn drag_to(&mut self, x: f32, view: Rect) {
        let (low, high) = Self::limits(view);
        if view.width() > 0.0 {
            self.divider = (x - view.min.x).clamp(low, high) / view.width();
        }
    }
}

/// Whether `\` is held, kept from the key events themselves (not from
/// egui's own list of keys down, which is by logical key: on a Mac a
/// release with Shift down is reported as the pipe key, and Backslash
/// would stay down). It is a key held, not a command.
#[derive(Clone, Copy, Debug, Default)]
pub struct HeldKey {
    held: bool,
    /// The key that started the hold: its physical key, or its logical key
    /// when there is none. On a layout where `\` is AltGr and another key,
    /// the release may be reported as something else, but from the same
    /// physical key.
    started_by: Option<Key>,
}

impl HeldKey {
    /// Takes in this frame's events; returns whether `\` is held now. Not
    /// while a text field has the keyboard (`typing`): the key is then the
    /// field's. A press with Shift down is the split view's key, and does
    /// not start a hold.
    pub fn update(&mut self, input: &InputState, typing: bool) -> bool {
        for event in &input.events {
            match event {
                Event::Key {
                    key,
                    physical_key,
                    pressed,
                    modifiers,
                    ..
                } => {
                    let backslash = *key == Key::Backslash || *physical_key == Some(Key::Backslash);
                    if *pressed {
                        if backslash && !modifiers.shift && !typing {
                            self.held = true;
                            self.started_by = Some(physical_key.unwrap_or(*key));
                        }
                    } else if backslash
                        || *key == Key::Pipe
                        || self.started_by == Some(physical_key.unwrap_or(*key))
                    {
                        // Whichever key the release is reported as.
                        self.held = false;
                    }
                }
                Event::WindowFocused(false) => self.held = false,
                _ => {}
            }
        }
        if typing {
            self.held = false;
        }
        self.held
    }
}

/// The parts of `view` to draw, each from its own stream: the left of the
/// divider from the before stream and the right from the after stream in
/// the split view, else all of it from one.
pub fn sides(shown: Shown, view: Rect, divider_x: f32) -> Vec<(Stream, Rect)> {
    match shown {
        Shown::After => vec![(Stream::After, view)],
        Shown::Before => vec![(Stream::Before, view)],
        Shown::Split => vec![
            (
                Stream::Before,
                Rect::from_min_max(view.min, pos2(divider_x, view.max.y)),
            ),
            (
                Stream::After,
                Rect::from_min_max(pos2(divider_x, view.min.y), view.max),
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_engine::{Geometry, InputProfileChoice, ScanType};

    #[test]
    fn before_document_keeps_film_profile_and_turns() {
        let mut doc = EditDoc::default();
        doc.film.souped = true;
        doc.film.scan_type = ScanType::RawNegative;
        doc.input_profile = InputProfileChoice::AdobeRgb;
        doc.geometry = Geometry {
            quarter_turns: 3,
            ..Default::default()
        };
        doc.tone.levels.master.gamma = 1.7;
        doc.tone.saturation.saturation = 40.0;
        let before = before_doc(&doc);
        assert_eq!(before.film, doc.film);
        assert_eq!(before.input_profile, InputProfileChoice::AdobeRgb);
        assert_eq!(
            before.geometry,
            Geometry {
                quarter_turns: 3,
                ..Default::default()
            }
        );
        assert_eq!(before.tone, pe_engine::Tone::default());
        assert!(before.tone.is_identity(false), "every tone group is off");
    }

    /// The before side, once shown, is kept when `\` is let go; closing
    /// the split with the key up lets it go; closing it with the key held
    /// does not.
    #[test]
    fn the_before_side_is_kept_until_the_split_is_closed_with_the_key_up() {
        let mut kept = false;
        assert_eq!(before_use(Shown::After, &mut kept), BeforeUse::Off);
        assert_eq!(before_use(Shown::Before, &mut kept), BeforeUse::Shown);
        assert_eq!(before_use(Shown::After, &mut kept), BeforeUse::Kept);
        assert_eq!(before_use(Shown::Split, &mut kept), BeforeUse::Shown);

        let mut compare = Compare::default();
        assert!(!compare.toggle_split(false), "opening lets nothing go");
        assert!(compare.split);
        assert!(compare.toggle_split(false), "closed, key up");
        assert!(!compare.split);
        compare.toggle_split(false);
        assert!(!compare.toggle_split(true), "closed with the key held");
    }
}
