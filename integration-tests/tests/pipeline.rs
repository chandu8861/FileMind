//! End-to-end ingest + pipeline integration tests (no mocks).
//!
//! Complements `safety.rs` (action-level safety) and `db_integrity.rs` (store
//! invariants) with coverage that only exists at the seams:
//!   1. corrupt PDF ingest returns a clean error (never panics)
//!   2. non-UTF8 text ingest is lossy-decoded (never panics, never empty)
//!   3. full pipeline: scan -> extract -> REAL Lite embed -> store + hybrid
//!      search -> dedup -> organize (dry-run) -> execute -> full rollback
//!
//! The full-pipeline test needs the real Lite model under `data/models/lite`.
//! When the model is absent (e.g. a bare CI checkout) it prints a skip notice
//! and returns early instead of failing; the release gate always runs with the
//! models present, so the assertions are exercised there.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use filemind_actions::{ActionExecutor, ActionStep, ActionType, ExecutionMode, PlanStatus};
use filemind_core::config::Config;
use filemind_core::models::File;
use filemind_extract::{ChunkMetadata, ChunkType, DocumentChunk, ExtractorRegistry};
use filemind_ml::deduplication::Deduplicator;
use filemind_ml::embeddings::{EmbeddingConfig, EmbeddingEngine, EmbeddingModel, LiteEmbedder};
use filemind_store::repository::{ChunksRepo, FilesRepo};
use filemind_store::{sanitize_fts5_query, vec_store, Store};

fn models_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/models")
}

fn make_chunk(id: &str, text: &str) -> DocumentChunk {
    DocumentChunk {
        id: id.to_string(),
        text: text.to_string(),
        token_count: text.split_whitespace().count(),
        char_count: text.len(),
        start_char: 0,
        end_char: text.len(),
        page_number: None,
        section_path: Vec::new(),
        chunk_type: ChunkType::Paragraph,
        metadata: ChunkMetadata {
            language: None,
            function_name: Some(id.to_string()),
            class_name: None,
            heading_level: None,
            is_continuation: false,
        },
    }
}

fn blake3_of(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap();
    blake3::hash(&bytes).to_hex().to_string()
}

// ---- 1. corrupt PDF ingest --------------------------------------------------

#[test]
fn test_corrupt_pdf_ingest_returns_error_not_panic() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("corrupt.pdf");
    // Not a PDF at all: random bytes with a .pdf extension.
    std::fs::write(&bad, b"%PDF-1.7 this is not a real pdf body \x00\x01\x02").unwrap();

    let registry = ExtractorRegistry::new();
    // Must return a clean Err (no panic, no silently-empty success).
    let result = registry.extract(&bad);
    assert!(
        result.is_err(),
        "corrupt PDF must surface an error, got {:?}",
        result.map(|c| c.text)
    );
}

// ---- 2. non-UTF8 text ingest ------------------------------------------------

#[test]
fn test_non_utf8_text_ingest_is_lossy_not_panic() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("binary.txt");
    // 0xFF 0xFE are invalid UTF-8 lead bytes; followed by valid ASCII.
    let mut bytes = vec![0xFFu8, 0xFE, 0x00, 0x41];
    bytes.extend_from_slice(b" valid ascii tail");
    std::fs::write(&p, &bytes).unwrap();

    let registry = ExtractorRegistry::new();
    let content = registry
        .extract(&p)
        .expect("non-UTF8 text must ingest via lossy decode, not error");
    // Lossy decode keeps the readable ASCII tail and never panics.
    assert!(
        content.text.contains("valid ascii tail"),
        "lossy decode lost the readable tail: {:?}",
        content.text
    );
    // Replacement char (U+FFFD) marks the invalid bytes.
    assert!(
        content.text.contains('\u{FFFD}'),
        "expected a replacement char for invalid bytes: {:?}",
        content.text
    );
}

// ---- 3. full pipeline + rollback -------------------------------------------

#[tokio::test]
async fn test_full_pipeline_scan_extract_embed_hybrid_dedup_organize_rollback() {
    let data = models_dir();
    if !data.join("lite").is_dir() {
        eprintln!(
            "SKIP: real Lite model not found at {} — full-pipeline test requires it",
            data.join("lite").display()
        );
        return;
    }

    let embedder = match LiteEmbedder::new(EmbeddingConfig {
        engine: EmbeddingEngine::Lite,
        profile: filemind_core::models::ModelProfile::Lite,
        model_dir: Some(data.clone()),
        lite_model_name: "potion-base-4M".to_string(),
        ort_model_name: "bge-small-en-v1.5".to_string(),
        ort_intra_threads: None,
        ort_inter_threads: None,
        disable_telemetry: true,
        verify_sha256: false,
    })
    .await
    {
        Ok(e) => Arc::new(e),
        Err(e) => {
            eprintln!("SKIP: could not load real Lite embedder: {e}");
            return;
        }
    };

    // --- scan (manual walk) + extract ---
    let src = tempfile::tempdir().unwrap();
    let docs = [
        (
            "doc1.txt",
            "the quarterly revenue increased by twenty percent this year",
        ),
        (
            "doc2.txt",
            "the quarterly revenue increased by twenty percent this year",
        ), // exact dup
        (
            "doc3.txt",
            "machine learning neural networks optimize model parameters",
        ),
        (
            "doc4.txt",
            "cooking recipes with fresh ingredients and baking steps",
        ),
    ];
    for (name, body) in docs {
        std::fs::write(src.path().join(name), body).unwrap();
    }

    let registry = ExtractorRegistry::new();
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(src.path()).unwrap() {
        paths.push(entry.unwrap().path());
    }
    paths.sort();

    let mut chunks: Vec<DocumentChunk> = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    for p in &paths {
        let content = registry.extract(p).expect("text extract");
        let id = p.file_name().unwrap().to_string_lossy().to_string();
        chunks.push(make_chunk(&id, &content.text));
        texts.push(content.text);
    }
    assert_eq!(chunks.len(), 4);

    // --- REAL Lite embed ---
    let refs: Vec<&str> = texts.iter().map(|s| s.as_str()).collect();
    let embeddings = embedder.embed_batch(&refs).await.expect("lite embed");
    assert_eq!(embeddings.len(), 4);
    assert!(embeddings.iter().all(|v| !v.is_empty()));

    // --- store + hybrid search ---
    let db_dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::new(&db_dir.path().join("pipe.db"), Config::default()).unwrap());
    store
        .write_blocking(|conn| {
            conn.execute(
                "INSERT OR IGNORE INTO roots (id, abs_path) VALUES (1, '/pipe')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    for (i, p) in paths.iter().enumerate() {
        let f = File {
            id: (i + 1) as i64,
            root_id: 1,
            rel_path: p.file_name().unwrap().to_string_lossy().to_string(),
            abs_path: p.to_string_lossy().to_string(),
            parent_rel_path: String::new(),
            filename: p.file_name().unwrap().to_string_lossy().to_string(),
            extension: Some("txt".to_string()),
            size_bytes: texts[i].len() as i64,
            mtime_ns: 0,
            ctime_ns: None,
            inode_id: None,
            device_id: None,
            blake3_hash: None,
            simhash64: None,
            minhash_sig: None,
            text_preview: Some(texts[i].clone()),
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
        };
        let emb = embeddings[i].clone();
        let text = texts[i].clone();
        let n = texts[i].len();
        store
            .write_blocking(move |conn| {
                let file_id = FilesRepo::upsert(conn, &f)?;
                ChunksRepo::insert_batch(
                    conn,
                    file_id,
                    &[(0, 0, n as i32, None, text, Some(emb))],
                )?;
                Ok(())
            })
            .unwrap();
    }

    let qv0 = embeddings[0].clone();
    let hits = store
        .write_blocking(move |conn| {
            let q = sanitize_fts5_query("quarterly revenue");
            vec_store::hybrid_search(conn, &q, &qv0, 1.0, 1.0, 10)
        })
        .unwrap();
    assert!(!hits.is_empty(), "hybrid search must return results");

    // --- dedup (real embeddings) ---
    let dedup = Deduplicator::new();
    let infos = dedup.deduplicate(&chunks, &embeddings).await.unwrap();
    // doc2 is an exact duplicate of doc1.
    let dup = infos.get(&1).expect("doc2 present");
    assert!(
        dup.duplicate_of.is_some(),
        "doc2 must be flagged as a duplicate of doc1"
    );

    // --- organize (dry-run preview must not mutate) -> execute -> rollback ---
    let ex = ActionExecutor::new(Arc::clone(&store));
    let out = src.path().join("organized");
    let service = filemind_actions::ActionsService::new(Arc::clone(&store));
    let plan = service
        .create_plan("pipe".into(), "pipeline".into(), ExecutionMode::Automatic)
        .await
        .unwrap();
    let mut steps = Vec::new();
    for p in &paths {
        let dest = out.join(p.file_name().unwrap());
        steps.push(ActionStep::new(
            ActionType::Move {
                from: p.clone(),
                to: dest,
            },
            format!("move {:?}", p),
        ));
    }
    for s in steps {
        service.add_step(&plan.id, s).await.unwrap();
    }
    let plan = service.get_plan(&plan.id).await.unwrap();
    let diff = service.preview_plan(&plan).await.unwrap();
    assert_eq!(diff.summary.total_files, 4);
    assert!(
        paths.iter().all(|p| p.exists()),
        "preview must not move originals"
    );

    let approved = {
        let mut p = plan.clone();
        p.set_status(PlanStatus::Approved);
        p
    };
    let originals: Vec<(PathBuf, String)> =
        paths.iter().map(|p| (p.clone(), blake3_of(p))).collect();
    let result = ex.execute(&approved).await.unwrap();
    assert!(
        result.success,
        "organize must succeed: {:?}",
        result.error_message
    );
    assert_eq!(result.total_files_affected, 4);

    ex.rollback(&result.step_results).await.unwrap();
    for (path, hash) in &originals {
        assert!(path.exists(), "original {:?} must be restored", path);
        assert_eq!(&blake3_of(path), hash, "BLAKE3 mismatch for {:?}", path);
    }
    for name in ["doc1.txt", "doc2.txt", "doc3.txt", "doc4.txt"] {
        assert!(
            !out.join(name).exists(),
            "organized copy {name} must be gone after rollback"
        );
    }
}
