# FileMind Real Benchmark Report

All metrics measured at runtime from real inference (no mocks, no hardcoded values).

## Engine: `standard-int8-onnx` — Xenova/bge-small-en-v1.5 (model_int8.onnx)

- embedding_dim: 384
- cold_start_ms: 466.2
- embed_ms_per_chunk: 4.915
- idle_rss_mb: 81.2
- peak_indexing_rss_mb: 85.4
- index_total_ms: 357.6
- hybrid_p50_ms: 0.520

| Retrieval | Recall@10 | nDCG@10 | MRR@10 |
|---|---|---|---|
| BM25-only | 0.8333 | 1.0000 | 1.0000 |
| Vector-only | 0.8333 | 1.0000 | 1.0000 |
| Hybrid RRF | 0.8333 | 1.0000 | 1.0000 |

Dedup: exact P=1.000 R=1.000, fuzzy P=1.000 R=1.000, hardlink_excluded=true

Clustering: NMI=0.783 ARI=0.602 outlier% before=0.0 after=0.0

## Engine: `lite-model2vec` — minishlab/potion-base-4M (model.safetensors)

- embedding_dim: 256
- cold_start_ms: 97.0
- embed_ms_per_chunk: 0.036
- idle_rss_mb: 62.7
- peak_indexing_rss_mb: 63.9
- index_total_ms: 89.7
- hybrid_p50_ms: 0.394

| Retrieval | Recall@10 | nDCG@10 | MRR@10 |
|---|---|---|---|
| BM25-only | 0.8333 | 1.0000 | 1.0000 |
| Vector-only | 0.8333 | 1.0000 | 1.0000 |
| Hybrid RRF | 0.8333 | 1.0000 | 1.0000 |

Dedup: exact P=1.000 R=1.000, fuzzy P=1.000 R=0.750, hardlink_excluded=true

Clustering: NMI=0.866 ARI=0.704 outlier% before=6.7 after=0.0

