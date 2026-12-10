//! FileMind Store - SQLite WAL + migrations + FTS5 + sqlite-vec + action_log

pub mod migrations;
pub mod repository;
pub mod vec_store;

pub use self::store::ReadConnection;
pub use self::store::Store;
pub use self::store::WriterQueue;
use crate::vec_store::create_vec_table;
pub use migrations::run_migrations;
pub use repository::*;

use chrono::Utc;
use filemind_core::{
    models::{
        CoAccessEdge, ExtensionStat, FileEntry, FolderEntry, SemanticLink, StorageStats,
        UserFeedback, VirtualFolder,
    },
    FileMindError, Result, DEFAULT_EMBEDDING_DIM, SCHEMA_VERSION,
};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Mutex;

/// Configure SQLite connection with optimal pragmas
pub fn configure_connection(conn: &Connection) -> Result<()> {
    // WAL mode for concurrent reads
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA mmap_size = 268435456;
         PRAGMA page_size = 4096;
         PRAGMA cache_size = -32768;", // 32MB cache
    )?;

    Ok(())
}

/// Open a new SQLite connection with proper configuration
pub fn open_connection(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;

    configure_connection(&conn)?;
    Ok(conn)
}

/// Verify schema version matches expected version
pub fn verify_schema_version(conn: &Connection) -> Result<()> {
    let version: i32 = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);

    if version != SCHEMA_VERSION {
        return Err(FileMindError::config(format!(
            "Schema version mismatch: expected {}, found {}. Run migrations.",
            SCHEMA_VERSION, version
        )));
    }

    Ok(())
}

/// Verify model compatibility on startup
pub fn verify_model_compatibility(
    conn: &Connection,
    active_model_id: &str,
    embedding_dim: usize,
) -> Result<()> {
    let stored_model: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'active_model_id'",
            [],
            |row| row.get(0),
        )
        .ok();

    let stored_dim: Option<usize> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'embedding_dim'",
            [],
            |row| {
                let s: String = row.get(0)?;
                s.parse().ok().ok_or(rusqlite::Error::InvalidColumnType(
                    0,
                    "embedding_dim".to_string(),
                    rusqlite::types::Type::Text,
                ))
            },
        )
        .ok();

    if let Some(model) = stored_model {
        if model != active_model_id {
            return Err(FileMindError::config(format!(
                "Model mismatch: database has '{}', but '{}' is loaded. Re-index required.",
                model, active_model_id
            )));
        }
    }

    if let Some(dim) = stored_dim {
        if dim != embedding_dim {
            return Err(FileMindError::config(format!(
                "Embedding dimension mismatch: database has {}, but model produces {}. Re-index required.",
                dim, embedding_dim
            )));
        }
    }

    Ok(())
}

mod store {
    use super::*;

    type WriterOp = Box<dyn FnOnce(&mut Connection) -> Result<()> + Send>;

    /// Thread-safe writer queue for serialized database writes
    pub struct WriterQueue {
        sender: crossbeam_channel::Sender<WriterOp>,
        _handle: std::thread::JoinHandle<()>,
    }

    impl WriterQueue {
        /// Create a new writer queue with a dedicated connection
        pub fn new(db_path: &Path) -> Result<Self> {
            let (sender, receiver) = crossbeam_channel::unbounded::<WriterOp>();
            let db_path = db_path.to_path_buf();

            let handle = std::thread::spawn(move || {
                let conn = open_connection(&db_path).expect("Failed to open writer connection");
                let mut conn = conn;

                for operation in receiver {
                    if let Err(e) = operation(&mut conn) {
                        tracing::error!("Writer queue operation failed: {}", e);
                    }
                }
            });

            Ok(Self {
                sender,
                _handle: handle,
            })
        }

        /// Submit a write operation to the queue
        pub fn write<F>(&self, op: F) -> Result<()>
        where
            F: FnOnce(&mut Connection) -> Result<()> + Send + 'static,
        {
            self.sender
                .send(Box::new(op))
                .map_err(|_| FileMindError::Database(rusqlite::Error::ExecuteReturnedResults))?;
            Ok(())
        }

        /// Submit a write operation and wait for result
        pub fn write_blocking<F, T>(&self, op: F) -> Result<T>
        where
            F: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
            T: Send + 'static,
        {
            let (tx, rx) = crossbeam_channel::bounded(1);
            self.sender
                .send(Box::new(move |conn| {
                    let result = op(conn);
                    tx.send(result)
                        .map_err(|_| FileMindError::Internal("Failed to send result".to_string()))
                }))
                .map_err(|_| FileMindError::Database(rusqlite::Error::ExecuteReturnedResults))?;

            rx.recv()
                .map_err(|_| FileMindError::Internal("Writer thread died".to_string()))?
        }

        /// Flush all pending writes and checkpoint WAL
        pub fn flush(&self) -> Result<()> {
            // Send a no-op to ensure all previous operations are processed
            self.write_blocking(|conn| {
                // Checkpoint WAL to ensure all writes are persisted to the main database file
                conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
                Ok(())
            })
        }
    }

    /// Shared store with read connections pool and writer queue
    pub struct Store {
        db_path: std::path::PathBuf,
        writer: Arc<WriterQueue>,
        read_pool: Arc<Mutex<Vec<Connection>>>,
    }

    impl Store {
        /// Create a new store with initialized database
        pub fn new(db_path: &Path, config: filemind_core::Config) -> Result<Self> {
            // Ensure parent directory exists
            if let Some(parent) = db_path.parent() {
                std::fs::create_dir_all(parent).map_err(FileMindError::Io)?;
            }

            // Open initial connection and run migrations
            let conn = open_connection(db_path)?;
            run_migrations(&conn)?;

            // Initialize meta table with current config
            initialize_meta(&conn, &config)?;

            // Create sqlite-vec virtual table for two-stage vector retrieval
            create_vec_table(&conn, DEFAULT_EMBEDDING_DIM)?;

            drop(conn);

            // Create writer queue
            let writer = Arc::new(WriterQueue::new(db_path)?);

            // Create read pool
            let read_pool = Arc::new(Mutex::new(Vec::new()));

            Ok(Self {
                db_path: db_path.to_path_buf(),
                writer,
                read_pool,
            })
        }

        /// Get a read connection from the pool
        pub async fn read_conn(&self) -> Result<ReadConnection> {
            let mut pool = self.read_pool.lock().await;

            if let Some(conn) = pool.pop() {
                // Verify connection is still valid
                if conn.execute("SELECT 1", []).is_ok() {
                    return Ok(ReadConnection {
                        conn: Some(conn),
                        pool: self.read_pool.clone(),
                    });
                }
            }

            // Create new connection
            let conn = open_connection(&self.db_path)?;
            Ok(ReadConnection {
                conn: Some(conn),
                pool: self.read_pool.clone(),
            })
        }

        /// Get the writer queue
        pub fn writer(&self) -> &Arc<WriterQueue> {
            &self.writer
        }

        /// Flush all pending writes and checkpoint WAL
        pub fn flush(&self) -> Result<()> {
            self.writer.flush()
        }

        /// Execute a write operation
        pub fn write<F>(&self, op: F) -> Result<()>
        where
            F: FnOnce(&mut Connection) -> Result<()> + Send + 'static,
        {
            self.writer.write(op)
        }

        /// Execute a write operation and wait for result
        pub fn write_blocking<F, T>(&self, op: F) -> Result<T>
        where
            F: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
            T: Send + 'static,
        {
            self.writer.write_blocking(op)
        }

        /// Get all watched roots
        pub async fn get_roots(&self) -> Result<Vec<filemind_core::models::Root>> {
            let conn = self.read_conn().await?;
            RootsRepo::get_all(conn.conn())
        }

        /// Add a watched root
        pub async fn add_root(
            &self,
            abs_path: &str,
            label: Option<&str>,
        ) -> Result<filemind_core::models::Root> {
            let abs_path = abs_path.to_string();
            let label = label.map(|s| s.to_string());
            self.write_blocking(move |conn| RootsRepo::add(conn, &abs_path, label.as_deref()))
        }

        /// Update a watched root's path and label
        pub async fn update_root(
            &self,
            id: i64,
            abs_path: &str,
            label: Option<&str>,
        ) -> Result<filemind_core::models::Root> {
            let abs_path = abs_path.to_string();
            let label = label.map(|s| s.to_string());
            self.write_blocking(move |conn| {
                RootsRepo::update(conn, id, &abs_path, label.as_deref())
            })
        }

        /// Remove a watched root
        pub async fn remove_root(&self, id: i64) -> Result<()> {
            self.write_blocking(move |conn| RootsRepo::remove(conn, id))
        }

        /// Get action history
        pub async fn get_action_history(
            &self,
            limit: usize,
        ) -> Result<Vec<filemind_core::models::ActionHistoryEntry>> {
            let conn = self.read_conn().await?;
            ActionLogRepo::get_recent(conn.conn(), limit)
        }

        /// Search files by keyword using FTS5
        pub async fn search_keyword(
            &self,
            query: &str,
            limit: usize,
        ) -> Result<Vec<filemind_core::models::File>> {
            let query = query.to_string();
            self.write_blocking(move |conn| {
                let sanitized = crate::sanitize_fts5_query(&query);
                // An empty / whitespace-only query has no FTS5 expression; return
                // no results rather than issuing an invalid `MATCH ''`.
                if sanitized.is_empty() {
                    return Ok(Vec::new());
                }
                FilesRepo::search_fts(conn, &sanitized, limit)
            })
        }

        /// Search files by vector similarity
        pub async fn search_vectors(
            &self,
            query_vector: &[f32],
            limit: usize,
        ) -> Result<Vec<(i64, f32)>> {
            let query_vector = query_vector.to_vec();
            self.write_blocking(move |conn| {
                crate::vec_store::vector_search(conn, &query_vector, limit)
            })
        }

        /// Get a file by ID
        pub async fn get_file(&self, file_id: i64) -> Result<Option<filemind_core::models::File>> {
            self.write_blocking(move |conn| FilesRepo::get_by_id(conn, file_id))
        }

        /// Get a file by absolute path
        pub async fn get_file_by_path(
            &self,
            abs_path: &str,
        ) -> Result<Option<filemind_core::models::File>> {
            let abs_path = abs_path.to_string();
            self.write_blocking(move |conn| FilesRepo::get_by_abs_path(conn, &abs_path))
        }

        /// Update file embedding
        pub async fn update_file_embedding(&self, file_id: i64, vector: &[f32]) -> Result<()> {
            let vector = vector.to_vec();
            self.write(move |conn| {
                FilesRepo::update_embedding(conn, file_id, &vector, "all-MiniLM-L6-v2")
            })
        }

        /// Update file category
        pub async fn update_file_category(
            &self,
            file_id: i64,
            category: &filemind_core::models::FileCategory,
        ) -> Result<()> {
            let category = format!("{:?}", category);
            self.write(move |conn| FilesRepo::update_category(conn, file_id, &category, 1.0))
        }

        /// Update file with all fields
        pub async fn update_file(&self, file: &filemind_core::models::File) -> Result<()> {
            let file = file.clone();
            self.write(move |conn| FilesRepo::update_file(conn, &file))
        }

        /// Update file cluster
        pub async fn update_file_cluster(&self, file_id: i64, cluster_id: i64) -> Result<()> {
            self.write(move |conn| FilesRepo::update_cluster(conn, file_id, cluster_id))
        }

        /// Get files without embeddings (for reindexing)
        pub async fn get_files_without_embeddings(
            &self,
        ) -> Result<Vec<filemind_core::models::File>> {
            self.write_blocking(move |conn| FilesRepo::get_without_embeddings(conn))
        }

        /// Get all files
        pub async fn get_all_files(&self) -> Result<Vec<filemind_core::models::File>> {
            let conn = self.read_conn().await?;
            FilesRepo::get_all(conn.conn())
        }

        /// Get files by root ID
        pub async fn get_files_by_root(
            &self,
            root_id: i64,
        ) -> Result<Vec<filemind_core::models::File>> {
            self.write_blocking(move |conn| FilesRepo::get_by_root(conn, root_id))
        }

        /// Get tags for a file
        pub async fn get_file_tags(&self, file_id: i64) -> Result<Vec<String>> {
            self.write_blocking(move |conn| {
                TagsRepo::get_file_tags(conn, file_id)
                    .map(|tags| tags.into_iter().map(|(name, _)| name).collect())
            })
        }

        /// Get duplicates by exact hash match
        pub async fn get_exact_duplicates(&self) -> Result<Vec<Vec<filemind_core::models::File>>> {
            self.write_blocking(|conn| FilesRepo::get_duplicates_by_size(conn))
        }

        /// Get all clusters
        pub async fn get_clusters(&self) -> Result<Vec<filemind_core::models::Cluster>> {
            let conn = self.read_conn().await?;
            ClustersRepo::get_all(conn.conn())
        }

        /// Get all files that have a stored document embedding vector
        pub async fn get_indexed_file_vectors(
            &self,
        ) -> Result<Vec<(filemind_core::models::File, Vec<f32>)>> {
            self.write_blocking(|conn| {
                let files = FilesRepo::get_all(conn)?;
                let mut out = Vec::new();
                for f in files {
                    if let Some(ref bytes) = f.doc_vector {
                        if let Ok(vec) = bincode::deserialize::<Vec<f32>>(bytes) {
                            if !vec.is_empty() {
                                out.push((f, vec));
                            }
                        }
                    }
                }
                Ok(out)
            })
        }

        /// Get files belonging to a specific cluster (or its children if parent Smart Folder)
        pub async fn get_cluster_files(
            &self,
            cluster_id: i64,
        ) -> Result<Vec<filemind_core::models::File>> {
            self.write_blocking(move |conn| FilesRepo::get_by_cluster(conn, cluster_id))
        }

        /// Get the next available cluster ID
        pub async fn next_cluster_id(&self) -> Result<i64> {
            let conn = self.read_conn().await?;
            let max_id: i64 = conn
                .conn()
                .query_row("SELECT COALESCE(MAX(id), 0) FROM clusters", [], |r| {
                    r.get(0)
                })
                .map_err(FileMindError::Database)?;
            Ok(max_id + 1)
        }

        /// Replace clusters for a specific parent Smart Folder label (keeping other folders' Smart Folders)
        pub async fn replace_folder_clusters(
            &self,
            parent_label: &str,
            clusters: Vec<filemind_core::models::Cluster>,
            assignments: Vec<(i64, Option<i64>)>,
        ) -> Result<()> {
            let parent_label = parent_label.to_string();
            self.write_blocking(move |conn| {
                let tx = conn.unchecked_transaction()?;
                // Find existing parent cluster with this label (if regenerating for same folder)
                let existing_parent: std::result::Result<i64, _> = tx.query_row(
                    "SELECT id FROM clusters WHERE parent_cluster_id IS NULL AND label = ? LIMIT 1",
                    [&parent_label],
                    |r| r.get(0),
                );
                if let Ok(old_parent_id) = existing_parent {
                    tx.execute(
                        "UPDATE files SET cluster_id = NULL WHERE cluster_id = ?1 OR cluster_id IN (SELECT id FROM clusters WHERE parent_cluster_id = ?1)",
                        [old_parent_id],
                    )?;
                    tx.execute(
                        "DELETE FROM clusters WHERE parent_cluster_id = ?1 OR id = ?1",
                        [old_parent_id],
                    )?;
                }
                for c in &clusters {
                    ClustersRepo::upsert(&tx, c)?;
                }
                for (file_id, cid) in assignments {
                    if let Some(cluster_id) = cid {
                        FilesRepo::update_cluster(&tx, file_id, cluster_id)?;
                    }
                }
                tx.commit()?;
                Ok(())
            })
        }

        /// Replace clusters and update file cluster assignments in one transaction
        pub async fn replace_clusters(
            &self,
            clusters: Vec<filemind_core::models::Cluster>,
            assignments: Vec<(i64, Option<i64>)>,
        ) -> Result<()> {
            self.write_blocking(move |conn| {
                let tx = conn.unchecked_transaction()?;
                tx.execute("UPDATE files SET cluster_id = NULL", [])?;
                tx.execute("DELETE FROM clusters", [])?;
                for c in &clusters {
                    ClustersRepo::upsert(&tx, c)?;
                }
                for (file_id, cid) in assignments {
                    if let Some(cluster_id) = cid {
                        FilesRepo::update_cluster(&tx, file_id, cluster_id)?;
                    }
                }
                tx.commit()?;
                Ok(())
            })
        }

        /// Count clusters
        pub async fn count_clusters(&self) -> Result<usize> {
            let conn = self.read_conn().await?;
            let count: i64 = conn
                .conn()
                .query_row("SELECT COUNT(*) FROM clusters", [], |r| r.get(0))
                .map_err(FileMindError::Database)?;
            Ok(count as usize)
        }

        /// Ensure a master "Smart Folders" virtual folder root exists and return its ID
        pub async fn ensure_master_smart_folders_root(&self) -> Result<i64> {
            self.write_blocking(|conn| {
                let existing: std::result::Result<i64, _> = conn.query_row(
                    "SELECT id FROM virtual_folders WHERE name = 'Smart Folders' AND is_shortcut = 0 LIMIT 1",
                    [],
                    |r| r.get(0),
                );
                if let Ok(id) = existing {
                    return Ok(id);
                }
                let vf = VirtualFoldersRepo::create(
                    conn,
                    &VirtualFolderCreateParams {
                        name: "Smart Folders".to_string(),
                        description: Some("Auto-generated semantic Smart Folders root".to_string()),
                        query_json: "{}".to_string(),
                        is_shortcut: false,
                        target_path: None,
                        icon: Some("brain".to_string()),
                        color: None,
                        sort_order: 0,
                        owner_root_id: None,
                    },
                )?;
                Ok(vf)
            })
        }

        /// Clear all Smart Folders (clusters, file cluster assignments, and master root)
        pub async fn clear_smart_folders_data(&self) -> Result<()> {
            self.write_blocking(|conn| {
                let tx = conn.unchecked_transaction()?;
                tx.execute("UPDATE files SET cluster_id = NULL", [])?;
                tx.execute("DELETE FROM clusters", [])?;
                tx.execute(
                    "DELETE FROM virtual_folders WHERE name = 'Smart Folders' AND is_shortcut = 0",
                    [],
                )?;
                tx.commit()?;
                Ok(())
            })
        }

        /// Delete specific clusters by ID (clearing file & child-cluster references)
        pub async fn delete_clusters(&self, ids: Vec<i64>) -> Result<usize> {
            if ids.is_empty() {
                return Ok(0);
            }
            self.write_blocking(move |conn| {
                let tx = conn.unchecked_transaction()?;
                let mut deleted = 0usize;
                for id in ids {
                    tx.execute(
                        "UPDATE files SET cluster_id = NULL WHERE cluster_id = ?",
                        [id],
                    )?;
                    tx.execute(
                        "UPDATE clusters SET parent_cluster_id = NULL WHERE parent_cluster_id = ?",
                        [id],
                    )?;
                    deleted += tx.execute("DELETE FROM clusters WHERE id = ?", [id])?;
                }
                tx.commit()?;
                Ok(deleted)
            })
        }

        /// Count duplicate groups
        pub async fn count_duplicate_groups(&self) -> Result<usize> {
            let conn = self.read_conn().await?;
            let count: i64 = conn
                .conn()
                .query_row(
                    "SELECT COUNT(*) FROM (
                        SELECT blake3_hash FROM files WHERE size_bytes > 0
                        GROUP BY blake3_hash HAVING COUNT(*) > 1
                    )",
                    [],
                    |r| r.get(0),
                )
                .map_err(FileMindError::Database)?;
            Ok(count as usize)
        }

        /// Set file index state (crash-resume checkpoint)
        pub async fn set_file_index_state(
            &self,
            file_id: i64,
            state: &str,
            current_step: Option<&str>,
            progress_percent: f64,
            error_msg: Option<&str>,
        ) -> Result<()> {
            let state = state.to_string();
            let current_step = current_step.map(|s| s.to_string());
            let error_msg = error_msg.map(|s| s.to_string());
            self.write(move |conn| {
                repository::FileIndexStateRepo::set_state(
                    conn,
                    file_id,
                    &state,
                    current_step.as_deref(),
                    progress_percent,
                    error_msg.as_deref(),
                )
            })
        }

        /// Get file index state
        pub async fn get_file_index_state(
            &self,
            file_id: i64,
        ) -> Result<Option<repository::FileIndexState>> {
            self.write_blocking(move |conn| {
                repository::FileIndexStateRepo::get_state(conn, file_id)
            })
        }

        /// Get files needing resume (crash recovery)
        pub async fn get_files_to_resume(&self) -> Result<Vec<repository::FileIndexState>> {
            self.write_blocking(move |conn| {
                repository::FileIndexStateRepo::get_files_to_resume(conn)
            })
        }

        /// Delete file index state (when fully indexed)
        pub async fn delete_file_index_state(&self, file_id: i64) -> Result<()> {
            self.write(move |conn| repository::FileIndexStateRepo::delete_state(conn, file_id))
        }

        /// Get index progress summary
        pub async fn get_index_progress_summary(&self) -> Result<repository::IndexProgressSummary> {
            self.write_blocking(move |conn| {
                repository::FileIndexStateRepo::get_progress_summary(conn)
            })
        }

        /// Get all virtual folders
        pub async fn get_virtual_folders(&self) -> Result<Vec<VirtualFolder>> {
            let conn = self.read_conn().await?;
            VirtualFoldersRepo::get_all(conn.conn())
        }

        /// Create a virtual folder (saved search)
        #[allow(clippy::too_many_arguments)]
        pub async fn create_virtual_folder(
            &self,
            name: &str,
            description: Option<&str>,
            query_json: &str,
            icon: Option<&str>,
            color: Option<&str>,
            sort_order: i32,
            owner_root_id: Option<i64>,
        ) -> Result<i64> {
            let params = VirtualFolderCreateParams {
                name: name.to_string(),
                description: description.map(|s| s.to_string()),
                query_json: query_json.to_string(),
                is_shortcut: false,
                target_path: None,
                icon: icon.map(|s| s.to_string()),
                color: color.map(|s| s.to_string()),
                sort_order,
                owner_root_id,
            };
            self.write_blocking(move |conn| VirtualFoldersRepo::create(conn, &params))
        }

        /// Create a shortcut (alias to existing path)
        #[allow(clippy::too_many_arguments)]
        pub async fn create_shortcut(
            &self,
            name: &str,
            target_path: &str,
            icon: Option<&str>,
            color: Option<&str>,
            sort_order: i32,
            owner_root_id: Option<i64>,
        ) -> Result<i64> {
            let name = name.to_string();
            let target_path = target_path.to_string();
            let icon = icon.map(|s| s.to_string());
            let color = color.map(|s| s.to_string());
            self.write_blocking(move |conn| {
                VirtualFoldersRepo::create_shortcut(
                    conn,
                    &name,
                    &target_path,
                    icon.as_deref(),
                    color.as_deref(),
                    sort_order,
                    owner_root_id,
                )
            })
        }

        /// Update a virtual folder
        #[allow(clippy::too_many_arguments)]
        pub async fn update_virtual_folder(
            &self,
            id: i64,
            name: Option<&str>,
            description: Option<&str>,
            query_json: Option<&str>,
            is_shortcut: Option<bool>,
            target_path: Option<&str>,
            icon: Option<&str>,
            color: Option<&str>,
            sort_order: Option<i32>,
            owner_root_id: Option<i64>,
        ) -> Result<()> {
            let params = VirtualFolderUpdateParams {
                name: name.map(|s| s.to_string()),
                description: description.map(|s| s.to_string()),
                query_json: query_json.map(|s| s.to_string()),
                is_shortcut,
                target_path: target_path.map(|s| s.to_string()),
                icon: icon.map(|s| s.to_string()),
                color: color.map(|s| s.to_string()),
                sort_order,
                owner_root_id,
            };
            self.write(move |conn| VirtualFoldersRepo::update(conn, id, &params))
        }

        /// Delete a virtual folder
        pub async fn delete_virtual_folder(&self, id: i64) -> Result<()> {
            self.write(move |conn| VirtualFoldersRepo::delete(conn, id))
        }

        /// Get shortcuts only
        pub async fn get_shortcuts(&self) -> Result<Vec<VirtualFolder>> {
            let conn = self.read_conn().await?;
            VirtualFoldersRepo::get_shortcuts(conn.conn())
        }

        /// Get virtual folders (saved searches) only
        pub async fn get_saved_searches(&self) -> Result<Vec<VirtualFolder>> {
            let conn = self.read_conn().await?;
            VirtualFoldersRepo::get_virtual_folders(conn.conn())
        }

        /// Resolve a shortcut to its target path
        pub async fn resolve_shortcut(&self, id: i64) -> Result<Option<String>> {
            self.write_blocking(move |conn| VirtualFoldersRepo::resolve_shortcut(conn, id))
        }

        /// Create a semantic link (A-MEM)
        #[allow(clippy::too_many_arguments)]
        pub async fn create_semantic_link(
            &self,
            source_type: &str,
            source_id: i64,
            target_type: &str,
            target_id: i64,
            link_type: &str,
            strength: f32,
            provenance: Option<&str>,
            metadata_json: Option<&str>,
        ) -> Result<i64> {
            let params = SemanticLinkParams {
                source_type: source_type.to_string(),
                source_id,
                target_type: target_type.to_string(),
                target_id,
                link_type: link_type.to_string(),
                strength,
                provenance: provenance.map(|s| s.to_string()),
                metadata_json: metadata_json.map(|s| s.to_string()),
            };
            self.write_blocking(move |conn| SemanticLinksRepo::upsert(conn, &params))
        }

        /// Get semantic links from a source
        pub async fn get_semantic_links_from(
            &self,
            source_type: &str,
            source_id: i64,
            limit: usize,
        ) -> Result<Vec<SemanticLink>> {
            let source_type = source_type.to_string();
            self.write_blocking(move |conn| {
                SemanticLinksRepo::get_by_source(conn, &source_type, source_id, limit)
            })
        }

        /// Get semantic links to a target
        pub async fn get_semantic_links_to(
            &self,
            target_type: &str,
            target_id: i64,
            limit: usize,
        ) -> Result<Vec<SemanticLink>> {
            let target_type = target_type.to_string();
            self.write_blocking(move |conn| {
                SemanticLinksRepo::get_by_target(conn, &target_type, target_id, limit)
            })
        }

        /// Get all semantic links for a file (bidirectional)
        pub async fn get_semantic_links_for_file(
            &self,
            file_id: i64,
            limit: usize,
        ) -> Result<Vec<SemanticLink>> {
            self.write_blocking(move |conn| SemanticLinksRepo::get_for_file(conn, file_id, limit))
        }

        /// Get semantic links by type
        pub async fn get_semantic_links_by_type(
            &self,
            link_type: &str,
            limit: usize,
        ) -> Result<Vec<SemanticLink>> {
            let link_type = link_type.to_string();
            self.write_blocking(move |conn| SemanticLinksRepo::get_by_type(conn, &link_type, limit))
        }

        /// Delete a semantic link
        pub async fn delete_semantic_link(
            &self,
            source_type: &str,
            source_id: i64,
            target_type: &str,
            target_id: i64,
            link_type: &str,
        ) -> Result<()> {
            let source_type = source_type.to_string();
            let target_type = target_type.to_string();
            let link_type = link_type.to_string();
            self.write(move |conn| {
                SemanticLinksRepo::delete(
                    conn,
                    &source_type,
                    source_id,
                    &target_type,
                    target_id,
                    &link_type,
                )
            })
        }

        /// Record co-access between two files (A-MEM)
        pub async fn record_co_access(&self, file_a: i64, file_b: i64) -> Result<()> {
            self.write(move |conn| CoAccessRepo::increment(conn, file_a, file_b))
        }

        /// Get top co-accessed files for a file
        pub async fn get_top_co_accessed(
            &self,
            file_id: i64,
            limit: usize,
        ) -> Result<Vec<(i64, i64)>> {
            self.write_blocking(move |conn| CoAccessRepo::get_top_related(conn, file_id, limit))
        }

        /// Get co-access edges
        pub async fn get_co_access_edges(&self, limit: usize) -> Result<Vec<CoAccessEdge>> {
            self.write_blocking(move |conn| CoAccessRepo::get_edges(conn, limit))
        }

        /// Get co-access edge between two files
        pub async fn get_co_access_edge(
            &self,
            file_a: i64,
            file_b: i64,
        ) -> Result<Option<CoAccessEdge>> {
            self.write_blocking(move |conn| CoAccessRepo::get_edge(conn, file_a, file_b))
        }

        /// Get storage statistics
        pub async fn get_storage_stats(&self) -> Result<StorageStats> {
            let conn = self.read_conn().await?;
            let files = FilesRepo::get_all(conn.conn())?;
            let roots = RootsRepo::get_all(conn.conn())?;

            let total_size: i64 = files.iter().map(|f| f.size_bytes).sum();
            let file_count = files.len() as i64;
            let folder_count = roots.len() as i64;

            // Get largest files
            let mut largest_files = files.clone();
            largest_files.sort_by_key(|f| std::cmp::Reverse(f.size_bytes));
            let largest_files = largest_files
                .into_iter()
                .take(100)
                .map(|f| FileEntry {
                    file_id: f.id,
                    path: f.abs_path,
                    name: f.filename,
                    size: f.size_bytes,
                })
                .collect();

            // Get extension breakdown
            let mut ext_map: std::collections::HashMap<String, (i64, i64)> =
                std::collections::HashMap::new();
            for f in &files {
                if let Some(ext) = &f.extension {
                    let entry = ext_map.entry(ext.clone()).or_insert((0, 0));
                    entry.0 += 1;
                    entry.1 += f.size_bytes;
                }
            }
            let mut extension_breakdown: Vec<ExtensionStat> = ext_map
                .into_iter()
                .map(|(ext, (count, size))| ExtensionStat {
                    extension: ext,
                    count,
                    total_size: size,
                })
                .collect();
            extension_breakdown.sort_by_key(|e| std::cmp::Reverse(e.total_size));

            // Get duplicates for reclaimable space
            let duplicates = FilesRepo::get_duplicates_by_size(conn.conn())?;
            let reclaimable_space: i64 = duplicates
                .iter()
                .map(|group| {
                    if group.len() > 1 {
                        group[1..].iter().map(|f| f.size_bytes).sum::<i64>()
                    } else {
                        0
                    }
                })
                .sum();

            // For largest_folders, we'll compute from roots
            let mut largest_folders: Vec<FolderEntry> = Vec::new();
            for root in &roots {
                let root_files: Vec<_> = files.iter().filter(|f| f.root_id == root.id).collect();
                let size: i64 = root_files.iter().map(|f| f.size_bytes).sum();
                largest_folders.push(FolderEntry {
                    path: root.abs_path.clone(),
                    name: root.label.clone().unwrap_or_else(|| root.abs_path.clone()),
                    size,
                    file_count: root_files.len() as i64,
                });
            }
            largest_folders.sort_by_key(|f| std::cmp::Reverse(f.size));
            largest_folders.truncate(100);

            Ok(StorageStats {
                total_size,
                file_count,
                folder_count,
                largest_files,
                largest_folders,
                extension_breakdown,
                reclaimable_space,
            })
        }

        /// Record a user feedback row (schema v6). `chosen_target` is required (NOT NULL).
        pub async fn record_user_feedback(
            &self,
            file_id: i64,
            action_type: &str,
            predicted_target: Option<&str>,
            chosen_target: &str,
        ) -> Result<i64> {
            let action_type = action_type.to_string();
            let predicted_target = predicted_target.map(|s| s.to_string());
            let chosen_target = chosen_target.to_string();
            self.write_blocking(move |conn| {
                let now = Utc::now().timestamp_millis();
                let feedback = UserFeedback {
                    id: 0,
                    file_id,
                    action_type,
                    predicted_target,
                    chosen_target,
                    created_at: now,
                };
                UserFeedbackRepo::record(conn, &feedback)
            })
        }

        /// Get recent user feedback rows (newest first).
        pub async fn get_user_feedback(&self, limit: usize) -> Result<Vec<UserFeedback>> {
            let conn = self.read_conn().await?;
            UserFeedbackRepo::recent(conn.conn(), limit)
        }
    }

    /// RAII read connection that returns to pool on drop
    pub struct ReadConnection {
        conn: Option<Connection>,
        pool: Arc<Mutex<Vec<Connection>>>,
    }

    impl ReadConnection {
        pub fn conn(&self) -> &Connection {
            self.conn.as_ref().expect("Connection already returned")
        }
    }

    impl Drop for ReadConnection {
        fn drop(&mut self) {
            if let Some(conn) = self.conn.take() {
                // Try to return to pool
                if let Ok(mut pool) = self.pool.try_lock() {
                    if pool.len() < 8 {
                        pool.push(conn);
                    }
                }
                // Pool full or locked, just drop
            }
        }
    }
}

/// Initialize meta table with current configuration
fn initialize_meta(conn: &Connection, config: &filemind_core::Config) -> Result<()> {
    // First check if existing meta values match the config (for model dimension guard)
    let existing_model: std::result::Result<String, _> = conn.query_row(
        "SELECT value FROM meta WHERE key = 'active_model_id'",
        [],
        |row| row.get(0),
    );
    let existing_dim: std::result::Result<String, _> = conn.query_row(
        "SELECT value FROM meta WHERE key = 'embedding_dim'",
        [],
        |row| row.get(0),
    );

    let expected_model = config.model.profile.model_id();
    let expected_dim = config.model.profile.embedding_dim().to_string();

    if let (Ok(model), Ok(dim)) = (existing_model, existing_dim) {
        if model != expected_model {
            return Err(FileMindError::config(format!(
                "Model mismatch: database has '{}', config expects '{}'",
                model, expected_model
            )));
        }
        if dim != expected_dim {
            return Err(FileMindError::config(format!(
                "Dimension mismatch: database has {}, config expects {}",
                dim, expected_dim
            )));
        }
    }

    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
        ("schema_version", SCHEMA_VERSION.to_string()),
    )?;

    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
        ("active_model_id", &config.model.profile.model_id()),
    )?;

    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
        (
            "embedding_dim",
            config.model.profile.embedding_dim().to_string(),
        ),
    )?;

    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
        (
            "supports_mrl",
            config.model.profile.supports_mrl().to_string(),
        ),
    )?;

    // Default prefixes for models
    let (query_prefix, doc_prefix) = match config.model.profile {
        filemind_core::models::ModelProfile::Pro => ("search_query: ", "search_document: "),
        _ => ("", ""),
    };

    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
        ("query_prefix", query_prefix),
    )?;

    conn.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?, ?)",
        ("doc_prefix", doc_prefix),
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_store_creation() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("test.db");
        let config = filemind_core::Config::default();

        Store::new(&db_path, config).unwrap();
        assert!(db_path.exists());
    }

    #[test]
    fn test_writer_queue() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("test.db");
        let config = filemind_core::Config::default();

        let store = Store::new(&db_path, config).unwrap();

        // Test write
        store
            .write(|conn| {
                conn.execute(
                    "INSERT INTO roots (abs_path, label) VALUES (?, ?)",
                    ("/test", "Test Root"),
                )?;
                Ok(())
            })
            .unwrap();

        // Test read
        let conn = store
            .write_blocking(|conn| {
                let count: i64 = conn.query_row("SELECT COUNT(*) FROM roots", [], |r| r.get(0))?;
                Ok(count)
            })
            .unwrap();

        assert_eq!(conn, 1);
    }
}
