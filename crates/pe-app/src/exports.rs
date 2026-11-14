//! The export queue's rules (plan, Task 16, "One export at a time"; B3,
//! B6, R2-B4).

use crate::worker::PhotoId;

/// The most exports that wait behind the running one.
pub const MAX_QUEUED: usize = 8;

/// What happens to an export asked for now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueAnswer {
    /// Nothing is running: it starts.
    Start,
    /// One from the same opening of the same photo is running: it waits
    /// its turn.
    Queue,
    /// Another opening's export is running ("Wait for the current export
    /// to finish."), or too many are waiting.
    Refuse(ExportRefusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportRefusal {
    OtherRunning,
    TooMany,
}

impl ExportRefusal {
    pub fn text(self) -> &'static str {
        match self {
            ExportRefusal::OtherRunning => "Wait for the current export to finish.",
            ExportRefusal::TooMany => "Eight exports are already waiting. Wait for some to finish.",
        }
    }
}

/// The rule. `running`: the opening whose export is running, if any;
/// `queued`: how many wait; `photo`: the opening asking. Exports queued
/// behind a running one are always from the same opening, so they share
/// its one level 0 (R2-B4); the same file opened again is a new opening.
pub fn queue_answer(running: Option<PhotoId>, queued: usize, photo: PhotoId) -> QueueAnswer {
    match running {
        None => QueueAnswer::Start,
        Some(r) if r != photo => QueueAnswer::Refuse(ExportRefusal::OtherRunning),
        Some(_) if queued >= MAX_QUEUED => QueueAnswer::Refuse(ExportRefusal::TooMany),
        Some(_) => QueueAnswer::Queue,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_queue_rules() {
        assert_eq!(queue_answer(None, 0, 7), QueueAnswer::Start);
        // The same opening: waits, up to eight.
        assert_eq!(queue_answer(Some(7), 0, 7), QueueAnswer::Queue);
        assert_eq!(queue_answer(Some(7), 7, 7), QueueAnswer::Queue);
        assert_eq!(
            queue_answer(Some(7), 8, 7),
            QueueAnswer::Refuse(ExportRefusal::TooMany)
        );
        // Another photo, or the same file opened again (a new opening).
        assert_eq!(
            queue_answer(Some(7), 0, 8),
            QueueAnswer::Refuse(ExportRefusal::OtherRunning)
        );
        assert!(
            ExportRefusal::OtherRunning
                .text()
                .starts_with("Wait for the current export")
        );
    }
}
