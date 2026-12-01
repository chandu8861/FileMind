//! Live filesystem watcher with debounced event handling

use filemind_core::{config::ScannerConfig, FileMindError, Result};
use filemind_store::{FilesRepo, Store};
use notify_debouncer_mini::{
    new_debouncer,
    notify::{RecommendedWatcher, RecursiveMode},
    DebouncedEvent, Debouncer,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tracing::{debug, error, info};

/// File system event type
#[derive(Debug, Clone, PartialEq)]
pub enum FsEventType {
    Created,
    Modified,
    Removed,
    Renamed,
}

/// Debounced file system event
#[derive(Debug, Clone)]
pub struct FsEvent {
    pub event_type: FsEventType,
    pub path: PathBuf,
    pub old_path: Option<PathBuf>, // For rename events
}

/// Watcher handle for managing the watcher lifecycle
pub struct FsWatcher {
    debouncer: Debouncer<RecommendedWatcher>,
    _tx: mpsc::UnboundedSender<FsEvent>,
    watched_paths: HashSet<PathBuf>,
    _config: ScannerConfig,
}

impl FsWatcher {
    /// Create a new filesystem watcher
    pub fn new(config: ScannerConfig) -> Result<(Self, mpsc::UnboundedReceiver<FsEvent>)> {
        let (tx, rx) = mpsc::unbounded_channel();
        let tx_clone = tx.clone();

        let debouncer = new_debouncer(
            Duration::from_millis(config.debounce_ms),
            None,
            move |result: std::result::Result<
                Vec<DebouncedEvent>,
                Vec<notify_debouncer_mini::notify::Error>,
            >| {
                match result {
                    Ok(events) => {
                        for event in events {
                            if let Some(fs_event) = Self::convert_event(event) {
                                let _ = tx_clone.send(fs_event);
                            }
                        }
                    }
                    Err(e) => {
                        error!("Watcher error: {:?}", e);
                    }
                }
            },
        )
        .map_err(|e| FileMindError::scanner(format!("Failed to create debouncer: {}", e)))?;

        Ok((
            Self {
                debouncer,
                _tx: tx,
                watched_paths: HashSet::new(),
                _config: config,
            },
            rx,
        ))
    }

    /// Convert notify event to our event type
    fn convert_event(event: DebouncedEvent) -> Option<FsEvent> {
        // Debug: infer the type of event.kind
        // let _: () = event.kind;

        // In notify-debouncer-mini 0.2, DebouncedEvent has `kind` (simplified EventKind) and `path` (PathBuf)
        let kind = event.kind;
        let path = event.path;

        // Check if path should be ignored
        if Self::should_ignore(&path) {
            return None;
        }

        // Handle rename: notify 5.x doesn't have Rename kind, it emits Create+Remove pair
        // We'll treat Create as Created, Remove as Removed, Modify as Modified
        // Use Debug representation to determine event type since EventKind might be private
        let kind_str = format!("{:?}", kind);
        let event_type = if kind_str.contains("Create") {
            FsEventType::Created
        } else if kind_str.contains("Modify") {
            FsEventType::Modified
        } else if kind_str.contains("Remove") {
            FsEventType::Removed
        } else {
            return None;
        };

        Some(FsEvent {
            event_type,
            path,
            old_path: None,
        })
    }

    /// Check if path should be ignored
    fn should_ignore(path: &Path) -> bool {
        // Ignore hidden files
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name.starts_with('.') {
                return true;
            }
        }

        // Ignore temp files
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext_lower = ext.to_lowercase();
            if matches!(ext_lower.as_str(), "tmp" | "temp" | "swp" | "swo" | "log") {
                return true;
            }
        }

        false
    }

    /// Watch a directory
    pub fn watch(&mut self, path: &Path) -> Result<()> {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());

        if self.watched_paths.contains(&path) {
            return Ok(());
        }

        self.debouncer
            .watcher()
            .watch(&path, RecursiveMode::Recursive)
            .map_err(|e| {
                FileMindError::scanner(format!("Failed to watch {}: {}", path.display(), e))
            })?;

        self.watched_paths.insert(path.clone());
        info!("Watching: {}", path.display());

        Ok(())
    }

    /// Unwatch a directory
    pub fn unwatch(&mut self, path: &Path) -> Result<()> {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());

        if !self.watched_paths.contains(&path) {
            return Ok(());
        }

        self.debouncer.watcher().unwatch(&path).map_err(|e| {
            FileMindError::scanner(format!("Failed to unwatch {}: {}", path.display(), e))
        })?;

        self.watched_paths.remove(&path);
        info!("Unwatched: {}", path.display());

        Ok(())
    }

    /// Get watched paths
    pub fn watched_paths(&self) -> &HashSet<PathBuf> {
        &self.watched_paths
    }

    /// Process events and update database
    pub async fn process_events(
        mut rx: mpsc::UnboundedReceiver<FsEvent>,
        store: Arc<Store>,
        config: ScannerConfig,
    ) {
        while let Some(event) = rx.recv().await {
            if let Err(e) = Self::handle_event(&store, &config, event).await {
                error!("Failed to handle event: {}", e);
            }
        }
    }

    /// Handle a single file system event
    async fn handle_event(
        store: &Arc<Store>,
        config: &ScannerConfig,
        event: FsEvent,
    ) -> Result<()> {
        match event.event_type {
            FsEventType::Created | FsEventType::Modified => {
                Self::handle_create_or_modify(store, config, &event.path).await
            }
            FsEventType::Removed => Self::handle_remove(store, &event.path).await,
            FsEventType::Renamed => {
                if let Some(old_path) = event.old_path {
                    Self::handle_rename(store, &old_path, &event.path).await
                } else {
                    Ok(())
                }
            }
        }
    }

    /// Handle file creation or modification
    async fn handle_create_or_modify(
        store: &Arc<Store>,
        _config: &ScannerConfig,
        path: &Path,
    ) -> Result<()> {
        // Check if file exists
        if !path.exists() || !path.is_file() {
            return Ok(());
        }

        // Check if already indexed and unchanged
        let meta = std::fs::metadata(path)?;
        let mtime = meta
            .modified()
            .unwrap_or(std::time::SystemTime::now())
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as i64;

        let abs_path = path.to_string_lossy().to_string();

        // Check existing file in DB
        let file_id = {
            let conn = store.read_conn().await?;
            if let Some(existing) = FilesRepo::get_by_abs_path(conn.conn(), &abs_path)? {
                // Check if actually modified
                if existing.mtime_ns == mtime && existing.size_bytes == meta.len() as i64 {
                    return Ok(()); // Unchanged
                }
                Some(existing.id)
            } else {
                None
            }
        };

        // Re-extract and re-index
        // This will be called by the ML pipeline
        debug!("File changed, needs re-indexing: {}", path.display());

        // Update status to discovered for re-processing
        if let Some(file_id) = file_id {
            store.write_blocking(move |conn| {
                FilesRepo::update_status(conn, file_id, "discovered")
            })?;
        }

        Ok(())
    }

    /// Handle file removal
    async fn handle_remove(store: &Arc<Store>, path: &Path) -> Result<()> {
        let abs_path = path.to_string_lossy().to_string();

        let conn = store.read_conn().await?;
        if let Some(existing) = FilesRepo::get_by_abs_path(conn.conn(), &abs_path)? {
            let file_id = existing.id;
            drop(conn);

            // Mark as removed (soft delete)
            store.write_blocking(move |conn| FilesRepo::update_status(conn, file_id, "removed"))?;

            info!("File removed: {}", path.display());
        }

        Ok(())
    }

    /// Handle file rename
    async fn handle_rename(store: &Arc<Store>, old_path: &Path, new_path: &Path) -> Result<()> {
        let old_abs = old_path.to_string_lossy().to_string();
        let new_abs = new_path.to_string_lossy().to_string();

        let conn = store.read_conn().await?;
        if let Some(existing) = FilesRepo::get_by_abs_path(conn.conn(), &old_abs)? {
            let file_id = existing.id;
            drop(conn);

            // Clone values needed for the closure
            let new_abs_clone = new_abs.clone();
            let new_filename = new_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let new_parent = new_path
                .parent()
                .unwrap_or(Path::new(""))
                .to_string_lossy()
                .to_string();

            // Update path in database
            store.write_blocking(move |conn| {
                conn.execute(
                    "UPDATE files SET abs_path = ?, rel_path = ?, filename = ?, parent_rel_path = ? WHERE id = ?",
                    (&new_abs_clone, &new_abs_clone, new_filename, new_parent, file_id)
                )?;
                Ok(())
            })?;

            info!(
                "File renamed: {} -> {}",
                old_path.display(),
                new_path.display()
            );
        }

        Ok(())
    }
}

/// Background watcher service
pub struct WatcherService {
    watcher: FsWatcher,
    _store: Arc<Store>,
    _config: ScannerConfig,
    _handle: Option<tokio::task::JoinHandle<()>>,
}

impl WatcherService {
    /// Create a new watcher service
    pub fn new(store: Arc<Store>, config: ScannerConfig) -> Result<Self> {
        let (watcher, rx) = FsWatcher::new(config.clone())?;

        let store_clone = store.clone();
        let config_clone = config.clone();

        let handle = tokio::spawn(async move {
            FsWatcher::process_events(rx, store_clone, config_clone).await;
        });

        Ok(Self {
            watcher,
            _store: store,
            _config: config,
            _handle: Some(handle),
        })
    }

    /// Watch a root directory
    pub fn watch_root(&mut self, path: &Path) -> Result<()> {
        self.watcher.watch(path)
    }

    /// Unwatch a root directory
    pub fn unwatch_root(&mut self, path: &Path) -> Result<()> {
        self.watcher.unwatch(path)
    }

    /// Get watched paths
    pub fn watched_paths(&self) -> &HashSet<PathBuf> {
        self.watcher.watched_paths()
    }
}

impl Drop for WatcherService {
    fn drop(&mut self) {
        if let Some(handle) = self._handle.take() {
            handle.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_watcher_creation() {
        let config = ScannerConfig::default();
        let (mut watcher, _rx) = FsWatcher::new(config).unwrap();

        let dir = tempfile::tempdir().unwrap();
        watcher.watch(dir.path()).unwrap();

        let canonical = dir.path().canonicalize().unwrap();
        assert!(watcher.watched_paths().contains(&canonical));
    }
}
