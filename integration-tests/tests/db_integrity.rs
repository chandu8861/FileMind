//! Phase 2 — Database, Storage & Portability integrity integration tests.
//!
//! Covers the pure-Rust, non-UI portion of MASTER_QA_EXECUTION_PLAN.md Phase 2:
//!   * 2.1 SQLite engine pragmas (WAL, foreign_keys, integrity_check)
//!   * 2.1 Concurrent readers + writers with zero SQLITE_BUSY / database-locked
//!   * 2.3 FTS5 query sanitizer fuzzing (adversarial / Unicode / oversized input)
//!
//! All assertions are against the real `filemind-store` stack (no mocks).

use std::sync::Arc;

use filemind_core::models::File;
use filemind_core::Config;
use filemind_store::repository::{ChunksRepo, FilesRepo};
use filemind_store::Store;

const EMB_DIM: usize = 8;

fn make_file(id: i64, rel: &str, text: &str) -> File {
    File {
        id,
        root_id: 1,
        rel_path: rel.to_string(),
        abs_path: format!("/bench/{}", rel),
        parent_rel_path: "Documents".to_string(),
        filename: rel.rsplit('/').next().unwrap_or(rel).to_string(),
        extension: Some("txt".to_string()),
        size_bytes: text.len() as i64,
        mtime_ns: 0,
        ctime_ns: None,
        inode_id: None,
        device_id: None,
        blake3_hash: None,
        simhash64: None,
        minhash_sig: None,
        text_preview: Some(text.to_string()),
        extractive_summary: None,
        keywords_json: None,
        doc_vector: None,
        cluster_id: None,
        primary_category: None,
        category_confidence: None,
        status: "indexed".to_string(),
        indexed_model: None,
        last_indexed_at: None,
        error_msg: None,
    }
}

fn seed(store: &Store, n: usize) -> anyhow::Result<()> {
    store.write_blocking(|conn| {
        conn.execute(
            "INSERT OR IGNORE INTO roots (id, abs_path) VALUES (1, '/bench')",
            [],
        )?;
        Ok(())
    })?;
    for i in 0..n {
        let text =
            format!("alpha beta document number {i} about machine learning and neural networks");
        let file = make_file(i as i64 + 1, &format!("Documents/doc_{i}.txt"), &text);
        let emb = vec![0.05f32; EMB_DIM];
        let char_count = text.len() as i32;
        let text_clone = text.clone();
        store.write_blocking(move |conn| {
            let file_id = FilesRepo::upsert(conn, &file)?;
            ChunksRepo::insert_batch(
                conn,
                file_id,
                &[(0, 0, char_count, None, text_clone, Some(emb))],
            )?;
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn test_pragmas_wal_foreign_keys_integrity() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::new(&dir.path().join("pragma.db"), Config::default())?;

    let (journal_mode, foreign_keys, integrity) = store.write_blocking(|conn| {
        let jm: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0))?;
        let fk: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
        let ic: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        Ok((jm, fk, ic))
    })?;

    assert_eq!(
        journal_mode.to_lowercase(),
        "wal",
        "journal_mode must be WAL"
    );
    assert_eq!(foreign_keys, 1, "foreign_keys pragma must be ON");
    assert_eq!(integrity, "ok", "integrity_check must report ok");
    Ok(())
}

#[tokio::test]
async fn test_fts5_sanitizer_fuzz_no_errors_and_deterministic() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Store::new(&dir.path().join("fts.db"), Config::default())?;
    seed(&store, 12)?;

    // 50+ adversarial queries: operators, quotes, globs, unicode, oversized, empty.
    let mut queries: Vec<String> = vec![
        "C++".into(),
        "C#".into(),
        "\"unclosed quote".into(),
        "foo*bar^2".into(),
        "NOT AND OR NEAR".into(),
        "(test))".into(),
        "path/to/file.rs".into(),
        "---".into(),
        "".into(),
        "   ".into(),
        "\t\n".into(),
        "αβγ".into(),
        "ಕನ್ನಡ".into(),
        "हिन्दी".into(),
        "中文".into(),
        "日本語".into(),
        "한국어".into(),
        "emoji 😀🎉 test".into(),
        "a".repeat(2000),
        "NEAR(a b)".into(),
        "*".into(),
        "\"".into(),
        "^".into(),
        "AND".into(),
        "OR NOT".into(),
        "foo AND (bar OR baz)".into(),
        "title:foo".into(),
        "col:1".into(),
        "%_".into(),
        "'; DROP TABLE files; --".into(),
        "machine learning".into(),
        "neural networks".into(),
        "document number 3".into(),
        "alpha beta".into(),
        "beta gamma".into(),
        "the".into(),
        "a b c d e f g h i j".into(),
        "supercalifragilisticexpialidocious".into(),
        "0".into(),
        "-1".into(),
        "3.14".into(),
        "foo+bar".into(),
        "foo-bar".into(),
        "foo^bar".into(),
        "\"quoted phrase\"".into(),
        "((double))".into(),
        "mix 中文 AND 日本語".into(),
        "trailing space ".into(),
        " leading".into(),
        "multi   space".into(),
        "tab\tsep".into(),
        "new\nline".into(),
    ];
    // Pad to a stable 60 queries.
    while queries.len() < 60 {
        queries.push(format!("alpha {0}", queries.len()));
    }

    for q in &queries {
        // Must never surface a SQL syntax error / panic.
        let r1 = store.search_keyword(q, 10).await?;
        let r2 = store.search_keyword(q, 10).await?;
        let ids1: Vec<i64> = r1.iter().map(|f| f.id).collect();
        let ids2: Vec<i64> = r2.iter().map(|f| f.id).collect();
        assert_eq!(ids1, ids2, "results must be deterministic for query {q:?}");
    }
    Ok(())
}

#[test]
fn test_concurrent_readers_and_writers_no_busy() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = Arc::new(Store::new(&dir.path().join("conc.db"), Config::default())?);
    seed(&store, 20)?;

    let mut handles = Vec::new();

    // 12 concurrent readers (live search).
    for _ in 0..12 {
        let store = Arc::clone(&store);
        handles.push(std::thread::spawn(move || -> anyhow::Result<()> {
            for _ in 0..25 {
                let rows = store.write_blocking(|conn| FilesRepo::search_fts(conn, "alpha", 10))?;
                let _ = rows.len();
            }
            Ok(())
        }));
    }

    // 4 concurrent writers (indexing / action log).
    for w in 0..4 {
        let store = Arc::clone(&store);
        handles.push(std::thread::spawn(move || -> anyhow::Result<()> {
            for i in 0..25 {
                let id = 1000 + w * 100 + i;
                let text = format!("writer {w} alpha beta gamma {i}");
                let file = make_file(id, &format!("Documents/w_{w}_{i}.txt"), &text);
                let emb = vec![0.02f32; EMB_DIM];
                let char_count = text.len() as i32;
                let tc = text.clone();
                store.write_blocking(move |conn| {
                    let fid = FilesRepo::upsert(conn, &file)?;
                    ChunksRepo::insert_batch(
                        conn,
                        fid,
                        &[(0, 0, char_count, None, tc, Some(emb))],
                    )?;
                    Ok(())
                })?;
            }
            Ok(())
        }));
    }

    for h in handles {
        h.join().expect("worker thread panicked")?;
    }
    Ok(())
}
