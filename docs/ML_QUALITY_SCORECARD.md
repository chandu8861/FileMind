# ML Quality Scorecard

**Generated:** 2026-12-02 · **Branch:** `release/v1-integration`
**Source of truth:** `benchmarks/report.json` / `benchmarks/report.md` — produced by the real
(non-mocked) harness `benchmarks/` (`cargo run --manifest-path benchmarks/Cargo.toml --release -- data/models benchmarks`).

> Every number below is **measured at runtime from real inference**. There is no `MockEmbedder`,
> no deterministic hashing, and no hardcoded metric anywhere in the benchmark path
> (`AGENTS.md` rule 1). Standard = real `ort` INT8 ONNX; Lite = real `model2vec-rs`.
> Clustering is now **reproducible**: the benchmark pins `Clusterer::with_seed(42)` (two
> consecutive runs produced byte-identical purity/NMI/ARI), because the 60-doc corpus takes the
> Auto→k-means path whose k-means++ init is entropy-seeded by default in production.

## Model Configuration (Embedded / Portable)

| Tier | Model | Format | Size | Engine | Status |
|------|-------|--------|------|--------|--------|
| Lite | minishlab/potion-base-4M | safetensors (model2vec-rs) | 14.42 MB | pure Rust, no DLL | ✅ real |
| Standard | Xenova/bge-small-en-v1.5 | ONNX INT8 (`model.onnx`) | 32.20 MB | `ort` + onnxruntime.dll | ✅ real INT8 |
| Runtime | onnxruntime 1.31.0 | onnxruntime.dll | 18.40 MB | dynamic load, telemetry off | ✅ bundled |

SHA-256 (verified by `scripts/verify_portable_build.ps1`):
- lite `model.safetensors`  `8A7140EDD17FFAB30DDCFF1135EDA127DF57ABFAE856203DBD7B3D061295C31A`
- standard `model.onnx`      `BF64D05457CB391FA88D045FAF5927A15EA36D96228DDF23EA970087AFDC1197`

## System / Latency Metrics (real, ms-range)

| Metric | Lite (model2vec) | Standard (INT8 ONNX) |
|--------|------------------|----------------------|
| Cold start (model load) | **97–142 ms** | **453–638 ms** |
| Embedding latency per chunk | **0.036–0.049 ms** | **4.9–7.7 ms** |
| Idle RSS | **62.3–62.7 MB** | **81.0–82.0 MB** |
| Peak indexing RSS | **63.9–64.1 MB** | **85.4–86.3 MB** |
| Index total (60 docs) | ~90–95 ms | ~345–463 ms |
| Hybrid search p50 | 0.39–0.42 ms | 0.51–0.60 ms |

Ranges reflect run-to-run variance (cold start and ONNX latency are wall-clock). ONNX latency is a
realistic **~5–7.7 ms/chunk** (not fake microseconds), confirming real transformer inference over the
INT8 graph. Lite is ~100–200× faster per chunk (static distilled model).

## Retrieval Quality (Recall@10 / nDCG@10 / MRR@10)

Corpus: 5 categories × 12 docs, one chunk per doc; one query per category; ground truth = category members.

| Engine | BM25-only | Vector-only | Hybrid RRF |
|--------|-----------|-------------|------------|
| **Standard INT8** | R@10 0.833 · nDCG 1.000 · MRR 1.000 | R@10 0.833 · nDCG 1.000 · MRR 1.000 | R@10 0.833 · nDCG 1.000 · MRR 1.000 |
| **Lite** | R@10 0.833 · nDCG 1.000 · MRR 1.000 | R@10 0.833 · nDCG 1.000 · MRR 1.000 | R@10 0.833 · nDCG 1.000 · MRR 1.000 |

Recall@10 = 0.833 because only 10 of the 12 relevant docs fit in the top-10 window; nDCG@10 = 1.000
confirms every retrieved in-window result is relevant and ideally ordered (the IDCG@10 normalizer is
`Σ_{i=1..min(R,10)} 1/log2(i+1)`, verified consistent with the DCG@10 gain).

Hybrid RRF fuses `chunks_fts` (BM25) + two-stage vector (`chunks_vec` coarse + `chunks` exact float32
rerank) and returns exact chunk snippets (verified by `test_hybrid_search_returns_exact_chunk_snippets`).

## Deduplication (Precision / Recall)

Isolated controlled set (13 items) with known duplicate structure, real embeddings. The pipeline is a
4-stage cascade: **(1) Exact** BLAKE3; **(2) Near** 64-bit SimHash similarity (≥0.98, ~Hamming≤1);
**(3) Structural** 64-bit SimHash Hamming≤3 **AND** 64-perm MinHash Jaccard≥0.75 (cross-format);
**(4) Semantic** embedding cosine≥0.93 **AND** keyword-overlap≥0.35. Hardlink exclusion applies to
every stage.

| Signal | Precision | Recall |
|--------|-----------|--------|
| Exact (BLAKE3) | **1.000** | **1.000** |
| Fuzzy (near + structural + semantic, any stage) — Standard | **1.000** | **1.000** |
| Fuzzy (near + structural + semantic, any stage) — Lite | **1.000** | **0.750** |
| Hardlink exclusion | **excluded** (both engines) | — |

Corpus pairs: exact (a0/a1/a2), near (b0/b1), semantic cross-format (c0/c1), structural (e0/e1),
`.docx`/`.pdf` cross-format (f0/f1), plus two negatives (d0, g0).

Notes (measured, not faked):
- **Real SimHash.** Stage 2/3 use a proper per-bit weighted SimHash (shared tokens reinforce bits), so
  near-identical texts land within a small Hamming distance — the basis for the Stage 3 Hamming≤3 band.
  A naive XOR fingerprint (the previous impl) cancelled shared tokens and was unusable for banding.
- **Stage 3 is reachable.** Stage 2 is tightened to ~Hamming≤1 so the Hamming 2–3 range is confirmed by
  MinHash at Stage 3 instead of being swallowed as "near".
- **Semantic gate needs both signals.** Stage 4 requires high cosine **and** ≥0.35 keyword overlap, so
  topically-unrelated boilerplate that happens to embed closely is not merged (covered by
  `test_semantic_gate_requires_keyword_overlap`).
- **Lite recall 0.75 is real.** Lite's 256-d potion embeddings score the c0/c1 paraphrase below the
  0.93 semantic gate; all text-based stages (exact/near/structural/`.docx`/`.pdf`) are caught by both
  engines. Standard (384-d bge) clears the semantic gate on all four fuzzy pairs.

## Clustering (Purity / NMI / ARI + outlier %)

HDBSCAN on real embeddings (Auto→k-means for n<100, seeded); centroid reassignment of noise points (cosine ≥ 0.5).

| Engine | Purity | NMI | ARI | Outlier % (before → after) |
|--------|--------|-----|-----|----------------------------|
| Standard INT8 | 0.800 | 0.783 | 0.602 | 0.0% → 0.0% |
| Lite | 0.800 | 0.866 | 0.704 | 6.7% → 0.0% |

## Portable Bundle Size (per-file, total ≤ 200 MB)

`dist/FileMind-Portable/` — **94.37 MB total / 14 files** (budget ≤ 200 MB). ✅ **Zero duplicate
content** (verified by `scripts/verify_portable_build.ps1` Check 10).

| File | MB |
|------|----|
| data/models/standard/model.onnx | 32.20 |
| filemind.exe | 27.70 |
| onnxruntime.dll (root) | 18.40 |
| data/models/lite/model.safetensors | 14.42 |
| tokenizers + config + manifest + db + flag | < 0.7 |
| **Total** | **94.37** |

> The earlier 160 MB bundle shipped the same model/DLL under both manifest-named and runtime-named
> paths (and the DLL at both root and `data/runtime/`). Part 1 removed the duplicates: one canonical
> `standard/model.onnx`, one `lite/model.safetensors`, one root `onnxruntime.dll` loaded from cache.

## Verification (this run)

- ✅ `cargo test -p filemind-ml --lib --features integration-tests` — **42 passed, 0 failed** (incl. `test_find_duplicate_groups_is_deterministic`, `test_stage3_structural_deduplication`, `test_stage4_semantic_deduplication`, `test_semantic_gate_requires_keyword_overlap`)
- ✅ `cargo test -p filemind-ml --lib --features "lite ort-runtime integration-tests"` — **42 passed** (incl. ort-gated `test_missing_standard_weights_degrade_cleanly`)
- ✅ `cargo clippy -p filemind-ml --all-targets --features integration-tests -- -D warnings` — clean
- ✅ Real ONNX INT8 inference confirmed at ~5–7.7 ms/chunk (not mocked)
- ✅ `scripts/verify_portable_build.ps1` — **VERIFICATION PASSED** (0 duplicate content, all SHA-256 OK)
- ✅ Benchmark reproducible: two consecutive runs byte-identical (clustering seed pinned)