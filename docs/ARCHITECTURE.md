# FileMind Architecture

> System diagrams, dataflow, schema, and design trade-offs.

---

## 🏛️ High-Level Architecture

```mermaid
graph TB
    subgraph "Tauri 2.x Desktop Shell"
        UI[React + TypeScript UI]
        IPC[IPC Command Router]
        Worker[Background ML Worker]
        Tray[System Tray / Menus]
    end

    subgraph "Rust Crates (Workspace)"
        Core[filemind-core]
        Store[filemind-store]
        Scanner[filemind-scanner]
        Extract[filemind-extract]
        ML[filemind-ml]
        Actions[filemind-actions]
    end

    subgraph "Storage Layer"
        SQLite[(SQLite WAL + FTS5 + sqlite-vec)]
        Models[Embedded ONNX Models]
        Config[config.toml]
    end

    UI --> IPC
    IPC --> Core
    IPC --> Store
    IPC --> Scanner
    IPC --> Extract
    IPC --> ML
    IPC --> Actions
    Worker --> ML
    Worker --> Store
    Worker --> Extract
    Worker --> Scanner
    Core --> Config
    Store --> SQLite
    ML --> Models
    ML --> Store
    Extract --> Store
    Scanner --> Store
    Actions --> Store
```

---

## 📦 Crate Responsibilities

| Crate | Responsibility | Key Types |
|-------|---------------|-----------|
| **filemind-core** | Domain models, config, portable path resolver, error types | `FileEntry`, `Config`, `PortablePathResolver`, `FileMindError` |
| **filemind-store** | SQLite WAL, migrations, FTS5, sqlite-vec, writer queue, repos | `Store`, `FilesRepo`, `ChunksRepo`, `ActionLogRepo` |
| **filemind-scanner** | Parallel walk, notify watcher, disk analytics | `Scanner`, `DiskAnalytics`, `Watcher` |
| **filemind-extract** | PDF, Office, Code (tree-sitter), chunking | `ExtractorRegistry`, `ExtractedContent`, `DocumentChunk` |
| **filemind-ml** | ONNX embeddings, RRF search, dedup, clustering, classify, summarize | `MlPipeline`, `Embedder`, `Deduplicator`, `Clusterer` |
| **filemind-actions** | ActionPlan, Dry-Run, rollback, trash, shortcuts | `ActionExecutor`, `ActionPlan`, `DiffEngine` |

---

## 🗄️ Database Schema (13 Tables)

```mermaid
erDiagram
    META ||--o{ ROOTS : "schema_version"
    ROOTS ||--o{ FILES : "root_id"
    FILES ||--o{ CHUNKS : "file_id"
    CHUNKS ||--o{ CHUNKS_FTS : "content_rowid"
    CHUNKS ||--o{ CHUNKS_VEC : "vec_id"
    FILES }|--o{ TAGS : "file_tags"
    FILES }|--o{ CLUSTERS : "cluster_id"
    FILES }|--o{ USER_FEEDBACK : "file_id"
    FILES }|--o{ SEMANTIC_LINKS : "src_file_id"
    FILES }|--o{ CO_ACCESS_EDGES : "file_a"
    FILES }|--o{ ACTION_LOG : "tx_id"
    VIRTUAL_FOLDERS }|--o{ FILES : "query_spec"
```

### Key Tables

| Table | Purpose | Key Indexes |
|-------|---------|-------------|
| `meta` | Schema version, active model ID, embedding dim | PK: `key` |
| `roots` | Watched folder roots with optional labels & volume IDs | UQ: `abs_path`, IX: `enabled` |
| `files` | File metadata, hashes, indexing tier, vectors, categories | IX: `size_bytes`, `blake3_hash`, `simhash64`, `parent_rel_path`, `extension`, `cluster_id` |
| `files_fts` | File-level FTS5 full-text search (filename, rel_path, preview, keywords) | Virtual table, triggers on `files` |
| `chunks` | Document chunks with float32 vectors | FK: `file_id` CASCADE |
| `chunks_fts` | Chunk-level FTS5 full-text search (porter + unicode61) | Virtual table, content=`chunks` |
| `chunks_vec` | sqlite-vec quantized vectors (bit[D]/int8[D]) | Virtual table `vec0` |
| `clusters` | Hierarchical Smart Folder clusters (`parent_cluster_id`, `depth`, `virtual_folder_id`) | IX: `file_count`, `parent_cluster_id` |
| `tags` + `file_tags` | System + user tags with confidence | PK: `(file_id, tag_id)` |
| `user_feedback` | Accepted/corrected labels for adaptive classifier | FK: `file_id` |
| `semantic_links` | A-MEM top-k kNN edges (cosine ≥ 0.72) | PK: `(src_file_id, dst_file_id)` |
| `co_access_edges` | Temporal co-access/co-modification boost | PK: `(file_a, file_b)` |
| `virtual_folders` | SFS-style non-destructive smart folders & Smart Folder containers | PK: `id` |
| `file_index_state` | Checkpointed per-file scan/ML resume state | PK: `file_id` |
| `action_log` | Transactional undo/rollback journal | PK: `(tx_id, step_idx)` |
| `meta` | Schema version (`SCHEMA_VERSION = 7`) and DB metadata | PK: `key` |

### SQLite Pragmas (on connect)
```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA temp_store = MEMORY;
PRAGMA mmap_size = 268435456;
```

---

## 🔄 Dataflow Pipelines

### 1. Scan → Extract → Embed → Index

```mermaid
sequenceDiagram
    participant User
    participant IPC
    participant Scanner
    participant Store
    participant Extractor
    participant ML
    User->>IPC: add_watched_folder(path, label?)
    IPC->>Scanner: scan_root(path) (tiered: FullContent / ApplicationMetadata / LargeOrModelBinary)
    Scanner->>Store: upsert FileEntry[] + files_fts
    IPC->>Worker: start_background_indexing()
    Worker->>Store: get_all_files()
    Worker->>Extractor: extract(file_path, content)
    Extractor-->>Worker: ExtractedContent + chunks
    Worker->>ML: embed_chunk(chunk)
    ML-->>Worker: float32 embedding
    Worker->>Store: insert chunk + vector
    Worker->>Store: update file.doc_vector (centroid)
```

### 2. Hybrid Search (RRF)

Vector retrieval is a **two-stage quantized SIMD scan + exact float32 rerank**
(not HNSW): stage 1 runs a fast coarse scan over binary-quantized vectors in the
`chunks_vec` (`vec0`) table using Hamming distance; stage 2 reranks the candidate
set with exact float32 cosine similarity over `chunks.vector_f32`. When the
`vec0` extension is unavailable the coarse stage is skipped and stage 2 performs
an exact float32 scan over `chunks` (graceful degradation, same results).

```mermaid
flowchart TD
    Query[User Query] --> Sanitize[FTS5 Sanitizer]
    Sanitize --> BM25[BM25 Rank via chunks_fts]
    Sanitize --> Coarse[Stage 1: Quantized SIMD Hamming scan over chunks_vec]
    Coarse --> RerankVec[Stage 2: Exact float32 cosine rerank over chunks]
    BM25 --> RRF[Reciprocal Rank Fusion]
    RerankVec --> RRF
    CoAccess[Co-Access Boost] --> RRF
    RRF --> Results[Top-K Results + Exact Chunk Snippets]
```

### 3. 4-Stage Deduplication Funnel

```mermaid
flowchart TD
    Files[All Files] --> Stage1[Stage 1: Size Grouping]
    Stage1 --> Stage2[Stage 2: BLAKE3 Hash]
    Stage2 --> Hardlink{Hardlink Check\n(device_id, inode_id)}
    Hardlink -->|Same inode| Skip[Skip - not duplicate]
    Hardlink -->|Different| Stage3[Stage 3: SimHash + MinHash]
    Stage3 --> Stage4[Stage 4: Cross-Format Semantic]
    Stage4 --> Groups[Duplicate Groups + Keeper]
```

### 4. Clustering Pipeline

```mermaid
flowchart TD
    Centroids[Document Centroids] --> PCA[Randomized PCA\n384-d → 15-d]
    PCA --> HDBSCAN[HDBSCAN\nadaptive min_cluster_size]
    HDBSCAN --> CTFIDF[c-TF-IDF + KeyBERT\nSemantic Labels]
    CTFIDF --> Container[Per-Root Smart Folder\nVirtual Container]
    Container --> Outliers{Outlier\ncosine ≥ 0.62?}
    Outliers -->|Yes| Reassign[Reassign to Nearest]
    Outliers -->|No| Unsorted[Unsorted Bucket]
```

---

## ⚖️ Design Trade-offs

| Decision | Rationale | Alternative Considered |
|----------|-----------|------------------------|
| **SQLite + sqlite-vec** vs PostgreSQL + pgvector | Zero external deps, portable, WAL concurrency sufficient | PostgreSQL for scale > 1M files |
| **ONNX Runtime (ort)** vs Python + transformers | Zero Python runtime, in-process, INT8 SIMD | Python for model flexibility |
| **RRF** vs Learned Ranker | No training data needed, interpretable, fast | Learned ranker for higher nDCG |
| **HDBSCAN** vs K-Means | No k needed, handles noise, variable density | K-Means for speed on > 100K docs |
| **SimHash 4-band** vs LSH Forest | O(N) lookup, proven at scale | LSH Forest for higher recall |
| **tree-sitter** vs Regex chunking | AST boundaries = semantic chunks | Regex for unsupported languages |
| **OS Trash** vs Hard Delete | User safety, recoverable | Hard delete for space |
| **Volume-relative paths** vs Absolute only | Portable USB relocation | Absolute for simplicity |

---

## 🔒 Security Boundaries

```
┌─────────────────────────────────────────────────────────────┐
│                    TAURI SANDBOX                            │
│  ┌─────────────────────────────────────────────────────┐   │
│  │  Rust Backend (Full FS Access via allowlist)        │   │
│  │  - Registered roots & live PC filesystem search     │   │
│  │  - Symlink/reparse-point & cloud placeholder skip   │   │
│  │  - Hardlink inode check                             │   │
│  │  - OS Trash for deletions                           │   │
│  │  - HKCU-only Windows Explorer integration           │   │
│  └─────────────────────────────────────────────────────┘   │
│                              │                              │
│  ┌─────────────────────────────────────────────────────┐   │
│  │  Frontend (WebView) - No Node.js, No FS Access      │   │
│  │  - IPC only via @tauri-apps/api                     │   │
│  │  - CSP: default-src 'self'; script-src 'self'       │   │
│  └─────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────┘
```

---

## 📈 Scalability Targets

| Scale | Files | Chunks | Vector Dim | Search p50 | RAM |
|-------|-------|--------|------------|------------|-----|
| **Small** | 10K | 50K | 384 | < 20 ms | < 100 MB |
| **Medium** | 100K | 500K | 384 | < 45 ms | < 300 MB |
| **Large** | 500K | 2.5M | 384 | < 80 ms | < 500 MB |

*Beyond 500K files: consider sharding roots across multiple DBs or migrating to PostgreSQL.*