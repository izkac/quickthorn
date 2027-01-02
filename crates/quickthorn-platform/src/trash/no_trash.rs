//! Which folders have no Recycle Bin on Windows.
//!
//! Windows has no Recycle Bin on a network share: a UNC path or a drive letter
//! mapped to a share. The decision reads only the path and the drive type, so a
//! slow or vanished server cannot block the caller.

use std::path::Path;

use crate::drives::WINDOWS_DRIVE_REMOTE;

/// Whether `folder` is on a Windows network share, given `drive_type` — the
/// `GetDriveTypeW` value for a drive letter. A path this cannot parse counts as
/// having a trash, so nothing changes by accident.
pub(crate) fn windows_folder_has_no_trash(folder: &Path, drive_type: impl Fn(char) -> u32) -> bool {
    let Some(text) = folder.to_str() else {
        return false;
    };
    let body = match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.starts_with(r"UNC\") => return true,
        Some(rest) => rest,
        None if is_unc(text) => return true,
        None => text,
    };
    drive_letter(body).is_some_and(|letter| drive_type(letter) == WINDOWS_DRIVE_REMOTE)
}

/// `\\server\share`, with either separator; not a `\\?\` or `\\.\` device path.
fn is_unc(text: &str) -> bool {
    let mut chars = text.chars();
    let lead = (chars.next(), chars.next(), chars.next());
    matches!(lead, (Some(a), Some(b), Some(c)) if is_separator(a) && is_separator(b) && !matches!(c, '?' | '.') && !is_separator(c))
}

/// The letter of a `X:` drive path.
fn drive_letter(text: &str) -> Option<char> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(letter), Some(':')) if letter.is_ascii_alphabetic() => Some(letter),
        _ => None,
    }
}

fn is_separator(c: char) -> bool {
    matches!(c, '\\' | '/')
}

#[cfg(test)]
mod tests {
    use super::windows_folder_has_no_trash;
    use crate::drives::{
        WINDOWS_DRIVE_CDROM, WINDOWS_DRIVE_FIXED, WINDOWS_DRIVE_REMOTE, WINDOWS_DRIVE_REMOVABLE,
    };
    use std::cell::RefCell;
    use std::path::Path;

    fn fake_drive_type(letter: char) -> u32 {
        match letter.to_ascii_uppercase() {
            'C' => WINDOWS_DRIVE_FIXED,
            'E' => WINDOWS_DRIVE_REMOVABLE,
            'D' => WINDOWS_DRIVE_CDROM,
            'Z' => WINDOWS_DRIVE_REMOTE,
            _ => 0,
        }
    }

    #[test]
    fn classifies_windows_paths_by_share_and_drive_type() {
        let table = [
            (r"\\server\share\dir", true),
            (r"\\server\share", true),
            ("//server/share/dir", true),
            (r"\\?\UNC\server\share\dir", true),
            (r"Z:\dir", true),
            ("z:/dir", true),
            (r"\\?\Z:\dir", true),
            (r"C:\dir", false),
            (r"\\?\C:\dir", false),
            (r"E:\dir", false),
            (r"D:\", false),
            (r"\\.\C:\dir", false),
            ("relative\\dir", false),
            ("", false),
        ];
        for (folder, expected) in table {
            assert_eq!(
                windows_folder_has_no_trash(Path::new(folder), fake_drive_type),
                expected,
                "{folder}"
            );
        }
    }

    #[test]
    fn share_paths_do_not_query_a_drive_type() {
        let asked = RefCell::new(Vec::new());
        let lookup = |letter: char| {
            asked.borrow_mut().push(letter);
            WINDOWS_DRIVE_FIXED
        };
        assert!(windows_folder_has_no_trash(
            Path::new(r"\\server\share\dir"),
            lookup
        ));
        assert!(windows_folder_has_no_trash(
            Path::new(r"\\?\UNC\server\share"),
            lookup
        ));
        assert!(asked.borrow().is_empty());
        assert!(!windows_folder_has_no_trash(
            Path::new(r"\\?\C:\dir"),
            lookup
        ));
        assert_eq!(*asked.borrow(), vec!['C']);
    }
}
