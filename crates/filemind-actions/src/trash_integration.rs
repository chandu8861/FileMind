//! Trash Integration - Safe file deletion with OS trash support

use filemind_core::{FileMindError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tracing::{info, warn};
use trash;

/// Result of a trash operation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrashResult {
    pub trash_id: String,
    pub original_path: PathBuf,
    pub trash_path: Option<PathBuf>,
    pub size: i64,
    pub trashed_at: chrono::DateTime<chrono::Utc>,
    pub success: bool,
    pub error_message: Option<String>,
}

/// Trash entry metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrashEntry {
    pub id: String,
    pub original_path: PathBuf,
    pub trash_path: PathBuf,
    pub size: i64,
    pub trashed_at: chrono::DateTime<chrono::Utc>,
    pub mime_type: Option<String>,
    pub metadata: HashMap<String, String>,
}

/// Trash manager for safe file deletion
pub struct TrashManager {
    entries: Arc<Mutex<HashMap<String, TrashEntry>>>,
    trash_dir: PathBuf,
    max_size_bytes: u64,
    max_age_days: u32,
}

impl TrashManager {
    pub fn new() -> Self {
        // Use system trash directory or create our own
        let trash_dir = dirs::data_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("filemind")
            .join("trash");

        Self {
            entries: Arc::new(Mutex::new(HashMap::new())),
            trash_dir,
            max_size_bytes: 10 * 1024 * 1024 * 1024, // 10 GB
            max_age_days: 30,
        }
    }

    pub fn with_config(trash_dir: PathBuf, max_size_bytes: u64, max_age_days: u32) -> Self {
        Self {
            entries: Arc::new(Mutex::new(HashMap::new())),
            trash_dir,
            max_size_bytes,
            max_age_days,
        }
    }

    /// Move files to trash
    pub async fn trash(&self, paths: Vec<PathBuf>) -> Result<Vec<TrashResult>> {
        let mut results = Vec::new();

        for path in paths {
            let result = self.trash_single(&path).await;
            results.push(result);
        }

        // Check quota after trashing
        self.enforce_quota().await?;

        Ok(results)
    }

    /// Move a single file/directory to trash
    async fn trash_single(&self, path: &Path) -> TrashResult {
        let trash_id = format!("trash_{}", uuid::Uuid::new_v4());
        let trashed_at = chrono::Utc::now();

        // Never trash a symlink: that could delete the link target's data or act
        // outside the managed tree.
        if let Ok(sym_meta) = tokio::fs::symlink_metadata(path).await {
            if sym_meta.file_type().is_symlink() {
                return TrashResult {
                    trash_id,
                    original_path: path.to_path_buf(),
                    trash_path: None,
                    size: 0,
                    trashed_at,
                    success: false,
                    error_message: Some(format!(
                        "Refusing to trash symlink: {:?}",
                        path
                    )),
                };
            }
        }

        // Get file info before trashing
        let metadata = match tokio::fs::metadata(path).await {
            Ok(m) => m,
            Err(e) => {
                return TrashResult {
                    trash_id,
                    original_path: path.to_path_buf(),
                    trash_path: None,
                    size: 0,
                    trashed_at,
                    success: false,
                    error_message: Some(format!("Failed to get metadata: {}", e)),
                };
            }
        };

        let size = metadata.len() as i64;

        // Ensure trash directory exists
        if let Err(e) = tokio::fs::create_dir_all(&self.trash_dir).await {
            return TrashResult {
                trash_id,
                original_path: path.to_path_buf(),
                trash_path: None,
                size,
                trashed_at,
                success: false,
                error_message: Some(format!("Failed to create trash directory: {}", e)),
            };
        }

        // Generate unique trash path
        let file_name = path.file_name().unwrap_or_default();
        let trash_path = self.trash_dir.join(&trash_id).join(file_name);

        // Create subdirectory for this trash operation
        if let Err(e) = tokio::fs::create_dir_all(trash_path.parent().unwrap()).await {
            return TrashResult {
                trash_id,
                original_path: path.to_path_buf(),
                trash_path: None,
                size,
                trashed_at,
                success: false,
                error_message: Some(format!("Failed to create trash subdirectory: {}", e)),
            };
        }

        // Try to use system trash first
        let success = match trash::delete(path) {
            Ok(_) => {
                // System trash succeeded - try to find where it went
                // Note: trash crate doesn't tell us the destination
                true
            }
            Err(_) => {
                // Fallback: move to our trash directory
                match self.move_to_trash_dir(path, &trash_path).await {
                    Ok(_) => true,
                    Err(e) => {
                        return TrashResult {
                            trash_id,
                            original_path: path.to_path_buf(),
                            trash_path: None,
                            size,
                            trashed_at,
                            success: false,
                            error_message: Some(format!("Failed to move to trash: {}", e)),
                        };
                    }
                }
            }
        };

        let entry = TrashEntry {
            id: trash_id.clone(),
            original_path: path.to_path_buf(),
            trash_path: trash_path.clone(),
            size,
            trashed_at,
            mime_type: None, // Could be detected
            metadata: HashMap::new(),
        };

        // Store entry
        {
            let mut entries = self.entries.lock().unwrap();
            entries.insert(trash_id.clone(), entry);
        }

        TrashResult {
            trash_id,
            original_path: path.to_path_buf(),
            trash_path: Some(trash_path),
            size,
            trashed_at,
            success,
            error_message: None,
        }
    }

    /// Move file to our trash directory (fallback)
    async fn move_to_trash_dir(&self, from: &Path, to: &Path) -> Result<()> {
        let meta = tokio::fs::metadata(from).await?;

        if meta.is_dir() {
            // For directories, copy recursively then remove
            Box::pin(self.copy_dir_recursive(from, to)).await?;
            tokio::fs::remove_dir_all(from).await?;
        } else {
            tokio::fs::rename(from, to).await?;
        }

        Ok(())
    }

    async fn copy_dir_recursive(&self, from: &Path, to: &Path) -> Result<()> {
        tokio::fs::create_dir_all(to).await?;

        let mut entries = tokio::fs::read_dir(from).await?;
        while let Some(entry) = entries.next_entry().await? {
            let from_path = entry.path();
            let to_path = to.join(entry.file_name());

            let meta = entry.metadata().await?;
            if meta.is_dir() {
                Box::pin(self.copy_dir_recursive(&from_path, &to_path)).await?;
            } else {
                tokio::fs::copy(&from_path, &to_path).await?;
            }
        }

        Ok(())
    }

    /// Restore files from trash
    pub async fn restore(&self, trash_ids: Vec<String>) -> Result<Vec<PathBuf>> {
        let mut restored = Vec::new();

        for trash_id in trash_ids {
            match self.restore_single(&trash_id).await {
                Ok(path) => restored.push(path),
                Err(e) => {
                    warn!("Failed to restore {}: {}", trash_id, e);
                }
            }
        }

        Ok(restored)
    }

    /// Restore a single file from trash
    async fn restore_single(&self, trash_id: &str) -> Result<PathBuf> {
        let entry = {
            let mut entries = self.entries.lock().unwrap();
            entries.remove(trash_id)
        };

        let entry = entry.ok_or_else(|| {
            FileMindError::not_found(format!("Trash entry not found: {}", trash_id))
        })?;

        // Ensure parent directory exists
        if let Some(parent) = entry.original_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }

        // Move from trash back to original location
        tokio::fs::rename(&entry.trash_path, &entry.original_path).await?;

        info!("Restored {:?} from trash", entry.original_path);

        Ok(entry.original_path)
    }

    /// Permanently delete a trash entry
    pub async fn delete_permanently(&self, trash_id: &str) -> Result<()> {
        let entry = {
            let mut entries = self.entries.lock().unwrap();
            entries.remove(trash_id)
        };

        if let Some(entry) = entry {
            if entry.trash_path.exists() {
                let meta = tokio::fs::metadata(&entry.trash_path).await?;
                if meta.is_dir() {
                    tokio::fs::remove_dir_all(&entry.trash_path).await?;
                } else {
                    tokio::fs::remove_file(&entry.trash_path).await?;
                }
            }
            info!("Permanently deleted trash entry: {}", trash_id);
        }

        Ok(())
    }

    /// Get all trash entries
    pub fn get_entries(&self) -> Vec<TrashEntry> {
        let entries = self.entries.lock().unwrap();
        entries.values().cloned().collect()
    }

    /// Get trash entry by ID
    pub fn get_entry(&self, trash_id: &str) -> Option<TrashEntry> {
        let entries = self.entries.lock().unwrap();
        entries.get(trash_id).cloned()
    }

    /// Get total trash size
    pub fn get_total_size(&self) -> u64 {
        let entries = self.entries.lock().unwrap();
        entries.values().map(|e| e.size as u64).sum()
    }

    /// Get trash entry count
    pub fn get_count(&self) -> usize {
        let entries = self.entries.lock().unwrap();
        entries.len()
    }

    /// Enforce quota (size and age limits)
    async fn enforce_quota(&self) -> Result<()> {
        // Remove oldest entries if over size limit
        let mut entries = {
            let entries = self.entries.lock().unwrap();
            entries.values().cloned().collect::<Vec<_>>()
        };

        // Sort by age (oldest first)
        entries.sort_by_key(|e| e.trashed_at);

        let mut total_size: u64 = entries.iter().map(|e| e.size as u64).sum();
        let cutoff_date = chrono::Utc::now() - chrono::Duration::days(self.max_age_days as i64);

        let mut to_remove = Vec::new();

        for entry in entries {
            let over_size = total_size > self.max_size_bytes;
            let over_age = entry.trashed_at < cutoff_date;

            if over_size || over_age {
                to_remove.push(entry.id.clone());
                total_size = total_size.saturating_sub(entry.size as u64);
            }
        }

        // Remove selected entries
        for id in to_remove {
            self.delete_permanently(&id).await?;
        }

        Ok(())
    }

    /// Empty trash completely
    pub async fn empty_trash(&self) -> Result<usize> {
        let entries = {
            let entries = self.entries.lock().unwrap();
            entries.keys().cloned().collect::<Vec<_>>()
        };

        let count = entries.len();
        for id in entries {
            self.delete_permanently(&id).await?;
        }

        info!("Emptied trash: {} entries removed", count);
        Ok(count)
    }
}

impl Default for TrashManager {
    fn default() -> Self {
        Self::new()
    }
}
