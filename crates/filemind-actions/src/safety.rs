//! Filesystem safety helpers: path-traversal / symlink rejection, filename
//! collision disambiguation, BLAKE3 hashing, and shell-free shortcut creation.
//!
//! Everything here is shell-free: no `cmd`, `sh`, or `powershell` is ever
//! spawned. OS integration uses the `opener` crate or direct FFI/syscalls.

use filemind_core::{FileMindError, Result};
use std::path::{Path, PathBuf};

/// Reject paths that escape `root` via `..` traversal or that are absolute when
/// a relative path was expected. Returns the canonicalized-safe path on success.
///
/// This is a lexical check (no filesystem access required) so it is safe to call
/// before any mutation.
pub fn ensure_within_root(path: &Path, root: &Path) -> Result<PathBuf> {
    let has_parent_traversal = path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir));
    if has_parent_traversal {
        return Err(FileMindError::validation(format!(
            "Path traversal rejected (contains '..'): {:?}",
            path
        )));
    }

    // Join onto root and verify the normalized result stays within root.
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        root.join(path)
    };
    let normalized = normalize_lexically(&joined);
    let root_norm = normalize_lexically(root);
    if !normalized.starts_with(&root_norm) {
        return Err(FileMindError::validation(format!(
            "Path escapes root: {:?} (root {:?})",
            path, root
        )));
    }
    Ok(normalized)
}

/// Lexically normalize a path (resolve `.` and `..`) without touching the disk.
fn normalize_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Reject symlinks (and reparse points) so destructive operations never follow
/// a link out of the managed tree.
pub fn reject_symlink(path: &Path) -> Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(FileMindError::validation(format!(
            "Refusing to operate on symlink: {:?}",
            path
        ))),
        Ok(_) => Ok(()),
        Err(e) => Err(FileMindError::Io(e)),
    }
}

/// Disambiguate a destination path so an existing file is never overwritten.
/// `report.pdf` -> `report (1).pdf` -> `report (2).pdf`, etc.
pub fn disambiguate_destination(to: &Path) -> PathBuf {
    if !to.exists() {
        return to.to_path_buf();
    }
    let parent = to.parent().unwrap_or_else(|| Path::new(""));
    let stem = to
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let ext = to
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .unwrap_or_default();

    for n in 1..100_000 {
        let candidate_name = if ext.is_empty() {
            format!("{} ({})", stem, n)
        } else {
            format!("{} ({}).{}", stem, n, ext)
        };
        let candidate = parent.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
    }
    // Extremely unlikely fallback: append a timestamp-ish suffix.
    let fallback = format!(
        "{}_{}",
        stem,
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    );
    parent.join(if ext.is_empty() {
        fallback
    } else {
        format!("{}.{}", fallback, ext)
    })
}

/// Compute the BLAKE3 hex digest of a file's contents, or `None` if it cannot be
/// read (e.g. directories or missing files).
pub fn hash_file(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    std::io::copy(&mut file, &mut hasher).ok()?;
    Some(hasher.finalize().to_hex().to_string())
}

/// Create a shell-free shortcut/alias at `to` pointing at `from`. Tries a real
/// OS symlink first; if the platform forbids it (e.g. Windows without the
/// privilege), writes a small `.filemind-shortcut` stub file that records the
/// target path. The original `from` is never modified.
pub fn create_shortcut(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if to.exists() {
        // Never overwrite an existing destination.
        return Err(FileMindError::validation(format!(
            "Shortcut destination already exists: {:?}",
            to
        )));
    }

    let is_dir = from.symlink_metadata().map(|m| m.is_dir()).unwrap_or(false);

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(from, to)?;
        let _ = is_dir;
        return Ok(());
    }

    #[cfg(windows)]
    {
        let link_result = if is_dir {
            std::os::windows::fs::symlink_dir(from, to)
        } else {
            std::os::windows::fs::symlink_file(from, to)
        };
        if link_result.is_ok() {
            return Ok(());
        }
        // Fall through to stub creation below.
    }

    // Cross-platform fallback: write a stub that records the target.
    let stub_name = format!(
        "{}.filemind-shortcut",
        to.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "link".to_string())
    );
    let stub_path = to.with_file_name(stub_name);
    std::fs::write(&stub_path, from.to_string_lossy().as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_disambiguate_no_collision() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("report.pdf");
        assert_eq!(disambiguate_destination(&target), target);
    }

    #[test]
    fn test_disambiguate_collision() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("report.pdf");
        std::fs::write(&target, b"x").unwrap();
        let next = disambiguate_destination(&target);
        assert_eq!(next.file_name().unwrap(), "report (1).pdf");
    }

    #[test]
    fn test_traversal_rejected() {
        let root = Path::new("/safe/root");
        assert!(ensure_within_root(Path::new("../../etc/passwd"), root).is_err());
        assert!(ensure_within_root(Path::new("sub/file.txt"), root).is_ok());
    }

    #[test]
    fn test_hash_file_matches_blake3() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.txt");
        std::fs::write(&f, b"hello").unwrap();
        let h = hash_file(&f).unwrap();
        assert_eq!(h, blake3::hash(b"hello").to_hex().to_string());
    }
}
