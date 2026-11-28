//! A drag as one undo step (plan, Task 11; B4, R-C11).
//!
//! The session owns the rules ([`crate::session::Action::StartDrag`] and
//! the others). [`DragDriver`] is the window's side: it turns a panel's
//! reports of a moving handle into the actions, and ends a drag whose end
//! was lost.

use crate::session::Action;
use crate::worker::PhotoId;
use pe_engine::EditDoc;

/// Fixed at mouse-down (B4, R-C11): the photo and version a drag is of, and
/// which drag it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragToken {
    pub photo: PhotoId,
    pub version: usize,
    pub id: u64,
}

impl DragToken {
    /// Whether this drag is of the photo and version that are open now.
    pub fn is_for(&self, photo: PhotoId, version: usize) -> bool {
        self.photo == photo && self.version == version
    }
}

/// What the window knows of the drag its panels are making.
#[derive(Debug, Default)]
pub struct DragDriver {
    /// The drag this window opened and has not ended.
    open: Option<DragToken>,
    /// The session ended the drag (an undo, a switch) while the button was
    /// still down: pointer movement means nothing until it is released
    /// (R-C11).
    ignoring: bool,
}

impl DragDriver {
    /// Call at the start of every frame. `button_down`: any mouse button is
    /// down. `pressed`: one went down this frame. `session`: the drag the
    /// session has open.
    ///
    /// A frame with no button down ends any open drag, so a lost end can
    /// never let two drags merge. A drag the session has closed meanwhile is
    /// forgotten, and the pointer ignored until the button is up.
    pub fn frame(
        &mut self,
        button_down: bool,
        pressed: bool,
        session: Option<DragToken>,
    ) -> Option<Action> {
        // A new press is a new gesture whatever came before: a release the
        // window never saw can't make it part of the old drag, or leave
        // the pointer ignored.
        if pressed {
            self.ignoring = false;
            if let Some(token) = self.open.take() {
                return Some(Action::EndDrag(token));
            }
        }
        if !button_down {
            self.ignoring = false;
            return self.open.take().map(Action::EndDrag);
        }
        if self.open.is_some() && self.open != session {
            self.open = None;
            self.ignoring = true;
        }
        None
    }

    /// A drag begins at a press that is not a step yet (a press on the
    /// photo, whose first edit waits for a reply): the drag is open from
    /// now, so the button's release ends it. The actions to take, `StartDrag`
    /// first; none when the pointer is being ignored.
    pub fn begin(&mut self, token: DragToken) -> Vec<Action> {
        if self.ignoring {
            return Vec::new();
        }
        self.open = Some(token);
        vec![Action::StartDrag(token)]
    }

    /// The panel reports one step of a drag. `new_token` asks the session
    /// for a token, called only when a drag has to be opened. The actions
    /// to take, in order: `StartDrag` first for a new drag.
    pub fn step(
        &mut self,
        new_token: impl FnOnce() -> Option<DragToken>,
        tag: &'static str,
        edit: impl FnOnce(&mut EditDoc) + 'static,
    ) -> Vec<Action> {
        if self.ignoring {
            return Vec::new();
        }
        let mut actions = Vec::with_capacity(2);
        let token = match self.open {
            Some(token) => token,
            None => {
                let Some(token) = new_token() else {
                    return actions;
                };
                self.open = Some(token);
                actions.push(Action::StartDrag(token));
                token
            }
        };
        actions.push(Action::EditDrag {
            token,
            tag,
            edit: Box::new(edit),
        });
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(id: u64) -> DragToken {
        DragToken {
            photo: 1,
            version: 0,
            id,
        }
    }

    fn gamma(value: f32) -> impl FnOnce(&mut EditDoc) {
        move |doc| doc.tone.levels.master.gamma = value
    }

    /// The tokens of the actions, in order, named.
    fn names(actions: &[Action]) -> Vec<(&'static str, u64)> {
        actions
            .iter()
            .map(|action| match action {
                Action::StartDrag(t) => ("start", t.id),
                Action::EditDrag { token, .. } => ("edit", token.id),
                Action::EndDrag(t) => ("end", t.id),
                other => panic!("not a drag action: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_token_is_for_its_own_photo_and_version_only() {
        let t = token(1);
        assert!(t.is_for(1, 0));
        assert!(!t.is_for(2, 0), "another photo");
        assert!(!t.is_for(1, 1), "another version");
    }

    #[test]
    fn the_first_step_opens_the_drag_and_the_rest_continue_it() {
        let mut driver = DragDriver::default();
        let first = driver.step(|| Some(token(7)), "levels", gamma(1.1));
        assert_eq!(names(&first), [("start", 7), ("edit", 7)]);
        let second = driver.step(|| panic!("a drag is open"), "levels", gamma(1.2));
        assert_eq!(names(&second), [("edit", 7)]);
    }

    #[test]
    fn a_frame_with_no_button_down_ends_the_drag_once() {
        let mut driver = DragDriver::default();
        driver.step(|| Some(token(3)), "levels", gamma(1.1));
        // The button is still down, and the session agrees.
        assert!(driver.frame(true, false, Some(token(3))).is_none());
        let end = driver.frame(false, false, Some(token(3))).unwrap();
        assert_eq!(names(&[end]), [("end", 3)]);
        assert!(driver.frame(false, false, Some(token(3))).is_none(), "once");
        // The next drag is a new one.
        let next = driver.step(|| Some(token(4)), "levels", gamma(1.3));
        assert_eq!(names(&next), [("start", 4), ("edit", 4)]);
    }

    #[test]
    fn a_drag_the_session_closed_is_ignored_until_the_button_is_up() {
        let mut driver = DragDriver::default();
        driver.step(|| Some(token(5)), "levels", gamma(1.1));
        // An Undo ended it: the session has none open, the button is down.
        assert!(driver.frame(true, false, None).is_none());
        let moving = driver.step(|| panic!("no new drag while held"), "levels", gamma(1.4));
        assert!(moving.is_empty(), "the pointer is ignored");
        assert!(driver.frame(true, false, None).is_none());
        assert!(
            driver
                .step(|| panic!("still held"), "levels", gamma(1.5))
                .is_empty()
        );
        // Released: nothing to end, and the next press is a new drag.
        assert!(driver.frame(false, false, None).is_none());
        let next = driver.step(|| Some(token(6)), "levels", gamma(1.6));
        assert_eq!(names(&next), [("start", 6), ("edit", 6)]);
    }

    #[test]
    fn a_new_press_ends_a_drag_whose_release_was_lost() {
        let mut driver = DragDriver::default();
        driver.step(|| Some(token(8)), "levels", gamma(1.1));
        // The release never reached the window: the button seems still down.
        assert!(driver.frame(true, false, Some(token(8))).is_none());
        // A new press is a new gesture: the old drag ends, and the step
        // that follows in the same frame is a drag of its own.
        let end = driver.frame(true, true, Some(token(8))).unwrap();
        assert_eq!(names(&[end]), [("end", 8)]);
        let next = driver.step(|| Some(token(9)), "levels", gamma(1.2));
        assert_eq!(names(&next), [("start", 9), ("edit", 9)]);
    }

    #[test]
    fn a_new_press_clears_ignoring() {
        let mut driver = DragDriver::default();
        driver.step(|| Some(token(5)), "levels", gamma(1.1));
        assert!(driver.frame(true, false, None).is_none(), "closed by Undo");
        assert!(
            driver
                .step(|| panic!("held"), "levels", gamma(1.4))
                .is_empty()
        );
        // The release was lost, and the user presses again.
        assert!(driver.frame(true, true, None).is_none(), "nothing to end");
        let next = driver.step(|| Some(token(6)), "levels", gamma(1.5));
        assert_eq!(names(&next), [("start", 6), ("edit", 6)]);
    }

    #[test]
    fn without_a_photo_there_is_no_drag() {
        let mut driver = DragDriver::default();
        assert!(driver.step(|| None, "levels", gamma(1.1)).is_empty());
        assert!(driver.frame(false, false, None).is_none());
    }
}
