//! Staged writes: content is written to a temporary file in the destination folder and then
//! moved into place, so a failure never leaves a half-written destination.

use crate::error::Result;
use std::path::{Path, PathBuf};

/// What to do when the destination already exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collision {
    /// Replace the destination; it keeps its own permissions.
    Replace,
    /// Fail and leave the existing destination untouched.
    Refuse,
}

/// Create an empty staging file named `.lumeview-*{suffix}` inside `dir`.
pub fn stage_in(dir: &Path, suffix: &str) -> Result<tempfile::NamedTempFile> {
    tempfile::Builder::new().prefix(".lumeview-").suffix(suffix).tempfile_in(dir).map_err(|e| e.to_string())
}

/// Flush `staged` to disk and move it to `dest`.
///
/// Staged files are created with mode 0600 on Unix, so afterwards the file gets the permissions
/// of the file it replaced, or what direct creation would give (0666 minus umask). Permission
/// handling is best effort and does nothing on other platforms.
pub fn publish(staged: tempfile::NamedTempFile, dest: &Path, collision: Collision) -> Result<()> {
    staged.as_file().sync_all().map_err(|e| e.to_string())?;
    let replaced = std::fs::metadata(dest).ok().map(|m| m.permissions());
    match collision {
        Collision::Replace => staged.persist(dest).map(drop).map_err(|e| e.error.to_string())?,
        Collision::Refuse => staged.persist_noclobber(dest).map(drop).map_err(|e| e.error.to_string())?,
    }
    apply_mode(dest, replaced);
    Ok(())
}

/// Publish `staged` as the first free name among `{stem}_{tag}.{ext}`, `{stem}_{tag}1.{ext}`,
/// `{stem}_{tag}2.{ext}`, … in `dir`, never replacing an existing file.
pub fn publish_numbered(
    staged: tempfile::NamedTempFile,
    dir: &Path,
    stem: &str,
    tag: &str,
    ext: &str,
) -> Result<PathBuf> {
    staged.as_file().sync_all().map_err(|e| e.to_string())?;
    let mut staged = staged;
    for index in 0u64.. {
        let number = if index == 0 { String::new() } else { index.to_string() };
        let dest = dir.join(format!("{stem}_{tag}{number}.{ext}"));
        match staged.persist_noclobber(&dest) {
            Ok(_) => {
                apply_mode(&dest, None);
                return Ok(dest);
            }
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => staged = e.file,
            Err(e) => return Err(e.error.to_string()),
        }
    }
    unreachable!()
}

#[cfg(unix)]
fn apply_mode(dest: &Path, replaced: Option<std::fs::Permissions>) {
    use std::os::unix::fs::PermissionsExt;
    let permissions = replaced.unwrap_or_else(|| {
        let umask = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| s.lines().find_map(|l| l.strip_prefix("Umask:").map(|v| v.trim().to_owned())))
            .and_then(|v| u32::from_str_radix(&v, 8).ok())
            .unwrap_or(0o022);
        std::fs::Permissions::from_mode(0o666 & !umask)
    });
    let _ = std::fs::set_permissions(dest, permissions);
}

#[cfg(not(unix))]
fn apply_mode(_dest: &Path, _replaced: Option<std::fs::Permissions>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn staged_with(dir: &Path, content: &str) -> tempfile::NamedTempFile {
        let mut file = stage_in(dir, ".tmp").unwrap();
        file.write_all(content.as_bytes()).unwrap();
        file
    }

    #[test]
    fn refuse_keeps_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("a.txt");
        std::fs::write(&dest, "old").unwrap();
        let result = publish(staged_with(dir.path(), "new"), &dest, Collision::Refuse);
        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "old");
    }

    #[test]
    fn replace_overwrites_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("a.txt");
        std::fs::write(&dest, "old").unwrap();
        publish(staged_with(dir.path(), "new"), &dest, Collision::Replace).unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "new");
    }

    #[cfg(unix)]
    #[test]
    fn replace_keeps_replaced_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("old.png");
        std::fs::write(&dest, b"x").unwrap();
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o640)).unwrap();
        publish(staged_with(dir.path(), "new"), &dest, Collision::Replace).unwrap();
        assert_eq!(std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777, 0o640);
    }

    #[cfg(unix)]
    #[test]
    fn new_file_gets_umask_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("new.png");
        publish(staged_with(dir.path(), "new"), &dest, Collision::Refuse).unwrap();
        let mode = std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777;
        assert_ne!(mode, 0o600);
        assert_eq!(mode & 0o600, 0o600);
    }

    #[test]
    fn numbered_names_have_no_gaps() {
        let dir = tempfile::tempdir().unwrap();
        let names: Vec<String> = (0..3)
            .map(|_| {
                let path =
                    publish_numbered(staged_with(dir.path(), "x"), dir.path(), "a", "rotate", "jpg").unwrap();
                path.file_name().unwrap().to_string_lossy().into_owned()
            })
            .collect();
        assert_eq!(names, ["a_rotate.jpg", "a_rotate1.jpg", "a_rotate2.jpg"]);
    }
}
