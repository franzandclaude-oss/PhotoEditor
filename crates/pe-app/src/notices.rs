//! What the top bar says about how a scan is being shown (plan, Task 13c).

use pe_engine::Notice;

/// The badge for a notice: why the scan is shown the way it is.
pub fn notice_text(n: Notice) -> &'static str {
    match n {
        Notice::AssumedSrgb => "No colour profile in this file. Showing it as sRGB.",
        Notice::AssumedGrayGamma22 => {
            "No colour profile in this file. Showing it as standard greyscale (gamma 2.2)."
        }
        // A grey raw scan is read as plain linear grey, not Adobe RGB, so
        // the sentence names neither (handover, decision 27).
        Notice::AssumedLinearAdobeRgb => {
            "Raw scan with no colour profile. Showing it as linear data."
        }
        Notice::RawNegativeNotConverted => {
            "This is a raw negative. Converting negatives arrives in a later version; \
             for now it is shown as scanned."
        }
    }
}

/// The badge shown when the film was souped.
pub const SOUPED_TEXT: &str = "Souped film";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_notice_has_text() {
        for n in [
            Notice::AssumedSrgb,
            Notice::AssumedGrayGamma22,
            Notice::AssumedLinearAdobeRgb,
            Notice::RawNegativeNotConverted,
        ] {
            let text = notice_text(n);
            assert!(!text.is_empty(), "{n:?} has no text");
            assert!(text.ends_with('.'), "{n:?}: {text}");
        }
        assert_eq!(SOUPED_TEXT, "Souped film");
    }
}
