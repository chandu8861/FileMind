# MASTER ENGINEERING SPECIFICATION: Build "FileMind" End-to-End (Production Release)

> **Usage Instructions for AI Coding Agent:** Read this entire specification before writing code. Execute strictly in the phased order defined in **Section 10**. Do not skip tests, do not leave placeholders or `todo!()` stubs, and do not advance to the next phase until the current phase compiles cleanly and passes all automated checks.

---
now I have uploaded to you all the reports regarding my ML project. I want you to go through all the reports, their pros and cons, and their profit and gain.  
  
Keep in mind one that's in product: it should be portable, easy to use, efficient, and lightweight. After all these things I need you to give me an end-to-end prompt for an AI agent to code the entire software end-to-end, with all proper documentation, testers, and everything. End-to-end it should build the entire prod product.
## 1. Role & Mission

You are a **Principal Systems Architect, Rust/Tauri Desktop Engineer, Applied ML Engineer, and QA Automation Lead**. Your mission is to design, implement, test, benchmark, document, and package **FileMind** — a production-grade, 100% offline, portable, lightweight, ML-powered desktop file manager for Windows, macOS, and Linux.

FileMind combines instant non-ML disk space analytics with local semantic search, automatic categorization, folder recommendations, 4-stage exact/near/semantic deduplication, extractive document summaries, and zero-data-loss transactional rollback.

---

## 2. Non-Negotiable Product Constraints & SLA Budgets

1. **Zero Python Runtime in Production Binary:**
   - The shipped desktop application MUST be pure **Rust + Tauri 2.x + TypeScript/React** with in-process **ONNX Runtime (`ort`)** and embedded **SQLite (`rusqlite` bundled + `FTS5` + `sqlite-vec`)**.
   - Do NOT require Python, Docker, Redis, Postgres, Elasticsearch, or external background servers for the product to run.
2. **True Portability (USB-Ready):**
   - When launched in Portable Mode (detected automatically by a `portable.flag` file beside the executable or via `--portable` CLI flag), all state MUST live in `./data/` alongside the binary (`./data/filemind.db`, `./data/models/`, `./data/config.toml`).
   - Store **volume-relative paths** alongside canonical paths so an indexed folder or external SSD/USB drive works cleanly across machines without re-indexing.
3. **Strict Lightweight Budgets:**
   - Binary + UI shell (excluding model weights): `$< 25\text{ MB}$`
   - Total portable bundle (including default INT8 ONNX model): `$< 100\text{ MB}$`
   - Idle RAM: `$< 60\text{ MB}$`
   - Active background ML indexing RSS ceiling: `$\le 500\text{ MB}$` (with graceful batch throttling and battery-power slowdown/pause)
   - Cold start to interactive UI: `$< 1.0\text{ s}$`
   - Hybrid search latency (p50 on 100K chunks): `$< 45\text{ ms}$`
4. **Air-Gapped Privacy by Default:**
   - Zero telemetry, zero analytics, and zero external network calls during indexing, search, deduplication, or organization.
   - Optional model downloads or local Ollama/`llama.cpp` abstractive summarization MUST be strictly opt-in and explicitly gated in Settings.
5. **Zero Data Loss Guarantee:**
   - Every physical file mutation (move, rename, delete, batch organize) MUST route through a transactional `ActionPlan` enforcing:
     - Mandatory **Dry-Run Diff Preview**
     - **OS Trash deletion** (`trash` crate) rather than hard deletion
     - **Symlink / reparse-point safety refusal**
     - **Hardlink inode safety check** during deduplication
     - **SQLite `action_log` one-click rollback**
6. **Zero Stubs or Placeholders:**
   - Every feature, UI screen, Tauri IPC command, ML pipeline, test suite, benchmark, script, and documentation file specified below MUST be completely implemented and verified. Never leave `todo!()`, `unimplemented!()`, or mock UI data in production code.

---

## 3. Repository Architecture (Monorepo)

Create and maintain the following clean workspace layout:

```text
filemind/
├── Cargo.toml                         # Rust workspace root
├── package.json                       # Frontend root (Vite + React + TS)
├── README.md                          # Quickstart, features, architecture, USB portable guide
├── CHANGELOG.md
├── LICENSE                            # Dual MIT / Apache-2.0
├── docs/
│   ├── ARCHITECTURE.md                # System diagrams, dataflow, schema, design trade-offs
│   ├── USER_GUIDE.md                  # End-user handbook (search, dedup, rollback, portable mode)
│   ├── API_IPC.md                     # All Tauri IPC commands, events & payload types
│   ├── SECURITY_PRIVACY.md            # Threat model, symlink/hardlink guards, offline guarantees
│   └── BENCHMARKS.md                  # Methodology & automated evaluation report guide
├── crates/
│   ├── filemind-core/                 # Domain models, config, portable path resolver, error types
│   ├── filemind-store/                # SQLite WAL + migrations + FTS5 + sqlite-vec + action_log
│   ├── filemind-scanner/              # Parallel disk scanner (ignore/rayon), storage tree, notify watcher
│   ├── filemind-extract/              # Pure-Rust extractors (PDF, DOCX, PPTX, XLSX, TXT/MD, tree-sitter AST, optional Tesseract CLI)
│   ├── filemind-ml/                   # ort ONNX INT8 embedder, chunker, RRF hybrid search, 4-stage dedup, PCA+HDBSCAN+c-TF-IDF clustering, 3-layer classifier, extractive summarizer, folder recommender
│   └── filemind-actions/              # Safe ActionPlan queue, Dry-Run diff engine, shortcut/link mode, OS trash, atomic rollback
├── src-tauri/                         # Tauri 2.x desktop shell, IPC handlers, background worker supervisor, tray/menus
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── src/
├── src/                               # React + TypeScript + Tailwind CSS frontend
│   ├── components/                    # Modular UI (Sidebar, FileTable, SearchBar, Treemap, DedupView, PreviewCard, Dropzone, DryRunModal, RollbackDrawer, SettingsModal)
│   ├── hooks/                         # Typed Tauri IPC hooks & event listeners
│   ├── stores/                        # Zustand state management
│   └── types/                         # TypeScript interfaces matching Rust serde DTOs
├── benchmarks/                        # Criterion microbenchmarks + synthetic corpus generator + evaluation runner (nDCG@10, Recall@10, P/R, NMI/ARI, RAM/latency)
├── tests/                             # End-to-end Rust integration tests & Playwright UI tests
├── scripts/                           # Default INT8 ONNX model fetcher (with SHA-256 verification) & portable bundle packager (.sh and .ps1)
└── .github/workflows/ci.yml           # Cross-platform CI (fmt, clippy, test, lint, portable builds for Win/Mac/Linux)
```

---

## 4. Verified Technology Stack

### Rust Backend (Edition 2021/2024, MSRV 1.90+)
- **Desktop Shell:** `tauri` (2.x), `tauri-plugin-dialog`, `tauri-plugin-shell`, `tauri-plugin-opener`
- **Storage:** `rusqlite` (`bundled` + `fts5` features), `sqlite-vec` (0.1.9+ statically linked/registered via `sqlite3_auto_extension`)
- **Parallelism & Async:** `tokio`, `rayon`, `crossbeam-channel`
- **Filesystem & Telemetry:** `ignore`, `notify`, `notify-debouncer-mini`, `blake3`, `trash`, `walkdir`, `sysinfo` (RAM, disk & battery telemetry)
- **Document Extraction:**
  - PDFs: `lopdf` + `pdf-extract` (resilient per-page fallback for corrupt/truncated PDFs)
  - Office Docs: `zip` + `quick-xml` (native `.docx`, `.pptx`, `.xlsx`, `.odt` parsing)
  - Source Code: `tree-sitter` + language grammars (Rust, Python, JS/TS, C/C++, Java) for AST-boundary chunking
  - Optional OCR: Bounded external `tesseract` CLI invocation gated behind an opt-in user setting
- **Edge ML & Numerics:** `ort` (2.0.x, CPU Execution Provider with INT8 SIMD), `tokenizers`, `ndarray`, `hdbscan`, `xxhash-rust` (fast SimHash/MinHash shingling)
- **Serialization & Observability:** `serde`, `serde_json`, `toml`, `thiserror`, `tracing`, `tracing-subscriber`, `uuid`, `chrono`

### Frontend
- `React` + `TypeScript` (strict mode) + `Vite` + `Tailwind CSS` + `lucide-react` + `zustand`
- `@tanstack/react-virtual` (virtualized file tables handling 100K+ rows smoothly)
- Custom interactive Canvas/SVG Squarified Treemap component for the Disk Space Analyzer
- `Vitest` + `@testing-library/react` + `Playwright` for UI and E2E testing

---

## 5. Unified SQLite Database Schema (`filemind-store`)

Configure SQLite immediately on connection open:

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA temp_store = MEMORY;
PRAGMA mmap_size = 268435456;
```

Serialize all database writes through a dedicated single-writer queue/channel while allowing concurrent read connections.

Implement versioned SQL migrations creating these tables:

1. `meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)`
   - MUST persist `schema_version`, `active_model_id`, `embedding_dim`, `supports_mrl`, `query_prefix`, `doc_prefix`, and `volume_root_id`.
   - **Startup Guard:** On boot, verify `active_model_id` and `embedding_dim` against the loaded ONNX model. If mismatched, enter a safe re-index prompt state rather than crashing or silently corrupting vector dimensions.
2. `roots (id INTEGER PRIMARY KEY, abs_path TEXT UNIQUE NOT NULL, label TEXT, volume_id TEXT, enabled INTEGER DEFAULT 1, last_scan_at INTEGER)`
3. `files (id INTEGER PRIMARY KEY, root_id INTEGER REFERENCES roots(id), rel_path TEXT NOT NULL, abs_path TEXT UNIQUE NOT NULL, parent_rel_path TEXT NOT NULL, filename TEXT NOT NULL, extension TEXT, size_bytes INTEGER NOT NULL, mtime_ns INTEGER NOT NULL, ctime_ns INTEGER, inode_id TEXT, device_id TEXT, blake3_hash TEXT, simhash64 INTEGER, minhash_sig BLOB, text_preview TEXT, extractive_summary TEXT, keywords_json TEXT, doc_vector BLOB, cluster_id INTEGER, primary_category TEXT, category_confidence REAL, status TEXT NOT NULL DEFAULT 'discovered', indexed_model TEXT, last_indexed_at INTEGER, error_msg TEXT)`
   - Create indexes on `(size_bytes)`, `(blake3_hash)`, `(simhash64)`, `(parent_rel_path)`, `(extension)`, and `(cluster_id)`.
4. `chunks (id INTEGER PRIMARY KEY, file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE, chunk_index INTEGER NOT NULL, start_offset INTEGER, end_offset INTEGER, section_label TEXT, content TEXT NOT NULL, vector_f32 BLOB)`
5. `chunks_fts`
   - `CREATE VIRTUAL TABLE chunks_fts USING fts5(content, filename, keywords, content='chunks', content_rowid='id', tokenize='porter unicode61');` kept transactionally synced with `chunks`.
6. `chunks_vec`
   - `sqlite-vec` `vec0` virtual table storing quantized `bit[D]` (or `int8[D]`) vectors for rapid candidate retrieval, paired with `chunks.vector_f32` for exact cosine reranking of top candidates.
7. `clusters (id INTEGER PRIMARY KEY, label TEXT NOT NULL, top_keywords_json TEXT, centroid_vec BLOB, file_count INTEGER, is_user_renamed INTEGER DEFAULT 0, updated_at INTEGER)`
8. `tags (id INTEGER PRIMARY KEY, name TEXT UNIQUE NOT NULL, description_keywords TEXT, prototype_vec BLOB, is_system INTEGER DEFAULT 0)` and `file_tags (file_id INTEGER REFERENCES files(id) ON DELETE CASCADE, tag_id INTEGER REFERENCES tags(id) ON DELETE CASCADE, confidence REAL, source TEXT, PRIMARY KEY (file_id, tag_id))`
9. `user_feedback (id INTEGER PRIMARY KEY, file_id INTEGER REFERENCES files(id) ON DELETE CASCADE, action_type TEXT, predicted_target TEXT, chosen_target TEXT, created_at INTEGER)`
10. `semantic_links (src_file_id INTEGER, dst_file_id INTEGER, similarity REAL, link_type TEXT, PRIMARY KEY (src_file_id, dst_file_id))` — A-MEM style top-$k$ kNN semantic edges.
11. `co_access_edges (file_a INTEGER, file_b INTEGER, weight REAL, last_updated INTEGER, PRIMARY KEY (file_a, file_b))` — Connections-style temporal co-access/co-modification boost edges.
12. `virtual_folders (id INTEGER PRIMARY KEY, name TEXT NOT NULL, query_spec_json TEXT NOT NULL, created_at INTEGER)` — SFS-style non-destructive Smart Folders.
13. `action_log (tx_id TEXT NOT NULL, step_idx INTEGER NOT NULL, op_type TEXT NOT NULL, old_path TEXT, new_path TEXT, blake3_hash TEXT, status TEXT NOT NULL, executed_at INTEGER NOT NULL, rolled_back_at INTEGER, PRIMARY KEY (tx_id, step_idx))` — Transactional undo/rollback journal.

---

## 6. Core Subsystem Specifications

### 6.1 Decoupled Parallel Scanner & Non-ML Disk Space Manager (`filemind-scanner`)
- **Instant Disk Analytics:** On adding any folder or drive, immediately run a multi-threaded walk (`ignore::WalkBuilder` with thread-local accumulators to prevent lock contention). Populate `files` metadata (`size_bytes`, `mtime_ns`, `extension`, `inode_id`, `device_id`) and compute exact recursive folder totals so the **Storage Treemap**, **Largest Files**, **Largest Folders**, **Extension Breakdown**, and **Stale/Oldest Files** views render within seconds—completely independent of ML indexing.
- **Smart Default Exclusions:** Automatically skip `.git`, `node_modules`, `target`, `__pycache__`, `.venv`, `$RECYCLE.BIN`, `System Volume Information`, and OS binary/cache directories (user-configurable).
- **Live Supervisor Watcher:** Use `notify-debouncer-mini` with a 500 ms write-behind coalescing window for creates, modifications, renames, and deletes. Only re-extract and re-embed when `mtime_ns`/`size_bytes` AND `blake3_hash` have actually changed.
- **Resource Governor:** Poll `sysinfo` every 5 seconds. Automatically throttle background worker concurrency on battery power or when RSS approaches 450 MB; flush temporary buffers cleanly.

### 6.2 Pure-Rust Document Extractors & Structure-Aware Chunking (`filemind-extract`)
- **Format Handlers:**
  - Plain text / markup / structured text (`.txt`, `.md`, `.csv`, `.json`, `.yaml`, `.toml`, `.log`): UTF-8 streaming read (capped at 2 MB raw text per file to avoid OOM on massive log files).
  - PDF (`.pdf`): Pure-Rust extraction via `lopdf`/`pdf-extract` with page-level error recovery so one malformed page never aborts the file. Flag files with `$< 20$` extracted chars/page as `needs_ocr = true`.
  - Office formats (`.docx`, `.pptx`, `.xlsx`, `.odt`): Pure-Rust `zip` + `quick-xml` parser extracting paragraphs, slides, and cells without external runtimes.
  - Source code (`.rs`, `.py`, `.ts`, `.tsx`, `.js`, `.c`, `.cpp`, `.java`, `.go`): `tree-sitter` AST chunker splitting along clean function, struct, class, and impl boundaries (with line-window fallback for unsupported languages).
  - Optional OCR: Disabled by default. When enabled in Settings and `tesseract` is detected on `PATH`, run bounded subprocess OCR only on flagged scanned PDFs or images.
- **Chunking & Document Centroid:**
  - Prose sliding window: target 320 tokens with 48-token overlap respecting sentence/paragraph boundaries.
  - Very long documents (`$> 40$` chunks): embed opening chunks plus evenly stratified middle/ending chunks to keep indexing fast and bounded.
  - Compute the L2-normalized **document centroid vector** as the unit-normalized mean of all chunk embeddings.

### 6.3 Selectable Edge ML Embedding Engine (`filemind-ml`)
Support **3 user-selectable offline profiles** (verified by SHA-256 on load):
1. **Standard (Default):** `BAAI/bge-small-en-v1.5` (INT8 ONNX, ~33.6 MB, 384-d, non-MRL) or `all-MiniLM-L6-v2` (INT8 ONNX, ~23 MB, 384-d, non-MRL).
2. **Lite (Ultra-Fast / Low-RAM):** Static distilled embedding lookup table (Model2Vec/word-piece quantized table, ~8–25 MB, sub-millisecond per doc, zero transformer compute).
3. **Pro (Multilingual / Long-Context — Optional Download):** `EmbeddingGemma` or `nomic-embed-text-v1.5` ONNX INT8 (768-d with Matryoshka MRL truncation to 256-d or 512-d).

**Strict Mathematical Guards:**
- NEVER truncate dimensions on non-MRL models (`bge-small-en-v1.5`, `all-MiniLM-L6-v2`).
- Always prepend model-required task prefixes (e.g., `search_query: ` / `search_document: ` for Nomic) and re-apply L2 normalization after any MRL truncation.
- Provide a feature-flagged **Deterministic Hash Embedder** exclusively for offline CI unit tests where ONNX weights are absent, while keeping real ONNX integration tests runnable via `scripts/fetch_default_model.sh`.

### 6.4 Hybrid Retrieval Engine (`filemind-ml` + `filemind-store`)
- **FTS5 Query Sanitizer:** Escape and sanitize all FTS5 syntax characters (`"`, `*`, `^`, `-`, `+`, `AND`, `OR`, `NOT`, `NEAR`, punctuation such as `C++` or `foo.bar`) prior to `MATCH` execution so arbitrary user input NEVER causes SQL syntax errors.
- **Two-Stage Vector Search:** Retrieve top-150 candidates via quantized `bit[D]` Hamming distance (or `int8` dot product) in `sqlite-vec`, then rerank those 150 candidates using exact `float32` cosine similarity.
- **Reciprocal Rank Fusion (RRF):**

$$\text{RRF}(d) = \frac{w_{\text{bm25}}}{60 + \text{rank}_{\text{bm25}}(d)} + \frac{w_{\text{vec}}}{60 + \text{rank}_{\text{vec}}(d)} + w_{\text{co}} \cdot \text{co\_access\_boost}(d)$$

- Default weights: `$w_{\text{bm25}} = 1.0$`, `$w_{\text{vec}} = 1.0$` (automatically boost `$w_{\text{bm25}} = 1.4$` when the query resembles a filename, code symbol, or identifier).
- Return the **best matching chunk snippet** with highlighted matches alongside metadata filters (extension, size range, date range, folder, tag).

### 6.5 Four-Stage Deduplication Funnel (`filemind-ml`)
Execute strictly from fastest to slowest stage:
1. **Stage 1 — Exact Size Pre-Filter:** Group in SQLite by `size_bytes > 0 HAVING COUNT(*) > 1`.
2. **Stage 2 — Cryptographic Exact Hash (`BLAKE3`) + Hardlink Safety:** Stream-hash only size-collision candidates. Before grouping two paths as deletable exact duplicates, compare `(device_id, inode_id)` — **refuse to mark OS hardlinks referencing the same physical inode as duplicate space.**
3. **Stage 3 — Lexical Near-Duplicate (`SimHash` + `MinHash`):** Compute a 64-bit SimHash over weighted 3-gram word shingles; find pairs within Hamming distance `$\le 3$` using 4-band 16-bit pigeonhole bucketing (`$O(N)$` lookup, NOT `$O(N^2)$` pairwise loops); confirm candidates with 64-permutation MinHash Jaccard similarity `$\ge 0.75$`.
4. **Stage 4 — Cross-Format Semantic Near-Duplicate:** Query `doc_vector` for pairs with cosine similarity `$\ge 0.94$` across *different file extensions* (e.g., `Contract.docx` vs `Contract_Signed.pdf`) verified by keyword Jaccard overlap `$\ge 0.35$` to suppress false positives on merely topically related files.
- **Suggested Keeper & Reclaimable Space:** Highlight a recommended "Keeper" (organized folder depth, newest `mtime`, non-Downloads preference) and report exact reclaimable bytes to the Storage Dashboard. Never auto-delete.

### 6.6 Clustering, 3-Layer Classification, Folder Recommendation & Smart Links (`filemind-ml`)
- **Unsupervised Clustering (Pure-Rust BERTopic Equivalent):**
  - Run randomized PCA (power-iteration SVD in `ndarray`, reducing 384-d `$\to$` 15-d) on document centroids, followed by `hdbscan` (adaptive `min_cluster_size`, EOM cluster selection).
  - Generate human-readable cluster labels via **c-TF-IDF** refined by **KeyBERT-style cosine similarity** between candidate n-gram embeddings and the cluster centroid.
  - **Outlier Reassignment:** Reassign HDBSCAN `-1` noise items to the nearest cluster centroid if cosine similarity `$\ge 0.62$`; place genuinely ambiguous items into an explicit **"Unsorted"** bucket.
- **3-Layer Multi-Label Classification:**
  1. *Zero-Shot Keyword Prototypes:* Embed concise keyword lists per tag/category (e.g., `"Finance & Tax": "invoice receipt tax gst salary bank statement"`) and score via cosine similarity.
  2. *Adaptive User-Feedback Classifier:* Incorporate accepted/corrected labels from `user_feedback` via updated class prototypes + weighted kNN (`$k = 5$`) over user-verified examples.
  3. *Confidence Abstention:* If top confidence `$< 0.42$` (configurable), abstain and assign `"Unsorted"`.
- **Explainable Folder Recommendation (Dropbox Smart-Move Style):**
  - Score candidate existing folders using:

$$\text{Score}(f, D) = 0.55 \cdot \cos(v_f, c_D) + 0.25 \cdot \text{knn\_vote}(f, D) + 0.15 \cdot \text{ext\_affinity}(f, D) + 0.05 \cdot \text{name\_overlap}(f, D)$$

  - Return **Top 3 candidate folders** with confidence percentages and plain-English explanations (e.g., *"Similar to 4 PDFs in `/Projects/Tax_2026` (89%)"*).
- **A-MEM Semantic Links:** Persist top-5 nearest document neighbors (cosine `$\ge 0.72$`) in `semantic_links` so every File Inspector Card displays "Related Files".

### 6.7 Two-Tier Extractive-First Summarizer (`filemind-ml`)
- **Tier 1 (Always-On, Zero-LLM):** Split text into sentences, embed sentences (or TF-IDF sentence vectors in Lite mode), and select the top 3–4 non-redundant sentences via **Maximal Marginal Relevance (MMR, `$\lambda = 0.7$`)** relative to the document centroid, plus top 5 keywords. Store immediately as the **File Summary Card**.
- **Tier 2 (Opt-In On-Demand Abstractive):** Only when enabled by the user in Settings and triggered via *"Deep Summarize"*, send ONLY the Tier-1 extracted salient passages (never raw multi-hundred-page dumps) to a user-configured local OpenAI-compatible/Ollama endpoint (`http://127.0.0.1:11434`).

### 6.8 Safe Action Engine, Shortcut Mode & Transactional Rollback (`filemind-actions`)
- Every move, rename, organize plan, or delete builds an immutable `ActionPlan` listing `(old_path, new_path, op_type, size_bytes, reason)`.
- **Mandatory Dry-Run Preview:** Display an interactive before/after tree diff and disk-space summary before executing any physical change.
- **Non-Destructive Mode (CFCOS-Inspired):** Provide a mode toggle on organization plans: **"Create Virtual Smart Folder / Shortcuts"** (zero physical moves) vs **"Move Files on Disk"**.
- **Execution Safety Guards:**
  - Refuse symlinks/reparse points and paths outside registered roots.
  - Detect filename collisions and auto-disambiguate (`report (1).pdf`).
  - Route deletions exclusively through OS Trash (`trash::delete`).
  - Commit each step atomically into `action_log` with `blake3_hash`.
- **One-Click Rollback:** Replay any `tx_id` in descending `step_idx` order, verifying destination hash integrity before restoring original paths.

---

## 7. Desktop UX & UI Specification (`src/`)

Build a clean, responsive desktop interface supporting Light & Dark themes and global keyboard shortcuts (`Ctrl+K` / `Cmd+K` search, `Esc` dismiss modals):

1. **Top Command & Search Bar:** Instant hybrid search with mode pills (`Hybrid`, `Semantic`, `Exact Keyword`), facet filter chips (type, size, date, tag), and live indexing status bar (progress, Pause/Resume toggle, battery-throttle indicator).
2. **Left Navigation Rail:**
   - **Watched Folders:** Hierarchical tree showing inline calculated folder sizes.
   - **Virtual Smart Folders:** Saved semantic queries and auto-discovered topic clusters.
   - **Storage Analyzer:** Interactive Squarified Treemap + Largest Files + Extension Breakdown + Reclaimable Space banner linked directly to Duplicates.
   - **Duplicate Center:** Tabbed views (`Exact`, `Near-Duplicate`, `Cross-Format Semantic`) with side-by-side preview, *Suggested Keeper* badge, and safe *Move to Trash* flow.
   - **Smart Import Dropzone:** Drag-and-drop messy files `$\to$` instant duplicate check + Top-3 recommended destination folders + 1-click Dry-Run move.
   - **Action History & Rollback:** Chronological audit log of all batch transactions with 1-click *Undo / Rollback*.
   - **Settings & Model Manager:** Portable Mode badge, Lite/Standard/Pro model switcher, OCR toggle, Optional Local LLM endpoint settings, and folder exclusion rules.
3. **Center File Workspace:** Virtualized high-speed table (`@tanstack/react-virtual`) displaying Name, Size, Type, AI Tags, Primary Category, Modified, and Duplicate Badge.
4. **Right Inspector / File Card:** Extractive Summary Card, Keywords, Top-3 Suggested Folders (with Accept/Dismiss feedback buttons), Related Files (A-MEM links), and Hash/Metadata panel.
5. **Dry-Run Diff Modal:** Interactive before/after tree with per-item checkboxes, Virtual/Shortcut vs Physical Move toggle, reclaimed space calculation, and explicit Confirm action.

---

## 8. Testing, Benchmarking & Quality Gates

Implement full automated verification across all 4 layers:

1. **Rust Unit Tests (`cargo test --workspace`):**
   - `filemind-store`: WAL concurrent read/write stability, migration idempotency, startup model-dimension mismatch guard, FTS5 query sanitizer edge cases (`C++`, `"unclosed`, `a*b`, `NOT OR`), `sqlite-vec` two-stage retrieval correctness.
   - `filemind-scanner`: parallel recursive size aggregation accuracy, exclusion rules, notify debouncer coalescing.
   - `filemind-extract`: fixture tests for PDF, DOCX, PPTX, XLSX, Markdown, Python/Rust AST chunking, and malformed PDF recovery.
   - `filemind-ml`: RRF ranking invariants, L2 normalization, non-MRL truncation refusal, 4-stage dedup (including **hardlink exclusion test**, SimHash Hamming `$\le 3$` 4-band bucketing, MinHash Jaccard, cross-format semantic dedup), PCA+HDBSCAN+c-TF-IDF clustering & outlier reassignment, 3-layer classifier abstention, and MMR extractive summarization.
   - `filemind-actions`: Dry-Run diff generation, symlink refusal, collision renaming, OS Trash execution, and multi-step move + **one-click rollback integrity verification**.
2. **End-to-End Integration & Portability Tests (`tests/integration/`):**
   - Generate a synthetic 500-file multi-format workspace containing exact duplicates, OS hardlinks, edited near-duplicates, cross-format duplicates, source code files, and a messy `Downloads/` directory. Execute the complete lifecycle: scan `$\to$` extract `$\to$` embed `$\to$` hybrid search `$\to$` dedup `$\to$` cluster `$\to$` recommend `$\to$` organize `$\to$` rollback, asserting byte-for-byte filesystem restoration.
   - **Portable USB Relocation Test:** Move the temp root and `./data/filemind.db` to a brand-new path and verify volume-relative path resolution works seamlessly with zero re-indexing.
3. **Frontend & E2E Tests (`npm run test` + Playwright):**
   - Vitest component tests covering `SearchBar`, `Treemap`, `DryRunModal`, `DedupView`, and `RollbackDrawer`.
   - Playwright E2E tests covering core user flows against Tauri IPC mocks/runtime.
4. **Quantitative Benchmark Suite (`benchmarks/`):**
   - Automated evaluation harness emitting `benchmarks/report.json` and formatted Markdown tables measuring:
     - **Retrieval:** Recall@10, nDCG@10, MRR@10 comparing BM25-only vs Vector-only vs Hybrid RRF.
     - **Deduplication:** Precision & Recall across exact, edited, and paraphrased synthetic pairs.
     - **Clustering & Classification:** Purity, NMI, ARI, Outlier `%` before/after reassignment, and Abstention precision.
     - **System SLA:** Cold start ms, indexing throughput (files/sec), p50/p95 hybrid search latency, peak worker RSS MB, and final portable bundle size MB.

---

## 9. Documentation, Scripts & CI/CD Deliverables

1. Author complete, accurate documentation in `README.md` and `docs/`:
   - `docs/ARCHITECTURE.md` (with Mermaid diagrams)
   - `docs/USER_GUIDE.md`
   - `docs/API_IPC.md`
   - `docs/SECURITY_PRIVACY.md`
   - `docs/BENCHMARKS.md`
2. Implement `scripts/fetch_default_model.sh` and `scripts/fetch_default_model.ps1` to download and SHA-256 verify the default INT8 ONNX model and `tokenizer.json` into `./data/models/`.
3. Implement `scripts/package_portable.sh` and `scripts/package_portable.ps1` to assemble a self-contained, ready-to-zip portable directory containing the compiled binary, `portable.flag`, and `./data/models/`.
4. Implement `.github/workflows/ci.yml` executing `cargo fmt --check`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`, `npm run lint`, `npm run test`, and cross-platform Tauri release builds (Ubuntu, Windows, macOS).

---

## 10. Strict 7-Phase Execution Protocol

Follow these phases strictly in order. **Do NOT move to the next phase until the current phase compiles with zero warnings and passes all tests:**

- [ ] **Phase 1 — Workspace, Core & Unified SQLite Store:** Scaffold the monorepo, `filemind-core`, and `filemind-store` (migrations, WAL writer queue, FTS5 sanitizer, `sqlite-vec` integration, `action_log`). Pass `cargo test -p filemind-core -p filemind-store`.
- [ ] **Phase 2 — Scanner, Extractors & Disk Analytics:** Implement `filemind-scanner` and `filemind-extract` with real multi-format test fixtures. Pass all scanner and extractor unit tests.
- [ ] **Phase 3 — Edge ML Engine:** Implement `filemind-ml` (`ort` INT8 inference + Lite static mode + chunker + hybrid RRF search + 4-stage dedup + PCA/HDBSCAN/c-TF-IDF clustering + 3-layer classifier + folder recommender + MMR summarizer). Pass all ML unit tests.
- [ ] **Phase 4 — Safe Action Engine & Rollback:** Implement `filemind-actions` (Dry-Run diff, shortcut mode, hardlink/symlink guards, OS Trash, atomic rollback). Pass all safety and rollback tests.
- [ ] **Phase 5 — Tauri 2.x Backend & React Frontend:** Wire all IPC commands, background supervisor worker with battery/RSS governor, and complete every UI view in Section 7. Verify `cargo check --workspace` and `npm run build` succeed cleanly.
- [ ] **Phase 6 — End-to-End Integration, Benchmarks & Verification:** Implement and run `tests/integration/` (including the portable USB relocation test), Vitest/Playwright suites, and the `benchmarks/` harness. Resolve every failure or `clippy` warning.
- [ ] **Phase 7 — Documentation, Scripts & CI/CD Packaging:** Finalize all `docs/`, model fetch scripts, portable packager scripts, and `.github/workflows/ci.yml`. Output a final verification summary reporting exact test counts, `clippy` status, measured bundle size, benchmark highlights, and launch instructions for both dev and portable USB modes.
