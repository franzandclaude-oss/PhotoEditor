//! What the top bar says about how a scan is being shown (plan, Task 13c).

use crate::display_profile::FallbackReason;
use crate::worker::TileFailure;
use pe_engine::{FilmSetup, Notice};

/// The top bar's line for a scan the user marked "Raw negative" that lacks
/// SilverFast's raw markers (decision 201).
pub const RAW_NOT_MARKED_TEXT: &str = "This scan isn't marked as a linear raw scan: the conversion treats it as one, so colours may be off";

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
        // Decision 201.
        Notice::RawNegativeNotMarked => RAW_NOT_MARKED_TEXT,
    })
}

/// The badge shown when the film's own colour is meant (souped,
/// redscaled or cross-processed): it names every ticked one. Built as
/// text, not a `pe_engine::Notice`, because its words depend on the ticks
/// and it shows alongside a profile notice. `None` when none is ticked.
pub fn colour_kept_text(film: &FilmSetup) -> Option<String> {
    let names: Vec<&str> = [
        (film.souped, "souped"),
        (film.redscale, "redscaled"),
        (film.cross_processed, "cross-processed"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect();
    let (last, rest) = names.split_last()?;
    let mut list = if rest.is_empty() {
        (*last).to_string()
    } else {
        format!("{} and {last}", rest.join(", "))
    };
    if let Some(first) = list.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Some(format!(
        "{list}: colour kept as shot, no automatic correction"
    ))
}

/// What the top bar says about the open photo: its profile notice, then
/// the colour-kept badge. Both can show at once.
pub fn photo_badges(notice: Option<Notice>, film: &FilmSetup) -> Vec<String> {
    notice
        .and_then(notice_text)
        .map(String::from)
        .into_iter()
        .chain(colour_kept_text(film))
        .collect()
}

/// The badge for a raw negative whose film base was estimated (call C8):
/// it stays until the base is set another way.
pub const BASE_ESTIMATED_TEXT: &str = "No film border could be confirmed: the film base was estimated. For the best colour, pick it with the film-base eyedropper in Negative Conversion, or use the roll's setting";

/// The badge for a raw negative Auto could not measure (Task 8): it was
/// given the plain default conversion.
pub const AUTO_FAILED_TEXT: &str =
    "Auto couldn't measure this scan: set the film base with the eyedropper in Negative Conversion";

/// The badges about a raw negative's conversion, worked out from what is
/// stored, so they come back with the photo: the base was estimated, or
/// Auto could not find one (the base is still the plain default).
pub fn conversion_badges(doc: &pe_engine::EditDoc) -> Vec<String> {
    use pe_engine::BaseFrom;
    if !doc.is_raw_negative() {
        return Vec::new();
    }
    match doc.conversion.as_ref().map(|c| c.base_from) {
        Some(BaseFrom::Estimated) => vec![BASE_ESTIMATED_TEXT.to_string()],
        Some(BaseFrom::Default) => vec![AUTO_FAILED_TEXT.to_string()],
        _ => Vec::new(),
    }
}

/// The top bar's line after *Use for this roll*.
pub const ROLL_SAVED_TEXT: &str = "Saved as this roll's setting";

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
        let n = Notice::AssumedLinearAdobeRgb;
        let text = notice_text(n).expect("a notice that has a line");
        assert!(text.ends_with('.'), "{n:?}: {text}");
        // Decision 201: these words exactly, and no full stop.
        assert_eq!(
            notice_text(Notice::RawNegativeNotMarked),
            Some(
                "This scan isn't marked as a linear raw scan: the conversion treats it as one, \
                 so colours may be off"
            )
        );
        // Not news: no line in the top bar.
        assert_eq!(notice_text(Notice::AssumedSrgb), None);
        assert_eq!(notice_text(Notice::AssumedGrayGamma22), None);
    }

    fn ticks(souped: bool, redscale: bool, cross_processed: bool) -> FilmSetup {
        FilmSetup {
            souped,
            redscale,
            cross_processed,
            ..FilmSetup::default()
        }
    }

    #[test]
    fn notice_names_every_tick() {
        let tail = ": colour kept as shot, no automatic correction";
        let cases = [
            (ticks(false, false, false), None),
            (ticks(true, false, false), Some("Souped")),
            (ticks(false, true, false), Some("Redscaled")),
            (ticks(false, false, true), Some("Cross-processed")),
            (ticks(true, true, false), Some("Souped and redscaled")),
            (ticks(true, false, true), Some("Souped and cross-processed")),
            (
                ticks(false, true, true),
                Some("Redscaled and cross-processed"),
            ),
            (
                ticks(true, true, true),
                Some("Souped, redscaled and cross-processed"),
            ),
        ];
        for (film, head) in cases {
            assert_eq!(
                colour_kept_text(&film).is_some(),
                film.colour_intended(),
                "{film:?}"
            );
            assert_eq!(
                colour_kept_text(&film),
                head.map(|h| format!("{h}{tail}")),
                "{film:?}"
            );
        }
    }

    #[test]
    fn a_profile_notice_and_the_colour_kept_badge_show_together() {
        let film = ticks(true, true, false);
        let badges = photo_badges(Some(Notice::AssumedLinearAdobeRgb), &film);
        assert_eq!(badges.len(), 2);
        assert!(badges[0].starts_with("Raw scan with no colour profile"));
        assert!(badges[1].starts_with("Souped and redscaled:"));
        // Either alone.
        assert_eq!(photo_badges(None, &film).len(), 1);
        assert_eq!(
            photo_badges(
                Some(Notice::AssumedLinearAdobeRgb),
                &ticks(false, false, false)
            )
            .len(),
            1
        );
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
