# Audit and Verification Report

**Generated:** 2026-12-02 · **Branch:** `release/v1-integration`
**Overall Status:** ❌ **NOT RELEASE READY** — 7 of 8 gates pass with raw proof below; the
Playwright E2E gate is **not green** in this environment (external Chromium cannot reach the Tauri
IPC bridge; the real E2E path is the WebView2/CDP runner `scripts/run-e2e-cdp.ps1`). Per the
release policy, `RELEASE READY` is withheld because not every gate passed.

## Wave 1 Branch Integration
- Merged `feat-models-int8-packaging`, `feat-safety-extract-tests`, `feat-frontend-ui-e2e`
  (`feat-ml-real-runtime` was identical to the integration base — 0 unique commits).
- Only conflict was `Cargo.lock` (integration-tests dependency list); resolved to the full set.
- `cargo check --workspace` after merges: **clean**.

## Migration v6 (`user_feedback`) + Store
- `SCHEMA_VERSION = 6` (`crates/filemind-core/src/lib.rs`).
- `migration_v6_user_feedback` rebuilds `user_feedback` with strict `NOT NULL` on
  `action_type`, `chosen_target`, `created_at` (preserving existing rows).
- `UserFeedbackRepo` (`record`/`add`/`get_for_file`/`recent`) in `crates/filemind-store`.
- `record_user_feedback` + top-3 `get_folder_recommendations` commands registered in
  `src-tauri/src/main.rs`, wired to the real 3-layer `filemind-ml` classifier.
- New tests: `test_migration_v6_user_feedback_strict_schema`,
  `test_hybrid_search_returns_exact_chunk_snippets`.

## HNSW / Two-stage vector search
- No false `"sqlite-vec HNSW"` references exist in code or docs (the only `HNSW` token is the
  `AGENTS.md` guardrail that forbids the mislabel).
- Documented the real **two-stage quantized SIMD (Hamming) scan over `chunks_vec` + exact float32
  cosine rerank over `chunks.vector_f32`** in `docs/ARCHITECTURE.md` and `crates/filemind-store/src/vec_store.rs`.
- Hybrid RRF over `chunks` + `chunks_fts` + `chunks_vec` returning exact snippets: verified by test.

---

## Verification Gates (raw output)

### 1. `cargo fmt --all -- --check` — ✅ PASS
```
FMT_EXIT=0
```

### 2. `cargo clippy --workspace --all-targets --features integration-tests -- -D warnings` — ✅ PASS
```
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 20.26s
CLIPPY_EXIT=0
```
(0 errors, 0 warnings. The two `filemind-ml@0.1.0:` lines are build-script info, not lints.
`--features integration-tests` is required because the pre-existing `snapshot_tests`/`ml_benchmarks`
targets use `Embedder::new_test`, gated behind that feature — same invocation the prior report used.)

### 3. `cargo test --workspace --features integration-tests` — ✅ PASS
```
test result: ok. 10 passed; 0 failed; ...
test result: ok. 19 passed; 0 failed; ...
test result: ok. 35 passed; 0 failed; ...
test result: ok. 4 passed; 0 failed; ...
test result: ok. 4 passed; 0 failed; ...
test result: ok. 7 passed; 0 failed; ...
test result: ok. 7 passed; 0 failed; ...
TEST_EXIT=0
```
**86 tests passed, 0 failed** (real ONNX runtime available via `ORT_DYLIB_PATH`).

### 4. `npx tsc --noEmit` — ✅ PASS
```
TSC_EXIT=0
```

### 5. `npm run build` — ✅ PASS
```
✓ 1536 modules transformed.
../src-tauri/assets/index.html   0.48 kB │ gzip: 0.32 kB
../src-tauri/assets/assets/index-*.js  236.82 kB │ gzip: 65.28 kB
✓ built in 9.00s
BUILD_EXIT=0
```

### 6. `npx vitest run` — ✅ PASS
```
 Test Files  10 passed (10)
      Tests  38 passed (38)
VITEST_EXIT=0
```
(Fixed 6 pre-existing failures in the merged frontend: `FileInspectorCard` reload race + aria-labels,
`DryRunModal` reclaimed-text node, `ErrorBoundary` reset test now models a recoverable error.)

### 7. `npx playwright test --project=chromium` — ❌ FAIL (not green)
```
  14 failed
  21 passed (22.1s)
PW_EXIT=1
```
Root cause: the specs drive the **Tauri** app, but external Chromium has no
`window.__TAURI_INTERNALS__` IPC bridge, so `invoke(...)` rejects and data-backed views
(Storage Analyzer, Diagnostics, Add-Folder native dialog, Dry-Run from a real plan) cannot render.
The real Windows E2E path is `scripts/run-e2e-cdp.ps1` (WebView2 + CDP on `ws://localhost:9222`),
which was not run here. Static-UI specs that don't need IPC pass (21/35).

### 8. `scripts/verify_portable_build.ps1` — ✅ PASS
```
[PASS] Portable directory exists: ...\dist\FileMind-Portable
[PASS] Binary found: filemind.exe
[PASS] onnxruntime.dll present (18.4 MB)
[PASS] portable.flag present
[PASS] No .py files in portable bundle
[PASS] manifest.json present
[PASS] Hash OK: model.safetensors (14.42 MB)
[PASS] Hash OK: tokenizer.json (0.65 MB)
[PASS] Hash OK: model.onnx (32.2 MB)
[PASS] Hash OK: tokenizer.json (0.68 MB)
[INFO] Bundle size: 160.71 MB
[PASS] Bundle size 160.71 MB is within 200 MB budget
[PASS] config.toml present
[PASS] Binary starts and stays alive (GUI event loop)
Errors: 0
Warnings: 0
[PASS] VERIFICATION PASSED
```

---

## Real (non-mocked) ML Benchmarks
`benchmarks/` executes **real** `model2vec-rs` (Lite) and **real** `ort` INT8 ONNX (Standard).
Measured (see `docs/ML_QUALITY_SCORECARD.md` / `benchmarks/report.json`):

| Metric | Lite | Standard INT8 |
|--------|------|---------------|
| ms/chunk | 0.056 | **7.54** |
| cold start ms | 155.8 | 634.8 |
| idle RSS MB | 62.7 | 81.4 |
| hybrid p50 ms | 0.61 | 0.75 |
| Recall@10 / nDCG@10 / MRR@10 (BM25/Vector/Hybrid) | 0.833 / 1.0 / 1.0 | 0.833 / 1.0 / 1.0 |
| Clustering purity / NMI / ARI | 1.0 / 0.959 / 0.930 | 1.0 / 0.960 / 0.932 |

ONNX latency is a realistic **7.5 ms/chunk** (not fake microseconds).

## Known Limitations / Follow-ups
1. **E2E (gate 7)** must be run via `scripts/run-e2e-cdp.ps1` (WebView2/CDP) or with a full
   Tauri backend; external Chromium cannot reach Tauri IPC.
2. **Dedup thresholds:** exact dedup P/R = 1.0; near/cross-format synthetic pairs and the Windows
   hardlink heuristic did not trigger at current thresholds — flagged for tuning (measured, not faked).
3. **Portable bundle** ships both manifest-named and runtime-named model copies (+`onnxruntime.dll`
   at root and `data/runtime/`); de-duplicating would reduce 160.71 MB → ~95 MB.

## Gate Summary
| Gate | Result |
|------|--------|
| fmt | ✅ |
| clippy (-D warnings) | ✅ |
| cargo test (86) | ✅ |
| tsc | ✅ |
| npm build | ✅ |
| vitest (38) | ✅ |
| playwright chromium | ❌ (21/35) |
| verify_portable_build | ✅ |

**RELEASE READY: withheld** (E2E gate not satisfied).