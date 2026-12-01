//! Disk analytics for instant storage visualization

use filemind_core::models::{ExtensionStat, FileEntry, FolderEntry, StorageStats};
use filemind_core::Result;
use filemind_store::{FilesRepo, Store};
use std::sync::Arc;

/// Analytics service for disk statistics
pub struct AnalyticsService {
    store: Arc<Store>,
}

impl AnalyticsService {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }

    /// Get storage stats for all roots
    pub async fn get_storage_stats(&self) -> Result<StorageStats> {
        let conn = self.store.read_conn().await?;

        // Get total stats
        let total_size: i64 = conn.conn().query_row(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM files WHERE status != 'removed'",
            [],
            |row| row.get(0),
        )?;

        let file_count: i64 = conn.conn().query_row(
            "SELECT COUNT(*) FROM files WHERE status != 'removed'",
            [],
            |row| row.get(0),
        )?;

        // Get largest files
        let mut stmt = conn.conn().prepare(
            "SELECT id, abs_path, filename, size_bytes FROM files 
             WHERE status != 'removed' 
             ORDER BY size_bytes DESC 
             LIMIT 50",
        )?;
        let largest_files: Vec<FileEntry> = stmt
            .query_map([], |row| {
                Ok(FileEntry {
                    file_id: row.get(0)?,
                    path: row.get(1)?,
                    name: row.get(2)?,
                    size: row.get::<_, i64>(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, rusqlite::Error>>()?;

        // Get largest folders (by recursive size)
        let mut stmt = conn.conn().prepare(
            "SELECT parent_rel_path as path, 
                    MAX(filename) as name,
                    SUM(size_bytes) as size,
                    COUNT(*) as file_count
             FROM files 
             WHERE status != 'removed'
             GROUP BY parent_rel_path
             ORDER BY size DESC
             LIMIT 50",
        )?;
        let largest_folders: Vec<FolderEntry> = stmt
            .query_map([], |row| {
                Ok(FolderEntry {
                    path: row.get(0)?,
                    name: row.get(1)?,
                    size: row.get::<_, i64>(2)?,
                    file_count: row.get(3)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, rusqlite::Error>>()?;

        // Get extension breakdown
        let mut stmt = conn.conn().prepare(
            "SELECT extension, 
                    COUNT(*) as count,
                    SUM(size_bytes) as total_size
             FROM files 
             WHERE status != 'removed' AND extension IS NOT NULL
             GROUP BY extension
             ORDER BY total_size DESC
             LIMIT 50",
        )?;
        let extension_breakdown: Vec<ExtensionStat> = stmt
            .query_map([], |row| {
                Ok(ExtensionStat {
                    extension: row.get(0)?,
                    count: row.get(1)?,
                    total_size: row.get::<_, i64>(2)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, rusqlite::Error>>()?;

        // Get reclaimable space (duplicates)
        let reclaimable_space = self.get_reclaimable_space().await?;

        Ok(StorageStats {
            total_size,
            file_count,
            folder_count: largest_folders.len() as i64,
            largest_files,
            largest_folders,
            extension_breakdown,
            reclaimable_space,
        })
    }

    /// Get reclaimable space from duplicates
    async fn get_reclaimable_space(&self) -> Result<i64> {
        // This would query the duplicates table
        // For now, return 0
        Ok(0)
    }

    /// Get storage stats for a specific root
    pub async fn get_root_stats(&self, root_id: i64) -> Result<RootStorageStats> {
        let conn = self.store.read_conn().await?;

        let total_size: i64 = conn.conn().query_row(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM files WHERE root_id = ? AND status != 'removed'",
            [root_id],
            |row| row.get(0)
        )?;

        let file_count: i64 = conn.conn().query_row(
            "SELECT COUNT(*) FROM files WHERE root_id = ? AND status != 'removed'",
            [root_id],
            |row| row.get(0),
        )?;

        let largest_files = FilesRepo::get_by_root(conn.conn(), root_id)?
            .into_iter()
            .filter(|f| f.status != "removed")
            .map(|f| FileEntry {
                file_id: f.id,
                path: f.abs_path,
                name: f.filename,
                size: f.size_bytes,
            })
            .collect::<Vec<_>>();

        Ok(RootStorageStats {
            root_id,
            total_size,
            file_count,
            largest_files,
        })
    }
}

/// Storage stats for a single root
#[derive(Debug, Clone)]
pub struct RootStorageStats {
    pub root_id: i64,
    pub total_size: i64,
    pub file_count: i64,
    pub largest_files: Vec<FileEntry>,
}

/// Space reclamation analysis
#[derive(Debug, Clone)]
pub struct ReclamationAnalysis {
    pub exact_duplicates: Vec<DuplicateGroup>,
    pub near_duplicates: Vec<DuplicateGroup>,
    pub cross_format_duplicates: Vec<DuplicateGroup>,
    pub total_reclaimable: u64,
}

#[derive(Debug, Clone)]
pub struct DuplicateGroup {
    pub files: Vec<FileEntry>,
    pub reclaimable_bytes: u64,
    pub suggested_keeper: FileEntry,
}

impl AnalyticsService {
    /// Analyze exact duplicates
    pub async fn analyze_exact_duplicates(&self) -> Result<Vec<DuplicateGroup>> {
        let conn = self.store.read_conn().await?;

        // Find files with same hash
        let mut stmt = conn.conn().prepare(
            "SELECT blake3_hash, COUNT(*) as cnt, SUM(size_bytes) as total_size
             FROM files 
             WHERE blake3_hash IS NOT NULL AND size_bytes > 0 AND status != 'removed'
             GROUP BY blake3_hash
             HAVING COUNT(*) > 1
             ORDER BY total_size DESC",
        )?;

        let mut groups = Vec::new();
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;

        for row in rows {
            let (hash, _count, _total_size) = row?;

            // Get files in this group
            let mut stmt2 = conn.conn().prepare(
                "SELECT id, abs_path, filename, size_bytes, mtime_ns
                 FROM files 
                 WHERE blake3_hash = ? AND status != 'removed'
                 ORDER BY mtime_ns DESC",
            )?;

            let files: Vec<FileEntry> = stmt2
                .query_map([&hash], |row| {
                    Ok(FileEntry {
                        file_id: row.get(0)?,
                        path: row.get(1)?,
                        name: row.get(2)?,
                        size: row.get::<_, i64>(3)?,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, rusqlite::Error>>()?;

            if files.len() >= 2 {
                let suggested_keeper = files[0].clone(); // Newest by mtime
                let reclaimable = (files.len() - 1) as u64 * files[0].size as u64;

                groups.push(DuplicateGroup {
                    files,
                    reclaimable_bytes: reclaimable,
                    suggested_keeper,
                });
            }
        }

        Ok(groups)
    }
}

#[cfg(test)]
mod tests {
    use crate::scanner::QuickScanner;
    use filemind_core::config::ScannerConfig;
    use std::fs::File;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn test_disk_analytics() {
        let dir = tempdir().unwrap();
        let root = dir.path();

        // Create test files
        File::create(root.join("large.txt"))
            .unwrap()
            .write_all(&vec![0u8; 1000])
            .unwrap();
        File::create(root.join("small.txt"))
            .unwrap()
            .write_all(b"small")
            .unwrap();
        std::fs::create_dir(root.join("subdir")).unwrap();
        File::create(root.join("subdir").join("medium.log"))
            .unwrap()
            .write_all(&[0u8; 100])
            .unwrap();

        let config = ScannerConfig::default();
        let analytics = QuickScanner::scan(root, &config).unwrap();

        assert_eq!(analytics.file_count, 3);
        assert!(analytics.total_size > 1000);
        assert!(!analytics.largest_files.is_empty());
        assert!(!analytics.extension_breakdown.is_empty());
    }
}
