//! The versions of a photo, in the top bar (plan, Task 14): switch between
//! them, make a new one, rename one, delete one.

/// The name offered for a new version: "Version N", where N is one more
/// than the number of versions, or the next number not already used.
pub fn default_version_name(names: &[&str]) -> String {
    (names.len() + 1..)
        .map(|n| format!("Version {n}"))
        .find(|name| !names.contains(&name.as_str()))
        .unwrap_or_default()
}

/// Whether `text` can be used as a name: something is left once trimmed.
pub fn usable(text: &str) -> bool {
    !text.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_version_is_named_after_the_count() {
        assert_eq!(default_version_name(&["Original"]), "Version 2");
        assert_eq!(default_version_name(&["Original", "B&W"]), "Version 3");
    }

    #[test]
    fn a_name_already_used_is_skipped() {
        assert_eq!(
            default_version_name(&["Original", "Version 3", "Version 4"]),
            "Version 5"
        );
    }

    #[test]
    fn a_name_needs_more_than_spaces() {
        assert!(usable("B&W"));
        assert!(usable("  warm  "));
        assert!(!usable(""));
        assert!(!usable("   "));
    }
}
