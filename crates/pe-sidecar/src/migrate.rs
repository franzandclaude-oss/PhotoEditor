//! Bringing the stored form of an older sidecar up to the current one.
//!
//! There has only ever been version 1, so nothing is changed yet; the
//! dispatch is here so that version 2 has a place to put its step.

use crate::format::FORMAT_VERSION;
use serde_json::Value;

/// `edit` as the current version would have written it, given that version
/// `from` wrote it. `None` if there is no such version to upgrade from.
///
/// The caller has already refused anything newer than [`FORMAT_VERSION`].
pub(crate) fn upgrade(mut edit: Value, from: u32) -> Option<Value> {
    if from == 0 || from > FORMAT_VERSION {
        return None;
    }
    // One step per version: `if version == 1 { …; version = 2; }` and so on.
    let version = from;
    if version != FORMAT_VERSION {
        return None;
    }
    if let Some(fields) = edit.as_object_mut() {
        fields.insert("format_version".into(), Value::from(FORMAT_VERSION));
    }
    Some(edit)
}
