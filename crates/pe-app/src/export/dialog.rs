//! The export dialog's own rules (plan, Task 16), apart from its drawing.

use pe_io::{ExportMeta, FilenameGuess};

/// The details the dialog starts with: those stored with the photo's
/// edits, else those remembered for its folder, field by field. If all four
/// are still empty, a guess from the file name fills what it can, and the
/// flag says so, to be labelled "Suggested from the file name".
pub fn initial_meta(
    sidecar_meta: &ExportMeta,
    folder: &ExportMeta,
    guess: &FilenameGuess,
) -> (ExportMeta, bool) {
    let pick = |a: &Option<String>, b: &Option<String>| {
        a.clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| b.clone().filter(|s| !s.trim().is_empty()))
    };
    let meta = ExportMeta {
        film_stock: pick(&sidecar_meta.film_stock, &folder.film_stock),
        camera: pick(&sidecar_meta.camera, &folder.camera),
        location: pick(&sidecar_meta.location, &folder.location),
        copyright: pick(&sidecar_meta.copyright, &folder.copyright),
    };
    if !meta.is_empty() {
        return (meta, false);
    }
    let guessed = ExportMeta {
        film_stock: guess.film_stock.clone(),
        camera: guess.camera.clone(),
        location: guess.location.clone(),
        copyright: None,
    };
    let used = !guessed.is_empty();
    (guessed, used)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(film: Option<&str>, camera: Option<&str>, copyright: Option<&str>) -> ExportMeta {
        ExportMeta {
            film_stock: film.map(Into::into),
            camera: camera.map(Into::into),
            location: None,
            copyright: copyright.map(Into::into),
        }
    }

    #[test]
    fn initial_meta_precedence() {
        let guess = FilenameGuess {
            film_stock: Some("Kodak 200".into()),
            camera: Some("Minolta".into()),
            location: Some("Goa".into()),
            ..FilenameGuess::default()
        };
        let sidecar = meta(Some("Portra 400"), None, None);
        let folder = meta(Some("Gold 200"), Some("Nikon FM2"), Some("© Ste"));

        // The photo's own details win, then the folder's, field by field;
        // the guess is not used once anything is set.
        let (got, guessed) = initial_meta(&sidecar, &folder, &guess);
        assert_eq!(
            got,
            meta(Some("Portra 400"), Some("Nikon FM2"), Some("© Ste"))
        );
        assert!(!guessed);

        // Nothing stored anywhere: the guess.
        let empty = ExportMeta::default();
        let (got, guessed) = initial_meta(&empty, &empty, &guess);
        assert_eq!(got.film_stock.as_deref(), Some("Kodak 200"));
        assert_eq!(got.location.as_deref(), Some("Goa"));
        assert!(guessed);

        // Nothing to guess either.
        let (got, guessed) = initial_meta(&empty, &empty, &FilenameGuess::default());
        assert!(got.is_empty());
        assert!(!guessed);

        // Blank text counts as nothing.
        let blank = meta(Some("  "), None, None);
        let (_, guessed) = initial_meta(&blank, &empty, &guess);
        assert!(guessed);
    }
}
