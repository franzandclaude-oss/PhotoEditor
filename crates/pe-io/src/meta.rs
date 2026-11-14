//! The details written into an exported file (film, camera, place,
//! copyright), and a guess at them from the scan's file name.

use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// What the user wants recorded in exported files. Stored in the sidecar,
/// so the names of the fields are part of that file's format; a field that
/// is missing there is simply not set.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportMeta {
    pub film_stock: Option<String>,
    pub camera: Option<String>,
    pub location: Option<String>,
    pub copyright: Option<String>,
}

/// The longest text written for one field, in bytes. Far more than a film,
/// a camera, a place or a copyright line needs; it keeps the details inside
/// the one segment of a JPEG that each kind of block must fit in.
pub(crate) const MAX_FIELD_BYTES: usize = 1500;

/// A field's text as it is written, if it says anything: control characters
/// (and the two code points XML forbids) become spaces, the ends are
/// trimmed, and what is left is cut to [`MAX_FIELD_BYTES`].
pub(crate) fn set(field: &Option<String>) -> Option<String> {
    let clean: String = field
        .as_deref()?
        .chars()
        .map(|c| match c {
            c if c.is_control() => ' ',
            '\u{fffe}' | '\u{ffff}' => ' ',
            c => c,
        })
        .collect();
    let clean = clean.trim();
    let mut end = clean.len().min(MAX_FIELD_BYTES);
    while !clean.is_char_boundary(end) {
        end -= 1;
    }
    let cut = clean[..end].trim_end();
    (!cut.is_empty()).then(|| cut.to_string())
}

impl ExportMeta {
    /// Nothing is set, so nothing is written to the file.
    pub fn is_empty(&self) -> bool {
        [
            &self.film_stock,
            &self.camera,
            &self.location,
            &self.copyright,
        ]
        .into_iter()
        .all(|field| set(field).is_none())
    }
}

/// `text` (already cleaned by [`set`]) as it may stand inside XML.
fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// The XMP packet for `meta`, holding only the fields that are set:
/// copyright as `dc:rights`, the film as `dc:subject` and as
/// `dc:description` ("Film: …"), the camera as `tiff:Model`, the place as
/// `Iptc4xmpCore:Location`.
pub fn build_xmp(meta: &ExportMeta) -> String {
    let mut body = String::new();
    // Writing to a String cannot fail.
    if let Some(rights) = set(&meta.copyright) {
        let _ = writeln!(
            body,
            "   <dc:rights><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:rights>",
            xml_escape(&rights)
        );
    }
    if let Some(film) = set(&meta.film_stock) {
        let film = xml_escape(&film);
        let _ = writeln!(
            body,
            "   <dc:subject><rdf:Bag><rdf:li>{film}</rdf:li></rdf:Bag></dc:subject>"
        );
        let _ = writeln!(
            body,
            "   <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">Film: {film}</rdf:li></rdf:Alt></dc:description>"
        );
    }
    if let Some(camera) = set(&meta.camera) {
        let _ = writeln!(body, "   <tiff:Model>{}</tiff:Model>", xml_escape(&camera));
    }
    if let Some(place) = set(&meta.location) {
        let _ = writeln!(
            body,
            "   <Iptc4xmpCore:Location>{}</Iptc4xmpCore:Location>",
            xml_escape(&place)
        );
    }
    format!(
        concat!(
            "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n",
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n",
            " <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n",
            "  <rdf:Description rdf:about=\"\"\n",
            "    xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n",
            "    xmlns:tiff=\"http://ns.adobe.com/tiff/1.0/\"\n",
            "    xmlns:Iptc4xmpCore=\"http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/\">\n",
            "{}",
            "  </rdf:Description>\n",
            " </rdf:RDF>\n",
            "</x:xmpmeta>\n",
            "<?xpacket end=\"w\"?>"
        ),
        body
    )
}

/// What a scan's file name suggests about the photo. Suggestions only: the
/// user confirms them, and wrong guesses on irregular names are expected.
#[derive(Debug, PartialEq, Eq, Default)]
pub struct FilenameGuess {
    pub roll: Option<String>,
    pub film_stock: Option<String>,
    pub camera: Option<String>,
    pub location: Option<String>,
    pub frame: Option<u32>,
}

/// Reads a file name (without its extension) of the shape
/// `roll - film - camera - place_frame`.
///
/// A trailing `_<digits>` is the frame. The rest is split on `" - "`.
/// Leading parts that are all digits or at most 3 characters long are the
/// roll. Of what remains: three or more parts are film, camera and place
/// (the rest joined again); two are film and place; one is the film. A name
/// with no `" - "` gives only the frame.
pub fn parse_filename(stem: &str) -> FilenameGuess {
    const SEP: &str = " - ";
    let mut guess = FilenameGuess::default();

    let mut rest = stem;
    if let Some((before, digits)) = stem.rsplit_once('_') {
        let is_number = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
        if let Some(frame) = is_number.then(|| digits.parse().ok()).flatten() {
            guess.frame = Some(frame);
            rest = before;
        }
    }
    if !rest.contains(SEP) {
        return guess;
    }

    let parts: Vec<&str> = rest.split(SEP).map(str::trim).collect();
    let is_roll_part = |part: &str| {
        !part.is_empty() && (part.bytes().all(|b| b.is_ascii_digit()) || part.chars().count() <= 3)
    };
    let roll_len = parts.iter().take_while(|part| is_roll_part(part)).count();
    let (roll, named) = parts.split_at(roll_len);
    let text = |parts: &[&str]| Some(parts.join(SEP)).filter(|s| !s.is_empty());

    guess.roll = text(roll);
    match named {
        [] => {}
        [film] => guess.film_stock = text(&[film]),
        [film, place] => {
            guess.film_stock = text(&[film]);
            guess.location = text(&[place]);
        }
        [film, camera, place @ ..] => {
            guess.film_stock = text(&[film]);
            guess.camera = text(&[camera]);
            guess.location = text(place);
        }
    }
    guess
}
