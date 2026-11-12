//! The few SilverFast settings the editor needs, pulled out of the XMP
//! packet by plain text search (no XML parser).
//!
//! SilverFast writes its values as attributes of one `rdf:Description`
//! element, for example `Silverfast:Negative="Yes"`. The same packet also
//! holds attributes with longer names (`Silverfast:GammaMakernotes`) and
//! escaped XML blobs that mention `GammaIn`, `FilmType` and so on, so every
//! lookup is anchored on the full `Silverfast:Name=` text.

/// What SilverFast recorded about a scan. A field is `None` when the packet
/// does not have it or its value makes no sense.
#[derive(Debug, Clone, PartialEq)]
pub struct SilverFastInfo {
    /// The scan was made from a negative.
    pub negative: Option<bool>,
    /// The gamma the samples were written with (1 for HDR RAW scans).
    pub gamma: Option<f32>,
    /// The scan is an HDR (RAW) scan.
    pub hdr_scan: Option<bool>,
    pub film_type: Option<String>,
}

const PREFIX: &str = "Silverfast:";

/// Reads the SilverFast values out of an XMP packet. `None` when the packet
/// has none of them, as in a file written by other software.
pub fn parse_silverfast_xmp(xmp: &str) -> Option<SilverFastInfo> {
    let info = SilverFastInfo {
        negative: field(xmp, "Negative").and_then(|v| yes_no(&v)),
        gamma: field(xmp, "Gamma").and_then(|v| gamma(&v)),
        hdr_scan: field(xmp, "HDRScan").and_then(|v| yes_no(&v)),
        film_type: field(xmp, "FilmType"),
    };
    let empty = info.negative.is_none()
        && info.gamma.is_none()
        && info.hdr_scan.is_none()
        && info.film_type.is_none();
    (!empty).then_some(info)
}

fn field(xmp: &str, name: &str) -> Option<String> {
    attribute(xmp, name)
        .or_else(|| element(xmp, name))
        .map(unescape)
}

/// The value of `Silverfast:name="…"`.
fn attribute<'a>(xmp: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{PREFIX}{name}=");
    for (at, _) in xmp.match_indices(&key) {
        // Part of a longer name, such as `OtherSilverfast:Gamma=`.
        if !xmp[..at]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace)
        {
            continue;
        }
        let rest = &xmp[at + key.len()..];
        let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            continue;
        };
        let rest = &rest[1..];
        if let Some(end) = rest.find(quote) {
            return Some(&rest[..end]);
        }
    }
    None
}

/// The text of `<Silverfast:name>…</Silverfast:name>`, the other way XMP
/// allows a value to be written.
fn element<'a>(xmp: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{PREFIX}{name}>");
    let close = format!("</{PREFIX}{name}>");
    let start = xmp.find(&open)? + open.len();
    let end = xmp[start..].find(&close)?;
    Some(xmp[start..start + end].trim())
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn yes_no(value: &str) -> Option<bool> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("yes") {
        Some(true)
    } else if value.eq_ignore_ascii_case("no") {
        Some(false)
    } else {
        None
    }
}

fn gamma(value: &str) -> Option<f32> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|g| g.is_finite() && *g > 0.0)
}
