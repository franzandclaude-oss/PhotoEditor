//! Guessing a photo's details from its file name, with the real shapes of
//! name in the sample folders.

use pe_io::{ExportMeta, FilenameGuess, parse_filename};

fn s(text: &str) -> Option<String> {
    Some(text.to_string())
}

#[test]
fn roll_film_camera_location_frame() {
    assert_eq!(
        parse_filename("22 - Kodak Kodachrome 200 - Minolta - Agonda Nico_2"),
        FilenameGuess {
            roll: s("22"),
            film_stock: s("Kodak Kodachrome 200"),
            camera: s("Minolta"),
            location: s("Agonda Nico"),
            frame: Some(2),
        }
    );
}

#[test]
fn roll_in_two_parts_and_location_in_two_parts() {
    assert_eq!(
        parse_filename("S3 - 2 - Kodak 200 - Minolta - Whitefield - Bardedas_25"),
        FilenameGuess {
            roll: s("S3 - 2"),
            film_stock: s("Kodak 200"),
            camera: s("Minolta"),
            location: s("Whitefield - Bardedas"),
            frame: Some(25),
        }
    );
}

/// A known wrong guess ("Pestwich" is a place, not a camera): the rule is
/// positional, and the user confirms what it suggests.
#[test]
fn three_parts_are_read_by_position() {
    assert_eq!(
        parse_filename("14 - Kepler 400 - Pestwich - Flower Soup 2_19"),
        FilenameGuess {
            roll: s("14"),
            film_stock: s("Kepler 400"),
            camera: s("Pestwich"),
            location: s("Flower Soup 2"),
            frame: Some(19),
        }
    );
}

#[test]
fn name_without_separators_gives_only_the_frame() {
    assert_eq!(
        parse_filename("Pokhara Red Soup_34"),
        FilenameGuess {
            frame: Some(34),
            ..FilenameGuess::default()
        }
    );
    assert_eq!(parse_filename("BAD"), FilenameGuess::default());
    assert_eq!(parse_filename(""), FilenameGuess::default());
}

#[test]
fn fewer_parts() {
    assert_eq!(
        parse_filename("7 - Ilford HP5 - Whitby_3"),
        FilenameGuess {
            roll: s("7"),
            film_stock: s("Ilford HP5"),
            camera: None,
            location: s("Whitby"),
            frame: Some(3),
        }
    );
    assert_eq!(
        parse_filename("7 - Ilford HP5"),
        FilenameGuess {
            roll: s("7"),
            film_stock: s("Ilford HP5"),
            ..FilenameGuess::default()
        }
    );
    // A frame number too long to be one is left in the name.
    assert_eq!(parse_filename("Roll_99999999999999999999").frame, None);
}

#[test]
fn empty_means_nothing_worth_writing() {
    assert!(ExportMeta::default().is_empty());
    let blank = ExportMeta {
        camera: s("   "),
        ..ExportMeta::default()
    };
    assert!(blank.is_empty());
    let set = ExportMeta {
        location: s("Whitby"),
        ..ExportMeta::default()
    };
    assert!(!set.is_empty());
}
