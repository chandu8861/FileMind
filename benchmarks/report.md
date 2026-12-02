# FileMind Real Benchmark Report

All metrics measured at runtime from real inference (no mocks, no hardcoded values).

## Engine: `standard-int8-onnx` — Xenova/bge-small-en-v1.5 (model_int8.onnx)

- embedding_dim: 384
- cold_start_ms: 634.8
- embed_ms_per_chunk: 7.543
- idle_rss_mb: 81.4
- peak_indexing_rss_mb: 86.1
- index_total_ms: 614.8
- hybrid_p50_ms: 0.749

| Retrieval | Recall@10 | nDCG@10 | MRR@10 |
|---|---|---|---|
| BM25-only | 0.8333 | 1.0000 | 1.0000 |
| Vector-only | 0.8333 | 1.0000 | 1.0000 |
| Hybrid RRF | 0.8333 | 1.0000 | 1.0000 |

Dedup: exact P=1.000 R=1.000, near P=1.000 R=0.000, cross P=0.000 R=0.000, hardlink_excluded=false

Clustering: NMI=0.960 ARI=0.932 outlier% before=0.0 after=0.0

## Engine: `lite-model2vec` — minishlab/potion-base-4M (model.safetensors)

- embedding_dim: 256
- cold_start_ms: 155.8
- embed_ms_per_chunk: 0.056
- idle_rss_mb: 62.7
- peak_indexing_rss_mb: 64.6
- index_total_ms: 123.2
- hybrid_p50_ms: 0.607

| Retrieval | Recall@10 | nDCG@10 | MRR@10 |
|---|---|---|---|
| BM25-only | 0.8333 | 1.0000 | 1.0000 |
| Vector-only | 0.8333 | 1.0000 | 1.0000 |
| Hybrid RRF | 0.8333 | 1.0000 | 1.0000 |

Dedup: exact P=1.000 R=1.000, near P=1.000 R=0.000, cross P=0.000 R=0.000, hardlink_excluded=false

Clustering: NMI=0.959 ARI=0.930 outlier% before=0.0 after=0.0

