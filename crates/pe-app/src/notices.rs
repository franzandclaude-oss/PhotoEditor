//! What the top bar says about how a scan is being shown (plan, Task 13c).

use crate::display_profile::FallbackReason;
use crate::worker::TileFailure;
use pe_engine::Notice;

/// The line for a notice: why the scan is shown the way it is. A file with
/// no colour profile that is read as plain sRGB or plain greyscale (the
/// usual case) says nothing: it isn't news (Ste, 21 November).
pub fn notice_text(n: Notice) -> Option<&'static str> {
    Some(match n {
        Notice::AssumedSrgb | Notice::AssumedGrayGamma22 => return None,
        // A grey raw scan is read as plain linear grey, not Adobe RGB, so
        // the sentence names neither (handover, decision 27).
        Notice::AssumedLinearAdobeRgb => {
            "Raw scan with no colour profile. Showing it as linear data."
        }
        Notice::RawNegativeNotConverted => {
            "This is a raw negative. Converting negatives arrives in a later version; \
             for now it is shown as scanned."
        }
    })
}

/// The badge shown when the film was souped.
pub const SOUPED_TEXT: &str = "Souped film";

/// The badge shown when the screen's own colour profile isn't used
/// (R6-M1).
pub const SCREEN_PROFILE_FALLBACK_TEXT: &str =
    "Your screen's colour profile can't be used. Showing colours as standard sRGB.";

/// The top bar's line while part of the picture couldn't be drawn.
pub fn tile_failure_text(message: &str) -> String {
    format!("Part of the picture couldn't be drawn: {message}")
}

/// What the top bar says about drawing the picture (R6-M1): the screen's
/// profile can't be used, or a tile of the photo on screen couldn't be
/// drawn in the viewer's current `generation`. One line per different
/// reason, in the order `failures` gives them.
pub fn drawing_badges(
    fell_back: Option<FallbackReason>,
    failures: &[TileFailure],
    generation: u64,
    has_photo: bool,
) -> Vec<String> {
    let mut badges: Vec<String> = fell_back
        .map(|_| SCREEN_PROFILE_FALLBACK_TEXT.to_string())
        .into_iter()
        .collect();
    let mut messages: Vec<&str> = Vec::new();
    // The window passes the viewer's list (`Viewer::tile_failures`), which
    // is always of the viewer's current generation, so the generation
    // check never drops one there; it stays as a guard for a list from
    // anywhere else, such as the worker's own.
    for failure in failures {
        if has_photo && failure.generation == generation && !messages.contains(&&*failure.message) {
            messages.push(&failure.message);
        }
    }
    badges.extend(messages.into_iter().map(tile_failure_text));
    badges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_notice_has_text() {
        for n in [
            Notice::AssumedLinearAdobeRgb,
            Notice::RawNegativeNotConverted,
        ] {
            let text = notice_text(n).expect("a notice that has a line");
            assert!(text.ends_with('.'), "{n:?}: {text}");
        }
        // Not news: no line in the top bar.
        assert_eq!(notice_text(Notice::AssumedSrgb), None);
        assert_eq!(notice_text(Notice::AssumedGrayGamma22), None);
        assert_eq!(SOUPED_TEXT, "Souped film");
    }

    fn failure(generation: u64, tx: u32, message: &str) -> TileFailure {
        TileFailure {
            stream: crate::before_after::Stream::After,
            generation,
            id: pe_engine::TileId {
                level: 0,
                tx,
                ty: 0,
            },
            kind: crate::worker::TileFailureKind::Deterministic,
            message: message.into(),
        }
    }

    #[test]
    fn an_old_generation_failure_is_dropped() {
        let failures = [failure(3, 0, "Old."), failure(4, 1, "New.")];
        assert_eq!(
            drawing_badges(None, &failures, 4, true),
            vec!["Part of the picture couldn't be drawn: New.".to_string()]
        );
    }

    #[test]
    fn two_tiles_with_one_message_give_one_line() {
        let failures = [
            failure(4, 0, "Same."),
            failure(4, 1, "Same."),
            failure(4, 2, "Other."),
        ];
        assert_eq!(
            drawing_badges(None, &failures, 4, true),
            vec![
                "Part of the picture couldn't be drawn: Same.".to_string(),
                "Part of the picture couldn't be drawn: Other.".to_string(),
            ]
        );
    }

    #[test]
    fn with_no_photo_the_tile_lines_go_but_the_profile_badge_stays() {
        let failures = [failure(4, 0, "Gone.")];
        let fell_back = Some(FallbackReason::CantDrawTiles);
        assert_eq!(
            drawing_badges(fell_back, &failures, 4, false),
            vec![SCREEN_PROFILE_FALLBACK_TEXT.to_string()]
        );
        assert_eq!(
            drawing_badges(fell_back, &failures, 4, true),
            vec![
                SCREEN_PROFILE_FALLBACK_TEXT.to_string(),
                "Part of the picture couldn't be drawn: Gone.".to_string(),
            ]
        );
    }
}
