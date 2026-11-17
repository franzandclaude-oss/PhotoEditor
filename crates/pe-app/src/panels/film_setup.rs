//! The film setup panel (plan, Task 14; in the right-hand panel, closed to
//! start with, since Task 11): what the scan is (scan type, film,
//! souped) and the colour profile its numbers are read with.

use pe_engine::{FilmKind, InputProfileChoice, ScanType};

/// The input profiles offered for a scan: only those of the right kind
/// (grey or colour), so an unusable choice can't be made from the list.
pub fn offered_profiles(gray: bool) -> &'static [InputProfileChoice] {
    use InputProfileChoice::*;
    if gray {
        &[Auto, GrayGamma22]
    } else {
        &[Auto, Srgb, AdobeRgb, LinearAdobeRgb]
    }
}

pub fn scan_type_label(t: ScanType) -> &'static str {
    match t {
        ScanType::DevelopedPositive => "Positive, ready to view",
        ScanType::RawNegative => "Raw negative",
        ScanType::RawPositive => "Raw positive",
    }
}

pub fn film_label(f: FilmKind) -> &'static str {
    match f {
        FilmKind::ColourNegative => "Colour negative",
        FilmKind::BwNegative => "Black-and-white negative",
        FilmKind::Slide => "Slide",
    }
}

/// How a choice is named in the list. `auto`: the description of the
/// profile Auto gives this scan, when it is known.
pub fn profile_label(choice: &InputProfileChoice, auto: Option<&str>) -> String {
    match choice {
        InputProfileChoice::Auto => match auto {
            Some(auto) => format!("Auto ({auto})"),
            None => "Auto".into(),
        },
        InputProfileChoice::Srgb => "sRGB".into(),
        InputProfileChoice::AdobeRgb => "Adobe RGB".into(),
        InputProfileChoice::GrayGamma22 => "Greyscale, gamma 2.2".into(),
        InputProfileChoice::LinearAdobeRgb => "Linear (Adobe RGB colours)".into(),
        InputProfileChoice::Custom { name, .. } => name.clone(),
    }
}

/// What the panel shows, read from the open photo.
pub struct FilmSetupView {
    pub film: pe_engine::FilmSetup,
    pub profile: InputProfileChoice,
    /// The description of the profile in use, when the choice is Auto.
    pub auto: Option<String>,
    pub gray: bool,
    pub editable: bool,
}

/// What the user changed in the panel.
pub enum FilmSetupChange {
    ScanType(ScanType),
    Film(FilmKind),
    Souped(bool),
    Profile(InputProfileChoice),
    /// *From file…*: pick a profile file.
    ProfileFromFile,
}

/// Draws the panel's controls. Returns what was changed, if anything.
pub fn film_setup_ui(ui: &mut eframe::egui::Ui, view: &FilmSetupView) -> Option<FilmSetupChange> {
    use eframe::egui::{self, ComboBox};
    let mut change = None;
    ui.add_enabled_ui(view.editable, |ui| {
        egui::Grid::new("film_setup")
            .num_columns(2)
            .spacing([8.0, 6.0])
            .show(ui, |ui| {
                ui.label("Scan");
                ComboBox::from_id_salt("scan_type")
                    .selected_text(scan_type_label(view.film.scan_type))
                    .show_ui(ui, |ui| {
                        for t in [
                            ScanType::DevelopedPositive,
                            ScanType::RawNegative,
                            ScanType::RawPositive,
                        ] {
                            if ui
                                .selectable_label(t == view.film.scan_type, scan_type_label(t))
                                .clicked()
                                && t != view.film.scan_type
                            {
                                change = Some(FilmSetupChange::ScanType(t));
                            }
                        }
                    });
                ui.end_row();

                ui.label("Film");
                ComboBox::from_id_salt("film")
                    .selected_text(film_label(view.film.film))
                    .show_ui(ui, |ui| {
                        for f in [
                            FilmKind::ColourNegative,
                            FilmKind::BwNegative,
                            FilmKind::Slide,
                        ] {
                            if ui
                                .selectable_label(f == view.film.film, film_label(f))
                                .clicked()
                                && f != view.film.film
                            {
                                change = Some(FilmSetupChange::Film(f));
                            }
                        }
                    });
                ui.end_row();

                ui.label("");
                let mut souped = view.film.souped;
                if ui.checkbox(&mut souped, "Souped film").changed() {
                    change = Some(FilmSetupChange::Souped(souped));
                }
                ui.end_row();
            });

        ui.add_space(8.0);
        ui.label("Colour profile of the scan");
        let auto = view.auto.as_deref();
        ComboBox::from_id_salt("input_profile")
            .selected_text(profile_label(&view.profile, auto))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                let offered = offered_profiles(view.gray);
                let custom = matches!(view.profile, InputProfileChoice::Custom { .. });
                let current = custom.then_some(&view.profile);
                for choice in offered.iter().chain(current) {
                    if ui
                        .selectable_label(*choice == view.profile, profile_label(choice, auto))
                        .clicked()
                        && *choice != view.profile
                    {
                        change = Some(FilmSetupChange::Profile(choice.clone()));
                    }
                }
            });
        if ui.button("From file…").clicked() {
            change = Some(FilmSetupChange::ProfileFromFile);
        }
    });
    change
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_engine::{EditDoc, resolve_input_profile};
    use pe_io::{Channels, ScanMeta};

    fn meta() -> ScanMeta {
        ScanMeta {
            icc: None,
            xmp: None,
            silverfast: None,
            dpi: None,
            software: None,
        }
    }

    #[test]
    fn only_profiles_that_suit_the_scan_are_offered() {
        for (gray, channels) in [(true, Channels::Gray), (false, Channels::Rgb)] {
            let offered = offered_profiles(gray);
            assert_eq!(offered.first(), Some(&InputProfileChoice::Auto));
            for choice in offered {
                let doc = EditDoc {
                    input_profile: choice.clone(),
                    ..EditDoc::default()
                };
                assert!(
                    resolve_input_profile(&meta(), channels, &doc).is_ok(),
                    "{choice:?} offered for {channels:?}"
                );
            }
        }
        assert_eq!(
            offered_profiles(true),
            [InputProfileChoice::Auto, InputProfileChoice::GrayGamma22]
        );
        assert_eq!(
            offered_profiles(false),
            [
                InputProfileChoice::Auto,
                InputProfileChoice::Srgb,
                InputProfileChoice::AdobeRgb,
                InputProfileChoice::LinearAdobeRgb,
            ]
        );
    }

    #[test]
    fn every_choice_has_a_name() {
        for t in [
            ScanType::DevelopedPositive,
            ScanType::RawNegative,
            ScanType::RawPositive,
        ] {
            assert!(!scan_type_label(t).is_empty(), "{t:?}");
        }
        for f in [
            FilmKind::ColourNegative,
            FilmKind::BwNegative,
            FilmKind::Slide,
        ] {
            assert!(!film_label(f).is_empty(), "{f:?}");
        }
        assert_eq!(
            profile_label(&InputProfileChoice::Auto, Some("sRGB IEC61966-2.1")),
            "Auto (sRGB IEC61966-2.1)"
        );
        assert_eq!(profile_label(&InputProfileChoice::Auto, None), "Auto");
        let custom = InputProfileChoice::Custom {
            name: "Epson V600".into(),
            icc_base64: "".into(),
        };
        assert_eq!(profile_label(&custom, None), "Epson V600");
        for choice in offered_profiles(false).iter().chain(offered_profiles(true)) {
            assert!(!profile_label(choice, None).is_empty(), "{choice:?}");
        }
    }
}
