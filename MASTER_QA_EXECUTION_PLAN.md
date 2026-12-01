# MASTER QA Execution Plan - FileMind

## Overview
Systematic execution of all 7 phases from the MASTER QA prompt. Each phase has specific deliverables and verification criteria.

---

## PHASE 1 — Zero-Stub, Hygiene & Architecture Compliance Audit

### 1.1 Zero Stubs / Incomplete Code Sweep
**Tasks:**
- [ ] Search Rust: `grep -r "todo!\|unimplemented!\|FIXME\|TODO\|HACK\|placeholder\|mock" --include="*.rs" | grep -v "tests/\|#\[cfg(test)\]" | grep -v "\.unwrap()" | grep -v "\.expect()"`
- [ ] Search TypeScript: `grep -r "TODO\|FIXME\|HACK\|placeholder\|console\.log" --include="*.ts" --include="*.tsx" src/`
- [ ] Find unsafe `.unwrap()`/`.expect()` on fallible I/O, IPC, DB, parser paths
- [ ] Replace with typed `Result` propagation + user-facing errors
- [ ] Verify zero skipped tests (`#[ignore]`, `it.skip`, `test.skip`, `xit`)

### 1.2 Zero Hidden Dependencies & Bloat Check
**Tasks:**
- [ ] Audit `Cargo.toml`, `src-tauri/Cargo.toml`, `package.json` for:
  - Zero Python runtime deps
  - Zero telemetry/analytics/cloud AI SDKs
  - Zero unnecessary heavy crates
- [ ] Run and fix: `cargo fmt --all -- --check`
- [ ] Run and fix: `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] Run and fix: `npx tsc --noEmit`
- [ ] Run and fix: `npm run lint` (if exists)

### 1.3 IPC & Type Contract Verification
**Tasks:**
- [ ] Extract all `#[tauri::command]` signatures from Rust
- [ ] Extract TypeScript interfaces from `src/types/`
- [ ] Cross-check: field names, casing (camelCase vs snake_case), optionality, error serialization
- [ ] Generate/update TypeScript types from Rust (if using ts-rs or similar)

**Deliverable:** `docs/phase1_audit_report.md` with findings and fixes

---

## PHASE 2 — Database, Storage & Portability Integrity Audit

### 2.1 SQLite Engine & Concurrency Stress
**Tasks:**
- [ ] Write test: verify `PRAGMA journal_mode = wal`, `foreign_keys = 1`, `integrity_check = ok`
- [ ] Write test: 16 concurrent readers + 4 concurrent writers (live search + indexing + watcher + action log)
- [ ] Verify zero `SQLITE_BUSY` / database-locked failures
- [ ] Write test: cascade deletes (file → chunks, chunks_fts, chunks_vec, file_tags, semantic_links, co_access_edges)

### 2.2 Startup Model/Dimension Guard
**Tasks:**
- [ ] Write test: mutate `meta.active_model_id` and `meta.embedding_dim` in test DB
- [ ] Verify clean mismatch detection + safe re-index prompt (no panic/corruption)

### 2.3 FTS5 Query Sanitizer Fuzzing
**Tasks:**
- [ ] Write test: 50+ adversarial queries:
  - `C++`, `C#`, `"unclosed quote`, `foo*bar^2`, `NOT AND OR NEAR`, `(test))`
  - `path/to/file.rs`, `---`, empty, whitespace-only, 2000-char, emojis
  - Unicode/Indic: `ಕನ್ನಡ`, `हिन्दी`, `中文`, `日本語`, `한국어`
- [ ] Verify zero SQL syntax errors, deterministic results

### 2.4 True Portable / USB Relocation Test
**Tasks:**
- [ ] Write test: index workspace in temp dir A with `portable.flag`
- [ ] Move entire directory to temp dir B
- [ ] Boot again, verify all indexed files/search/duplicates/rollback resolve via volume-relative paths
- [ ] Test NFC vs NFD filename normalization (macOS/Windows/Linux)

**Deliverable:** `docs/phase2_audit_report.md` with test results

---

## PHASE 3 — Exhaustive Subsystem & Edge-Case Testing

### 3.1 Scanner, Watcher & Disk Space Analyzer
**Tasks:**
- [ ] Generate 500+ adversarial synthetic corpus:
  - 0-byte files, 50+ nested dirs, Unicode filenames, permission-denied dirs
  - Broken symlinks, circular symlinks (no infinite loop)
  - Rapid burst edits (100 writes/200ms → debounced)
  - Rename vs delete+create
- [ ] Verify Storage Treemap byte totals match OS recursive sums (0% variance, hardlinks counted once)
- [ ] Test resource governor: low-battery/high-RSS → throttles without deadlock

### 3.2 Pure-Rust Extractors & Chunking
**Tasks:**
- [ ] Test format matrix:
  - Valid + corrupted/truncated PDF
  - Scanned image-only PDF → `needs_ocr = true` (no crash)
  - DOCX, PPTX, XLSX, ODT, MD, CSV, JSON
  - Non-UTF-8/Latin-1 TXT
  - Password-protected PDF/ZIP → graceful error_msg
  - 25 MB log file → honors 2 MB cap (no OOM)
- [ ] AST chunking: RS, PY, TS, JS, C, CPP, JAVA → function/class/struct boundaries

### 3.3 Edge ML Engine, Embeddings & Hybrid Search
**Tasks:**
- [ ] Mathematical invariants:
  - All stored vectors L2-normalized (±1e-4), zero NaN/Inf
  - MRL truncation on non-MRL models → explicit error
  - Model prefixes (`search_query:`, `search_document:`, BGE instruction) applied correctly
  - RRF (k=60) fusion: dual-signal docs ranked higher, BM25 auto-boost on exact ID queries
- [ ] Tier switching: Lite/Standard/Pro load + SHA-256 verify + top-3 on paraphrase
- [ ] Missing/corrupt model → graceful degrade to Lexical + Disk + Exact Dedup + recovery banner

### 3.4 Four-Stage Deduplication Funnel
**Tasks:**
- [ ] Stage 1-2: 3 identical copies + 2 hardlinks to same inode
  - 3 copies grouped, reclaimable bytes accurate
  - Hardlinks (same device_id, inode_id) EXCLUDED from deletion/reclaimable
- [ ] Stage 3: SimHash (4-band, O(N)) + MinHash Jaccard (≥0.75)
  - 1-3 word edits caught with ≥90% P/R
  - Zero quadratic slowdown on 10k fingerprints
- [ ] Stage 4: Cross-format (docx+pdf identical) + distinct ML papers
  - Identical pair flagged, distinct papers NOT merged (keyword overlap guard)
  - Keeper preference: organized folders > Downloads

### 3.5 Clustering, Classification, Folder Recommendations & Summarization
**Tasks:**
- [ ] Corpus extremes: 0, 1, 4, 50, 1000 files → HDBSCAN/PCA never panics, meaningful c-TF-IDF labels
- [ ] Outlier/abstention: ambiguous files → "Unsorted" (not force-assigned)
- [ ] Adaptive feedback: 3 corrections → subsequent files rank correct folder #1 with explanation
- [ ] Summarization: Tier-1 MMR = 3-4 non-redundant sentences + 5 keywords
- [ ] Tier-2 local LLM: (a) unreachable port → clean timeout + toast, (b) mock server → only Tier-1 passages sent

### 3.6 Safety Layer, Security & Atomic Rollback
**Tasks:**
- [ ] Dry-run mandatory: no move/rename/delete without `ActionPlan`
- [ ] Virtual/Shortcut mode → physical paths untouched
- [ ] Security boundaries:
  - Path traversal (`../../etc/passwd`, `..\Windows\System32`) → rejected
  - Symlink/reparse point → refused + logged
  - Command injection via filename → safe `Command::new().arg()` no shell
  - Tauri CSP + capabilities = least privilege
  - Zero outbound network during scan/index/search/dedup/cluster
- [ ] Collision + rollback:
  - Existing filename → safe disambiguation (`name (1).ext`)
  - Delete duplicate → OS Trash (recoverable), never hard-unlink
  - 25-file batch → One-Click Rollback → all files exact original path + BLAKE3 hash
  - Mid-batch failure (locked file at step 12) → partial halt + clean rollback steps 1-11

**Deliverable:** `docs/phase3_audit_report.md` with all test results

---

## PHASE 4 — Frontend UX, Accessibility & E2E Testing

### 4.1 Test Execution
**Tasks:**
- [ ] Install Tauri CLI: `cargo install tauri-cli --locked`
- [ ] Run Vitest: `npx vitest run` (already passing)
- [ ] Run Playwright E2E covering:
  - Add root → Storage Treemap → drill down
  - Ctrl/Cmd+K hybrid search + mode pills + facets
  - Duplicate Center workflow (inspect → keeper → dry-run → undo)
  - Smart Import Dropzone (drag-drop → alert/recommend → accept)
  - Action History Drawer (inspect → rollback)
  - Settings & Model Manager (switch tiers, exclusions, portable indicator)

### 4.2 UI Stress & Polish
**Tasks:**
- [ ] Render 50,000 rows virtualized table → smooth scroll, no DOM bloat
- [ ] Responsive: 1024x680 and 1920x1080
- [ ] Full keyboard navigation
- [ ] Light/dark themes readable
- [ ] Empty/loading/error states
- [ ] React Error Boundaries (no crash on component error)

**Deliverable:** `docs/phase4_audit_report.md`

---

## PHASE 5 — Quantitative Benchmarks & Hard SLA Enforcement

### 5.1 Automated Benchmark Suite
**Tasks:**
- [ ] Build/run `benchmarks/` suite
- [ ] Measure and compare against SLAs:

| Metric | Target | Status |
|--------|--------|--------|
| Compiled binary + UI (excl. model) | < 25 MB | [ ] |
| Portable bundle (incl. INT8 ONNX) | < 100 MB | [ ] |
| Cold start to interactive | < 1.0 s | [ ] |
| Idle RAM (post-scan settle) | < 60 MB | [ ] |
| Peak ML worker RSS | ≤ 500 MB | [ ] |
| Hybrid search p50 (100K chunks) | < 45 ms | [ ] |
| nDCG@10 & Recall@10 | Hybrid > BM25 & Vector | [ ] |
| Exact dedup P/R | 100% / 100% | [ ] |
| Near-dup P/R | ≥ 90% / ≥ 85% | [ ] |
| Clustering outlier rate | Tracked & reduced | [ ] |

- [ ] If ANY fails: profile (flamegraph, memory profiler, bundle analyzer), optimize, re-run

**Deliverable:** `docs/phase5_benchmark_report.md` with measured numbers

---

## PHASE 6 — Proactive High-ROI Improvements

### 6.1 Crash-Resume Indexing Checkpoints
- [ ] Persist per-file state: `discovered → extracted → embedded → indexed`
- [ ] Relaunch resumes from exact remaining queue

### 6.2 Incremental Cluster Assignment
- [ ] New/edited files → nearest centroid if cosine ≥ threshold
- [ ] Full re-cluster only when unclustered > 15% of corpus

### 6.3 Power-User Inline Search Operators
- [ ] Parse filters in search bar: `ext:pdf`, `size:>10mb`, `after:2026-01`, `folder:College`, `tag:Finance`
- [ ] Apply as SQL WHERE, send clean terms to embedder/FTS5

### 6.4 Messy Folder Auto-Triage Wizard
- [ ] 1-click for Downloads/Desktop:
  - Exact duplicates
  - Installers/archives
  - High-confidence destination docs
  - Unsorted items
- [ ] Single reviewable Dry-Run plan

### 6.5 Index Health & Self-Healing Diagnostics Panel
- [ ] Settings view: DB size, chunk/vector counts, orphans, integrity_check, model SHA-256
- [ ] One-click "Optimize & Compact DB (VACUUM)"
- [ ] "Export Diagnostic Bundle" (zero file contents)

### 6.6 Instant OS Integration Actions
- [ ] File row + preview card: "Open File", "Reveal in Explorer/Finder/Files", "Copy Path", "Copy Summary"
- [ ] Keyboard shortcuts

### 6.7 Automated Portable Smoke-Test Script
- [ ] `scripts/verify_portable_build.sh` + `.ps1`
- [ ] Unzip → temp folder, validate size < 100 MB
- [ ] Verify no missing shared libs (`ldd`/`otool -L`/DLL check)
- [ ] Headless smoke test

### 6.8 Additional Defect-Driven Improvements
- [ ] Document and fix any UX friction, slow SQL (EXPLAIN QUERY PLAN), log spam, packaging edge cases

**Deliverable:** `docs/phase6_improvements_report.md`

---

## PHASE 7 — Final Verification & Release Sign-Off

### 7.1 Full Suite Re-run
- [ ] Re-run ALL tests from scratch: Rust unit, adversarial integration, portable relocation, Vitest, Playwright, clippy, fmt, tsc

### 7.2 Generate Release Report
- [ ] Create `docs/AUDIT_AND_VERIFICATION_REPORT.md` with:
  1. Executive Verdict: `RELEASE READY` or `BLOCKED`
  2. Test Matrix: commands + pass/fail counts
  3. SLA Scorecard: measured vs target
  4. Security & Privacy Checklist
  5. Defect & Improvement Log (file paths + test refs)
  6. User Quick-Verification Steps (5 checks in 3 min)

---

## Execution Order & Dependencies

```
Phase 1 (independent) → Phase 2 (needs Phase 1 clean) → Phase 3 (needs Phase 2 DB solid)
    ↓
Phase 4 (needs Tauri CLI, can run parallel with Phase 3)
    ↓
Phase 5 (needs Phase 3-4 working)
    ↓
Phase 6 (can start during Phase 5, needs Phase 3-4)
    ↓
Phase 7 (final, needs all complete)
```

## Estimated Effort
- Phase 1: 2-3 hours
- Phase 2: 3-4 hours
- Phase 3: 6-8 hours (most complex)
- Phase 4: 2-3 hours (+ Tauri CLI install)
- Phase 5: 3-4 hours (benchmark iteration)
- Phase 6: 4-6 hours
- Phase 7: 1-2 hours
**Total: ~21-30 hours**

---

## Next Immediate Action
Start Phase 1.1: Zero stub sweep across entire codebase.