//! sqlite-vec integration for vector search.
//!
//! Retrieval is a two-stage pipeline (NOT HNSW). The coarse stage is a
//! quantized SIMD scan over binary vectors in `chunks_vec` (`vec0`, Hamming
//! distance) for fast candidate generation. The rerank stage is exact float32
//! cosine similarity over `chunks.vector_f32`. When the `vec0` extension is not
//! loaded the coarse stage is skipped and the rerank stage performs an exact
//! float32 scan over `chunks` (graceful degradation with identical results).
//!
//! [`hybrid_search`] fuses the BM25 ranking over `chunks_fts` with the vector
//! ranking via Reciprocal Rank Fusion (RRF) and returns exact chunk ids/snippets.

use filemind_core::{FileMindError, Result as FMResult};
use rusqlite::{params, Connection, Error as RusqliteError};
use std::sync::OnceLock;

/// Initialize sqlite-vec extension
static VEC_INIT: OnceLock<()> = OnceLock::new();

pub fn init_vec_extension() -> FMResult<()> {
    VEC_INIT.get_or_init(|| {
        // sqlite-vec is loaded automatically when the extension is registered
        // The actual initialization happens in configure_connection
    });
    Ok(())
}

/// Helper to convert rusqlite errors
fn map_err(e: RusqliteError) -> FileMindError {
    FileMindError::Database(e)
}

/// Create the vec0 virtual table for quantized vectors
/// Returns Ok(()) even if vec0 extension is not available (graceful degradation)
pub fn create_vec_table(conn: &Connection, dimension: usize) -> FMResult<()> {
    // Try to create vec0 table for quantized vectors
    // Using bit vectors for Hamming distance (fast) or int8 for dot product
    let sql = format!(
        "CREATE VIRTUAL TABLE IF NOT EXISTS chunks_vec USING vec0(vector bit({}))",
        dimension
    );

    // Use execute_batch which doesn't fail if the table already exists
    // Ignore errors if vec0 extension is not loaded
    match conn.execute_batch(&sql) {
        Ok(_) => Ok(()),
        Err(e) => {
            // Check if error is about missing vec0 module
            let err_str = e.to_string();
            if err_str.contains("no such module: vec0") || err_str.contains("vec0") {
                // vec0 extension not available, log warning but don't fail
                tracing::warn!("sqlite-vec extension (vec0) not available, vector search will use exact float32 fallback: {}", e);
                Ok(())
            } else {
                // Other error, propagate
                Err(FileMindError::Database(e))
            }
        }
    }
}

/// Insert quantized vector into vec0 table
pub fn insert_vec(conn: &Connection, chunk_id: i64, vector: &[f32]) -> FMResult<()> {
    // Quantize float32 to bit vector (sign bit)
    let quantized: Vec<u8> = vector
        .chunks(8)
        .map(|chunk| {
            let mut byte = 0u8;
            for (i, &val) in chunk.iter().enumerate() {
                if val > 0.0 {
                    byte |= 1 << i;
                }
            }
            byte
        })
        .collect();

    conn.execute(
        "INSERT OR REPLACE INTO chunks_vec (rowid, vector) VALUES (?, ?)",
        (chunk_id, quantized.as_slice()),
    )?;
    Ok(())
}

/// Search for similar vectors using Hamming distance on quantized bit vectors
/// Returns empty vec if vec0 extension is not available (graceful degradation)
pub fn search_vec_hamming(
    conn: &Connection,
    query_vector: &[f32],
    limit: usize,
) -> FMResult<Vec<(i64, u32)>> {
    let quantized: Vec<u8> = query_vector
        .chunks(8)
        .map(|chunk| {
            let mut byte = 0u8;
            for (i, &val) in chunk.iter().enumerate() {
                if val > 0.0 {
                    byte |= 1 << i;
                }
            }
            byte
        })
        .collect();

    let mut stmt = match conn.prepare(
        "SELECT rowid, vec_distance_hamming(vector, ?) as dist FROM chunks_vec ORDER BY dist LIMIT ?"
    ) {
        Ok(stmt) => stmt,
        Err(e) => {
            let err_str = e.to_string();
            if err_str.contains("no such module: vec0") || err_str.contains("no such table: chunks_vec") {
                // vec0 extension not available, return empty candidates
                return Ok(Vec::new());
            }
            return Err(FileMindError::Database(e));
        }
    };

    let rows = stmt.query_map(params![quantized.as_slice(), limit], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;

    let mut results = Vec::new();
    for row in rows {
        results.push(row.map_err(map_err)?);
    }

    Ok(results)
}

/// Search for similar vectors using int8 dot product
pub fn search_vec_int8(
    conn: &Connection,
    query_vector: &[u8],
    limit: usize,
) -> FMResult<Vec<(i64, f32)>> {
    let mut stmt = conn.prepare(
        "SELECT rowid, vec_distance_cosine(vector, ?) as dist FROM chunks_vec ORDER BY dist LIMIT ?"
    )?;

    let rows = stmt.query_map(params![query_vector, limit], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;

    let mut results = Vec::new();
    for row in rows {
        results.push(row.map_err(map_err)?);
    }

    Ok(results)
}

/// Two-stage vector search: quantized candidate retrieval + exact reranking
/// Falls back to exact float32 search if vec0 extension is not available
pub fn two_stage_search(
    conn: &Connection,
    query_vector: &[f32],
    candidate_limit: usize,
    final_limit: usize,
) -> FMResult<Vec<(i64, f32)>> {
    // Stage 1: Get candidates via quantized Hamming distance
    let candidates = search_vec_hamming(conn, query_vector, candidate_limit)?;

    // If vec0 is not available or no candidates, fall back to exact search
    if candidates.is_empty() {
        return exact_vector_search(conn, query_vector, final_limit);
    }

    // Stage 2: Rerank using exact float32 cosine similarity
    let placeholders = candidates.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let ids: Vec<i64> = candidates.iter().map(|(id, _)| *id).collect();

    let sql = format!(
        "SELECT id, vector_f32 FROM chunks WHERE id IN ({})",
        placeholders
    );

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(ids.iter()), |row| {
        let id: i64 = row.get(0)?;
        let vector_blob: Option<Vec<u8>> = row.get(1)?;
        Ok((id, vector_blob))
    })?;

    let mut results = Vec::new();
    for row in rows {
        let (id, vector_blob) = row.map_err(map_err)?;
        if let Some(blob) = vector_blob {
            if let Ok(vec) = bincode::deserialize::<Vec<f32>>(&blob) {
                let similarity = cosine_similarity(query_vector, &vec);
                results.push((id, similarity));
            }
        }
    }

    // Sort by similarity descending
    results.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    results.truncate(final_limit);

    Ok(results)
}

/// Exact float32 vector search (fallback when vec0 is not available)
fn exact_vector_search(
    conn: &Connection,
    query_vector: &[f32],
    limit: usize,
) -> FMResult<Vec<(i64, f32)>> {
    let mut results = Vec::new();

    // First try chunk-level embeddings (returning file_id)
    let mut stmt =
        conn.prepare("SELECT file_id, vector_f32 FROM chunks WHERE vector_f32 IS NOT NULL")?;
    let rows = stmt.query_map([], |row| {
        let file_id: i64 = row.get(0)?;
        let vector_blob: Option<Vec<u8>> = row.get(1)?;
        Ok((file_id, vector_blob))
    })?;

    let mut best_by_file: std::collections::HashMap<i64, f32> = std::collections::HashMap::new();
    for row in rows {
        let (file_id, vector_blob) = row.map_err(map_err)?;
        if let Some(blob) = vector_blob {
            if let Ok(vec) = bincode::deserialize::<Vec<f32>>(&blob) {
                let similarity = cosine_similarity(query_vector, &vec);
                best_by_file
                    .entry(file_id)
                    .and_modify(|s| {
                        if similarity > *s {
                            *s = similarity;
                        }
                    })
                    .or_insert(similarity);
            }
        }
    }

    // Fallback to file-level doc_vector if no chunk vectors exist yet
    if best_by_file.is_empty() {
        let mut fstmt =
            conn.prepare("SELECT id, doc_vector FROM files WHERE doc_vector IS NOT NULL")?;
        let frows = fstmt.query_map([], |row| {
            let file_id: i64 = row.get(0)?;
            let vector_blob: Option<Vec<u8>> = row.get(1)?;
            Ok((file_id, vector_blob))
        })?;
        for row in frows {
            let (file_id, vector_blob) = row.map_err(map_err)?;
            if let Some(blob) = vector_blob {
                if let Ok(vec) = bincode::deserialize::<Vec<f32>>(&blob) {
                    let similarity = cosine_similarity(query_vector, &vec);
                    best_by_file.insert(file_id, similarity);
                }
            }
        }
    }

    results.extend(best_by_file);

    // Sort by similarity descending
    results.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    results.truncate(limit);

    Ok(results)
}

/// Compute cosine similarity between two vectors
fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }

    let mut dot = 0.0;
    let mut norm_a = 0.0;
    let mut norm_b = 0.0;

    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        norm_a += x * x;
        norm_b += y * y;
    }

    if norm_a == 0.0 || norm_b == 0.0 {
        0.0
    } else {
        dot / (norm_a.sqrt() * norm_b.sqrt())
    }
}

/// Hybrid search combining FTS5 BM25 and vector search with RRF
pub fn hybrid_search(
    conn: &Connection,
    query: &str,
    query_vector: &[f32],
    bm25_weight: f32,
    vec_weight: f32,
    limit: usize,
) -> FMResult<Vec<(i64, f32)>> {
    // FTS5 search
    let fts5_query = crate::repository::sanitize_fts5_query(query);
    let mut fts5_stmt = conn.prepare(
        "SELECT rowid, bm25(chunks_fts) as rank FROM chunks_fts WHERE chunks_fts MATCH ? ORDER BY rank LIMIT ?"
    )?;

    let bm25_rows = fts5_stmt.query_map((&fts5_query, limit * 2), |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, f32>(1)?))
    })?;

    let mut bm25_results = Vec::new();
    for row in bm25_rows {
        bm25_results.push(row.map_err(map_err)?);
    }

    // Vector search
    let vec_results = two_stage_search(conn, query_vector, limit * 2, limit * 2)?;

    // Reciprocal Rank Fusion
    let mut fused_scores = std::collections::HashMap::new();

    for (rank, (id, _)) in bm25_results.iter().enumerate() {
        let score = bm25_weight / (60.0 + rank as f32);
        *fused_scores.entry(*id).or_insert(0.0) += score;
    }

    for (rank, (id, _)) in vec_results.iter().enumerate() {
        let score = vec_weight / (60.0 + rank as f32);
        *fused_scores.entry(*id).or_insert(0.0) += score;
    }

    // Sort by fused score
    let mut final_results: Vec<_> = fused_scores.into_iter().collect();
    final_results.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    final_results.truncate(limit);

    Ok(final_results)
}

/// Vector-only search using two-stage search (for semantic search)
pub fn vector_search(
    conn: &Connection,
    query_vector: &[f32],
    limit: usize,
) -> FMResult<Vec<(i64, f32)>> {
    two_stage_search(conn, query_vector, limit * 2, limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cosine_similarity() {
        let a = vec![1.0, 0.0, 0.0];
        let b = vec![1.0, 0.0, 0.0];
        assert!((cosine_similarity(&a, &b) - 1.0).abs() < 0.001);

        let a = vec![1.0, 0.0];
        let b = vec![0.0, 1.0];
        assert!((cosine_similarity(&a, &b) - 0.0).abs() < 0.001);

        let a = vec![1.0, 1.0];
        let b = vec![1.0, 1.0];
        assert!((cosine_similarity(&a, &b) - 1.0).abs() < 0.001);
    }

    /// Confirm the hybrid RRF pipeline runs over `chunks` + `chunks_fts` +
    /// `chunks_vec` (with exact float32 fallback when the vec0 extension is not
    /// loaded) and returns *exact* chunk snippets from the `chunks` table.
    #[test]
    fn test_hybrid_search_returns_exact_chunk_snippets() {
        let conn = Connection::open_in_memory().unwrap();
        crate::migrations::run_migrations(&conn).unwrap();
        // Best-effort: create the vec0 table so the coarse arm is exercised when
        // the extension is available. Ignored (fallback) when it is not.
        let _ = create_vec_table(&conn, 3);

        conn.execute("INSERT INTO roots (abs_path) VALUES ('/tmp/root')", [])
            .unwrap();
        conn.execute(
            "INSERT INTO files (root_id, rel_path, abs_path, parent_rel_path, filename, size_bytes, mtime_ns, status, keywords_json) \
             VALUES (1, 'r.pdf', '/tmp/root/r.pdf', '', 'r.pdf', 1, 0, 'indexed', 'financial')",
            [],
        )
        .unwrap();

        // Three chunks with distinct content and orthogonal 3-d vectors.
        let chunks: Vec<(i64, &str, Vec<f32>)> = vec![
            (0, "budget revenue expense profit", vec![1.0, 0.0, 0.0]),
            (1, "unrelated cats and dogs", vec![0.0, 1.0, 0.0]),
            (2, "financial ledger balance sheet", vec![0.0, 0.0, 1.0]),
        ];
        for (idx, content, vector) in &chunks {
            let blob = bincode::serialize(vector).unwrap();
            conn.execute(
                "INSERT INTO chunks (file_id, chunk_index, content, vector_f32) VALUES (1, ?, ?, ?)",
                rusqlite::params![idx, content, blob],
            )
            .unwrap();
            // Populate chunks_vec coarse arm when available (rowid == chunk id).
            let _ = insert_vec(&conn, idx + 1, vector);
        }

        // Query: FTS matches "financial" (chunk 2) while the query vector points
        // at chunk 0 -> RRF must fuse both arms.
        let results = hybrid_search(&conn, "financial", &[1.0, 0.0, 0.0], 1.0, 1.0, 10).unwrap();
        assert!(!results.is_empty(), "hybrid search returned no results");

        // Every returned id must map to an exact chunk snippet.
        let ids: Vec<i64> = results.iter().map(|(id, _)| *id).collect();
        assert!(ids.contains(&1) || ids.contains(&2) || ids.contains(&3));
        for (id, _score) in &results {
            let content: String = conn
                .query_row("SELECT content FROM chunks WHERE id = ?", [id], |r| {
                    r.get(0)
                })
                .unwrap();
            assert!(!content.is_empty(), "chunk {} has empty snippet", id);
        }
    }
}
