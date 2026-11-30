//! The film setup panel (plan, Task 14; in the right-hand panel, closed to
//! start with, since Task 11): what the scan is (scan type, film, and the
//! souped, redscale and cross-processed ticks) and the colour profile its
//! numbers are read with.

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

/// The three ticks the panel offers side by side; any number can be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Souped,
    Redscale,
    CrossProcessed,
}

/// The ticks in the order they are drawn, with their labels.
pub const TICKS: [(Tick, &str); 3] = [
    (Tick::Souped, "Souped"),
    (Tick::Redscale, "Redscale"),
    (Tick::CrossProcessed, "Cross-processed"),
];

impl Tick {
    pub fn get(self, film: &pe_engine::FilmSetup) -> bool {
        match self {
            Tick::Souped => film.souped,
            Tick::Redscale => film.redscale,
            Tick::CrossProcessed => film.cross_processed,
        }
    }

    pub fn set(self, film: &mut pe_engine::FilmSetup, on: bool) {
        match self {
            Tick::Souped => film.souped = on,
            Tick::Redscale => film.redscale = on,
            Tick::CrossProcessed => film.cross_processed = on,
        }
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
    Tick(Tick, bool),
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
                ui.horizontal_wrapped(|ui| {
                    for (tick, label) in TICKS {
                        let mut on = tick.get(&view.film);
                        if ui.checkbox(&mut on, label).changed() {
                            change = Some(FilmSetupChange::Tick(tick, on));
                        }
                    }
                });
                ui.end_row();
            });

        // A raw negative has no input profile: the conversion reads the
        // scanner's own values whatever profile is embedded (A4, C12), so
        // there is no choice to offer.
        if view.film.scan_type == ScanType::RawNegative {
            return;
        }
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
    fn film_setup_offers_three_ticks() {
        let labels: Vec<&str> = TICKS.iter().map(|(_, l)| *l).collect();
        assert_eq!(labels, ["Souped", "Redscale", "Cross-processed"]);
        // Each tick changes only its own flag; more than one can be on.
        let mut film = pe_engine::FilmSetup::default();
        for (tick, _) in TICKS {
            assert!(!tick.get(&film));
            tick.set(&mut film, true);
            assert!(tick.get(&film));
        }
        assert!(film.souped && film.redscale && film.cross_processed);
        Tick::Redscale.set(&mut film, false);
        assert!(film.souped && !film.redscale && film.cross_processed);
    }

    /// The panel drawn for real: a click on a tick's label gives that
    /// tick's change, and only that one.
    #[test]
    fn clicking_a_drawn_tick_gives_its_change() {
        use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, Vec2};
        let view = FilmSetupView {
            film: pe_engine::FilmSetup::default(),
            profile: InputProfileChoice::Auto,
            auto: None,
            gray: false,
            editable: true,
        };
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut frame = |events: Vec<Event>| {
            time += 0.05;
            let input = egui::RawInput {
                events,
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 400.0))),
                ..Default::default()
            };
            let mut change = None;
            let out = ctx.run_ui(input, |ui| change = film_setup_ui(ui, &view));
            // Where each label's text was drawn.
            let mut labels = Vec::new();
            for clipped in &out.shapes {
                if let egui::epaint::Shape::Text(text) = &clipped.shape {
                    labels.push((text.galley.text().to_string(), text.visual_bounding_rect()));
                }
            }
            out.drop_without_applying_deltas();
            (change, labels)
        };
        let (change, labels) = frame(Vec::new());
        assert!(change.is_none());
        for (tick, label) in TICKS {
            let at = labels
                .iter()
                .find(|(text, _)| text == label)
                .unwrap_or_else(|| panic!("{label} not drawn: {labels:?}"))
                .1
                .center();
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            frame(vec![Event::PointerMoved(at)]);
            frame(vec![button(true)]);
            let (change, _) = frame(vec![button(false)]);
            assert!(
                matches!(change, Some(FilmSetupChange::Tick(t, true)) if t == tick),
                "{label}"
            );
        }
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
