//! Database migrations for FileMind

use filemind_core::{FileMindError, Result};
use rusqlite::Connection;

/// Run all pending migrations
pub fn run_migrations(conn: &Connection) -> Result<()> {
    // Create meta table first if not exists
    conn.execute(
        "CREATE TABLE IF NOT EXISTS meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        )",
        [],
    )?;

    // Get current schema version
    let current_version: i32 = conn.query_row(
        "SELECT COALESCE(MAX(CAST(value AS INTEGER)), 0) FROM meta WHERE key = 'schema_version'",
        [],
        |row| row.get(0),
    ).unwrap_or(0);

    let target_version = crate::SCHEMA_VERSION;

    if current_version >= target_version {
        ensure_fts_tables_exist(conn)?;
        return Ok(());
    }

    // Run migrations sequentially
    for version in (current_version + 1)..=target_version {
        match version {
            1 => migration_v1_initial_schema(conn)?,
            2 => migration_v2_rollback_tables(conn)?,
            3 => migration_v3_checkpoint_tables(conn)?,
            4 => migration_v4_chunk_vector_tables(conn)?,
            5 => migration_v5_virtual_folders_semantic_links(conn)?,
            6 => migration_v6_user_feedback(conn)?,
            7 => migration_v7_hierarchical_clusters(conn)?,
            _ => {
                return Err(FileMindError::config(format!(
                    "Unknown migration version: {}",
                    version
                )))
            }
        }

        // Update version
        conn.execute(
            "INSERT OR REPLACE INTO meta (key, value) VALUES ('schema_version', ?)",
            [version.to_string()],
        )?;

        tracing::info!("Applied migration v{}", version);
    }

    ensure_fts_tables_exist(conn)?;
    Ok(())
}

/// Ensure FTS5 virtual tables and triggers exist even on older databases
/// created before `files_fts` / `chunks_fts` were added to v1.
fn ensure_fts_tables_exist(conn: &Connection) -> Result<()> {
    let files_fts_exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='files_fts')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);

    // Always ensure triggers are correct - drop existing ones first to handle case where
    // table was recreated but triggers still reference old (non-existent) table
    conn.execute_batch(
        r#"
        DROP TRIGGER IF EXISTS files_fts_insert;
        DROP TRIGGER IF EXISTS files_fts_update;
        DROP TRIGGER IF EXISTS files_fts_delete;
        "#,
    )?;

    if !files_fts_exists {
        tracing::warn!("files_fts table missing; creating and backfilling from files");
        conn.execute_batch(
            r#"
            CREATE VIRTUAL TABLE IF NOT EXISTS files_fts USING fts5(
                filename,
                rel_path,
                text_preview,
                keywords_json,
                tokenize='porter unicode61'
            );

            INSERT INTO files_fts(rowid, filename, rel_path, text_preview, keywords_json)
            SELECT id, filename, rel_path, COALESCE(text_preview, ''), COALESCE(keywords_json, '')
            FROM files;
            "#,
        )?;
    }

    // Create triggers (always, after ensuring table exists)
    conn.execute_batch(
        r#"
        CREATE TRIGGER files_fts_insert AFTER INSERT ON files BEGIN
            INSERT INTO files_fts(rowid, filename, rel_path, text_preview, keywords_json)
            VALUES (new.id, new.filename, new.rel_path, COALESCE(new.text_preview, ''), COALESCE(new.keywords_json, ''));
        END;

        CREATE TRIGGER files_fts_update AFTER UPDATE ON files BEGIN
            DELETE FROM files_fts WHERE rowid = old.id;
            INSERT INTO files_fts(rowid, filename, rel_path, text_preview, keywords_json)
            VALUES (new.id, new.filename, new.rel_path, COALESCE(new.text_preview, ''), COALESCE(new.keywords_json, ''));
        END;

        CREATE TRIGGER files_fts_delete AFTER DELETE ON files BEGIN
            DELETE FROM files_fts WHERE rowid = old.id;
        END;
        "#,
    )?;

    let chunks_fts_exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='chunks_fts')",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);

    // Always ensure triggers are correct - drop existing ones first
    conn.execute_batch(
        r#"
        DROP TRIGGER IF EXISTS chunks_fts_insert;
        DROP TRIGGER IF EXISTS chunks_fts_update;
        DROP TRIGGER IF EXISTS chunks_fts_delete;
        "#,
    )?;

    if !chunks_fts_exists {
        tracing::warn!("chunks_fts table missing; creating and backfilling from chunks");
        conn.execute_batch(
            r#"
            CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(
                content,
                filename,
                keywords,
                tokenize='porter unicode61'
            );

            INSERT INTO chunks_fts(rowid, content, filename, keywords)
            SELECT c.id, c.content, f.filename, f.keywords_json
            FROM chunks c
            LEFT JOIN files f ON f.id = c.file_id;
            "#,
        )?;
    }

    // Create triggers (always, after ensuring table exists)
    conn.execute_batch(
        r#"
        CREATE TRIGGER chunks_fts_insert AFTER INSERT ON chunks BEGIN
            INSERT INTO chunks_fts(rowid, content, filename, keywords)
            VALUES (new.id, new.content,
                    (SELECT filename FROM files WHERE id = new.file_id),
                    (SELECT keywords_json FROM files WHERE id = new.file_id));
        END;

        CREATE TRIGGER chunks_fts_update AFTER UPDATE ON chunks BEGIN
            DELETE FROM chunks_fts WHERE rowid = old.id;
            INSERT INTO chunks_fts(rowid, content, filename, keywords)
            VALUES (new.id, new.content,
                    (SELECT filename FROM files WHERE id = new.file_id),
                    (SELECT keywords_json FROM files WHERE id = new.file_id));
        END;

        CREATE TRIGGER chunks_fts_delete AFTER DELETE ON chunks BEGIN
            DELETE FROM chunks_fts WHERE rowid = old.id;
        END;
        "#,
    )?;

    Ok(())
}

/// Migration v2: Rollback tables (already created in v1, this is a no-op for existing databases)
fn migration_v2_rollback_tables(_conn: &Connection) -> Result<()> {
    // Rollback tables are already created in v1 migration
    // This migration exists for schema version tracking
    Ok(())
}

/// Migration v3: Crash-resume indexing checkpoints
fn migration_v3_checkpoint_tables(conn: &Connection) -> Result<()> {
    let sql = r#"
        -- File index state table for crash-resume checkpoints
        CREATE TABLE IF NOT EXISTS file_index_state (
            file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
            state TEXT NOT NULL DEFAULT 'discovered', -- discovered, extracting, embedding, indexed, error
            current_step TEXT,
            progress_percent REAL DEFAULT 0.0,
            error_msg TEXT,
            updated_at INTEGER NOT NULL,
            created_at INTEGER NOT NULL
        );
        
        CREATE INDEX IF NOT EXISTS idx_file_index_state_state ON file_index_state(state);
        CREATE INDEX IF NOT EXISTS idx_file_index_state_updated ON file_index_state(updated_at);
        
        -- Search filter cache for power-user inline operators
        CREATE TABLE IF NOT EXISTS search_filter_cache (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            filter_hash TEXT UNIQUE NOT NULL,
            filter_spec_json TEXT NOT NULL,
            sql_where_clause TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            hit_count INTEGER DEFAULT 0
        );
        
        CREATE INDEX IF NOT EXISTS idx_search_filter_cache_hash ON search_filter_cache(filter_hash);
        CREATE INDEX IF NOT EXISTS idx_search_filter_cache_hits ON search_filter_cache(hit_count);
    "#;

    conn.execute_batch(sql)?;
    Ok(())
}

/// Migration v4: Chunk-level vector tables for two-stage retrieval
/// Creates the sqlite-vec virtual table for quantized vectors (Hamming distance)
/// and adds any missing indexes for optimal vector search performance.
/// Gracefully handles missing vec0 extension.
fn migration_v4_chunk_vector_tables(conn: &Connection) -> Result<()> {
    let sql = r#"
        -- sqlite-vec virtual table for quantized vectors (bit vectors for Hamming distance)
        -- This table is created by the vec0 extension and stores binary-quantized embeddings
        -- for fast coarse retrieval before exact float32 reranking.
        -- Dimension matches DEFAULT_EMBEDDING_DIM (384) -> 384 bits = 48 bytes
        CREATE VIRTUAL TABLE IF NOT EXISTS chunks_vec USING vec0(
            vector bit(384)
        );
        
        -- Index for faster lookups (vec0 may not need this, but keep for compatibility)
        CREATE INDEX IF NOT EXISTS idx_chunks_vec_rowid ON chunks_vec(rowid);
    "#;

    // Try to create the vec0 table, but don't fail if extension is not available
    match conn.execute_batch(sql) {
        Ok(_) => Ok(()),
        Err(e) => {
            let err_str = e.to_string();
            if err_str.contains("no such module: vec0") || err_str.contains("vec0") {
                // vec0 extension not available, log warning but don't fail migration
                tracing::warn!("sqlite-vec extension (vec0) not available during migration v4, vector search will use exact float32 fallback: {}", e);
                Ok(())
            } else {
                // Other error, propagate
                Err(FileMindError::Database(e))
            }
        }
    }
}

/// Migration v5: Virtual folders/shortcuts and A-MEM semantic links
/// Adds tables for virtual folder management and associative memory semantic links
fn migration_v5_virtual_folders_semantic_links(conn: &Connection) -> Result<()> {
    // Add missing columns to virtual_folders table (created in v1 with fewer columns)
    let alter_vf = [
        "ALTER TABLE virtual_folders ADD COLUMN is_shortcut INTEGER DEFAULT 0",
        "ALTER TABLE virtual_folders ADD COLUMN target_path TEXT",
        "ALTER TABLE virtual_folders ADD COLUMN icon TEXT",
        "ALTER TABLE virtual_folders ADD COLUMN color TEXT",
        "ALTER TABLE virtual_folders ADD COLUMN sort_order INTEGER DEFAULT 0",
        "ALTER TABLE virtual_folders ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE virtual_folders ADD COLUMN owner_root_id INTEGER REFERENCES roots(id) ON DELETE SET NULL",
    ];

    for stmt in alter_vf {
        let _ = conn.execute(stmt, []);
    }

    // Create indexes for virtual_folders
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_virtual_folders_shortcut ON virtual_folders(is_shortcut)",
        [],
    )?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_virtual_folders_root ON virtual_folders(owner_root_id)",
        [],
    )?;

    // Add missing columns to semantic_links table (created in v1 with different schema)
    let alter_sl = [
        "ALTER TABLE semantic_links ADD COLUMN source_type TEXT",
        "ALTER TABLE semantic_links ADD COLUMN source_id INTEGER",
        "ALTER TABLE semantic_links ADD COLUMN target_type TEXT",
        "ALTER TABLE semantic_links ADD COLUMN target_id INTEGER",
        "ALTER TABLE semantic_links ADD COLUMN link_type TEXT",
        "ALTER TABLE semantic_links ADD COLUMN strength REAL DEFAULT 1.0",
        "ALTER TABLE semantic_links ADD COLUMN provenance TEXT",
        "ALTER TABLE semantic_links ADD COLUMN metadata_json TEXT",
        "ALTER TABLE semantic_links ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE semantic_links ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0",
    ];

    for stmt in alter_sl {
        let _ = conn.execute(stmt, []);
    }

    // Backfill source_type, target_type, source_id, target_id from existing columns
    // Only run if the new columns are empty
    conn.execute(
        "UPDATE semantic_links SET source_type = 'file', source_id = src_file_id, target_type = 'file', target_id = dst_file_id WHERE source_id IS NULL",
        [],
    )?;

    conn.execute(
        "UPDATE semantic_links SET link_type = COALESCE(link_type, 'semantic'), strength = COALESCE(strength, 1.0) WHERE link_type IS NULL",
        [],
    )?;

    // Create indexes for semantic_links
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semantic_links_source ON semantic_links(source_type, source_id)",
        [],
    )?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semantic_links_target ON semantic_links(target_type, target_id)",
        [],
    )?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semantic_links_type ON semantic_links(link_type)",
        [],
    )?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_semantic_links_strength ON semantic_links(strength)",
        [],
    )?;

    // Add missing columns to co_access_edges table (created in v1 with different schema)
    let alter_ca = [
        "ALTER TABLE co_access_edges ADD COLUMN id INTEGER PRIMARY KEY AUTOINCREMENT",
        "ALTER TABLE co_access_edges ADD COLUMN access_count INTEGER DEFAULT 1",
        "ALTER TABLE co_access_edges ADD COLUMN last_accessed_at INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE co_access_edges ADD COLUMN first_accessed_at INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE co_access_edges ADD COLUMN file_id_1 INTEGER",
        "ALTER TABLE co_access_edges ADD COLUMN file_id_2 INTEGER",
    ];

    for stmt in alter_ca {
        let _ = conn.execute(stmt, []);
    }

    // Backfill access_count, timestamps, and file_id columns from existing columns
    conn.execute(
        "UPDATE co_access_edges SET access_count = COALESCE(access_count, 1), last_accessed_at = COALESCE(last_accessed_at, last_updated, 0), first_accessed_at = COALESCE(first_accessed_at, last_updated, 0), file_id_1 = file_a, file_id_2 = file_b WHERE access_count IS NULL",
        [],
    )?;

    // Create indexes for co_access_edges
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_co_access_edges_file1 ON co_access_edges(file_id_1)",
        [],
    )?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_co_access_edges_file2 ON co_access_edges(file_id_2)",
        [],
    )?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_co_access_edges_count ON co_access_edges(access_count)",
        [],
    )?;

    // Add unique constraint on new columns (file_id_1, file_id_2)
    conn.execute(
        "CREATE UNIQUE INDEX IF NOT EXISTS idx_co_access_edges_unique ON co_access_edges(file_id_1, file_id_2)",
        [],
    )?;

    Ok(())
}

/// Migration v6: Rebuild `user_feedback` with strict NOT NULL constraints.
///
/// The v1 schema created `user_feedback` with nullable columns. v6 rebuilds the
/// table so that `action_type`, `chosen_target` and `created_at` are NOT NULL,
/// matching the `UserFeedbackRepo` contract used by the classifier feedback loop.
/// Existing rows are preserved (NULL `chosen_target` becomes an empty string and
/// NULL `created_at` becomes 0).
fn migration_v6_user_feedback(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS user_feedback_new (
            id INTEGER PRIMARY KEY,
            file_id INTEGER REFERENCES files(id) ON DELETE CASCADE,
            action_type TEXT NOT NULL,
            predicted_target TEXT,
            chosen_target TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );

        INSERT INTO user_feedback_new (id, file_id, action_type, predicted_target, chosen_target, created_at)
        SELECT id, file_id, action_type, predicted_target,
               COALESCE(chosen_target, ''), COALESCE(created_at, 0)
        FROM user_feedback;

        DROP TABLE user_feedback;
        ALTER TABLE user_feedback_new RENAME TO user_feedback;

        CREATE INDEX IF NOT EXISTS idx_user_feedback_file ON user_feedback(file_id);
        CREATE INDEX IF NOT EXISTS idx_user_feedback_created ON user_feedback(created_at);
        "#,
    )?;
    Ok(())
}

/// Migration v7: Hierarchical Smart Folders
/// Adds virtual_folder_id to clusters table for linking clusters to virtual folders,
/// and adds parent_cluster_id and depth for hierarchical clustering.
fn migration_v7_hierarchical_clusters(conn: &Connection) -> Result<()> {
    // Add missing columns to clusters table
    let alter_clusters = [
        "ALTER TABLE clusters ADD COLUMN virtual_folder_id INTEGER REFERENCES virtual_folders(id) ON DELETE SET NULL",
        "ALTER TABLE clusters ADD COLUMN parent_cluster_id INTEGER REFERENCES clusters(id) ON DELETE SET NULL",
        "ALTER TABLE clusters ADD COLUMN depth INTEGER DEFAULT 0",
    ];

    for stmt in alter_clusters {
        let _ = conn.execute(stmt, []);
    }

    // Create indexes for hierarchical clusters
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_clusters_virtual_folder ON clusters(virtual_folder_id)",
        [],
    )?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_clusters_parent ON clusters(parent_cluster_id)",
        [],
    )?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_clusters_depth ON clusters(depth)",
        [],
    )?;

    Ok(())
}

/// Migration v1: Initial schema creation
fn migration_v1_initial_schema(conn: &Connection) -> Result<()> {
    let sql = r#"
        -- Roots table: watched folders
        CREATE TABLE IF NOT EXISTS roots (
            id INTEGER PRIMARY KEY,
            abs_path TEXT UNIQUE NOT NULL,
            label TEXT,
            volume_id TEXT,
            enabled INTEGER DEFAULT 1,
            last_scan_at INTEGER
        );
        
        -- Files table: core file metadata
        CREATE TABLE IF NOT EXISTS files (
            id INTEGER PRIMARY KEY,
            root_id INTEGER REFERENCES roots(id) ON DELETE CASCADE,
            rel_path TEXT NOT NULL,
            abs_path TEXT UNIQUE NOT NULL,
            parent_rel_path TEXT NOT NULL,
            filename TEXT NOT NULL,
            extension TEXT,
            size_bytes INTEGER NOT NULL,
            mtime_ns INTEGER NOT NULL,
            ctime_ns INTEGER,
            inode_id TEXT,
            device_id TEXT,
            blake3_hash TEXT,
            simhash64 INTEGER,
            minhash_sig BLOB,
            text_preview TEXT,
            extractive_summary TEXT,
            keywords_json TEXT,
            doc_vector BLOB,
            cluster_id INTEGER,
            primary_category TEXT,
            category_confidence REAL,
            status TEXT NOT NULL DEFAULT 'discovered',
            indexed_model TEXT,
            last_indexed_at INTEGER,
            error_msg TEXT
        );
        
        -- Chunks table: document chunks with embeddings
        CREATE TABLE IF NOT EXISTS chunks (
            id INTEGER PRIMARY KEY,
            file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
            chunk_index INTEGER NOT NULL,
            start_offset INTEGER,
            end_offset INTEGER,
            section_label TEXT,
            content TEXT NOT NULL,
            vector_f32 BLOB
        );
        
        -- FTS5 virtual table for full-text search (regular content, not external)
        CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(
            content,
            filename,
            keywords,
            tokenize='porter unicode61'
        );
        
        -- Triggers to keep FTS5 in sync
        CREATE TRIGGER IF NOT EXISTS chunks_fts_insert AFTER INSERT ON chunks BEGIN
            INSERT INTO chunks_fts(rowid, content, filename, keywords)
            VALUES (new.id, new.content, 
                    (SELECT filename FROM files WHERE id = new.file_id),
                    (SELECT keywords_json FROM files WHERE id = new.file_id));
        END;
        
        CREATE TRIGGER IF NOT EXISTS chunks_fts_update AFTER UPDATE ON chunks BEGIN
            DELETE FROM chunks_fts WHERE rowid = old.id;
            INSERT INTO chunks_fts(rowid, content, filename, keywords)
            VALUES (new.id, new.content, 
                    (SELECT filename FROM files WHERE id = new.file_id),
                    (SELECT keywords_json FROM files WHERE id = new.file_id));
        END;
        
        CREATE TRIGGER IF NOT EXISTS chunks_fts_delete AFTER DELETE ON chunks BEGIN
            DELETE FROM chunks_fts WHERE rowid = old.id;
        END;
        
        -- Triggers to clean up semantic_links when files are deleted
        CREATE TRIGGER IF NOT EXISTS files_delete_semantic_links AFTER DELETE ON files BEGIN
            DELETE FROM semantic_links WHERE src_file_id = old.id OR dst_file_id = old.id;
        END;
        
        -- Triggers to clean up co_access_edges when files are deleted
        CREATE TRIGGER IF NOT EXISTS files_delete_co_access_edges AFTER DELETE ON files BEGIN
            DELETE FROM co_access_edges WHERE file_a = old.id OR file_b = old.id;
        END;
        
        -- FTS5 virtual table for file-level full-text search (regular content, not external)
        CREATE VIRTUAL TABLE IF NOT EXISTS files_fts USING fts5(
            filename,
            rel_path,
            text_preview,
            keywords_json,
            tokenize='porter unicode61'
        );
        
        -- Triggers to keep files_fts in sync
        CREATE TRIGGER IF NOT EXISTS files_fts_insert AFTER INSERT ON files BEGIN
            INSERT INTO files_fts(rowid, filename, rel_path, text_preview, keywords_json)
            VALUES (new.id, new.filename, new.rel_path, COALESCE(new.text_preview, ''), COALESCE(new.keywords_json, ''));
        END;
        
        CREATE TRIGGER IF NOT EXISTS files_fts_update AFTER UPDATE ON files BEGIN
            DELETE FROM files_fts WHERE rowid = old.id;
            INSERT INTO files_fts(rowid, filename, rel_path, text_preview, keywords_json)
            VALUES (new.id, new.filename, new.rel_path, COALESCE(new.text_preview, ''), COALESCE(new.keywords_json, ''));
        END;
        
        CREATE TRIGGER IF NOT EXISTS files_fts_delete AFTER DELETE ON files BEGIN
            DELETE FROM files_fts WHERE rowid = old.id;
        END;
        
        -- sqlite-vec virtual table for vector search (quantized)
        -- Note: vec0 table creation happens after extension loading
        -- CREATE VIRTUAL TABLE chunks_vec USING vec0(
        --     vector bit(384)
        -- );
        
        -- Clusters table: document clusters
        CREATE TABLE IF NOT EXISTS clusters (
            id INTEGER PRIMARY KEY,
            label TEXT NOT NULL,
            top_keywords_json TEXT,
            centroid_vec BLOB,
            file_count INTEGER,
            is_user_renamed INTEGER DEFAULT 0,
            updated_at INTEGER
        );
        
        -- Tags table
        CREATE TABLE IF NOT EXISTS tags (
            id INTEGER PRIMARY KEY,
            name TEXT UNIQUE NOT NULL,
            description_keywords TEXT,
            prototype_vec BLOB,
            is_system INTEGER DEFAULT 0
        );
        
        -- File-Tag associations
        CREATE TABLE IF NOT EXISTS file_tags (
            file_id INTEGER REFERENCES files(id) ON DELETE CASCADE,
            tag_id INTEGER REFERENCES tags(id) ON DELETE CASCADE,
            confidence REAL,
            source TEXT,
            PRIMARY KEY (file_id, tag_id)
        );
        
        -- User feedback for classifier training
        CREATE TABLE IF NOT EXISTS user_feedback (
            id INTEGER PRIMARY KEY,
            file_id INTEGER REFERENCES files(id) ON DELETE CASCADE,
            action_type TEXT,
            predicted_target TEXT,
            chosen_target TEXT,
            created_at INTEGER
        );
        
        -- Semantic links (A-MEM style)
        CREATE TABLE IF NOT EXISTS semantic_links (
            src_file_id INTEGER,
            dst_file_id INTEGER,
            similarity REAL,
            link_type TEXT,
            PRIMARY KEY (src_file_id, dst_file_id)
        );
        
        -- Co-access edges (Connections-style)
        CREATE TABLE IF NOT EXISTS co_access_edges (
            file_a INTEGER,
            file_b INTEGER,
            weight REAL,
            last_updated INTEGER,
            PRIMARY KEY (file_a, file_b)
        );
        
        -- Virtual folders (Smart Folders)
        CREATE TABLE IF NOT EXISTS virtual_folders (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            query_spec_json TEXT NOT NULL,
            created_at INTEGER
        );
        
        -- Action log for transactional rollback
        CREATE TABLE IF NOT EXISTS action_log (
            tx_id TEXT NOT NULL,
            step_idx INTEGER NOT NULL,
            op_type TEXT NOT NULL,
            old_path TEXT,
            new_path TEXT,
            blake3_hash TEXT,
            status TEXT NOT NULL,
            executed_at INTEGER NOT NULL,
            rolled_back_at INTEGER,
            PRIMARY KEY (tx_id, step_idx)
        );
        
        -- Indexes for performance
        CREATE INDEX IF NOT EXISTS idx_files_size ON files(size_bytes);
        CREATE INDEX IF NOT EXISTS idx_files_hash ON files(blake3_hash);
        CREATE INDEX IF NOT EXISTS idx_files_simhash ON files(simhash64);
        CREATE INDEX IF NOT EXISTS idx_files_parent ON files(parent_rel_path);
        CREATE INDEX IF NOT EXISTS idx_files_extension ON files(extension);
        CREATE INDEX IF NOT EXISTS idx_files_cluster ON files(cluster_id);
        CREATE INDEX IF NOT EXISTS idx_files_status ON files(status);
        CREATE INDEX IF NOT EXISTS idx_files_mtime ON files(mtime_ns);
        CREATE INDEX IF NOT EXISTS idx_chunks_file ON chunks(file_id);
        CREATE INDEX IF NOT EXISTS idx_semantic_links_src ON semantic_links(src_file_id);
        CREATE INDEX IF NOT EXISTS idx_co_access_a ON co_access_edges(file_a);
        CREATE INDEX IF NOT EXISTS idx_action_log_tx ON action_log(tx_id);
        CREATE INDEX IF NOT EXISTS idx_action_log_executed ON action_log(executed_at);
        
        -- Rollback points for transactional rollback
        CREATE TABLE IF NOT EXISTS rollback_points (
            id TEXT PRIMARY KEY,
            transaction_id TEXT NOT NULL,
            plan_id TEXT NOT NULL,
            plan_name TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            data TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_rollback_points_tx ON rollback_points(transaction_id);
        CREATE INDEX IF NOT EXISTS idx_rollback_points_created ON rollback_points(created_at);
        
        -- Rollback results for audit trail
        CREATE TABLE IF NOT EXISTS rollback_results (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            transaction_id TEXT NOT NULL,
            success INTEGER NOT NULL,
            steps_rolled_back INTEGER NOT NULL,
            steps_failed INTEGER NOT NULL,
            errors TEXT,
            started_at INTEGER NOT NULL,
            completed_at INTEGER NOT NULL,
            duration_ms INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_rollback_results_tx ON rollback_results(transaction_id);
        CREATE INDEX IF NOT EXISTS idx_rollback_results_completed ON rollback_results(completed_at);
    "#;

    conn.execute_batch(sql)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use rusqlite::Result as RusqliteResult;

    #[test]
    fn test_migration_v1() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();

        // Verify all tables exist
        let tables: Vec<String> = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<RusqliteResult<Vec<_>>>()
            .unwrap();

        assert!(tables.contains(&"roots".to_string()));
        assert!(tables.contains(&"files".to_string()));
        assert!(tables.contains(&"chunks".to_string()));
        assert!(tables.contains(&"chunks_fts".to_string()));
        assert!(tables.contains(&"clusters".to_string()));
        assert!(tables.contains(&"tags".to_string()));
        assert!(tables.contains(&"file_tags".to_string()));
        assert!(tables.contains(&"user_feedback".to_string()));
        assert!(tables.contains(&"semantic_links".to_string()));
        assert!(tables.contains(&"co_access_edges".to_string()));
        assert!(tables.contains(&"virtual_folders".to_string()));
        assert!(tables.contains(&"action_log".to_string()));
    }

    #[test]
    fn test_migration_v6_user_feedback_strict_schema() {
        use crate::repository::UserFeedbackRepo;
        use filemind_core::models::UserFeedback;

        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();

        // schema_version must be 7 (v7 adds hierarchical clusters)
        let version: i32 = conn
            .query_row(
                "SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'schema_version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, 7);

        // user_feedback columns must enforce NOT NULL on action_type/chosen_target/created_at
        let notnull: Vec<String> = conn
            .prepare("PRAGMA table_info(user_feedback)")
            .unwrap()
            .query_map([], |row| {
                let name: String = row.get(1)?;
                let not_null: i32 = row.get(3)?;
                Ok((name, not_null))
            })
            .unwrap()
            .collect::<RusqliteResult<Vec<_>>>()
            .unwrap()
            .into_iter()
            .filter(|(_, nn)| *nn == 1)
            .map(|(n, _)| n)
            .collect();
        assert!(notnull.contains(&"action_type".to_string()));
        assert!(notnull.contains(&"chosen_target".to_string()));
        assert!(notnull.contains(&"created_at".to_string()));

        // Round-trip through UserFeedbackRepo requires a real file row (FK).
        conn.execute("INSERT INTO roots (abs_path) VALUES ('/tmp/root')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO files (root_id, rel_path, abs_path, parent_rel_path, filename, size_bytes, mtime_ns, status) \
             VALUES (1, 'a.txt', '/tmp/root/a.txt', '', 'a.txt', 1, 0, 'discovered')",
            [],
        )
        .unwrap();
        let fb = UserFeedback {
            id: 0,
            file_id: 1,
            action_type: "move".to_string(),
            predicted_target: Some("docs".to_string()),
            chosen_target: "reports".to_string(),
            created_at: 123,
        };
        let id = UserFeedbackRepo::record(&conn, &fb).unwrap();
        assert!(id > 0);
        let fetched = UserFeedbackRepo::get_for_file(&conn, 1).unwrap();
        assert_eq!(fetched.len(), 1);
        assert_eq!(fetched[0].chosen_target, "reports");
    }

    #[test]
    fn test_ensure_fts_tables_repairs_legacy_db() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        run_migrations(&conn).unwrap();

        // Insert a root and file first, then simulate an older DB missing files_fts
        conn.execute("INSERT INTO roots (abs_path) VALUES ('/tmp/legacy')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO files (root_id, rel_path, abs_path, parent_rel_path, filename, size_bytes, mtime_ns, status)
             VALUES (1, 'report.txt', '/tmp/legacy/report.txt', '', 'report.txt', 10, 0, 'discovered')",
            [],
        )
        .unwrap();
        conn.execute_batch("DROP TABLE files_fts;").unwrap();

        // Re-running migrations at latest schema_version must recreate and backfill files_fts
        run_migrations(&conn).unwrap();

        let hits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM files_fts WHERE files_fts MATCH 'report'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(hits, 1);

        // Deleting root must succeed cleanly without 'no such table: files_fts'
        conn.execute("DELETE FROM roots WHERE id = 1", []).unwrap();
    }
}
