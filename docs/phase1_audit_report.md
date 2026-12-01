# Phase 1 Audit Report - Zero-Stub & IPC Verification

## 1.1 Stubs / Incomplete Code Found

### Rust Placeholders/TODOs:
1. `crates/filemind-extract/src/chunker.rs` - "This is a placeholder - actual implementation would use embeddings" + `Some(vec![0.0; 384])` placeholder
2. `crates/filemind-ml/src/embeddings.rs` - "TODO: Implement ONNX inference with ort 2.0 API"
3. `crates/filemind-ml/src/models/mod.rs` - Fallback placeholder module
4. `crates/filemind-store/src/vec_store.rs` - `placeholders` variable name (not a stub, just SQL param placeholders)
5. `src-tauri/src/commands.rs:768` - `reindex_with_ml` returns placeholder (line 768: "For now, return placeholder")

### Unsafe `.unwrap()` / `.expect()` on Fallible I/O, IPC, DB, Parser Paths:
**Production code (not tests):**
- `src-tauri/src/main.rs:37,38,45,81` - `expect()` on fs create_dir, Store::new, tauri run
- `crates/filemind-ml/src/embeddings.rs:68` - `expect("Failed to initialize ONNX Runtime")`
- `crates/filemind-ml/src/models/mod.rs:59,60,63` - `expect()` on model loading
- `crates/filemind-ml/src/models/embedded_model.rs:7572678` - `expect("Model integrity check failed")`
- `crates/filemind-store/src/lib.rs:140,485` - `expect()` on DB connection
- `crates/filemind-actions/src/executor.rs:143` - `.unwrap()` on Option
- `crates/filemind-extract/src/chunker.rs:642` - `.unwrap()`
- Multiple `.lock().unwrap()` on mutexes (acceptable for internal sync)
- `build.rs` - acceptable for build-time

### TypeScript:
- Only HTML `placeholder` attributes found (not code placeholders)
- No `console.log`, `TODO`, `FIXME`, `HACK` in source

### Ignored Tests:
- None found (zero `#[ignore]`, `it.skip`, `test.skip`, `xit`)

---

## 1.2 Dependencies Audit
**CLEAN** - No Python runtime, telemetry/analytics, cloud AI SDKs, or unnecessary heavy crates.

---

## 1.3 IPC & Type Contract Mismatches

| TypeScript Interface | Rust Command/Struct | Mismatches |
|---------------------|---------------------|------------|
| `WatchedFolder` | `WatchedFolderResponse` | OK (i64→number auto-coerce) |
| `SearchRequest` | `SearchRequest` | OK (mode: string vs "hybrid"\|"semantic"\|"keyword") |
| `SearchFilters` | `SearchFilters` | OK |
| `SearchResult` | `SearchResult` | OK (i64→number) |
| `DuplicateGroup` | `DuplicateGroup` | OK |
| `DuplicateFile` | `DuplicateFile` | OK |
| `StorageStats` | `StorageStats` | OK |
| `ClusterInfo` | `ClusterInfo` | OK |
| `FolderRecommendation` | `FolderRecommendation` | **Rust uses `query_spec_json` as `folder_path`** |
| `ActionOperation` | `ActionOperation` | **Rust doesn't handle `create_shortcut` op_type** |
| `ActionPlanRequest` | `ActionPlanRequest` | OK |
| `DryRunResponse` | `DryRunResponse` | OK |
| `ActionHistoryEntry` | `ActionHistoryEntry` | OK |
| `Settings` | `SettingsResponse` | OK |
| `UpdateSettingsRequest` | `UpdateSettingsRequest` | OK |
| `MlPipelineStatus` | `MlPipelineStatus` | OK |
| `MlReindexResult` | `MlReindexResult` | **Rust returns placeholder** |

### Critical Issues:
1. **`reindex_with_ml`** - Returns hardcoded zeros (placeholder)
2. **`get_duplicates`** - Only returns exact duplicates (stage 1), ignores `_stage` parameter
3. **`get_folder_recommendations`** - Uses `query_spec_json` as `folder_path` (likely wrong)
4. **`ActionOperation.op_type`** - `create_shortcut` in TS but not handled in Rust
5. **Multiple `.unwrap_or_default()` / `.unwrap_or(false)`** on fallible store operations in search commands

---

## Fix Priority Order

### P0 - Critical (blocks correct functionality)
1. Implement `reindex_with_ml` properly
2. Fix `get_duplicates` to support all stages
4. Fix `get_folder_recommendations` folder_path
5. Handle `create_shortcut` in ActionOperation

### P1 - High (safety/correctness)
6. Replace unsafe `.expect()` on I/O with proper error handling
7. Replace `.unwrap_or_default()` on fallible store calls with proper error propagation

### P2 - Medium (hygiene)
8. Fix placeholder comments in extract/ml crates