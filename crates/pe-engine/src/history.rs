//! Undo history: every state the user has been through, with a cursor.
//!
//! A drag (of a slider, say) reports many values; committed under one tag
//! they collapse into a single step, so one undo returns to the value from
//! before the drag.

use std::sync::Arc;

/// The states a value has been through, the one that is current, and the
/// later ones that can be redone.
#[derive(Debug)]
pub struct History<T: Clone + PartialEq> {
    /// Never empty. `steps[cursor]` is the current state; later entries are
    /// what redo returns to.
    steps: Vec<Arc<T>>,
    cursor: usize,
    /// Tag of the step still being coalesced into. When set, the current
    /// state is the newest one and it was made under this tag.
    open: Option<&'static str>,
}

impl<T: Clone + PartialEq> History<T> {
    pub fn new(initial: T) -> Self {
        Self {
            steps: vec![Arc::new(initial)],
            cursor: 0,
            open: None,
        }
    }

    /// The current state. Shared, so holding it costs no copy.
    pub fn current(&self) -> &Arc<T> {
        &self.steps[self.cursor]
    }

    /// Makes `next` the current state as a new step, and forgets what could
    /// have been redone. Does nothing if `next` equals the current state.
    pub fn commit(&mut self, next: T) {
        self.end_coalesce();
        if **self.current() != next {
            self.push(next);
        }
    }

    /// Like [`History::commit`], but successive calls with the same `tag`
    /// share one step: each replaces the value of the one before. The step
    /// stays open until [`History::end_coalesce`], a commit with another
    /// tag, a plain commit, or an undo or redo.
    pub fn commit_coalesced(&mut self, next: T, tag: &'static str) {
        if self.open != Some(tag) {
            self.end_coalesce();
        }
        if **self.current() == next {
            return;
        }
        if self.open.is_some() {
            // An open step is always the newest: there is no redo to clear.
            // Back at the state before the drag: hold that very document, so
            // closing the step later changes nothing anyone can see.
            self.steps[self.cursor] = if self.cursor > 0 && *self.steps[self.cursor - 1] == next {
                Arc::clone(&self.steps[self.cursor - 1])
            } else {
                Arc::new(next)
            };
        } else {
            self.push(next);
            self.open = Some(tag);
        }
    }

    /// Closes the step being coalesced into, at the end of a drag. A drag
    /// that ended where it began leaves no step behind.
    pub fn end_coalesce(&mut self) {
        if self.open_step_is_empty() {
            self.steps.pop();
            self.cursor -= 1;
        }
        self.open = None;
    }

    /// Replaces the base of a history that has only its starting step, as
    /// when Auto's answer becomes the starting point of a photo. False,
    /// changing nothing, if there is more than that one step.
    pub fn replace_start(&mut self, next: T) -> bool {
        self.end_coalesce();
        if self.steps.len() != 1 {
            return false;
        }
        self.steps[0] = Arc::new(next);
        true
    }

    /// Replaces the document of the newest step, keeping its place, so one
    /// undo still goes back to the step before it. False, changing nothing,
    /// if the newest step is not the current one (something was undone) or
    /// there is no step but the first.
    pub fn replace_newest(&mut self, next: T) -> bool {
        self.end_coalesce();
        if self.cursor + 1 != self.steps.len() || self.cursor == 0 {
            return false;
        }
        self.steps[self.cursor] = Arc::new(next);
        true
    }

    /// The state before the current one, if there is one.
    pub fn previous(&self) -> Option<&Arc<T>> {
        self.cursor.checked_sub(1).map(|i| &self.steps[i])
    }

    /// Steps back one state. False, changing nothing, at the first one.
    pub fn undo(&mut self) -> bool {
        self.end_coalesce();
        if self.cursor == 0 {
            return false;
        }
        self.cursor -= 1;
        true
    }

    /// Steps forward again after an undo. False if there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        self.end_coalesce();
        if self.cursor + 1 >= self.steps.len() {
            return false;
        }
        self.cursor += 1;
        true
    }

    /// Replaces every state held, the current one and those that can be
    /// undone or redone, by `fix` of it: for a change that must hold in all
    /// of them (a trim fitted to a scan of another size), so no undo or
    /// redo brings back the old value. States `fix` leaves equal keep their
    /// shared allocation. Neighbouring states that come out equal become
    /// one, so no undo or redo does nothing visible; the cursor still
    /// points at the same (fixed) state.
    pub fn fix_all(&mut self, mut fix: impl FnMut(&T) -> T) {
        self.end_coalesce();
        let mut kept: Vec<Arc<T>> = Vec::with_capacity(self.steps.len());
        let mut cursor = 0;
        for (i, step) in self.steps.iter().enumerate() {
            let fixed = fix(step);
            let fixed = if fixed != **step {
                Arc::new(fixed)
            } else {
                Arc::clone(step)
            };
            if kept.last().is_none_or(|last| **last != *fixed) {
                kept.push(fixed);
            }
            if i == self.cursor {
                cursor = kept.len() - 1;
            }
        }
        self.steps = kept;
        self.cursor = cursor;
    }

    /// Every state held, current or not: for measuring what the history
    /// keeps in memory.
    #[doc(hidden)]
    pub fn steps(&self) -> impl Iterator<Item = &Arc<T>> {
        self.steps.iter()
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > usize::from(self.open_step_is_empty())
    }

    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.steps.len()
    }

    /// Adds `next` after the current state, dropping any redo states.
    fn push(&mut self, next: T) {
        self.steps.truncate(self.cursor + 1);
        self.steps.push(Arc::new(next));
        self.cursor += 1;
    }

    /// True while a drag is open and its value is back where it began, so
    /// that the open step changes nothing.
    fn open_step_is_empty(&self) -> bool {
        self.open.is_some()
            && self.cursor > 0
            && self.steps[self.cursor] == self.steps[self.cursor - 1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_all_changes_every_state_and_keeps_the_cursor() {
        let mut history = History::new(1);
        history.commit(20);
        history.commit(30);
        assert!(history.undo());
        history.fix_all(|n| (*n).min(25));
        assert_eq!(**history.current(), 20);
        assert!(history.can_undo() && history.can_redo());
        assert!(history.redo());
        assert_eq!(**history.current(), 25);
        assert!(history.undo() && history.undo());
        assert_eq!(**history.current(), 1);
    }

    /// Neighbours that come out equal are one step, before, at and after
    /// the cursor, and the cursor stays on the same fixed state.
    #[test]
    fn fix_all_merges_equal_neighbours_and_keeps_the_cursor_on_its_state() {
        for at in 0..6 {
            let mut history = History::new(11);
            for n in [12, 25, 26, 40, 41] {
                history.commit(n);
            }
            for _ in 0..5 - at {
                assert!(history.undo());
            }
            let before = **history.current() / 10;
            history.fix_all(|n| n / 10);
            assert_eq!(**history.current(), before, "cursor at {at}");
            let mut seen = vec![before];
            while history.undo() {
                seen.push(**history.current());
            }
            let mut back = vec![**history.current()];
            while history.redo() {
                back.push(**history.current());
            }
            assert_eq!(back, [1, 2, 4], "cursor at {at}");
            assert_eq!(seen.last(), Some(&1));
        }
    }

    #[test]
    fn commit_then_undo_redo() {
        let mut history = History::new(1);
        assert_eq!(**history.current(), 1);
        assert!(!history.can_undo());
        assert!(!history.can_redo());

        history.commit(2);
        history.commit(3);
        assert_eq!(**history.current(), 3);
        assert!(history.can_undo());
        assert!(!history.can_redo());

        assert!(history.undo());
        assert_eq!(**history.current(), 2);
        assert!(history.can_undo());
        assert!(history.can_redo());
        assert!(history.undo());
        assert_eq!(**history.current(), 1);
        assert!(!history.can_undo());

        assert!(history.redo());
        assert_eq!(**history.current(), 2);
        assert!(history.redo());
        assert_eq!(**history.current(), 3);
        assert!(!history.can_redo());
        assert!(!history.redo());
        assert_eq!(**history.current(), 3);
    }

    #[test]
    fn equal_commit_is_noop() {
        let mut history = History::new(1);
        history.commit(2);
        assert_eq!(history.steps.len(), 2);
        let before = Arc::clone(history.current());

        history.commit(2);
        assert_eq!(history.steps.len(), 2);
        assert!(Arc::ptr_eq(history.current(), &before));
        history.commit_coalesced(2, "levels");
        history.end_coalesce();
        assert_eq!(history.steps.len(), 2);
        assert!(Arc::ptr_eq(history.current(), &before));

        // It does not clear redo either.
        assert!(history.undo());
        history.commit(1);
        assert_eq!(history.steps.len(), 2);
        assert!(history.can_redo());
        assert!(history.redo());
        assert_eq!(**history.current(), 2);
    }

    #[test]
    fn commit_after_undo_clears_redo() {
        let mut history = History::new(1);
        history.commit(2);
        history.commit(3);
        assert!(history.undo());
        assert!(history.undo());
        assert!(history.can_redo());

        history.commit(9);
        assert!(!history.can_redo());
        assert!(!history.redo());
        assert_eq!(**history.current(), 9);
        assert_eq!(history.steps.len(), 2);
        assert!(history.undo());
        assert_eq!(**history.current(), 1);

        // The same for a coalesced commit.
        history.commit_coalesced(5, "levels");
        assert!(!history.can_redo());
        assert_eq!(history.steps.len(), 2);
    }

    #[test]
    fn drag_collapses_to_one_step() {
        let mut history = History::new(0);
        history.commit(100);
        for value in 101..=120 {
            history.commit_coalesced(value, "levels");
            assert_eq!(**history.current(), value);
        }
        history.end_coalesce();
        assert_eq!(**history.current(), 120);
        assert_eq!(history.steps.len(), 3);

        assert!(history.undo());
        assert_eq!(**history.current(), 100);
        assert!(history.redo());
        assert_eq!(**history.current(), 120);

        // A second drag with the same tag, after the first ended, is its own
        // step.
        for value in 121..=140 {
            history.commit_coalesced(value, "levels");
        }
        history.end_coalesce();
        assert!(history.undo());
        assert_eq!(**history.current(), 120);
        assert!(history.undo());
        assert_eq!(**history.current(), 100);
    }

    #[test]
    fn different_tag_starts_new_step() {
        let mut history = History::new(0);
        history.commit_coalesced(1, "levels");
        history.commit_coalesced(2, "levels");
        history.commit_coalesced(10, "rotate");
        history.commit_coalesced(11, "rotate");
        history.end_coalesce();
        assert_eq!(history.steps.len(), 3);

        assert_eq!(**history.current(), 11);
        assert!(history.undo());
        assert_eq!(**history.current(), 2);
        assert!(history.undo());
        assert_eq!(**history.current(), 0);
        assert!(!history.undo());
    }

    #[test]
    fn undo_at_start_returns_false() {
        let mut history = History::new(7);
        assert!(!history.can_undo());
        assert!(!history.undo());
        assert_eq!(**history.current(), 7);
        assert!(!history.redo());

        history.commit(8);
        assert!(history.undo());
        assert!(!history.undo());
        assert_eq!(**history.current(), 7);
    }

    #[test]
    fn plain_commit_and_undo_close_a_drag() {
        // A plain commit in between: the next coalesced commit must not
        // replace it.
        let mut history = History::new(0);
        history.commit_coalesced(1, "levels");
        history.commit(2);
        history.commit_coalesced(3, "levels");
        assert_eq!(history.steps.len(), 4);
        assert!(history.undo());
        assert_eq!(**history.current(), 2);

        // Undo in the middle of a drag: the next value must not overwrite
        // the state undo went back to.
        let mut history = History::new(0);
        history.commit_coalesced(1, "levels");
        assert!(history.undo());
        history.commit_coalesced(2, "levels");
        assert!(history.undo());
        assert_eq!(**history.current(), 0);

        // Redo likewise.
        let mut history = History::new(0);
        history.commit(1);
        assert!(history.undo());
        history.commit_coalesced(5, "levels");
        assert!(history.undo());
        assert!(history.redo());
        history.commit_coalesced(6, "levels");
        assert!(history.undo());
        assert_eq!(**history.current(), 5);
    }

    #[test]
    fn drag_back_to_where_it_began_leaves_no_step() {
        let mut history = History::new(0);
        history.commit(1);
        history.commit_coalesced(2, "levels");
        history.commit_coalesced(3, "levels");
        history.commit_coalesced(1, "levels");
        assert_eq!(**history.current(), 1);
        history.end_coalesce();
        assert_eq!(history.steps.len(), 2);
        assert!(history.undo());
        assert_eq!(**history.current(), 0);

        // Mid-drag, coming back to the start does not end the drag.
        let mut history = History::new(0);
        history.commit_coalesced(1, "levels");
        history.commit_coalesced(0, "levels");
        assert!(!history.can_undo());
        assert!(!history.undo());
        history.commit_coalesced(4, "levels");
        history.end_coalesce();
        assert_eq!(history.steps.len(), 2);
        assert!(history.undo());
        assert_eq!(**history.current(), 0);
        assert!(!history.can_undo());
    }

    #[test]
    fn states_are_shared_not_copied() {
        let mut history = History::new(vec![1u8; 16]);
        let first = Arc::clone(history.current());
        history.commit(vec![2u8; 16]);
        assert!(history.undo());
        assert!(Arc::ptr_eq(history.current(), &first));
    }

    #[test]
    fn a_drag_that_comes_back_keeps_the_same_document() {
        let mut history = History::new(1);
        history.commit(5);
        let before = Arc::clone(history.current());
        let could_undo = history.can_undo();

        history.commit_coalesced(7, "levels");
        history.commit_coalesced(9, "levels");
        assert!(!Arc::ptr_eq(history.current(), &before));
        history.commit_coalesced(5, "levels");
        // Back at the start: already the very same document as before.
        assert!(Arc::ptr_eq(history.current(), &before));

        history.end_coalesce();
        assert!(Arc::ptr_eq(history.current(), &before));
        assert_eq!(history.can_undo(), could_undo);
        assert!(!history.can_redo());
        assert_eq!(history.steps.len(), 2);
        assert!(history.undo());
        assert_eq!(**history.current(), 1);
    }

    #[test]
    fn replace_start_swaps_the_only_step() {
        let mut history = History::new(1);
        assert!(history.replace_start(5));
        assert_eq!(**history.current(), 5);
        assert!(!history.can_undo() && !history.can_redo());
        // Not once there is more than the starting step.
        history.commit(6);
        assert!(!history.replace_start(9));
        assert_eq!(**history.current(), 6);
        assert!(history.undo());
        assert_eq!(**history.current(), 5);
    }

    #[test]
    fn replace_newest_swaps_the_newest_step_in_place() {
        let mut history = History::new(1);
        history.commit(2);
        assert!(history.replace_newest(7));
        assert_eq!(**history.current(), 7);
        assert_eq!(history.previous().map(|p| **p), Some(1));
        assert!(history.undo());
        assert_eq!(**history.current(), 1);
        // Not while an undo has left it: the newest is not the current.
        assert!(!history.replace_newest(8));
        assert!(history.redo());
        assert_eq!(**history.current(), 7);
    }

    #[test]
    fn replace_closes_an_open_drag_first() {
        let mut history = History::new(1);
        history.commit_coalesced(2, "x");
        assert!(history.replace_newest(3));
        history.commit_coalesced(4, "x");
        history.end_coalesce();
        assert!(history.undo());
        assert_eq!(**history.current(), 3);
    }
}
