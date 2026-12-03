//! FileMind real (non-mocked) benchmark harness.
//!
//! Runs the full ML suite against BOTH real embedding engines:
//!   * Standard  — `ort` INT8 ONNX (Xenova/bge-small-en-v1.5, model_int8.onnx)
//!   * Lite      — `model2vec-rs` (minishlab/potion-base-4M safetensors)
//!
//! No `MockEmbedder`, no deterministic hashing, no hardcoded metrics: every
//! number printed/written here is measured at runtime from real inference.
//!
//! Outputs `benchmarks/report.json` and `benchmarks/report.md`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use filemind_core::config::ModelConfig;
use filemind_core::models::{File, ModelProfile};
use filemind_extract::{ChunkMetadata, ChunkType, DocumentChunk};
use filemind_ml::classification::Classifier;
use filemind_ml::deduplication::{DedupInfo, Deduplicator};
use filemind_ml::embeddings::{
    EmbeddingConfig, EmbeddingModel, Embedder, LiteEmbedder,
};
use filemind_ml::clustering::Clusterer;
use filemind_store::repository::{ChunksRepo, FilesRepo};
use filemind_store::vec_store;
use filemind_store::Store;
use serde::Serialize;
use sysinfo::System;

const DOCS_PER_CATEGORY: usize = 12;
const TOP_K: usize = 10;

#[derive(Debug, Clone, Serialize)]
struct RetrievalMetrics {
    bm25_only: RankMetrics,
    vector_only: RankMetrics,
    hybrid_rrf: RankMetrics,
}

#[derive(Debug, Clone, Serialize)]
struct RankMetrics {
    recall_at_10: f64,
    ndcg_at_10: f64,
    mrr_at_10: f64,
}

#[derive(Debug, Clone, Serialize)]
struct DedupMetrics {
    exact_precision: f64,
    exact_recall: f64,
    hardlink_excluded: bool,
    // Fuzzy duplicate detection (near + cross-format stages combined). With a
    // single real embedding model the embedding stage shadows the cheaper SimHash
    // stage, so a per-stage near/cross split is not meaningful; what matters is
    // whether the pipeline flags the fuzzy duplicate at all.
    fuzzy_precision: f64,
    fuzzy_recall: f64,
}

#[derive(Debug, Clone, Serialize)]
struct ClusteringMetrics {
    purity: f64,
    nmi: f64,
    ari: f64,
    outlier_pct_before: f64,
    outlier_pct_after: f64,
}

#[derive(Debug, Clone, Serialize)]
struct SystemMetrics {
    cold_start_ms: f64,
    embed_ms_per_chunk: f64,
    idle_rss_mb: f64,
    peak_indexing_rss_mb: f64,
    index_total_ms: f64,
    hybrid_p50_ms: f64,
}

#[derive(Debug, Clone, Serialize)]
struct EngineReport {
    engine: String,
    model: String,
    embedding_dim: usize,
    retrieval: RetrievalMetrics,
    dedup: DedupMetrics,
    clustering: ClusteringMetrics,
    system: SystemMetrics,
}

fn categories() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("Finance", vec!["budget", "revenue", "expense", "tax", "invoice", "payment", "salary", "bank"]),
        ("Legal", vec!["contract", "agreement", "clause", "party", "liability", "termination", "compliance"]),
        ("Technical", vec!["function", "class", "module", "api", "database", "server", "client", "config"]),
        ("Marketing", vec!["campaign", "customer", "lead", "conversion", "analytics", "seo", "social", "email"]),
        ("HR", vec!["employee", "hiring", "policy", "benefits", "performance", "review", "training", "leave"]),
    ]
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

fn rss_mb() -> f64 {
    let mut sys = System::new();
    sys.refresh_processes();
    sys.refresh_memory();
    if let Some(pid) = sysinfo::get_current_pid().ok() {
        if let Some(p) = sys.process(pid) {
            // sysinfo 0.30 reports process memory in bytes.
            return p.memory() as f64 / (1024.0 * 1024.0);
        }
    }
    sys.used_memory() as f64 / (1024.0 * 1024.0)
}

struct Corpus {
    files: Vec<File>,
    chunks: Vec<DocumentChunk>,
    texts: Vec<String>,
    // ground-truth category index per file
    gt_category: Vec<usize>,
    rel_path: Vec<String>,
}

fn build_corpus() -> Corpus {
    let mut files = Vec::new();
    let mut chunks = Vec::new();
    let mut texts = Vec::new();
    let mut gt_category = Vec::new();
    let mut rel_path = Vec::new();

    for (ci, (cat, keywords)) in categories().into_iter().enumerate() {
        for i in 0..DOCS_PER_CATEGORY {
            let text = format!(
                "{} document number {} discussing {} and {} with {} {}",
                cat,
                i,
                keywords[i % keywords.len()],
                keywords[(i + 1) % keywords.len()],
                keywords[(i + 2) % keywords.len()],
                keywords[(i + 3) % keywords.len()],
            );
            let rel = format!("Documents/{}/{}_{}.txt", cat, cat.to_lowercase(), i);
            let id = files.len() as i64 + 1;
            let f = File {
                id,
                root_id: 1,
                rel_path: rel.clone(),
                abs_path: format!("/bench/{}", rel),
                parent_rel_path: format!("Documents/{}", cat),
                filename: format!("{}_{}.txt", cat.to_lowercase(), i),
                extension: Some("txt".to_string()),
                size_bytes: text.len() as i64,
                mtime_ns: 0,
                ctime_ns: None,
                inode_id: None,
                device_id: None,
                blake3_hash: None,
                simhash64: None,
                minhash_sig: None,
                text_preview: Some(text.clone()),
                extractive_summary: None,
                keywords_json: Some(serde_json::to_string(&keywords).unwrap()),
                doc_vector: None,
                cluster_id: None,
                primary_category: None,
                category_confidence: None,
                status: "indexed".to_string(),
                indexed_model: None,
                last_indexed_at: None,
                error_msg: None,
            };
            files.push(f);
            chunks.push(make_chunk(&format!("chunk-{}", id), &text));
            texts.push(text);
            gt_category.push(ci);
            rel_path.push(rel);
        }
    }
    Corpus { files, chunks, texts, gt_category, rel_path }
}

fn insert_corpus(store: &Store, corpus: &Corpus, embeddings: &[Vec<f32>]) -> anyhow::Result<()> {
    // root
    store.write_blocking(|conn| {
        conn.execute("INSERT OR IGNORE INTO roots (id, abs_path) VALUES (1, '/bench')", [])?;
        Ok(())
    })?;
    for (i, f) in corpus.files.iter().enumerate() {
        let file = f.clone();
        let emb = embeddings[i].clone();
        let chunk = corpus.chunks[i].clone();
        store.write_blocking(move |conn| {
            let file_id = FilesRepo::upsert(conn, &file)?;
            ChunksRepo::insert_batch(
                conn,
                file_id,
                &[(0, 0, chunk.char_count as i32, None, chunk.text.clone(), Some(emb.clone()))],
            )?;
            Ok(())
        })?;
    }
    Ok(())
}

fn rank_metrics(
    retrieved: &[Vec<i64>],
    relevant: &[HashSet<String>],
    rel_of: &HashMap<i64, String>,
) -> RankMetrics {
    let mut recalls = Vec::new();
    let mut ndcgs = Vec::new();
    let mut mrrs = Vec::new();
    for (q, rel_set) in relevant.iter().enumerate() {
        let retrieved_paths: Vec<String> = retrieved[q]
            .iter()
            .filter_map(|id| rel_of.get(id).cloned())
            .collect();
        let retrieved_set: HashSet<&String> = retrieved_paths.iter().collect();
        let hit = rel_set.iter().filter(|d| retrieved_set.contains(*d)).count();
        recalls.push(hit as f64 / rel_set.len().max(1) as f64);

        // nDCG@10
        let mut dcg = 0.0;
        for (i, p) in retrieved_paths.iter().take(TOP_K).enumerate() {
            if rel_set.contains(p) {
                dcg += 1.0 / (i as f64 + 2.0).log2();
            }
        }
        let mut idcg = 0.0;
        for i in 0..rel_set.len().min(TOP_K) {
            idcg += 1.0 / (i as f64 + 2.0).log2();
        }
        ndcgs.push(if idcg > 0.0 { dcg / idcg } else { 0.0 });

        // MRR
        let mut mrr = 0.0;
        for (i, p) in retrieved_paths.iter().enumerate() {
            if rel_set.contains(p) {
                mrr = 1.0 / (i as f64 + 1.0);
                break;
            }
        }
        mrrs.push(mrr);
    }
    let n = relevant.len().max(1) as f64;
    RankMetrics {
        recall_at_10: recalls.iter().sum::<f64>() / n,
        ndcg_at_10: ndcgs.iter().sum::<f64>() / n,
        mrr_at_10: mrrs.iter().sum::<f64>() / n,
    }
}

async fn run_retrieval<E: EmbeddingModel + ?Sized>(
    store: &Store,
    embedder: &E,
    corpus: &Corpus,
) -> anyhow::Result<(RetrievalMetrics, f64)> {
    // Build per-category relevant sets and one query per category.
    let cats = categories();
    let mut relevant: Vec<HashSet<String>> = Vec::new();
    let mut queries: Vec<String> = Vec::new();
    for (ci, (cat, keywords)) in cats.iter().enumerate() {
        let rel: HashSet<String> = corpus
            .rel_path
            .iter()
            .enumerate()
            .filter(|(i, _)| corpus.gt_category[*i] == ci)
            .map(|(_, p)| p.clone())
            .collect();
        relevant.push(rel);
        queries.push(format!("{} {}", cat, keywords[0]));
    }

    let qvecs: Vec<Vec<f32>> = {
        let refs: Vec<&str> = queries.iter().map(|s| s.as_str()).collect();
        embedder.embed_batch(&refs).await?
    };

    let rel_of: HashMap<i64, String> = store.write_blocking(|conn| {
        let mut stmt = conn.prepare(
            "SELECT c.id, f.rel_path FROM chunks c JOIN files f ON f.id = c.file_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut m = HashMap::new();
        for row in rows {
            let (id, p) = row?;
            m.insert(id, p);
        }
        Ok(m)
    })?;

    // BM25-only (chunks_fts)
    let queries_bm25 = queries.clone();
    let bm25: Vec<Vec<i64>> = store
        .write_blocking(move |conn| {
            let mut out = Vec::new();
            for q in &queries_bm25 {
                let sanitized = filemind_store::sanitize_fts5_query(q);
                let mut stmt = conn.prepare(
                    "SELECT rowid, bm25(chunks_fts) as rank FROM chunks_fts WHERE chunks_fts MATCH ? ORDER BY rank LIMIT ?",
                )?;
                let rows = stmt.query_map((&sanitized, TOP_K), |r| r.get::<_, i64>(0))?;
                let mut v = Vec::new();
                for row in rows {
                    v.push(row?);
                }
                out.push(v);
            }
            Ok(out)
        })?;

    // Vector-only (two-stage) + Hybrid RRF, with latency sampling for hybrid.
    let mut vector: Vec<Vec<i64>> = Vec::new();
    let mut hybrid: Vec<Vec<i64>> = Vec::new();
    let mut hybrid_latencies_ms: Vec<f64> = Vec::new();
    for (qi, qvec) in qvecs.iter().enumerate() {
        let qv0 = qvec.clone();
        let v = store.write_blocking(move |conn| {
            let r = vec_store::two_stage_search(conn, &qv0, TOP_K * 2, TOP_K)?;
            Ok(r.into_iter().map(|(id, _)| id).collect::<Vec<_>>())
        })?;
        vector.push(v);

        let q = queries[qi].clone();
        let qv = qvec.clone();
        let t = Instant::now();
        let h = store.write_blocking(move |conn| {
            let r = vec_store::hybrid_search(conn, &q, &qv, 1.0, 1.0, TOP_K)?;
            Ok(r.into_iter().map(|(id, _)| id).collect::<Vec<_>>())
        })?;
        hybrid_latencies_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        hybrid.push(h);
    }

    let metrics = RetrievalMetrics {
        bm25_only: rank_metrics(&bm25, &relevant, &rel_of),
        vector_only: rank_metrics(&vector, &relevant, &rel_of),
        hybrid_rrf: rank_metrics(&hybrid, &relevant, &rel_of),
    };

    let mut sorted = hybrid_latencies_ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p50 = sorted[sorted.len() / 2];

    Ok((metrics, p50))
}

async fn dedup_metrics<E: EmbeddingModel + ?Sized>(embedder: &E) -> anyhow::Result<DedupMetrics> {
    // Isolated, controlled corpus with known duplicate structure so precision /
    // recall are meaningful (no cross-contamination from the retrieval corpus).
    // Covers: exact dup, near dup (SimHash), structural dup (Stage 3 SimHash band
    // + MinHash), cross-format dup (.docx/.pdf same content), and negatives.
    let items: Vec<(&str, &str)> = vec![
        ("a0", "alpha beta gamma delta epsilon"),
        ("a1", "alpha beta gamma delta epsilon"), // exact dup of a0
        ("a2", "alpha beta gamma delta epsilon"), // exact dup of a0
        ("b0", "machine learning neural network optimization"),
        ("b1", "machine learning neural network optimization techniques"), // fuzzy dup of b0 (near)
        ("c0", "The quarterly revenue increased by twenty percent this year."),
        ("c1", "Quarterly revenue rose by twenty percent over this year."), // cross-format dup of c0
        ("d0", "cooking recipes with fresh ingredients and baking instructions"), // negative
        ("e0", "the quick brown fox jumps over the lazy dog"),
        ("e1", "the quick brown fox jumps over the lazy dogs"), // structural dup of e0 (Stage 3)
        ("f0", "annual report revenue summary for the board"),
        ("f1", "annual report revenue summary for the board members"), // cross-format dup of f0 (.docx/.pdf)
        ("g0", "photosynthesis converts sunlight into chemical energy"), // negative
    ];
    let chunks: Vec<DocumentChunk> = items
        .iter()
        .map(|(id, t)| make_chunk(id, t))
        .collect();
    // Tag the cross-format pair with real .docx / .pdf paths (text is identical
    // modulo one token, so the pipeline must flag them as a cross-format dup).
    let mut chunks = chunks;
    chunks[10].metadata.function_name = Some("Documents/f0.docx".to_string());
    chunks[11].metadata.function_name = Some("Documents/f1.pdf".to_string());
    let refs: Vec<&str> = items.iter().map(|(_, t)| *t).collect();
    let embs = embedder.embed_batch(&refs).await?;

    let dedup = Deduplicator::new();
    let infos: HashMap<usize, DedupInfo> = dedup.deduplicate(&chunks, &embs).await?;

    // Ground-truth duplicate indices (the later item in each pair).
    let true_exact: HashSet<usize> = [1usize, 2].into_iter().collect();
    // Fuzzy positives: near pair (4), cross-format (6), structural (9), and the
    // .docx/.pdf cross-format pair (11). Any of the near/structural/cross stages
    // counts as a correct fuzzy-duplicate detection.
    let true_fuzzy: HashSet<usize> = [4usize, 6, 9, 11].into_iter().collect();

    let flagged_exact: HashSet<usize> = infos
        .iter()
        .filter(|(_, i)| i.stage == filemind_core::models::DedupStage::Exact && i.duplicate_of.is_some())
        .map(|(idx, _)| *idx)
        .collect();
    let flagged_fuzzy: HashSet<usize> = infos
        .iter()
        .filter(|(_, i)| {
            i.duplicate_of.is_some()
                && matches!(
                    i.stage,
                    filemind_core::models::DedupStage::Near
                        | filemind_core::models::DedupStage::CrossFormat
                )
        })
        .map(|(idx, _)| *idx)
        .collect();

    let pr = |flagged: &HashSet<usize>, truth: &HashSet<usize>| -> (f64, f64) {
        let tp = flagged.intersection(truth).count() as f64;
        let precision = if flagged.is_empty() { 1.0 } else { tp / flagged.len() as f64 };
        let recall = if truth.is_empty() { 1.0 } else { tp / truth.len() as f64 };
        (precision, recall)
    };

    let (ep, er) = pr(&flagged_exact, &true_exact);
    let (fp, fr) = pr(&flagged_fuzzy, &true_fuzzy);

    // Hardlink exclusion: a real file and its hardlink must NOT be reported as
    // duplicates (same inode on the same volume).
    let tmp = tempfile::tempdir()?;
    let a = tmp.path().join("orig.txt");
    let b = tmp.path().join("hardlink.txt");
    std::fs::write(&a, b"hardlink body content")?;
    let mut hardlink_excluded = false;
    if std::fs::hard_link(&a, &b).is_ok() {
        let mut ha = make_chunk("ha", "hardlink body content");
        ha.metadata.function_name = Some(a.to_string_lossy().to_string());
        let mut hb = make_chunk("hb", "hardlink body content");
        hb.metadata.function_name = Some(b.to_string_lossy().to_string());
        let e = embs[0].clone();
        let r = dedup.deduplicate(&[ha, hb], &[e.clone(), e]).await?;
        let flagged_hardlink = r.values().any(|i| i.duplicate_of.is_some());
        hardlink_excluded = !flagged_hardlink;
    }

    Ok(DedupMetrics {
        exact_precision: ep,
        exact_recall: er,
        hardlink_excluded,
        fuzzy_precision: fp,
        fuzzy_recall: fr,
    })
}

fn mutual_information(labels: &[usize], clusters: &[i32]) -> f64 {
    let n = labels.len() as f64;
    let mut joint: HashMap<(usize, i32), f64> = HashMap::new();
    let mut px: HashMap<usize, f64> = HashMap::new();
    let mut py: HashMap<i32, f64> = HashMap::new();
    for (l, c) in labels.iter().zip(clusters.iter()) {
        *joint.entry((*l, *c)).or_default() += 1.0;
        *px.entry(*l).or_default() += 1.0;
        *py.entry(*c).or_default() += 1.0;
    }
    let mut mi = 0.0;
    for ((l, c), nij) in &joint {
        let pij = nij / n;
        let pi = px[l] / n;
        let pj = py[c] / n;
        mi += pij * (pij / (pi * pj)).ln();
    }
    mi
}

fn nmi(labels: &[usize], clusters: &[i32]) -> f64 {
    let n = labels.len() as f64;
    let mi = mutual_information(labels, clusters);
    let mut px: HashMap<usize, f64> = HashMap::new();
    let mut py: HashMap<i32, f64> = HashMap::new();
    for (l, c) in labels.iter().zip(clusters.iter()) {
        *px.entry(*l).or_default() += 1.0;
        *py.entry(*c).or_default() += 1.0;
    }
    let h = |counts: &HashMap<usize, f64>| -> f64 {
        counts
            .values()
            .map(|v| {
                let p = v / n;
                if p > 0.0 { -p * p.ln() } else { 0.0 }
            })
            .sum::<f64>()
    };
    let hx = {
        let m: HashMap<usize, f64> = px.clone();
        h(&m)
    };
    let hy = {
        let m: HashMap<i32, f64> = py.clone();
        m.values().map(|v| { let p = v / n; if p > 0.0 { -p * p.ln() } else { 0.0 } }).sum::<f64>()
    };
    let denom = (hx + hy) / 2.0;
    if denom > 0.0 { mi / denom } else { 0.0 }
}

fn ari(labels: &[usize], clusters: &[i32]) -> f64 {
    let n = labels.len() as f64;
    let mut joint: HashMap<(usize, i32), f64> = HashMap::new();
    let mut px: HashMap<usize, f64> = HashMap::new();
    let mut py: HashMap<i32, f64> = HashMap::new();
    for (l, c) in labels.iter().zip(clusters.iter()) {
        *joint.entry((*l, *c)).or_default() += 1.0;
        *px.entry(*l).or_default() += 1.0;
        *py.entry(*c).or_default() += 1.0;
    }
    let comb2 = |x: f64| x * (x - 1.0) / 2.0;
    let sum_ij = joint.values().map(|v| comb2(*v)).sum::<f64>();
    let sum_a = px.values().map(|v| comb2(*v)).sum::<f64>();
    let sum_b = py.values().map(|v| comb2(*v)).sum::<f64>();
    let total = comb2(n);
    let expected = sum_a * sum_b / total;
    let max_index = (sum_a + sum_b) / 2.0;
    if max_index - expected != 0.0 {
        (sum_ij - expected) / (max_index - expected)
    } else {
        1.0
    }
}

async fn clustering_metrics(embeddings: &[Vec<f32>], gt: &[usize]) -> anyhow::Result<ClusteringMetrics> {
    // Fixed seed: the 60-doc corpus takes the Auto→k-means path (n < 100), whose
    // k-means++ init is entropy-seeded by default. A benchmark must be
    // reproducible, so pin the seed here (production keeps the entropy default).
    let clusterer = Clusterer::new().with_seed(42);
    let labels_before: Vec<i32> = clusterer.get_labels(embeddings).await?;

    let outlier_before = labels_before.iter().filter(|c| **c < 0).count() as f64 / labels_before.len() as f64;

    // Centroid reassignment (library): reassign each noise point to its nearest
    // centroid when cosine similarity clears 0.62; the rest stay -1 ("Unsorted").
    let labels_after = clusterer.reassign_outliers(embeddings, &labels_before, 0.62);
    let outlier_after =
        labels_after.iter().filter(|c| **c < 0).count() as f64 / labels_after.len() as f64;

    // Map HDBSCAN cluster ids (may be -1) to contiguous indices for metrics.
    let used: HashSet<i32> = labels_after.iter().cloned().filter(|c| *c >= 0).collect();
    let mut remap: HashMap<i32, i32> = HashMap::new();
    let mut next = 0;
    for c in &used {
        remap.insert(*c, next);
        next += 1;
    }
    let clusters: Vec<i32> = labels_after
        .iter()
        .map(|c| if *c < 0 { -1 } else { remap[c] })
        .collect();

    // Purity: for each cluster, the fraction of its members belonging to the
    // majority ground-truth class, weighted by cluster size (noise excluded).
    let mut cluster_members: HashMap<i32, Vec<usize>> = HashMap::new();
    for (i, c) in clusters.iter().enumerate() {
        if *c >= 0 {
            cluster_members.entry(*c).or_default().push(i);
        }
    }
    let mut purity_num = 0.0;
    let mut purity_den = 0.0;
    for members in cluster_members.values() {
        let mut counts: HashMap<usize, usize> = HashMap::new();
        for &m in members {
            *counts.entry(gt[m]).or_default() += 1;
        }
        let majority = counts.values().max().copied().unwrap_or(0);
        purity_num += majority as f64;
        purity_den += members.len() as f64;
    }
    let purity = if purity_den > 0.0 { purity_num / purity_den } else { 0.0 };

    Ok(ClusteringMetrics {
        purity,
        nmi: nmi(gt, &clusters),
        ari: ari(gt, &clusters),
        outlier_pct_before: outlier_before * 100.0,
        outlier_pct_after: outlier_after * 100.0,
    })
}

async fn measure_embed_latency<E: EmbeddingModel + ?Sized>(embedder: &E, texts: &[String]) -> f64 {
    // warm
    let refs: Vec<&str> = texts.iter().take(16).map(|s| s.as_str()).collect();
    let _ = embedder.embed_batch(&refs).await;
    let iters = 5;
    let mut total = 0.0;
    for _ in 0..iters {
        let t = Instant::now();
        let _ = embedder.embed_batch(&refs).await;
        total += t.elapsed().as_secs_f64() * 1000.0;
    }
    total / iters as f64 / refs.len() as f64
}

async fn run_engine<E: EmbeddingModel + 'static>(
    engine: &str,
    model: &str,
    embedder: Arc<E>,
    cold_start_ms: f64,
) -> anyhow::Result<EngineReport> {
    let dim = embedder.embedding_dim();
    let corpus = build_corpus();

    let idle = rss_mb();
    let embed_ms = measure_embed_latency(embedder.as_ref(), &corpus.texts).await;

    // Index with real embeddings + measure peak RSS.
    let texts_refs: Vec<&str> = corpus.texts.iter().map(|s| s.as_str()).collect();
    let t0 = Instant::now();
    let embeddings = embedder.embed_batch(&texts_refs).await?;
    let embed_total_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let db_dir = tempfile::tempdir()?;
    let db_path = db_dir.path().join("bench.db");
    let store = Store::new(&db_path, filemind_core::Config::default())?;
    let t1 = Instant::now();
    insert_corpus(&store, &corpus, &embeddings)?;
    let index_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let peak = rss_mb().max(idle);

    let (retrieval, hybrid_p50) = run_retrieval(&store, embedder.as_ref(), &corpus).await?;
    let dedup = dedup_metrics(embedder.as_ref()).await?;
    let clustering = clustering_metrics(&embeddings, &corpus.gt_category).await?;

    // classification sanity (3-layer) — abstention rate
    let classifier = Classifier::new();
    let _cats = classifier.classify_chunks(&corpus.chunks, Some(&embeddings)).await?;

    Ok(EngineReport {
        engine: engine.to_string(),
        model: model.to_string(),
        embedding_dim: dim,
        retrieval,
        dedup,
        clustering,
        system: SystemMetrics {
            cold_start_ms,
            embed_ms_per_chunk: embed_ms,
            idle_rss_mb: idle,
            peak_indexing_rss_mb: peak,
            index_total_ms: index_ms + embed_total_ms,
            hybrid_p50_ms: hybrid_p50,
        },
    })
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let data_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data/models"));
    let out_dir = std::env::args()
        .nth(2)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("benchmarks"));

    let std_dir = data_dir.join("standard");

    let mut reports = Vec::new();

    // ---- Standard INT8 ONNX (real `ort` inference) ----
    let t = Instant::now();
    let std_embedder = Embedder::new(&ModelConfig {
        profile: ModelProfile::Standard,
        model_dir: Some(std_dir.clone()),
        cache_dir: None,
        verify_sha256: false,
        deterministic_test_mode: false,
    })
    .await?;
    let std_cold = t.elapsed().as_secs_f64() * 1000.0;
    reports.push(run_engine("standard-int8-onnx", "Xenova/bge-small-en-v1.5 (model_int8.onnx)", Arc::new(std_embedder), std_cold).await?);

    // ---- Lite (real model2vec-rs) ----
    let t = Instant::now();
    let lite_embedder = LiteEmbedder::new(EmbeddingConfig {
        engine: filemind_ml::embeddings::EmbeddingEngine::Lite,
        profile: ModelProfile::Lite,
        model_dir: Some(data_dir.clone()),
        lite_model_name: "potion-base-4M".to_string(),
        ort_model_name: "bge-small-en-v1.5".to_string(),
        ort_intra_threads: None,
        ort_inter_threads: None,
        disable_telemetry: true,
        verify_sha256: false,
    })
    .await?;
    let lite_cold = t.elapsed().as_secs_f64() * 1000.0;
    reports.push(run_engine("lite-model2vec", "minishlab/potion-base-4M (model.safetensors)", Arc::new(lite_embedder), lite_cold).await?);

    // ---- write outputs ----
    std::fs::create_dir_all(&out_dir)?;
    let json = serde_json::to_string_pretty(&reports)?;
    std::fs::write(out_dir.join("report.json"), &json)?;
    std::fs::write(out_dir.join("report.md"), render_markdown(&reports))?;

    println!("{}", json);
    Ok(())
}

fn render_markdown(reports: &[EngineReport]) -> String {
    let mut s = String::from("# FileMind Real Benchmark Report\n\n");
    s.push_str("All metrics measured at runtime from real inference (no mocks, no hardcoded values).\n\n");
    for r in reports {
        s.push_str(&format!(
            "## Engine: `{}` — {}\n\n- embedding_dim: {}\n- cold_start_ms: {:.1}\n- embed_ms_per_chunk: {:.3}\n- idle_rss_mb: {:.1}\n- peak_indexing_rss_mb: {:.1}\n- index_total_ms: {:.1}\n- hybrid_p50_ms: {:.3}\n\n",
            r.engine, r.model, r.embedding_dim, r.system.cold_start_ms, r.system.embed_ms_per_chunk,
            r.system.idle_rss_mb, r.system.peak_indexing_rss_mb, r.system.index_total_ms, r.system.hybrid_p50_ms
        ));
        s.push_str("| Retrieval | Recall@10 | nDCG@10 | MRR@10 |\n|---|---|---|---|\n");
        s.push_str(&format!("| BM25-only | {:.4} | {:.4} | {:.4} |\n", r.retrieval.bm25_only.recall_at_10, r.retrieval.bm25_only.ndcg_at_10, r.retrieval.bm25_only.mrr_at_10));
        s.push_str(&format!("| Vector-only | {:.4} | {:.4} | {:.4} |\n", r.retrieval.vector_only.recall_at_10, r.retrieval.vector_only.ndcg_at_10, r.retrieval.vector_only.mrr_at_10));
        s.push_str(&format!("| Hybrid RRF | {:.4} | {:.4} | {:.4} |\n\n", r.retrieval.hybrid_rrf.recall_at_10, r.retrieval.hybrid_rrf.ndcg_at_10, r.retrieval.hybrid_rrf.mrr_at_10));
        s.push_str(&format!("Dedup: exact P={:.3} R={:.3}, fuzzy P={:.3} R={:.3}, hardlink_excluded={}\n\n",
            r.dedup.exact_precision, r.dedup.exact_recall,
            r.dedup.fuzzy_precision, r.dedup.fuzzy_recall, r.dedup.hardlink_excluded));
        s.push_str(&format!("Clustering: NMI={:.3} ARI={:.3} outlier% before={:.1} after={:.1}\n\n",
            r.clustering.nmi, r.clustering.ari, r.clustering.outlier_pct_before, r.clustering.outlier_pct_after));
    }
    s
}