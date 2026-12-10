//! Portable path resolution for FileMind

use crate::error::{FileMindError, Result};
use std::path::{Path, PathBuf};

/// Resolved portable paths for the application
#[derive(Debug, Clone)]
pub struct PortablePaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub models_dir: PathBuf,
    pub config_path: PathBuf,
    pub logs_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub is_portable: bool,
}

impl PortablePaths {
    /// Resolve paths based on portable mode
    pub fn resolve(portable: bool) -> Self {
        if portable {
            Self::resolve_portable()
        } else {
            Self::resolve_system()
        }
    }

    /// Resolve paths for portable mode (USB/stick)
    fn resolve_portable() -> Self {
        // In portable mode, everything lives next to the executable
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));

        let data_dir = exe_dir.join("data");
        let models_dir = data_dir.join("models");
        let logs_dir = data_dir.join("logs");
        let cache_dir = data_dir.join("cache");

        Self {
            data_dir: data_dir.clone(),
            db_path: data_dir.join("filemind.db"),
            models_dir,
            config_path: data_dir.join("config.toml"),
            logs_dir,
            cache_dir,
            is_portable: true,
        }
    }

    /// Resolve paths for system installation
    fn resolve_system() -> Self {
        let data_dir = dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("FileMind");

        let models_dir = data_dir.join("models");
        let logs_dir = data_dir.join("logs");
        let cache_dir = data_dir.join("cache");

        Self {
            data_dir: data_dir.clone(),
            db_path: data_dir.join("filemind.db"),
            models_dir,
            config_path: data_dir.join("config.toml"),
            logs_dir,
            cache_dir,
            is_portable: false,
        }
    }

    /// Ensure all directories exist
    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [
            &self.data_dir,
            &self.models_dir,
            &self.logs_dir,
            &self.cache_dir,
        ] {
            std::fs::create_dir_all(dir).map_err(FileMindError::Io)?;
        }
        Ok(())
    }

    /// Convert absolute path to volume-relative path
    /// Returns (volume_id, relative_path)
    pub fn to_volume_relative(&self, abs_path: &Path) -> Result<(String, String)> {
        // On Windows, volume ID is the drive letter (e.g., "C:")
        // On Unix, we use the filesystem UUID or device ID
        #[cfg(windows)]
        {
            let path_str = abs_path.to_string_lossy();
            if path_str.len() >= 2 {
                let volume_id = &path_str[..2]; // "C:"
                let rel_path = if path_str.len() > 2 {
                    &path_str[3..] // Skip "C:\"
                } else {
                    ""
                };
                Ok((volume_id.to_string(), rel_path.to_string()))
            } else {
                Err(FileMindError::path_resolution("Invalid Windows path"))
            }
        }
        #[cfg(not(windows))]
        {
            // On Unix, use the mount point as volume ID
            use std::os::unix::fs::MetadataExt;
            let meta = std::fs::metadata(abs_path).map_err(FileMindError::Io)?;
            let device_id = meta.dev();
            let volume_id = format!("dev:{:x}", device_id);

            // Find the mount point to compute relative path
            let mount_point = find_mount_point(abs_path)?;
            let rel_path = abs_path
                .strip_prefix(&mount_point)
                .map_err(|_| FileMindError::path_resolution("Path not under mount point"))?
                .to_string_lossy()
                .to_string();

            Ok((volume_id, rel_path))
        }
    }

    /// Resolve volume-relative path back to absolute path
    pub fn from_volume_relative(&self, volume_id: &str, rel_path: &str) -> Result<PathBuf> {
        #[cfg(windows)]
        {
            // volume_id is like "C:"
            let abs_path = PathBuf::from(volume_id).join(rel_path);
            Ok(abs_path)
        }
        #[cfg(not(windows))]
        {
            // volume_id is like "dev:801"
            // We need to find the mount point for this device
            let mount_point = find_mount_point_by_device(volume_id)?;
            Ok(mount_point.join(rel_path))
        }
    }
}

/// Find the mount point for a given path (Unix only)
#[cfg(not(windows))]
fn find_mount_point(path: &Path) -> Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;

    let target_dev = std::fs::metadata(path).map_err(FileMindError::Io)?.dev();
    let mut current = path.to_path_buf();

    loop {
        let meta = std::fs::metadata(&current).map_err(FileMindError::Io)?;
        if meta.dev() != target_dev {
            // We crossed a mount point, parent is the mount point
            return Ok(current.parent().unwrap_or(&current).to_path_buf());
        }
        if !current.pop() {
            break;
        }
    }

    Ok(PathBuf::from("/"))
}

/// Find mount point by device ID (Unix only)
#[cfg(not(windows))]
fn find_mount_point_by_device(device_id: &str) -> Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    // Parse device ID from "dev:801" format
    let dev_str = device_id.strip_prefix("dev:").unwrap_or(device_id);
    let target_dev = u64::from_str_radix(dev_str, 16)
        .map_err(|_| FileMindError::path_resolution("Invalid device ID"))?;

    // Read /proc/mounts to find mount point for device
    let mounts = std::fs::read_to_string("/proc/mounts").map_err(FileMindError::Io)?;
    for line in mounts.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 3 {
            // Check if this mount point has the target device
            if let Ok(meta) = std::fs::metadata(parts[1]) {
                if meta.dev() == target_dev {
                    return Ok(PathBuf::from(parts[1]));
                }
            }
        }
    }

    Err(FileMindError::path_resolution(
        "Mount point not found for device",
    ))
}
