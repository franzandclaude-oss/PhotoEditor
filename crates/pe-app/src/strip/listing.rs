//! Which scans are in a folder, in the order people expect.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// The `*.tif` / `*.tiff` files in `folder` (any letter case), in natural
/// order. Nothing else: no subfolders, no edits files.
pub fn list_scans(folder: &Path) -> Vec<PathBuf> {
    try_list_scans(folder).unwrap_or_default()
}

/// Like [`list_scans`], but a folder that can't be read is an error, not an
/// empty list: a folder that is briefly out of reach must not empty the
/// strip.
pub fn try_list_scans(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let entries = std::fs::read_dir(folder)?;
    let mut scans: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            if !is_tiff(&path) {
                return None;
            }
            // A file, or a link to one; never a folder, whatever its name.
            // The entry's own type comes with the listing; only a link
            // needs a second look, at what it points to.
            let is_file = match entry.file_type() {
                Ok(kind) if kind.is_file() => true,
                Ok(kind) if kind.is_symlink() => path.is_file(),
                Ok(_) => false,
                // Unsure: ask the long way, as before.
                Err(_) => path.is_file(),
            };
            is_file.then_some(path)
        })
        .collect();
    scans.sort_by(|a, b| natural_cmp(&name(a), &name(b)));
    Ok(scans)
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn is_tiff(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("tif") || e.eq_ignore_ascii_case("tiff"))
}

/// Compares names as people read them: runs of digits as numbers, letters
/// without regard to case.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (da, db) = (take(&mut a), take(&mut b));
                let (ta, tb) = (da.trim_start_matches('0'), db.trim_start_matches('0'));
                // As numbers: the longer is larger, then digit by digit;
                // equal numbers with more leading zeros come after.
                let order = ta
                    .len()
                    .cmp(&tb.len())
                    .then_with(|| ta.cmp(tb))
                    .then_with(|| da.len().cmp(&db.len()));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let folded = x.to_lowercase().cmp(y.to_lowercase());
                if folded != Ordering::Equal {
                    return folded;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// The scan `step` places from `current` in `list`, if there is one.
pub fn neighbour(list: &[PathBuf], current: &Path, step: i32) -> Option<PathBuf> {
    let at = list.iter().position(|p| p == current)?;
    let to = at.checked_add_signed(step as isize)?;
    list.get(to).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn names(list: &[PathBuf]) -> Vec<String> {
        list.iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn strip_lists_only_tiffs_in_natural_order() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "a_10.tif",
            "a_2.TIF",
            "a_1.tiff",
            "x.jpg",
            "a_1.tiff.pedit",
            "notes.txt",
        ] {
            fs::write(dir.path().join(name), b"x").unwrap();
        }
        fs::create_dir(dir.path().join("sub.tif")).unwrap();
        assert_eq!(
            names(&list_scans(dir.path())),
            ["a_1.tiff", "a_2.TIF", "a_10.tif"]
        );
        assert!(list_scans(&dir.path().join("missing")).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn strip_treats_links_by_what_they_point_to() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("real.tif"), b"x").unwrap();
        fs::create_dir(dir.path().join("folder")).unwrap();
        symlink(dir.path().join("real.tif"), dir.path().join("to_file.tif")).unwrap();
        symlink(dir.path().join("folder"), dir.path().join("to_dir.tif")).unwrap();
        symlink(dir.path().join("gone.tif"), dir.path().join("broken.tif")).unwrap();
        // A link whose name is not a scan's is no scan, whatever it holds.
        symlink(dir.path().join("real.tif"), dir.path().join("to_file.jpg")).unwrap();
        assert_eq!(names(&list_scans(dir.path())), ["real.tif", "to_file.tif"]);
    }

    #[test]
    fn natural_cmp_cases() {
        assert_eq!(natural_cmp("RR_5", "RR_14"), Ordering::Less);
        assert_eq!(natural_cmp("RR_14", "RR_29"), Ordering::Less);
        assert_eq!(natural_cmp("b", "A"), Ordering::Greater);
        assert_eq!(natural_cmp("img007", "img7"), Ordering::Greater);
        assert_eq!(natural_cmp("Copy (2)", "Copy (10)"), Ordering::Less);
        assert_eq!(natural_cmp("a", "a"), Ordering::Equal);
        // Longer than any integer type: still compared as a number.
        assert_eq!(
            natural_cmp("f_99999999999999999999999", "f_100000000000000000000000"),
            Ordering::Less
        );
    }

    #[test]
    fn neighbour_stops_at_ends() {
        let list: Vec<PathBuf> = ["/s/1.tif", "/s/2.tif", "/s/3.tif"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(neighbour(&list, Path::new("/s/1.tif"), -1), None);
        assert_eq!(
            neighbour(&list, Path::new("/s/1.tif"), 1),
            Some(PathBuf::from("/s/2.tif"))
        );
        assert_eq!(
            neighbour(&list, Path::new("/s/3.tif"), -1),
            Some(PathBuf::from("/s/2.tif"))
        );
        assert_eq!(neighbour(&list, Path::new("/s/3.tif"), 1), None);
        assert_eq!(neighbour(&list, Path::new("/s/9.tif"), 1), None);
    }
}
