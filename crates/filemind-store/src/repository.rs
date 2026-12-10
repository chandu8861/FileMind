//! Database repository operations for FileMind

use chrono::{DateTime, Utc};
use filemind_core::{
    error::{FileMindError, Result as FMResult},
    models::{
        ActionHistoryEntry, ActionLogEntry, Chunk, Cluster, CoAccessEdge, File, Root, SemanticLink,
        UserFeedback, VirtualFolder,
    },
};
use rusqlite::{params, Connection, Error as RusqliteError, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Rollback point for a transaction
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollbackPoint {
    pub id: String,
    pub transaction_id: String,
    pub plan_id: String,
    pub plan_name: String,
    pub created_at: DateTime<Utc>,
    pub step_rollbacks: Vec<StepRollback>,
    pub metadata: HashMap<String, String>,
}

/// Rollback data for a single step
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepRollback {
    pub step_id: String,
    pub action_type: String,
    pub rollback_data: serde_json::Value,
    pub applied: bool,
}

/// Result of a rollback operation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollbackResult {
    pub transaction_id: String,
    pub success: bool,
    pub steps_rolled_back: usize,
    pub steps_failed: usize,
    pub errors: Vec<String>,
    pub started_at: DateTime<Utc>,
    pub completed_at: DateTime<Utc>,
    pub duration_ms: u64,
}

/// Helper to convert rusqlite row get errors to FileMind errors
fn map_row_err(e: RusqliteError) -> FileMindError {
    FileMindError::Database(e)
}

/// Repository for roots (watched folders)
pub struct RootsRepo;

impl RootsRepo {
    pub fn get_all(conn: &Connection) -> FMResult<Vec<Root>> {
        let mut stmt = conn.prepare(
            "SELECT id, abs_path, label, volume_id, enabled, last_scan_at FROM roots WHERE enabled = 1 ORDER BY abs_path"
        )?;
        let rows = stmt.query_map([], Self::row_to_root)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    pub fn get_by_id(conn: &Connection, id: i64) -> FMResult<Option<Root>> {
        let mut stmt = conn.prepare(
            "SELECT id, abs_path, label, volume_id, enabled, last_scan_at FROM roots WHERE id = ?",
        )?;
        let root = stmt
            .query_row([id], Self::row_to_root)
            .optional()
            .map_err(map_row_err)?;
        Ok(root)
    }

    pub fn add(conn: &Connection, abs_path: &str, label: Option<&str>) -> FMResult<Root> {
        conn.execute(
            "INSERT INTO roots (abs_path, label, enabled) VALUES (?, ?, 1)",
            (abs_path, label),
        )?;
        let id = conn.last_insert_rowid();
        Self::get_by_id(conn, id)?
            .ok_or_else(|| FileMindError::Internal("Failed to retrieve inserted root".to_string()))
    }

    pub fn remove(conn: &Connection, id: i64) -> FMResult<()> {
        let tx = conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE virtual_folders SET owner_root_id = NULL WHERE owner_root_id = ?",
            [id],
        )?;
        tx.execute("DELETE FROM files WHERE root_id = ?", [id])?;
        tx.execute("DELETE FROM roots WHERE id = ?", [id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn update(
        conn: &Connection,
        id: i64,
        abs_path: &str,
        label: Option<&str>,
    ) -> FMResult<Root> {
        conn.execute(
            "UPDATE roots SET abs_path = ?, label = ? WHERE id = ?",
            (abs_path, label, id),
        )?;
        Self::get_by_id(conn, id)?
            .ok_or_else(|| FileMindError::Internal("Root not found after update".to_string()))
    }

    pub fn update_last_scan(conn: &Connection, id: i64, timestamp: i64) -> FMResult<()> {
        conn.execute(
            "UPDATE roots SET last_scan_at = ? WHERE id = ?",
            (timestamp, id),
        )?;
        Ok(())
    }

    fn row_to_root(row: &Row) -> std::result::Result<Root, RusqliteError> {
        Ok(Root {
            id: row.get(0)?,
            abs_path: row.get(1)?,
            label: row.get(2)?,
            volume_id: row.get(3)?,
            enabled: row.get(4)?,
            last_scan_at: row.get(5)?,
        })
    }
}

/// Repository for files
pub struct FilesRepo;

impl FilesRepo {
    pub fn upsert(conn: &Connection, file: &File) -> FMResult<i64> {
        conn.execute(
            r#"
            INSERT INTO files (
                root_id, rel_path, abs_path, parent_rel_path, filename, extension,
                size_bytes, mtime_ns, ctime_ns, inode_id, device_id, blake3_hash,
                simhash64, minhash_sig, text_preview, extractive_summary, keywords_json,
                doc_vector, cluster_id, primary_category, category_confidence,
                status, indexed_model, last_indexed_at, error_msg
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(abs_path) DO UPDATE SET
                root_id = excluded.root_id,
                rel_path = excluded.rel_path,
                parent_rel_path = excluded.parent_rel_path,
                filename = excluded.filename,
                extension = excluded.extension,
                size_bytes = excluded.size_bytes,
                mtime_ns = excluded.mtime_ns,
                ctime_ns = excluded.ctime_ns,
                inode_id = excluded.inode_id,
                device_id = excluded.device_id,
                blake3_hash = excluded.blake3_hash,
                simhash64 = excluded.simhash64,
                minhash_sig = excluded.minhash_sig,
                text_preview = excluded.text_preview,
                extractive_summary = excluded.extractive_summary,
                keywords_json = excluded.keywords_json,
                doc_vector = excluded.doc_vector,
                cluster_id = excluded.cluster_id,
                primary_category = excluded.primary_category,
                category_confidence = excluded.category_confidence,
                status = excluded.status,
                indexed_model = excluded.indexed_model,
                last_indexed_at = excluded.last_indexed_at,
                error_msg = excluded.error_msg
            "#,
            params![
                file.root_id,
                file.rel_path,
                file.abs_path,
                file.parent_rel_path,
                file.filename,
                file.extension,
                file.size_bytes,
                file.mtime_ns,
                file.ctime_ns,
                file.inode_id,
                file.device_id,
                file.blake3_hash,
                file.simhash64,
                file.minhash_sig,
                file.text_preview,
                file.extractive_summary,
                file.keywords_json,
                file.doc_vector,
                file.cluster_id,
                file.primary_category,
                file.category_confidence,
                file.status,
                file.indexed_model,
                file.last_indexed_at,
                file.error_msg
            ],
        )?;

        // Get the ID (either inserted or existing)
        let id: i64 = conn.query_row(
            "SELECT id FROM files WHERE abs_path = ?",
            [&file.abs_path],
            |row| row.get(0),
        )?;

        Ok(id)
    }

    pub fn get_by_id(conn: &Connection, id: i64) -> FMResult<Option<File>> {
        let mut stmt = conn.prepare("SELECT * FROM files WHERE id = ?")?;
        let file = stmt
            .query_row([id], Self::row_to_file)
            .optional()
            .map_err(map_row_err)?;
        Ok(file)
    }

    pub fn get_by_abs_path(conn: &Connection, abs_path: &str) -> FMResult<Option<File>> {
        let mut stmt = conn.prepare("SELECT * FROM files WHERE abs_path = ?")?;
        let file = stmt
            .query_row([abs_path], Self::row_to_file)
            .optional()
            .map_err(map_row_err)?;
        Ok(file)
    }

    pub fn get_by_hash(conn: &Connection, hash: &str) -> FMResult<Vec<File>> {
        let mut stmt =
            conn.prepare("SELECT * FROM files WHERE blake3_hash = ? AND size_bytes > 0")?;
        let rows = stmt.query_map([hash], Self::row_to_file)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    pub fn get_by_simhash(conn: &Connection, simhash: i64, _distance: u32) -> FMResult<Vec<File>> {
        let mut stmt =
            conn.prepare("SELECT * FROM files WHERE simhash64 = ? AND size_bytes > 0")?;
        let rows = stmt.query_map([simhash], Self::row_to_file)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    pub fn get_by_root(conn: &Connection, root_id: i64) -> FMResult<Vec<File>> {
        let mut stmt = conn.prepare("SELECT * FROM files WHERE root_id = ? ORDER BY rel_path")?;
        let rows = stmt.query_map([root_id], Self::row_to_file)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    pub fn get_duplicates_by_size(conn: &Connection) -> FMResult<Vec<Vec<File>>> {
        let mut stmt = conn.prepare(
            "SELECT * FROM files WHERE size_bytes IN (
                SELECT size_bytes FROM files WHERE size_bytes > 0
                GROUP BY size_bytes HAVING COUNT(*) > 1
            ) ORDER BY size_bytes, abs_path",
        )?;
        let rows = stmt.query_map([], Self::row_to_file)?;
        let mut files = Vec::new();
        for row in rows {
            files.push(row.map_err(map_row_err)?);
        }

        // Group by size
        let mut groups = Vec::new();
        let mut current_group = Vec::new();
        let mut current_size = 0;

        for file in files {
            if file.size_bytes != current_size {
                if !current_group.is_empty() {
                    groups.push(current_group);
                }
                current_group = Vec::new();
                current_size = file.size_bytes;
            }
            current_group.push(file);
        }
        if !current_group.is_empty() {
            groups.push(current_group);
        }

        Ok(groups)
    }

    pub fn update_status(conn: &Connection, id: i64, status: &str) -> FMResult<()> {
        conn.execute("UPDATE files SET status = ? WHERE id = ?", (status, id))?;
        Ok(())
    }

    pub fn update_embedding(
        conn: &Connection,
        id: i64,
        vector: &[f32],
        model: &str,
    ) -> FMResult<()> {
        let vector_bytes =
            bincode::serialize(vector).map_err(|e| FileMindError::Internal(e.to_string()))?;
        let timestamp = Utc::now().timestamp_millis();
        conn.execute(
            "UPDATE files SET doc_vector = ?, indexed_model = ?, last_indexed_at = ?, status = 'indexed' WHERE id = ?",
            (vector_bytes, model, timestamp, id),
        )?;
        Ok(())
    }

    pub fn update_cluster(conn: &Connection, id: i64, cluster_id: i64) -> FMResult<()> {
        conn.execute(
            "UPDATE files SET cluster_id = ? WHERE id = ?",
            (cluster_id, id),
        )?;
        Ok(())
    }

    pub fn update_category(
        conn: &Connection,
        id: i64,
        category: &str,
        confidence: f32,
    ) -> FMResult<()> {
        conn.execute(
            "UPDATE files SET primary_category = ?, category_confidence = ? WHERE id = ?",
            (category, confidence, id),
        )?;
        Ok(())
    }

    pub fn update_extractive_summary(
        conn: &Connection,
        id: i64,
        summary: &str,
        keywords: &[String],
    ) -> FMResult<()> {
        let keywords_json =
            serde_json::to_string(keywords).map_err(|e| FileMindError::Internal(e.to_string()))?;
        conn.execute(
            "UPDATE files SET extractive_summary = ?, keywords_json = ? WHERE id = ?",
            (summary, keywords_json, id),
        )?;
        Ok(())
    }

    /// Update multiple file fields at once
    pub fn update_file(conn: &Connection, file: &File) -> FMResult<()> {
        conn.execute(
            "UPDATE files SET 
                primary_category = ?,
                category_confidence = ?,
                extractive_summary = ?,
                keywords_json = ?,
                cluster_id = ?,
                status = ?,
                indexed_model = ?,
                last_indexed_at = ?
            WHERE id = ?",
            (
                &file.primary_category,
                file.category_confidence,
                &file.extractive_summary,
                &file.keywords_json,
                file.cluster_id,
                &file.status,
                &file.indexed_model,
                file.last_indexed_at,
                file.id,
            ),
        )?;
        Ok(())
    }

    pub fn count_by_root(conn: &Connection, root_id: i64) -> FMResult<i64> {
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM files WHERE root_id = ?",
            [root_id],
            |row| row.get(0),
        )?;
        Ok(count)
    }

    pub fn total_size_by_root(conn: &Connection, root_id: i64) -> FMResult<i64> {
        let size: i64 = conn.query_row(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM files WHERE root_id = ?",
            [root_id],
            |row| row.get(0),
        )?;
        Ok(size)
    }

    /// Update tags for a file (replaces all tags)
    pub fn update_tags(conn: &Connection, file_id: i64, tags: &[String]) -> FMResult<()> {
        // Remove existing tags
        conn.execute("DELETE FROM file_tags WHERE file_id = ?", [file_id])?;

        // Add new tags
        for tag in tags {
            let tag_id = TagsRepo::get_or_create(conn, tag)?;
            TagsRepo::add_file_tag(conn, file_id, tag_id, 1.0, "action")?;
        }
        Ok(())
    }

    /// Remove specific tags from a file
    pub fn remove_tags(conn: &Connection, file_id: i64, tags: &[String]) -> FMResult<()> {
        for tag in tags {
            if let Some(tag_id) = conn
                .query_row("SELECT id FROM tags WHERE name = ?", [tag], |row| {
                    row.get::<usize, i64>(0)
                })
                .optional()?
            {
                conn.execute(
                    "DELETE FROM file_tags WHERE file_id = ? AND tag_id = ?",
                    (file_id, tag_id),
                )?;
            }
        }
        Ok(())
    }

    /// Update metadata for a file (stored as JSON in keywords_json for now)
    pub fn update_metadata(
        conn: &Connection,
        file_id: i64,
        metadata: &HashMap<String, String>,
    ) -> FMResult<()> {
        // For now, store metadata in keywords_json as JSON
        // In a full implementation, you'd have a separate metadata table
        let metadata_json =
            serde_json::to_string(metadata).map_err(|e| FileMindError::Internal(e.to_string()))?;
        conn.execute(
            "UPDATE files SET keywords_json = ? WHERE id = ?",
            (metadata_json, file_id),
        )?;
        Ok(())
    }

    /// Get a file by absolute path (alias for get_by_abs_path)
    pub fn get_by_path(conn: &Connection, path: &Path) -> FMResult<Option<File>> {
        Self::get_by_abs_path(conn, path.to_string_lossy().as_ref())
    }

    /// Search files using FTS5
    pub fn search_fts(conn: &Connection, query: &str, limit: usize) -> FMResult<Vec<File>> {
        let mut stmt = conn.prepare(
            "SELECT files.* FROM files_fts JOIN files ON files_fts.rowid = files.id 
             WHERE files_fts MATCH ? 
             ORDER BY rank 
             LIMIT ?",
        )?;
        let rows = stmt.query_map([query, &limit.to_string()], Self::row_to_file)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get all files
    pub fn get_all(conn: &Connection) -> FMResult<Vec<File>> {
        let mut stmt = conn.prepare("SELECT * FROM files ORDER BY id")?;
        let rows = stmt.query_map([], Self::row_to_file)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get all files assigned to a cluster (including child clusters if parent container)
    pub fn get_by_cluster(conn: &Connection, cluster_id: i64) -> FMResult<Vec<File>> {
        let mut stmt = conn.prepare(
            "SELECT * FROM files
             WHERE cluster_id = ?1
                OR cluster_id IN (SELECT id FROM clusters WHERE parent_cluster_id = ?1)
             ORDER BY filename COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([cluster_id], Self::row_to_file)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get all files without embeddings (for reindexing)
    pub fn get_without_embeddings(conn: &Connection) -> FMResult<Vec<File>> {
        let mut stmt = conn.prepare(
            "SELECT * FROM files WHERE (doc_vector IS NULL AND status != 'metadata_only') OR status NOT IN ('indexed', 'metadata_only') ORDER BY id",
        )?;
        let rows = stmt.query_map([], Self::row_to_file)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    fn row_to_file(row: &Row) -> std::result::Result<File, RusqliteError> {
        Ok(File {
            id: row.get(0)?,
            root_id: row.get(1)?,
            rel_path: row.get(2)?,
            abs_path: row.get(3)?,
            parent_rel_path: row.get(4)?,
            filename: row.get(5)?,
            extension: row.get(6)?,
            size_bytes: row.get(7)?,
            mtime_ns: row.get(8)?,
            ctime_ns: row.get(9)?,
            inode_id: row.get(10)?,
            device_id: row.get(11)?,
            blake3_hash: row.get(12)?,
            simhash64: row.get(13)?,
            minhash_sig: row.get(14)?,
            text_preview: row.get(15)?,
            extractive_summary: row.get(16)?,
            keywords_json: row.get(17)?,
            doc_vector: row.get(18)?,
            cluster_id: row.get(19)?,
            primary_category: row.get(20)?,
            category_confidence: row.get(21)?,
            status: row.get(22)?,
            indexed_model: row.get(23)?,
            last_indexed_at: row.get(24)?,
            error_msg: row.get(25)?,
        })
    }
}

// ============================================================================
// File Index State Repository (Crash-Resume Checkpoints)
// ============================================================================

/// Repository for file index state (crash-resume checkpoints)
pub struct FileIndexStateRepo;

impl FileIndexStateRepo {
    /// Set or update the index state for a file
    pub fn set_state(
        conn: &Connection,
        file_id: i64,
        state: &str,
        current_step: Option<&str>,
        progress_percent: f64,
        error_msg: Option<&str>,
    ) -> FMResult<()> {
        let now = Utc::now().timestamp_millis();
        conn.execute(
            r#"
            INSERT INTO file_index_state (file_id, state, current_step, progress_percent, error_msg, updated_at, created_at)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(file_id) DO UPDATE SET
                state = excluded.state,
                current_step = excluded.current_step,
                progress_percent = excluded.progress_percent,
                error_msg = excluded.error_msg,
                updated_at = excluded.updated_at
            "#,
            params![file_id, state, current_step, progress_percent, error_msg, now, now],
        )?;
        Ok(())
    }

    /// Get the index state for a file
    pub fn get_state(conn: &Connection, file_id: i64) -> FMResult<Option<FileIndexState>> {
        let mut stmt = conn.prepare(
            "SELECT file_id, state, current_step, progress_percent, error_msg, updated_at, created_at 
             FROM file_index_state WHERE file_id = ?"
        )?;
        let state = stmt
            .query_row([file_id], Self::row_to_state)
            .optional()
            .map_err(map_row_err)?;
        Ok(state)
    }

    /// Get all files with a specific state
    pub fn get_files_by_state(conn: &Connection, state: &str) -> FMResult<Vec<FileIndexState>> {
        let mut stmt = conn.prepare(
            "SELECT file_id, state, current_step, progress_percent, error_msg, updated_at, created_at 
             FROM file_index_state WHERE state = ? ORDER BY updated_at"
        )?;
        let rows = stmt.query_map([state], Self::row_to_state)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get files that need to resume (not indexed, not error)
    pub fn get_files_to_resume(conn: &Connection) -> FMResult<Vec<FileIndexState>> {
        let mut stmt = conn.prepare(
            "SELECT file_id, state, current_step, progress_percent, error_msg, updated_at, created_at 
             FROM file_index_state 
             WHERE state NOT IN ('indexed', 'error') 
             ORDER BY updated_at"
        )?;
        let rows = stmt.query_map([], Self::row_to_state)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Delete state for a file (when fully indexed or removed)
    pub fn delete_state(conn: &Connection, file_id: i64) -> FMResult<()> {
        conn.execute("DELETE FROM file_index_state WHERE file_id = ?", [file_id])?;
        Ok(())
    }

    /// Get index progress summary
    pub fn get_progress_summary(conn: &Connection) -> FMResult<IndexProgressSummary> {
        let total: i64 = conn.query_row(
            "SELECT COUNT(*) FROM files WHERE status != 'deleted'",
            [],
            |r| r.get(0),
        )?;

        let indexed: i64 = conn.query_row(
            "SELECT COUNT(*) FROM file_index_state WHERE state = 'indexed'",
            [],
            |r| r.get(0),
        )?;

        let extracting: i64 = conn.query_row(
            "SELECT COUNT(*) FROM file_index_state WHERE state = 'extracting'",
            [],
            |r| r.get(0),
        )?;

        let embedding: i64 = conn.query_row(
            "SELECT COUNT(*) FROM file_index_state WHERE state = 'embedding'",
            [],
            |r| r.get(0),
        )?;

        let error: i64 = conn.query_row(
            "SELECT COUNT(*) FROM file_index_state WHERE state = 'error'",
            [],
            |r| r.get(0),
        )?;

        let discovered: i64 = conn.query_row(
            "SELECT COUNT(*) FROM file_index_state WHERE state = 'discovered'",
            [],
            |r| r.get(0),
        )?;

        Ok(IndexProgressSummary {
            total_files: total,
            discovered,
            extracting,
            embedding,
            indexed,
            error,
        })
    }

    fn row_to_state(row: &Row) -> std::result::Result<FileIndexState, RusqliteError> {
        Ok(FileIndexState {
            file_id: row.get(0)?,
            state: row.get(1)?,
            current_step: row.get(2)?,
            progress_percent: row.get(3)?,
            error_msg: row.get(4)?,
            updated_at: row.get(5)?,
            created_at: row.get(6)?,
        })
    }
}

/// File index state for crash-resume checkpoints
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileIndexState {
    pub file_id: i64,
    pub state: String,
    pub current_step: Option<String>,
    pub progress_percent: f64,
    pub error_msg: Option<String>,
    pub updated_at: i64,
    pub created_at: i64,
}

/// Index progress summary for UI
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexProgressSummary {
    pub total_files: i64,
    pub discovered: i64,
    pub extracting: i64,
    pub embedding: i64,
    pub indexed: i64,
    pub error: i64,
}

/// Repository for search filter cache (power-user inline operators)
pub struct SearchFilterCacheRepo;

impl SearchFilterCacheRepo {
    /// Store a compiled filter
    pub fn store_filter(
        conn: &Connection,
        filter_hash: &str,
        filter_spec_json: &str,
        sql_where_clause: &str,
    ) -> FMResult<()> {
        let now = Utc::now().timestamp_millis();
        conn.execute(
            r#"
            INSERT INTO search_filter_cache (filter_hash, filter_spec_json, sql_where_clause, created_at, hit_count)
            VALUES (?, ?, ?, ?, 0)
            ON CONFLICT(filter_hash) DO UPDATE SET
                filter_spec_json = excluded.filter_spec_json,
                sql_where_clause = excluded.sql_where_clause
            "#,
            params![filter_hash, filter_spec_json, sql_where_clause, now],
        )?;
        Ok(())
    }

    /// Get a compiled filter
    pub fn get_filter(
        conn: &Connection,
        filter_hash: &str,
    ) -> FMResult<Option<SearchFilterCacheEntry>> {
        let mut stmt = conn.prepare(
            "SELECT filter_hash, filter_spec_json, sql_where_clause, created_at, hit_count 
             FROM search_filter_cache WHERE filter_hash = ?",
        )?;
        let entry = stmt
            .query_row([filter_hash], Self::row_to_entry)
            .optional()
            .map_err(map_row_err)?;
        Ok(entry)
    }

    /// Increment hit count
    pub fn increment_hit(conn: &Connection, filter_hash: &str) -> FMResult<()> {
        conn.execute(
            "UPDATE search_filter_cache SET hit_count = hit_count + 1 WHERE filter_hash = ?",
            [filter_hash],
        )?;
        Ok(())
    }

    fn row_to_entry(row: &Row) -> std::result::Result<SearchFilterCacheEntry, RusqliteError> {
        Ok(SearchFilterCacheEntry {
            filter_hash: row.get(0)?,
            filter_spec_json: row.get(1)?,
            sql_where_clause: row.get(2)?,
            created_at: row.get(3)?,
            hit_count: row.get(4)?,
        })
    }
}

/// Search filter cache entry
#[derive(Debug, Clone)]
pub struct SearchFilterCacheEntry {
    pub filter_hash: String,
    pub filter_spec_json: String,
    pub sql_where_clause: String,
    pub created_at: i64,
    pub hit_count: i64,
}

/// Repository for index health diagnostics
pub struct IndexHealthRepo;

impl IndexHealthRepo {
    /// Get comprehensive index health report
    pub fn get_health_report(conn: &Connection) -> FMResult<IndexHealthReport> {
        let db_size: i64 = conn.query_row(
            "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
            [],
            |r| r.get(0),
        )?;

        let file_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM files WHERE status != 'deleted'",
            [],
            |r| r.get(0),
        )?;

        let chunk_count: i64 = conn.query_row("SELECT COUNT(*) FROM chunks", [], |r| r.get(0))?;

        let vector_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM files WHERE doc_vector IS NOT NULL",
            [],
            |r| r.get(0),
        )?;

        let fts_size: i64 = conn.query_row("SELECT COUNT(*) FROM chunks_fts", [], |r| r.get(0))?;

        let orphan_chunks: i64 = conn.query_row(
            "SELECT COUNT(*) FROM chunks WHERE file_id NOT IN (SELECT id FROM files)",
            [],
            |r| r.get(0),
        )?;

        let integrity_ok: bool = conn.query_row("PRAGMA integrity_check", [], |r| {
            let s: String = r.get(0)?;
            Ok(s == "ok")
        })?;

        let model_id: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'active_model_id'",
                [],
                |r| r.get(0),
            )
            .ok();

        let embedding_dim: Option<i64> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'embedding_dim'",
                [],
                |r| {
                    let s: String = r.get(0)?;
                    s.parse().ok().ok_or(RusqliteError::InvalidColumnType(
                        0,
                        "embedding_dim".to_string(),
                        rusqlite::types::Type::Text,
                    ))
                },
            )
            .ok();

        Ok(IndexHealthReport {
            db_size_bytes: db_size,
            file_count,
            chunk_count,
            vector_count,
            fts_size,
            orphan_chunks,
            integrity_ok,
            model_id,
            embedding_dim,
        })
    }
}

/// Index health report
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexHealthReport {
    pub db_size_bytes: i64,
    pub file_count: i64,
    pub chunk_count: i64,
    pub vector_count: i64,
    pub fts_size: i64,
    pub orphan_chunks: i64,
    pub integrity_ok: bool,
    pub model_id: Option<String>,
    pub embedding_dim: Option<i64>,
}

/// Repository for chunks
pub struct ChunksRepo;

/// Type alias for chunk insert batch parameters
type ChunkInsertBatch<'a> = &'a [(i32, i32, i32, Option<String>, String, Option<Vec<f32>>)];

impl ChunksRepo {
    pub fn insert_batch(conn: &Connection, file_id: i64, chunks: ChunkInsertBatch) -> FMResult<()> {
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO chunks (file_id, chunk_index, start_offset, end_offset, section_label, content, vector_f32) VALUES (?, ?, ?, ?, ?, ?, ?)"
            )?;
            for (chunk_index, start_offset, end_offset, section_label, content, vector) in chunks {
                let vector_bytes = vector
                    .as_ref()
                    .map(|v| {
                        bincode::serialize(v).map_err(|e| FileMindError::Internal(e.to_string()))
                    })
                    .transpose()?;
                stmt.execute(params![
                    file_id,
                    chunk_index,
                    start_offset,
                    end_offset,
                    section_label,
                    content,
                    vector_bytes
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_by_file(conn: &Connection, file_id: i64) -> FMResult<Vec<Chunk>> {
        let mut stmt =
            conn.prepare("SELECT * FROM chunks WHERE file_id = ? ORDER BY chunk_index")?;
        let rows = stmt.query_map([file_id], Self::row_to_chunk)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    pub fn delete_by_file(conn: &Connection, file_id: i64) -> FMResult<()> {
        conn.execute("DELETE FROM chunks WHERE file_id = ?", [file_id])?;
        Ok(())
    }

    fn row_to_chunk(row: &Row) -> std::result::Result<Chunk, RusqliteError> {
        let vector_blob: Option<Vec<u8>> = row.get(7)?;
        let vector_f32 = vector_blob.and_then(|b| bincode::deserialize(&b).ok());

        Ok(Chunk {
            id: row.get(0)?,
            file_id: row.get(1)?,
            chunk_index: row.get(2)?,
            start_offset: row.get(3)?,
            end_offset: row.get(4)?,
            section_label: row.get(5)?,
            content: row.get(6)?,
            vector_f32,
        })
    }
}

/// Repository for clusters
pub struct ClustersRepo;

impl ClustersRepo {
    pub fn upsert(conn: &Connection, cluster: &Cluster) -> FMResult<i64> {
        conn.execute(
            r#"
            INSERT INTO clusters (id, label, top_keywords_json, centroid_vec, file_count, is_user_renamed, updated_at, virtual_folder_id, parent_cluster_id, depth)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(id) DO UPDATE SET
                label = excluded.label,
                top_keywords_json = excluded.top_keywords_json,
                centroid_vec = excluded.centroid_vec,
                file_count = excluded.file_count,
                is_user_renamed = excluded.is_user_renamed,
                updated_at = excluded.updated_at,
                virtual_folder_id = excluded.virtual_folder_id,
                parent_cluster_id = excluded.parent_cluster_id,
                depth = excluded.depth
            "#,
            params![
                cluster.id, cluster.label, cluster.top_keywords_json,
                cluster.centroid_vec, cluster.file_count, cluster.is_user_renamed,
                cluster.updated_at, cluster.virtual_folder_id, cluster.parent_cluster_id, cluster.depth
            ],
        )?;
        Ok(cluster.id)
    }

    pub fn get_all(conn: &Connection) -> FMResult<Vec<Cluster>> {
        let mut stmt = conn.prepare("SELECT * FROM clusters ORDER BY file_count DESC")?;
        let rows = stmt.query_map([], Self::row_to_cluster)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    pub fn get_by_id(conn: &Connection, id: i64) -> FMResult<Option<Cluster>> {
        let mut stmt = conn.prepare("SELECT * FROM clusters WHERE id = ?")?;
        let cluster = stmt
            .query_row([id], Self::row_to_cluster)
            .optional()
            .map_err(map_row_err)?;
        Ok(cluster)
    }

    fn row_to_cluster(row: &Row) -> std::result::Result<Cluster, RusqliteError> {
        Ok(Cluster {
            id: row.get(0)?,
            label: row.get(1)?,
            top_keywords_json: row.get(2)?,
            centroid_vec: row.get(3)?,
            file_count: row.get(4)?,
            is_user_renamed: row.get(5)?,
            updated_at: row.get(6)?,
            virtual_folder_id: row.get(7)?,
            parent_cluster_id: row.get(8)?,
            depth: row.get(9)?,
        })
    }
}

/// Repository for tags
pub struct TagsRepo;

impl TagsRepo {
    pub fn get_or_create(conn: &Connection, name: &str) -> FMResult<i64> {
        // Try to get existing
        if let Some(id) = conn
            .query_row("SELECT id FROM tags WHERE name = ?", [name], |row| {
                row.get(0)
            })
            .optional()?
        {
            return Ok(id);
        }

        // Create new
        conn.execute("INSERT INTO tags (name, is_system) VALUES (?, 0)", [name])?;
        Ok(conn.last_insert_rowid())
    }

    pub fn add_file_tag(
        conn: &Connection,
        file_id: i64,
        tag_id: i64,
        confidence: f32,
        source: &str,
    ) -> FMResult<()> {
        conn.execute(
            "INSERT OR REPLACE INTO file_tags (file_id, tag_id, confidence, source) VALUES (?, ?, ?, ?)",
            (file_id, tag_id, confidence, source),
        )?;
        Ok(())
    }

    pub fn get_file_tags(conn: &Connection, file_id: i64) -> FMResult<Vec<(String, f32)>> {
        let mut stmt = conn.prepare(
            "SELECT t.name, ft.confidence FROM tags t JOIN file_tags ft ON t.id = ft.tag_id WHERE ft.file_id = ? ORDER BY ft.confidence DESC"
        )?;
        let rows = stmt.query_map([file_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }
}

/// Repository for user feedback (schema v6: strict NOT NULL columns)
pub struct UserFeedbackRepo;

impl UserFeedbackRepo {
    /// Record a single feedback row. `chosen_target` and `action_type` are NOT NULL.
    pub fn record(conn: &Connection, feedback: &UserFeedback) -> FMResult<i64> {
        conn.execute(
            "INSERT INTO user_feedback (file_id, action_type, predicted_target, chosen_target, created_at) VALUES (?, ?, ?, ?, ?)",
            (&feedback.file_id, &feedback.action_type, &feedback.predicted_target, &feedback.chosen_target, feedback.created_at),
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Backwards-compatible alias for [`Self::record`].
    pub fn add(conn: &Connection, feedback: &UserFeedback) -> FMResult<i64> {
        Self::record(conn, feedback)
    }

    pub fn get_for_file(conn: &Connection, file_id: i64) -> FMResult<Vec<UserFeedback>> {
        let mut stmt =
            conn.prepare("SELECT * FROM user_feedback WHERE file_id = ? ORDER BY created_at DESC")?;
        let rows = stmt.query_map([file_id], Self::row_to_feedback)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Return the most recent feedback rows across all files (newest first).
    pub fn recent(conn: &Connection, limit: usize) -> FMResult<Vec<UserFeedback>> {
        let mut stmt =
            conn.prepare("SELECT * FROM user_feedback ORDER BY created_at DESC, id DESC LIMIT ?")?;
        let rows = stmt.query_map([limit as i64], Self::row_to_feedback)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    fn row_to_feedback(row: &Row) -> std::result::Result<UserFeedback, RusqliteError> {
        Ok(UserFeedback {
            id: row.get(0)?,
            file_id: row.get(1)?,
            action_type: row.get(2)?,
            predicted_target: row.get(3)?,
            chosen_target: row.get(4)?,
            created_at: row.get(5)?,
        })
    }
}

/// Parameters for creating/updating a semantic link
#[derive(Debug, Clone)]
pub struct SemanticLinkParams {
    pub source_type: String,
    pub source_id: i64,
    pub target_type: String,
    pub target_id: i64,
    pub link_type: String,
    pub strength: f32,
    pub provenance: Option<String>,
    pub metadata_json: Option<String>,
}

/// Repository for semantic links (A-MEM)
pub struct SemanticLinksRepo;

impl SemanticLinksRepo {
    /// Create or update a semantic link
    pub fn upsert(conn: &Connection, params: &SemanticLinkParams) -> FMResult<i64> {
        let now = Utc::now().timestamp_millis();
        conn.execute(
            r#"
            INSERT INTO semantic_links (
                source_type, source_id, target_type, target_id,
                link_type, strength, provenance, metadata_json, created_at, updated_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(source_type, source_id, target_type, target_id, link_type) DO UPDATE SET
                strength = excluded.strength,
                provenance = excluded.provenance,
                metadata_json = excluded.metadata_json,
                updated_at = excluded.updated_at
            "#,
            params![
                &params.source_type,
                params.source_id,
                &params.target_type,
                params.target_id,
                &params.link_type,
                params.strength,
                &params.provenance,
                &params.metadata_json,
                now,
                now
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Get links from a source
    pub fn get_by_source(
        conn: &Connection,
        source_type: &str,
        source_id: i64,
        limit: usize,
    ) -> FMResult<Vec<SemanticLink>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, source_type, source_id, target_type, target_id,
                   link_type, strength, provenance, metadata_json, created_at, updated_at
            FROM semantic_links
            WHERE source_type = ? AND source_id = ?
            ORDER BY strength DESC
            LIMIT ?
            "#,
        )?;
        let rows = stmt.query_map(params![source_type, source_id, limit], Self::row_to_link)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get links to a target
    pub fn get_by_target(
        conn: &Connection,
        target_type: &str,
        target_id: i64,
        limit: usize,
    ) -> FMResult<Vec<SemanticLink>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, source_type, source_id, target_type, target_id,
                   link_type, strength, provenance, metadata_json, created_at, updated_at
            FROM semantic_links
            WHERE target_type = ? AND target_id = ?
            ORDER BY strength DESC
            LIMIT ?
            "#,
        )?;
        let rows = stmt.query_map(params![target_type, target_id, limit], Self::row_to_link)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get bidirectional links for a file
    pub fn get_for_file(
        conn: &Connection,
        file_id: i64,
        limit: usize,
    ) -> FMResult<Vec<SemanticLink>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, source_type, source_id, target_type, target_id,
                   link_type, strength, provenance, metadata_json, created_at, updated_at
            FROM semantic_links
            WHERE (source_type = 'file' AND source_id = ?)
               OR (target_type = 'file' AND target_id = ?)
            ORDER BY strength DESC
            LIMIT ?
            "#,
        )?;
        let rows = stmt.query_map(params![file_id, file_id, limit], Self::row_to_link)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get links by type
    pub fn get_by_type(
        conn: &Connection,
        link_type: &str,
        limit: usize,
    ) -> FMResult<Vec<SemanticLink>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, source_type, source_id, target_type, target_id,
                   link_type, strength, provenance, metadata_json, created_at, updated_at
            FROM semantic_links
            WHERE link_type = ?
            ORDER BY strength DESC
            LIMIT ?
            "#,
        )?;
        let rows = stmt.query_map(params![link_type, limit], Self::row_to_link)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Delete a specific link
    pub fn delete(
        conn: &Connection,
        source_type: &str,
        source_id: i64,
        target_type: &str,
        target_id: i64,
        link_type: &str,
    ) -> FMResult<()> {
        conn.execute(
            "DELETE FROM semantic_links WHERE source_type = ? AND source_id = ? AND target_type = ? AND target_id = ? AND link_type = ?",
            params![source_type, source_id, target_type, target_id, link_type],
        )?;
        Ok(())
    }

    fn row_to_link(row: &Row) -> std::result::Result<SemanticLink, RusqliteError> {
        Ok(SemanticLink {
            id: row.get(0)?,
            source_type: row.get(1)?,
            source_id: row.get(2)?,
            target_type: row.get(3)?,
            target_id: row.get(4)?,
            link_type: row.get(5)?,
            strength: row.get(6)?,
            provenance: row.get(7)?,
            metadata_json: row.get(8)?,
            created_at: row.get(9)?,
            updated_at: row.get(10)?,
        })
    }
}

/// Repository for co-access edges (A-MEM)
pub struct CoAccessRepo;

impl CoAccessRepo {
    /// Increment co-access count between two files
    pub fn increment(conn: &Connection, file_a: i64, file_b: i64) -> FMResult<()> {
        // Ensure consistent ordering (file_id_1 < file_id_2)
        let (id_1, id_2) = if file_a < file_b {
            (file_a, file_b)
        } else {
            (file_b, file_a)
        };
        let now = Utc::now().timestamp_millis();

        conn.execute(
            r#"
            INSERT INTO co_access_edges (file_id_1, file_id_2, access_count, last_accessed_at, first_accessed_at)
            VALUES (?, ?, 1, ?, ?)
            ON CONFLICT(file_id_1, file_id_2) DO UPDATE SET
                access_count = access_count + 1,
                last_accessed_at = excluded.last_accessed_at
            "#,
            (id_1, id_2, now, now),
        )?;
        Ok(())
    }

    /// Get top related files by co-access frequency
    pub fn get_top_related(
        conn: &Connection,
        file_id: i64,
        limit: usize,
    ) -> FMResult<Vec<(i64, i64)>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT CASE WHEN file_id_1 = ? THEN file_id_2 ELSE file_id_1 END as other_id, access_count
            FROM co_access_edges
            WHERE file_id_1 = ? OR file_id_2 = ?
            ORDER BY access_count DESC
            LIMIT ?
            "#,
        )?;
        let rows = stmt.query_map(params![file_id, file_id, file_id, limit], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get co-access edges with full details
    pub fn get_edges(conn: &Connection, limit: usize) -> FMResult<Vec<CoAccessEdge>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, file_id_1, file_id_2, access_count, last_accessed_at, first_accessed_at
            FROM co_access_edges
            ORDER BY access_count DESC
            LIMIT ?
            "#,
        )?;
        let rows = stmt.query_map([limit], Self::row_to_edge)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get co-access edge between two specific files
    pub fn get_edge(conn: &Connection, file_a: i64, file_b: i64) -> FMResult<Option<CoAccessEdge>> {
        let (id_1, id_2) = if file_a < file_b {
            (file_a, file_b)
        } else {
            (file_b, file_a)
        };
        let mut stmt = conn.prepare(
            "SELECT id, file_id_1, file_id_2, access_count, last_accessed_at, first_accessed_at 
             FROM co_access_edges WHERE file_id_1 = ? AND file_id_2 = ?",
        )?;
        let edge = stmt
            .query_row([id_1, id_2], Self::row_to_edge)
            .optional()
            .map_err(map_row_err)?;
        Ok(edge)
    }

    fn row_to_edge(row: &Row) -> std::result::Result<CoAccessEdge, RusqliteError> {
        Ok(CoAccessEdge {
            id: row.get(0)?,
            file_id_1: row.get(1)?,
            file_id_2: row.get(2)?,
            access_count: row.get(3)?,
            last_accessed_at: row.get(4)?,
            first_accessed_at: row.get(5)?,
        })
    }
}

/// Parameters for creating a virtual folder
#[derive(Debug, Clone, Default)]
pub struct VirtualFolderCreateParams {
    pub name: String,
    pub description: Option<String>,
    pub query_json: String,
    pub is_shortcut: bool,
    pub target_path: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub sort_order: i32,
    pub owner_root_id: Option<i64>,
}

/// Parameters for updating a virtual folder
#[derive(Debug, Clone, Default)]
pub struct VirtualFolderUpdateParams {
    pub name: Option<String>,
    pub description: Option<String>,
    pub query_json: Option<String>,
    pub is_shortcut: Option<bool>,
    pub target_path: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub sort_order: Option<i32>,
    pub owner_root_id: Option<i64>,
}

/// Repository for virtual folders (Smart Folders + Shortcuts)
pub struct VirtualFoldersRepo;

impl VirtualFoldersRepo {
    /// Create a new virtual folder or shortcut
    pub fn create(conn: &Connection, params: &VirtualFolderCreateParams) -> FMResult<i64> {
        let now = Utc::now().timestamp_millis();
        let is_shortcut_i = if params.is_shortcut { 1 } else { 0 };
        conn.execute(
            r#"
            INSERT INTO virtual_folders (
                name, description, query_json, is_shortcut, target_path,
                icon, color, sort_order, created_at, updated_at, owner_root_id
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
            params![
                &params.name,
                &params.description,
                &params.query_json,
                is_shortcut_i,
                &params.target_path,
                &params.icon,
                &params.color,
                params.sort_order,
                now,
                now,
                params.owner_root_id
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Create a shortcut (alias to existing path)
    pub fn create_shortcut(
        conn: &Connection,
        name: &str,
        target_path: &str,
        icon: Option<&str>,
        color: Option<&str>,
        sort_order: i32,
        owner_root_id: Option<i64>,
    ) -> FMResult<i64> {
        let now = Utc::now().timestamp_millis();
        conn.execute(
            r#"
            INSERT INTO virtual_folders (
                name, description, query_json, is_shortcut, target_path,
                icon, color, sort_order, created_at, updated_at, owner_root_id
            ) VALUES (?, '', '', 1, ?, ?, ?, ?, ?, ?, ?)
            "#,
            params![
                name,
                target_path,
                icon,
                color,
                sort_order,
                now,
                now,
                owner_root_id
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Get all virtual folders (both saved searches and shortcuts)
    pub fn get_all(conn: &Connection) -> FMResult<Vec<VirtualFolder>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, name, description, query_json, is_shortcut, target_path,
                   icon, color, sort_order, created_at, updated_at, owner_root_id
            FROM virtual_folders
            ORDER BY sort_order, created_at DESC
            "#,
        )?;
        let rows = stmt.query_map([], Self::row_to_virtual_folder)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get virtual folders by root
    pub fn get_by_root(conn: &Connection, root_id: i64) -> FMResult<Vec<VirtualFolder>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, name, description, query_json, is_shortcut, target_path,
                   icon, color, sort_order, created_at, updated_at, owner_root_id
            FROM virtual_folders
            WHERE owner_root_id = ?
            ORDER BY sort_order, created_at DESC
            "#,
        )?;
        let rows = stmt.query_map([root_id], Self::row_to_virtual_folder)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get only shortcuts
    pub fn get_shortcuts(conn: &Connection) -> FMResult<Vec<VirtualFolder>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, name, description, query_json, is_shortcut, target_path,
                   icon, color, sort_order, created_at, updated_at, owner_root_id
            FROM virtual_folders
            WHERE is_shortcut = 1
            ORDER BY sort_order, created_at DESC
            "#,
        )?;
        let rows = stmt.query_map([], Self::row_to_virtual_folder)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get only virtual folders (saved searches)
    pub fn get_virtual_folders(conn: &Connection) -> FMResult<Vec<VirtualFolder>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, name, description, query_json, is_shortcut, target_path,
                   icon, color, sort_order, created_at, updated_at, owner_root_id
            FROM virtual_folders
            WHERE is_shortcut = 0
            ORDER BY sort_order, created_at DESC
            "#,
        )?;
        let rows = stmt.query_map([], Self::row_to_virtual_folder)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    /// Get a virtual folder by ID
    pub fn get_by_id(conn: &Connection, id: i64) -> FMResult<Option<VirtualFolder>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, name, description, query_json, is_shortcut, target_path,
                   icon, color, sort_order, created_at, updated_at, owner_root_id
            FROM virtual_folders
            WHERE id = ?
            "#,
        )?;
        let folder = stmt
            .query_row([id], Self::row_to_virtual_folder)
            .optional()
            .map_err(map_row_err)?;
        Ok(folder)
    }

    /// Update a virtual folder
    pub fn update(conn: &Connection, id: i64, params: &VirtualFolderUpdateParams) -> FMResult<()> {
        let now = Utc::now().timestamp_millis();

        // Build dynamic update query
        let mut updates = Vec::new();
        let mut param_values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(name) = &params.name {
            updates.push("name = ?");
            param_values.push(Box::new(name.clone()));
        }
        if let Some(description) = &params.description {
            updates.push("description = ?");
            param_values.push(Box::new(description.clone()));
        }
        if let Some(query_json) = &params.query_json {
            updates.push("query_json = ?");
            param_values.push(Box::new(query_json.clone()));
        }
        if let Some(is_shortcut) = params.is_shortcut {
            updates.push("is_shortcut = ?");
            param_values.push(Box::new(if is_shortcut { 1 } else { 0 }));
        }
        if let Some(target_path) = &params.target_path {
            updates.push("target_path = ?");
            param_values.push(Box::new(target_path.clone()));
        }
        if let Some(icon) = &params.icon {
            updates.push("icon = ?");
            param_values.push(Box::new(icon.clone()));
        }
        if let Some(color) = &params.color {
            updates.push("color = ?");
            param_values.push(Box::new(color.clone()));
        }
        if let Some(sort_order) = params.sort_order {
            updates.push("sort_order = ?");
            param_values.push(Box::new(sort_order));
        }
        if let Some(owner_root_id) = params.owner_root_id {
            updates.push("owner_root_id = ?");
            param_values.push(Box::new(owner_root_id));
        }

        if updates.is_empty() {
            return Ok(());
        }

        updates.push("updated_at = ?");
        param_values.push(Box::new(now));
        param_values.push(Box::new(id));

        let sql = format!(
            "UPDATE virtual_folders SET {} WHERE id = ?",
            updates.join(", ")
        );
        let params_ref: Vec<&dyn rusqlite::ToSql> =
            param_values.iter().map(|p| p.as_ref()).collect();
        conn.execute(&sql, rusqlite::params_from_iter(params_ref))?;
        Ok(())
    }

    /// Delete a virtual folder
    pub fn delete(conn: &Connection, id: i64) -> FMResult<()> {
        conn.execute("DELETE FROM virtual_folders WHERE id = ?", [id])?;
        Ok(())
    }

    /// Resolve a shortcut to its target path
    pub fn resolve_shortcut(conn: &Connection, id: i64) -> FMResult<Option<String>> {
        let mut stmt = conn
            .prepare("SELECT target_path FROM virtual_folders WHERE id = ? AND is_shortcut = 1")?;
        let path: Option<String> = stmt.query_row([id], |row| row.get(0)).optional()?;
        Ok(path)
    }

    fn row_to_virtual_folder(row: &Row) -> std::result::Result<VirtualFolder, RusqliteError> {
        Ok(VirtualFolder {
            id: row.get(0)?,
            name: row.get(1)?,
            description: row.get(2)?,
            query_json: row.get(3)?,
            is_shortcut: row.get(4)?,
            target_path: row.get(5)?,
            icon: row.get(6)?,
            color: row.get(7)?,
            sort_order: row.get(8)?,
            created_at: row.get(9)?,
            updated_at: row.get(10)?,
            owner_root_id: row.get(11)?,
        })
    }
}

/// Repository for action log
pub struct ActionLogRepo;

impl ActionLogRepo {
    pub fn log_step(conn: &Connection, entry: &ActionLogEntry) -> FMResult<()> {
        conn.execute(
            r#"
            INSERT INTO action_log (tx_id, step_idx, op_type, old_path, new_path, blake3_hash, status, executed_at, rolled_back_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
            params![
                &entry.tx_id, entry.step_idx, &entry.op_type, &entry.old_path,
                &entry.new_path, &entry.blake3_hash, &entry.status,
                entry.executed_at, entry.rolled_back_at
            ],
        )?;
        Ok(())
    }

    pub fn get_transaction(conn: &Connection, tx_id: &str) -> FMResult<Vec<ActionLogEntry>> {
        let mut stmt =
            conn.prepare("SELECT * FROM action_log WHERE tx_id = ? ORDER BY step_idx")?;
        let rows = stmt.query_map([tx_id], Self::row_to_entry)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    pub fn get_recent(conn: &Connection, limit: usize) -> FMResult<Vec<ActionHistoryEntry>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT tx_id, MAX(executed_at) as timestamp, COUNT(*) as operation_count,
                   MAX(status) as status,
                   GROUP_CONCAT(op_type || ' ' || COALESCE(old_path, '') || ' -> ' || COALESCE(new_path, ''), '; ') as summary
            FROM action_log
            GROUP BY tx_id
            ORDER BY timestamp DESC
            LIMIT ?
            "#
        )?;
        let rows = stmt.query_map([limit], Self::row_to_history_entry)?;
        let mut results = Vec::new();
        for row in rows {
            results.push(row.map_err(map_row_err)?);
        }
        Ok(results)
    }

    pub fn mark_rolled_back(conn: &Connection, tx_id: &str) -> FMResult<()> {
        let timestamp = Utc::now().timestamp_millis();
        conn.execute(
            "UPDATE action_log SET status = 'rolled_back', rolled_back_at = ? WHERE tx_id = ?",
            (timestamp, tx_id),
        )?;
        Ok(())
    }

    fn row_to_entry(row: &Row) -> std::result::Result<ActionLogEntry, RusqliteError> {
        Ok(ActionLogEntry {
            tx_id: row.get(0)?,
            step_idx: row.get(1)?,
            op_type: row.get(2)?,
            old_path: row.get(3)?,
            new_path: row.get(4)?,
            blake3_hash: row.get(5)?,
            status: row.get(6)?,
            executed_at: row.get(7)?,
            rolled_back_at: row.get(8)?,
        })
    }

    fn row_to_history_entry(row: &Row) -> std::result::Result<ActionHistoryEntry, RusqliteError> {
        Ok(ActionHistoryEntry {
            tx_id: row.get(0)?,
            timestamp: row.get(1)?,
            operation_count: row.get(2)?,
            status: row.get(3)?,
            summary: row.get(4)?,
        })
    }

    /// Store rollback point
    pub fn store_rollback_point(conn: &Connection, point: &RollbackPoint) -> FMResult<()> {
        let data =
            serde_json::to_string(point).map_err(|e| FileMindError::Internal(e.to_string()))?;
        conn.execute(
            "INSERT OR REPLACE INTO rollback_points (id, transaction_id, plan_id, plan_name, created_at, data) VALUES (?, ?, ?, ?, ?, ?)",
            (&point.id, &point.transaction_id, &point.plan_id, &point.plan_name, point.created_at.timestamp_millis(), &data),
        )?;
        Ok(())
    }

    /// Record rollback result
    pub fn record_rollback(conn: &Connection, result: &RollbackResult) -> FMResult<()> {
        conn.execute(
            "INSERT INTO rollback_results (transaction_id, success, steps_rolled_back, steps_failed, errors, started_at, completed_at, duration_ms) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            (&result.transaction_id, result.success, result.steps_rolled_back as i64, result.steps_failed as i64, &result.errors.join("; "), result.started_at.timestamp_millis(), result.completed_at.timestamp_millis(), result.duration_ms as i64),
        )?;
        Ok(())
    }

    /// Cleanup old rollback points
    pub fn cleanup_rollback_points(conn: &Connection, cutoff: DateTime<Utc>) -> FMResult<usize> {
        let cutoff_ms = cutoff.timestamp_millis();
        let deleted = conn.execute(
            "DELETE FROM rollback_points WHERE created_at < ?",
            [cutoff_ms],
        )?;
        Ok(deleted)
    }
}

/// FTS5 query sanitizer.
///
/// Guarantees the produced string is always a valid FTS5 MATCH expression:
/// every whitespace-separated token that is not a plain alphanumeric/underscore
/// word (or a standalone boolean operator) is wrapped in a double-quoted string
/// with internal quotes doubled. This neutralises every FTS5 metacharacter
/// (`" * ^ - + : ( ) # .` …), column filters, and operator injection, so
/// adversarial input can never raise "fts5: syntax error".
pub fn sanitize_fts5_query(query: &str) -> String {
    let tokens: Vec<&str> = query.split_whitespace().filter(|t| !t.is_empty()).collect();
    let is_op = |t: &str| matches!(t, "AND" | "OR" | "NOT" | "NEAR");

    let mut result = String::with_capacity(query.len() * 2);
    let mut prev_value = false;

    for (i, tok) in tokens.iter().enumerate() {
        let next_is_value = tokens.get(i + 1).is_some_and(|t| !is_op(t));
        // A boolean operator is only valid between two value tokens; otherwise it
        // is emitted as a literal word so a query of only operators still parses.
        let emit_as_op = is_op(tok) && prev_value && next_is_value;

        if !result.is_empty() {
            result.push(' ');
        }

        if emit_as_op {
            result.push_str(tok);
            prev_value = false;
        } else if is_op(tok) {
            // Reserved operator word outside operator position must be quoted so
            // FTS5 treats it as a literal search term, not a dangling operator.
            result.push('"');
            result.push_str(tok);
            result.push('"');
            prev_value = true;
        } else if tok.chars().all(|c| c.is_alphanumeric() || c == '_') {
            // Plain word (Unicode letters/digits included) — safe as a bareword.
            result.push_str(tok);
            prev_value = true;
        } else {
            // Treat the whole token as a quoted string; double any internal quote.
            result.push('"');
            for c in tok.chars() {
                if c == '"' {
                    result.push('"');
                }
                result.push(c);
            }
            result.push('"');
            prev_value = true;
        }
    }

    result.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_fts5_query() {
        assert_eq!(sanitize_fts5_query("hello world"), "hello world");
        // Tokens with any non-alphanumeric char are quoted as a whole string.
        assert_eq!(sanitize_fts5_query("C++"), "\"C++\"");
        assert_eq!(sanitize_fts5_query("C#"), "\"C#\"");
        assert_eq!(sanitize_fts5_query("foo*bar"), "\"foo*bar\"");
        assert_eq!(sanitize_fts5_query("(test))"), "\"(test))\"");
        assert_eq!(
            sanitize_fts5_query("path/to/file.rs"),
            "\"path/to/file.rs\""
        );
        // Standalone boolean operators are preserved.
        assert_eq!(sanitize_fts5_query("test AND prod"), "test AND prod");
        // Internal quotes are doubled.
        assert_eq!(sanitize_fts5_query("\"quoted"), "\"\"\"quoted\"");
        // Unicode barewords pass through; emoji is quoted.
        assert_eq!(sanitize_fts5_query("中文"), "中文");
        assert_eq!(sanitize_fts5_query("😀"), "\"😀\"");
        // Empty / whitespace-only input yields an empty (valid) query.
        assert_eq!(sanitize_fts5_query("   "), "");
    }

    #[test]
    fn test_remove_root_cascades_cleanly() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::migrations::run_migrations(&conn).unwrap();

        let root = RootsRepo::add(&conn, "C:\\temp\\watched", Some("Watched")).unwrap();

        conn.execute(
            "INSERT INTO files (root_id, rel_path, abs_path, parent_rel_path, filename, extension, size_bytes, mtime_ns, status)
             VALUES (?, 'doc.txt', 'C:\\temp\\watched\\doc.txt', '', 'doc.txt', 'txt', 128, 1000, 'indexed')",
            [root.id],
        )
        .unwrap();
        let file_id = conn.last_insert_rowid();

        conn.execute(
            "INSERT INTO chunks (file_id, chunk_index, content) VALUES (?, 0, 'invoice total amount')",
            [file_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO file_index_state (file_id, state, updated_at, created_at) VALUES (?, 'indexed', 1000, 1000)",
            [file_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO user_feedback (file_id, action_type, predicted_target, chosen_target, created_at) VALUES (?, 'move', 'Finance', 'Invoices', 1000)",
            [file_id],
        )
        .unwrap();

        RootsRepo::remove(&conn, root.id).unwrap();

        let root_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM roots WHERE id = ?", [root.id], |r| {
                r.get(0)
            })
            .unwrap();
        let file_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM files WHERE root_id = ?",
                [root.id],
                |r| r.get(0),
            )
            .unwrap();
        let chunk_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM chunks WHERE file_id = ?",
                [file_id],
                |r| r.get(0),
            )
            .unwrap();
        let fts_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM files_fts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(root_count, 0);
        assert_eq!(file_count, 0);
        assert_eq!(chunk_count, 0);
        assert_eq!(fts_count, 0);
    }

    #[test]
    fn test_remove_root_legacy_no_action_fk() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE roots (id INTEGER PRIMARY KEY, abs_path TEXT NOT NULL, label TEXT, volume_id TEXT, enabled INTEGER DEFAULT 1, last_scan_at INTEGER);
             CREATE TABLE virtual_folders (id INTEGER PRIMARY KEY, name TEXT, owner_root_id INTEGER REFERENCES roots(id) ON DELETE SET NULL);
             CREATE TABLE files (id INTEGER PRIMARY KEY, root_id INTEGER REFERENCES roots(id), abs_path TEXT);",
        )
        .unwrap();

        conn.execute(
            "INSERT INTO roots (id, abs_path) VALUES (1, 'C:\\legacy')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO files (id, root_id, abs_path) VALUES (10, 1, 'C:\\legacy\\a.txt')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO virtual_folders (id, name, owner_root_id) VALUES (5, 'Shortcut', 1)",
            [],
        )
        .unwrap();

        RootsRepo::remove(&conn, 1).unwrap();

        let roots_left: i64 = conn
            .query_row("SELECT COUNT(*) FROM roots", [], |r| r.get(0))
            .unwrap();
        let files_left: i64 = conn
            .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
            .unwrap();
        let vf_owner: Option<i64> = conn
            .query_row(
                "SELECT owner_root_id FROM virtual_folders WHERE id = 5",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(roots_left, 0);
        assert_eq!(files_left, 0);
        assert_eq!(vf_owner, None);
    }
}
