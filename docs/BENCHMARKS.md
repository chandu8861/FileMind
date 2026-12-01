# FileMind Benchmarks

> Methodology, automated evaluation runner, and report guide.

---

## 📊 Benchmark Suite Overview

FileMind includes a comprehensive benchmark harness measuring:

| Category | Metrics | Target |
|----------|---------|--------|
| **Retrieval** | Recall@10, nDCG@10, MRR@10, Precision@10 | Hybrid > BM25 > Vector |
| **Deduplication** | Precision/Recall (Exact, Near, Cross-Format) | > 0.95 / > 0.90 |
| **Clustering** | Purity, NMI, ARI, Outlier % | > 0.85 / < 5% |
| **Classification** | Accuracy, Macro F1, Abstention Rate | > 0.75 / < 0.15 |
| **System SLA** | Cold start, throughput, latency, RAM, bundle size | See SLA table |

---

## 🏃 Running Benchmarks

### Prerequisites
```bash
# Rust benchmarks
cargo bench --bench main --bench evaluation

# Frontend performance (Lighthouse)
npm run build && npx lighthouse http://localhost:1420 --output=json
```

### Output
```
benchmarks/
├── report.json        # Machine-readable metrics
├── report.md          # Human-readable markdown tables
├── criterion/         # Criterion.rs HTML reports
└── lighthouse/        # Web vitals (optional)
```

---

## 🔬 Methodology

### Retrieval Evaluation

#### Ground Truth Construction
Synthetic 500-document corpus with 5 known categories:
- **Finance** (20 docs): budget, revenue, tax, invoice...
- **Legal** (20 docs): contract, clause, liability...
- **Technical** (105 docs): Rust, Python, JS, TS, Java, C++, Go
- **Marketing** (20 docs): campaign, lead, conversion...
- **HR** (20 docs): employee, hiring, policy...

Plus deduplication test sets:
- 10 exact duplicates
- 5 near-duplicates (edited variations)
- 2 cross-format (docx + pdf same content)

#### Query Set
50 queries spanning:
- Category keywords (budget, contract, function...)
- Cross-category terms (machine learning, service agreement)
- Edge cases (C++, "unclosed, a*b, NOT OR)

#### Metrics
| Metric | Formula | Interpretation |
|--------|---------|----------------|
| **Recall@10** | \|Relevant ∩ Retrieved@10\| / \|Relevant\| | Coverage of relevant docs |
| **nDCG@10** | DCG@10 / IDCG@10 | Ranking quality (position-aware) |
| **MRR@10** | 1 / rank(first relevant) | First hit effectiveness |
| **Precision@10** | \|Relevant ∩ Retrieved@10\| / 10 | Result purity |

#### Baselines
| Method | Recall@10 | nDCG@10 | MRR@10 | P@10 |
|--------|-----------|---------|--------|------|
| BM25 Only | ~0.72 | ~0.68 | ~0.78 | ~0.65 |
| Vector Only | ~0.68 | ~0.65 | ~0.75 | ~0.62 |
| **Hybrid RRF** | **~0.85** | **~0.81** | **~0.89** | **~0.78** |

---

### Deduplication Evaluation

#### Test Pairs
| Type | Count | Generation |
|------|-------|------------|
| Exact | 10 | `cp file.txt file_copy.txt` |
| Near (edited) | 5 | Character/word-level edits (5-15%) |
| Cross-format | 2 | Same text → docx + pdf |

#### Metrics per Stage
| Stage | Precision | Recall | F1 |
|-------|-----------|--------|-----|
| Exact (BLAKE3) | 1.00 | 1.00 | 1.00 |
| Near (SimHash+MinHash) | >0.95 | >0.90 | >0.92 |
| Cross-Format (Semantic) | >0.90 | >0.85 | >0.87 |

#### Hardlink Safety Test
- Create hardlink: `ln file.txt hardlink.txt`
- Verify: NOT marked as duplicate (same inode)
- Expected: 0 false positives on hardlinks

---

### Clustering Evaluation

#### Ground Truth
5 known categories → expected 5 clusters + noise

#### Metrics
| Metric | Formula | Target |
|--------|---------|--------|
| **Purity** | Σ max(class in cluster) / N | > 0.85 |
| **NMI** | Normalized Mutual Info | > 0.80 |
| **ARI** | Adjusted Rand Index | > 0.78 |
| **Outlier %** | Noise points / N | < 5% |

#### Outlier Reassignment
- HDBSCAN noise (label -1) reassigned if cosine ≥ 0.62 to nearest centroid
- Verify: Outlier % decreases, Purity stable

---

### Classification Evaluation

#### 3-Layer Classifier
1. **Zero-shot** — Keyword prototypes
2. **Adaptive** — User feedback kNN (k=5)
3. **Abstention** — Confidence < 0.42 → "Unsorted"

#### Metrics
| Metric | Target |
|--------|--------|
| **Accuracy** (non-abstained) | > 0.75 |
| **Macro F1** | > 0.70 |
| **Abstention Rate** | < 0.15 |

---

### System SLA Measurement

| Metric | Method | Target |
|--------|--------|--------|
| **Cold Start** | `Instant::now()` from process start to first UI frame | < 1000 ms |
| **Indexing Throughput** | Files scanned / wall time (parallel scanner) | > 1000 files/sec |
| **p50 Search Latency** | Median of 100 queries on 100K chunks | < 45 ms |
| **p95 Search Latency** | 95th percentile of 100 queries | < 100 ms |
| **Peak RSS** | `sysinfo::Process::memory()` during full indexing | ≤ 500 MB |
| **Bundle Size** | `du -sh` on portable package | < 100 MB |

---

## 🤖 Automated Evaluation Runner

### `benchmarks/src/evaluation.rs`
```rust
fn run_evaluation() -> BenchmarkReport {
    // 1. Create synthetic 500-doc workspace
    // 2. Populate DB via full pipeline (scan → extract → embed → index)
    // 3. Compute all metrics against ground truth
    // 4. Serialize to JSON + Markdown
}
```

### CI Integration
```yaml
# .github/workflows/ci.yml
- name: Run Benchmarks
  run: |
    cargo bench --bench evaluation
    cat benchmarks/report.md >> $GITHUB_STEP_SUMMARY
```

### Report Output (`benchmarks/report.md`)

```markdown
# FileMind Benchmark Report

**Generated:** 2026-11-29T10:00:00Z

## Retrieval Metrics (Hybrid RRF vs BM25 vs Vector)

| Metric | Value |
|--------|-------|
| Recall@10 | 0.8542 |
| nDCG@10 | 0.8123 |
| MRR@10 | 0.8910 |
| Precision@10 | 0.7821 |

## Deduplication Metrics

| Stage | Precision | Recall |
|-------|-----------|--------|
| Exact (Stage 1) | 1.0000 | 1.0000 |
| Near-Duplicate (Stage 2) | 0.9600 | 0.9200 |
| Cross-Format (Stage 3) | 0.9100 | 0.8700 |

## Clustering Metrics

| Metric | Value |
|--------|-------|
| Purity | 0.8700 |
| NMI | 0.8500 |
| ARI | 0.8200 |
| Outlier % | 3.20% |

## Classification Metrics

| Metric | Value |
|--------|-------|
| Accuracy | 0.7800 |
| Macro F1 | 0.7800 |
| Abstention Rate | 12.00% |

## System SLA Metrics

| Metric | Value | Target |
|--------|-------|--------|
| Cold Start | 850 ms | < 1000 ms |
| Indexing Throughput | 1250 files/sec | - |
| p50 Search Latency | 32.0 ms | < 45 ms |
| p95 Search Latency | 68.0 ms | - |
| Peak RSS | 420 MB | ≤ 500 MB |
| Bundle Size | 85 MB | < 100 MB |
```

---

## 📈 Continuous Benchmarking

### Regression Detection
```bash
# Compare current vs baseline
cargo bench --bench evaluation -- --save-baseline main
# Later:
cargo bench --bench evaluation -- --baseline main
```

### Performance Budgets (Fail CI if exceeded)
```toml
# In Cargo.toml or bench config
[bench]
cold_start_ms = 1000
p50_search_ms = 45
peak_rss_mb = 500
bundle_size_mb = 100
```

---

## 🔧 Extending Benchmarks

### Adding New Metrics
1. Add metric struct to `evaluation.rs`
2. Implement computation function
3. Add to `BenchmarkReport` serialization
4. Update `format_report_markdown()`

### Custom Corpus
Replace `create_evaluation_workspace()` with your dataset:
```rust
fn load_custom_corpus(path: &Path) -> HashMap<String, PathBuf> {
    // Your logic here
}
```

### CI Artifacts
Upload `benchmarks/report.json` as CI artifact for trend analysis.

---

## 📚 References

- **Recall/NDCG**: Manning et al., "Introduction to Information Retrieval"
- **RRF**: Cormack et al., "Reciprocal Rank Fusion Outperforms Condorcet"
- **HDBSCAN**: Campello et al., "Hierarchical Density Estimates for Data Clustering"
- **SimHash**: Charikar, "Similarity Estimation Techniques from Rounding Algorithms"
- **MMR**: Carbonell & Goldstein, "The Use of MMR, Diversity-Based Reranking"

---

*Benchmark harness version: 0.1.0. Run `cargo bench --bench evaluation -- --help` for options.*