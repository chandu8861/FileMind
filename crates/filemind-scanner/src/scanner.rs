//! Parallel disk scanner with ignore rules and instant disk analytics

use blake3;
use chrono::Utc;
use filemind_core::{
    config::ScannerConfig,
    error::{FileMindError, Result},
    models::{File, FileStatus},
};
use filemind_store::{repository::FileIndexStateRepo, FilesRepo, RootsRepo, Store};
use ignore::{WalkBuilder, WalkState};
use num_cpus;
use rayon::prelude::*;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{debug, info, instrument};

/// Scan progress callback
pub type ProgressCallback = Arc<dyn Fn(ScanProgress) + Send + Sync>;

/// Scan progress information
#[derive(Debug, Clone)]
pub struct ScanProgress {
    pub files_scanned: usize,
    pub bytes_scanned: u64,
    pub current_path: Option<String>,
    pub errors: usize,
}

/// Scan result summary
#[derive(Debug, Clone)]
pub struct ScanResult {
    pub files_discovered: usize,
    pub bytes_total: u64,
    pub duration_ms: u64,
    pub errors: Vec<String>,
}

/// File metadata for parallel accumulation
#[derive(Debug, Clone)]
struct FileMeta {
    root_id: i64,
    rel_path: String,
    abs_path: String,
    parent_rel_path: String,
    filename: String,
    extension: Option<String>,
    size_bytes: u64,
    mtime_ns: i64,
    ctime_ns: Option<i64>,
    inode_id: Option<String>,
    device_id: Option<String>,
    blake3_hash: Option<String>,
}

/// Thread-local accumulator for parallel scanning
struct ScanAccumulator {
    files: Vec<FileMeta>,
    total_size: u64,
    file_count: usize,
    errors: Vec<String>,
}

impl ScanAccumulator {
    fn new() -> Self {
        Self {
            files: Vec::new(),
            total_size: 0,
            file_count: 0,
            errors: Vec::new(),
        }
    }

    fn add(&mut self, meta: FileMeta) {
        self.total_size += meta.size_bytes;
        self.file_count += 1;
        self.files.push(meta);
    }

    fn merge(&mut self, other: ScanAccumulator) {
        self.total_size += other.total_size;
        self.file_count += other.file_count;
        self.files.extend(other.files);
        self.errors.extend(other.errors);
    }
}

/// Parallel disk scanner
pub struct DiskScanner {
    store: Arc<Store>,
    config: ScannerConfig,
    progress: Option<ProgressCallback>,
    should_stop: Arc<AtomicBool>,
}

impl DiskScanner {
    /// Create a new disk scanner
    pub fn new(store: Arc<Store>, config: ScannerConfig) -> Self {
        Self {
            store,
            config,
            progress: None,
            should_stop: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Set progress callback
    pub fn with_progress(mut self, callback: ProgressCallback) -> Self {
        self.progress = Some(callback);
        self
    }

    /// Scan a root directory
    #[instrument(skip(self))]
    pub async fn scan_root(&self, root_id: i64, root_path: &str) -> Result<ScanResult> {
        let start = SystemTime::now();
        info!("Starting scan of root {}: {}", root_id, root_path);

        let root_path = PathBuf::from(root_path);
        if !root_path.exists() {
            return Err(FileMindError::scanner(format!(
                "Root path does not exist: {}",
                root_path.display()
            )));
        }

        self.should_stop.store(false, Ordering::Relaxed);

        // Build ignore walker
        let walker = self.build_walker(&root_path)?;

        // Parallel scan using thread-local accumulators
        let accumulator = self.parallel_scan(walker, root_id, &root_path)?;

        // Persist to database
        let persisted = self.persist_files(root_id, accumulator.files).await?;

        // Update root last_scan_at
        let timestamp = Utc::now().timestamp_millis();
        RootsRepo::update_last_scan(self.store.read_conn().await?.conn(), root_id, timestamp)?;

        let duration = start.elapsed().unwrap_or_default().as_millis() as u64;

        info!(
            "Scan completed: {} files, {} bytes in {}ms",
            persisted, accumulator.total_size, duration
        );

        Ok(ScanResult {
            files_discovered: persisted,
            bytes_total: accumulator.total_size,
            duration_ms: duration,
            errors: accumulator.errors,
        })
    }

    /// Stop the scanner
    pub fn stop(&self) {
        self.should_stop.store(true, Ordering::Relaxed);
    }

    /// Check if scanner should stop
    pub fn should_stop(&self) -> bool {
        self.should_stop.load(Ordering::Relaxed)
    }

    /// Build walker with ignore rules
    fn build_walker(&self, root: &Path) -> Result<WalkBuilder> {
        let mut builder = WalkBuilder::new(root);
        builder
            .follow_links(self.config.follow_symlinks)
            .hidden(!self.config.scan_hidden)
            .git_ignore(true)
            .git_global(true)
            .git_exclude(true)
            .parents(true)
            .max_depth(None)
            .threads(self.config.parallel_workers.unwrap_or_else(num_cpus::get));

        // Add custom exclude patterns
        for pattern in &self.config.excluded_folders {
            builder.add_ignore(pattern);
        }

        Ok(builder)
    }

    /// Perform parallel scan using rayon
    fn parallel_scan(
        &self,
        walker: WalkBuilder,
        root_id: i64,
        root_path: &Path,
    ) -> Result<ScanAccumulator> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let should_stop = self.should_stop.clone();
        let progress_cb = self.progress.clone();
        let max_file_size = self.config.max_file_size_mb * 1024 * 1024;
        let config_excluded_ext = self.config.excluded_extensions.clone();

        // Walk and send entries to channel
        let walker_handle = std::thread::spawn(move || {
            walker.build_parallel().run(|| {
                let tx = tx.clone();
                let should_stop = should_stop.clone();
                let progress_cb = progress_cb.clone();
                let config_excluded_ext = config_excluded_ext.clone(); // Clone for inner closure
                let mut local_count = 0;
                let mut local_bytes = 0u64;

                Box::new(move |result| {
                    if should_stop.load(Ordering::Relaxed) {
                        return WalkState::Quit;
                    }

                    match result {
                        Ok(entry) => {
                            if entry.file_type().map(|ft| ft.is_file()).unwrap_or(false) {
                                // Get path before borrowing entry for metadata
                                let path = entry.path().to_path_buf();

                                // Check extension exclusion
                                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                                    if config_excluded_ext
                                        .iter()
                                        .any(|e| e.eq_ignore_ascii_case(ext))
                                    {
                                        return WalkState::Continue;
                                    }
                                }

                                // Get metadata
                                if let Ok(meta) = entry.metadata() {
                                    let size = meta.len();

                                    // Check file size limit
                                    if size > max_file_size {
                                        return WalkState::Continue;
                                    }

                                    local_count += 1;
                                    local_bytes += size;

                                    // Send to processor
                                    if tx.send(entry.into_path()).is_err() {
                                        return WalkState::Quit;
                                    }

                                    // Report progress periodically
                                    if local_count % 100 == 0 {
                                        if let Some(cb) = &progress_cb {
                                            cb(ScanProgress {
                                                files_scanned: local_count,
                                                bytes_scanned: local_bytes,
                                                current_path: path.to_str().map(|s| s.to_string()),
                                                errors: 0,
                                            });
                                        }
                                    }
                                }
                            }
                        }
                        Err(err) => {
                            debug!("Walk error: {}", err);
                        }
                    }
                    WalkState::Continue
                })
            });
        });

        // Process files in parallel using rayon
        let accumulator = rx
            .into_iter()
            .collect::<Vec<_>>()
            .into_par_iter()
            .map(|path| self.process_file(root_id, root_path, &path))
            .fold(ScanAccumulator::new, |mut acc, result| {
                match result {
                    Ok(meta) => acc.add(meta),
                    Err(e) => acc.errors.push(e.to_string()),
                }
                acc
            })
            .reduce(ScanAccumulator::new, |mut a, b| {
                a.merge(b);
                a
            });

        walker_handle
            .join()
            .map_err(|_| FileMindError::scanner("Walker thread panicked"))?;

        Ok(accumulator)
    }

    /// Process a single file
    fn process_file(&self, root_id: i64, root_path: &Path, abs_path: &Path) -> Result<FileMeta> {
        let meta = fs::metadata(abs_path)?;

        // Compute relative path
        let rel_path = abs_path
            .strip_prefix(root_path)
            .map_err(|_| FileMindError::scanner("Path not under root"))?
            .to_string_lossy()
            .to_string();

        let parent_rel_path = abs_path
            .parent()
            .and_then(|p| p.strip_prefix(root_path).ok())
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        let filename = abs_path
            .file_name()
            .ok_or_else(|| FileMindError::scanner("No filename"))?
            .to_string_lossy()
            .to_string();

        let extension = abs_path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase().to_string());

        // Get timestamps
        let mtime = meta
            .modified()
            .unwrap_or(SystemTime::now())
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as i64;

        let ctime = meta
            .created()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64);

        // Get inode/device (Unix)
        #[cfg(unix)]
        let (inode_id, device_id) = {
            use std::os::unix::fs::MetadataExt;
            (Some(meta.ino().to_string()), Some(meta.dev().to_string()))
        };

        #[cfg(windows)]
        let (inode_id, device_id) = (None, None);

        // Compute BLAKE3 hash for files under threshold (e.g., 10MB)
        let blake3_hash = if meta.len() <= 10 * 1024 * 1024 {
            Self::compute_blake3(abs_path).ok()
        } else {
            None
        };

        Ok(FileMeta {
            root_id,
            rel_path,
            abs_path: abs_path.to_string_lossy().to_string(),
            parent_rel_path,
            filename,
            extension,
            size_bytes: meta.len(),
            mtime_ns: mtime,
            ctime_ns: ctime,
            inode_id,
            device_id,
            blake3_hash,
        })
    }

    /// Compute BLAKE3 hash of a file
    fn compute_blake3(path: &Path) -> Result<String> {
        let mut hasher = blake3::Hasher::new();
        let mut file = fs::File::open(path)?;
        std::io::copy(&mut file, &mut hasher)?;
        Ok(hasher.finalize().to_hex().to_string())
    }

    /// Persist files to database
    async fn persist_files(&self, _root_id: i64, files: Vec<FileMeta>) -> Result<usize> {
        let mut count = 0;
        let store = self.store.clone();

        for meta in files {
            let file = File {
                id: 0,
                root_id: meta.root_id,
                rel_path: meta.rel_path,
                abs_path: meta.abs_path,
                parent_rel_path: meta.parent_rel_path,
                filename: meta.filename,
                extension: meta.extension,
                size_bytes: meta.size_bytes as i64,
                mtime_ns: meta.mtime_ns,
                ctime_ns: meta.ctime_ns,
                inode_id: meta.inode_id,
                device_id: meta.device_id,
                blake3_hash: meta.blake3_hash,
                simhash64: None,
                minhash_sig: None,
                text_preview: None,
                extractive_summary: None,
                keywords_json: None,
                doc_vector: None,
                cluster_id: None,
                primary_category: None,
                category_confidence: None,
                status: FileStatus::Discovered.to_string(),
                indexed_model: None,
                last_indexed_at: None,
                error_msg: None,
            };

            // Persist file and get its ID, then set checkpoint
            let file_id = store.write_blocking(move |conn| FilesRepo::upsert(conn, &file))?;

            // Set crash-resume checkpoint: discovered
            store.write_blocking(move |conn| {
                FileIndexStateRepo::set_state(
                    conn,
                    file_id,
                    "discovered",
                    Some("scanner"),
                    0.0,
                    None,
                )
            })?;

            count += 1;
        }

        Ok(count)
    }
}

/// Quick scan for instant disk analytics (no hashing, no persistence)
pub struct QuickScanner;

impl QuickScanner {
    /// Scan and return instant analytics
    pub fn scan(root_path: &Path, config: &ScannerConfig) -> Result<DiskAnalytics> {
        let walker = Self::build_walker(root_path, config)?;

        let mut analytics = DiskAnalytics::new();

        walker.build().for_each(|result| {
            if let Ok(entry) = result {
                if entry.file_type().map(|ft| ft.is_file()).unwrap_or(false) {
                    if let Ok(meta) = entry.metadata() {
                        let path = entry.path();
                        analytics.add_file(path, &meta, config);
                    }
                }
            }
        });

        analytics.finalize();
        Ok(analytics)
    }

    fn build_walker(root: &Path, config: &ScannerConfig) -> Result<WalkBuilder> {
        let mut builder = WalkBuilder::new(root);
        builder
            .follow_links(config.follow_symlinks)
            .hidden(!config.scan_hidden)
            .git_ignore(true)
            .git_global(true)
            .git_exclude(true)
            .parents(true);

        for pattern in &config.excluded_folders {
            builder.add_ignore(pattern);
        }

        Ok(builder)
    }
}

/// Instant disk analytics (no persistence)
#[derive(Debug, Clone, Default)]
pub struct DiskAnalytics {
    pub total_size: u64,
    pub file_count: u64,
    pub folder_count: u64,
    pub largest_files: Vec<FileEntry>,
    pub largest_folders: std::collections::HashMap<String, FolderStat>,
    pub extension_breakdown: std::collections::HashMap<String, ExtensionStat>,
    pub oldest_files: Vec<FileEntry>,
    pub stale_files: Vec<FileEntry>,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub modified: i64,
}

#[derive(Debug, Clone, Default)]
pub struct FolderStat {
    pub size: u64,
    pub file_count: u64,
}

#[derive(Debug, Clone, Default)]
pub struct ExtensionStat {
    pub count: u64,
    pub total_size: u64,
}

impl DiskAnalytics {
    fn new() -> Self {
        Self {
            largest_files: Vec::new(),
            largest_folders: std::collections::HashMap::new(),
            extension_breakdown: std::collections::HashMap::new(),
            oldest_files: Vec::new(),
            stale_files: Vec::new(),
            ..Default::default()
        }
    }

    fn add_file(&mut self, path: &Path, meta: &fs::Metadata, _config: &ScannerConfig) {
        let size = meta.len();
        self.total_size += size;
        self.file_count += 1;

        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let path_str = path.to_string_lossy().to_string();

        // Track extension
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext = ext.to_lowercase();
            let stat = self.extension_breakdown.entry(ext).or_default();
            stat.count += 1;
            stat.total_size += size;
        }

        // Track folder stats
        if let Some(parent) = path.parent() {
            let parent_str = parent.to_string_lossy().to_string();
            let folder = self.largest_folders.entry(parent_str).or_default();
            folder.size += size;
            folder.file_count += 1;
        }

        // Track largest files (keep top 100)
        let mtime = meta
            .modified()
            .unwrap_or(SystemTime::now())
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as i64;

        let entry = FileEntry {
            path: path_str.clone(),
            name,
            size,
            modified: mtime,
        };

        self.largest_files.push(entry.clone());
        self.oldest_files.push(entry);

        // Keep only top 100
        self.largest_files
            .sort_by_key(|b| std::cmp::Reverse(b.size));
        self.largest_files.truncate(100);

        self.oldest_files.sort_by_key(|a| a.modified);
        self.oldest_files.truncate(100);
    }

    fn finalize(&mut self) {
        // Convert folders to sorted vec
        let mut folders: Vec<_> = self.largest_folders.drain().collect();
        folders.sort_by_key(|b| std::cmp::Reverse(b.1.size));
        folders.truncate(100);

        // Store back (we'll use this for the API)
        // For now, just keep the hashmap
    }

    /// Get top N largest files
    pub fn top_largest_files(&self, n: usize) -> Vec<FileEntry> {
        self.largest_files.iter().take(n).cloned().collect()
    }

    /// Get top N largest folders
    pub fn top_largest_folders(&self, n: usize) -> Vec<(String, FolderStat)> {
        let mut folders: Vec<_> = self
            .largest_folders
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        folders.sort_by_key(|b| std::cmp::Reverse(b.1.size));
        folders.into_iter().take(n).collect()
    }

    /// Get extension breakdown
    pub fn extension_breakdown(&self) -> Vec<(String, ExtensionStat)> {
        let mut exts: Vec<_> = self
            .extension_breakdown
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        exts.sort_by_key(|b| std::cmp::Reverse(b.1.total_size));
        exts
    }

    /// Get oldest files
    pub fn oldest_files(&self, n: usize) -> Vec<FileEntry> {
        self.oldest_files.iter().take(n).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn test_quick_scanner() {
        let dir = tempdir().unwrap();
        let root = dir.path();

        // Create test files
        File::create(root.join("test1.txt"))
            .unwrap()
            .write_all(b"hello")
            .unwrap();
        File::create(root.join("test2.txt"))
            .unwrap()
            .write_all(b"world")
            .unwrap();
        std::fs::create_dir(root.join("subdir")).unwrap();
        File::create(root.join("subdir").join("test3.log"))
            .unwrap()
            .write_all(b"log")
            .unwrap();

        let config = ScannerConfig::default();
        let analytics = QuickScanner::scan(root, &config).unwrap();

        assert_eq!(analytics.file_count, 3);
        assert!(analytics.total_size > 0);
    }
}
