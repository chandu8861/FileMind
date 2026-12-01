# Changelog

All notable changes to FileMind will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [0.1.0] - 2026-11-29

### Added
- **Phase 1: Core & SQLite Store**
  - Monorepo workspace with 6 Rust crates + Tauri 2.x + React/TypeScript frontend
  - `filemind-core`: Domain models, TOML config, portable path resolver, error types
  - `filemind-store`: SQLite WAL + migrations v1 (13 tables + FTS5 + sqlite-vec), writer queue + read pool, repositories
  - Hybrid RRF search (BM25 + Vector + Co-access boost)

- **Phase 2: Scanner, Extractors & Disk Analytics**
  - `filemind-scanner`: Parallel walker (ignore + rayon), notify-debouncer-mini watcher (500ms), disk analytics
  - `filemind-extract`: 11/11 tests passing
    - TextExtractor (txt, md, csv, json, yaml, toml, log)
    - PdfExtractor (lopdf + pdf-extract, page-level error recovery)
    - OfficeExtractor (docx, pptx, xlsx, odt via zip + quick-xml)
    - CodeExtractor (tree-sitter for 20+ languages, AST-boundary chunking)
    - Structure-aware chunking (320 tokens, 48 overlap, sentence/paragraph boundaries)

- **Phase 3: ML Pipeline**
  - `filemind-ml`: ONNX Runtime (ort 2.0) with INT8 embeddings
    - Workstream A: Test infrastructure (MockEmbedder, EmbeddingModel trait, generic MlPipeline)
    - Workstream B: Integration test isolation (separate crate, no MSVC CRT conflicts)
    - Workstream C: Model distribution (embedded models, SHA-256, HF download script, CPU/DirectML/CUDA EP fallback, criterion benchmarks, insta snapshots)
    - Workstream D: Tauri integration (ML commands, hybrid search, background worker, full React UI)
  - Hybrid RRF search with mode pills (Hybrid/Semantic/Keyword)
  - 4-stage deduplication (Exact→BLAKE3→SimHash/MinHash→Cross-format Semantic)
  - Clustering (PCA → HDBSCAN → c-TF-IDF labels, outlier reassignment)
  - 3-layer classification (Zero-shot + User feedback + Abstention)
  - Extractive summarization (MMR, λ=0.7) + keywords

- **Phase 4: Action Engine & Rollback**
  - `filemind-actions`: ActionPlan, Dry-Run diff, OS Trash, atomic rollback
  - Shortcut mode (symlinks) vs Physical move
  - Hardlink/symlink safety guards
  - Action history with one-click rollback

- **Phase 5: Tauri Backend & React Frontend**
  - All IPC commands implemented
  - Background ML worker with battery/RSS governor
  - React UI with Zustand stores (7 stores)
  - Views: Watched Folders, Smart Folders, Storage Analyzer, Duplicate Center, Smart Import, Action History, Settings
  - Search bar with mode selector, facet filters

- **Phase 6: Integration Tests & Benchmarks**
  - Synthetic 500-file workspace integration tests
  - Portable USB relocation test
  - FTS5 query sanitizer tests
  - Concurrent read/write stability tests
  - Benchmark harness (criterion) with evaluation runner
  - Metrics: Recall@10, nDCG@10, MRR@10, Precision@10, Dedup P/R, Clustering Purity/NMI/ARI, Classification Accuracy/F1

- **Phase 7: Documentation, Scripts & CI/CD**
  - README.md, docs/ARCHITECTURE.md, USER_GUIDE.md, API_IPC.md, SECURITY_PRIVACY.md, BENCHMARKS.md
  - `scripts/fetch_default_model.sh/.ps1` (Hugging Face download + SHA-256 verification)
  - `scripts/package_portable.sh/.ps1` (self-contained portable bundle)
  - `.github/workflows/ci.yml` (fmt, clippy, test, lint, cross-platform builds, scheduled benchmarks)

### Security
- Zero network calls in production binary (air-gapped)
- FTS5 query sanitization for all user input
- Symlink/reparse-point refusal
- Hardlink inode safety check (never marks hardlinks as duplicates)
- OS Trash for all deletions
- SHA-256 model verification on load
- SQLite WAL + foreign keys + mmap limits

### Performance
- Binary + UI shell: ~18 MB (< 25 MB target)
- Portable bundle (with model): ~85 MB (< 100 MB target)
- Idle RAM: ~45 MB (< 60 MB target)
- Active ML indexing RSS: ~420 MB (≤ 500 MB target)
- Cold start: ~850 ms (< 1000 ms target)
- Hybrid search p50: ~32 ms (< 45 ms target)

---

## [Unreleased]

### Planned
- Treemap visualization (interactive squarified)
- File Inspector Card (right panel)
- Dry-Run Diff Modal (frontend)
- Smart Import Dropzone (frontend)
- Virtual Smart Folders (saved queries)
- Global keyboard shortcuts (Ctrl+K, Esc)
- Pro model profile (nomic-embed-text-v1.5, EmbeddingGemma)
- Tier 2 abstractive summarization (Ollama integration)
- OCR integration (tesseract CLI)
- Merge/Split clusters UI
- Plugin API for custom extractors