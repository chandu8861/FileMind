# FileMind API Reference (Tauri IPC)

> All Tauri IPC commands, events, and payload types.

---

## 📡 Command Categories

| Category | Commands |
|----------|----------|
| **Watched Folders** | `get_watched_folders`, `add_watched_folder`, `update_watched_folder`, `remove_watched_folder`, `pick_folder_dialog`, `start_scan`, `pause_scan`, `resume_scan`, `get_scan_status`, `list_user_folders` |
| **Search & Browse** | `search_files`, `search_filesystem`, `list_directory_contents` |
| **ML Pipeline** | `get_ml_status`, `init_ml_pipeline`, `embed_text`, `reindex_with_ml` |
| **Duplicates & Triage** | `get_duplicates`, `get_storage_stats`, `get_messy_folders`, `get_triage_suggestions`, `execute_triage_plan` |
| **Clusters (Smart Folders)** | `get_clusters`, `get_cluster_files`, `clear_smart_folders_data`, `delete_clusters`, `create_smart_folders_with_params` |
| **Folder Recommendations & Feedback** | `get_folder_recommendations`, `record_user_feedback` |
| **Actions & History** | `execute_action_plan`, `rollback_action`, `get_action_history` |
| **Virtual Folders & A-MEM** | `get_virtual_folders`, `create_virtual_folder`, `create_shortcut`, `update_virtual_folder`, `delete_virtual_folder`, `resolve_shortcut`, `create_semantic_link`, `get_semantic_links_from`, `get_semantic_links_to`, `get_semantic_links_for_file`, `get_semantic_links_by_type`, `delete_semantic_link`, `record_co_access`, `get_top_co_accessed`, `get_co_access_edges`, `get_co_access_edge` |
| **Explorer Integration** | `get_explorer_integration_status`, `set_explorer_integration`, `consume_pending_deep_action` |
| **Sample Playground** | `create_sample_playground`, `run_playground_e2e_check`, `cleanup_sample_playground` |
| **Settings & Diagnostics** | `get_settings`, `update_settings`, `get_index_health`, `get_index_progress`, `get_files_to_resume`, `optimize_database`, `export_diagnostic_bundle` |

---

## 📂 Watched Folders

### `get_watched_folders`
```typescript
// Input: none
// Output: WatchedFolder[]
interface WatchedFolder {
  id: number;
  root_id: number;
  path: string;
  label?: string;
  enabled: boolean;
  file_count: number;
  total_size: number;
  last_scan_at?: number; // Unix timestamp (ms)
}
```

### `add_watched_folder`
```typescript
// Input:
interface AddWatchedFolderRequest {
  path: string;
  label?: string;
}
// Output: WatchedFolder (created)
```

### `remove_watched_folder`
```typescript
// Input:
interface RemoveWatchedFolderRequest {
  id: number;
}
// Output: void
```

### `start_scan`
```typescript
// Input: none
// Output: void
// Triggers full scan of all enabled roots
```

### `pause_scan`
```typescript
// Input: none
// Output: void
// Pauses background scanner
```

### `resume_scan`
```typescript
// Input: none
// Output: void
// Resumes background scanner
```

---

## 🔍 Search

### `search_files`
```typescript
// Input:
interface SearchRequest {
  query: string;
  mode: 'hybrid' | 'semantic' | 'keyword';
  limit?: number;        // default: 50
  offset?: number;       // default: 0
  scope?: 'indexed' | 'filesystem' | 'both'; // default: 'indexed'
  filters?: SearchFilters;
}

interface SearchFilters {
  extensions?: string[];
  size_range?: [number, number];  // [min_bytes, max_bytes]
  date_range?: [number, number];  // [min_mtime_ms, max_mtime_ms]
  folders?: number[];             // root IDs
  tags?: string[];
  has_duplicates?: boolean;
}

// Output: SearchResult[]
interface SearchResult {
  file_id: number;
  name: string;
  path: string;
  size: number;
  extension?: string;
  modified: number;
  category?: string;
  tags: string[];
  score: number;
  snippet?: string;        // Highlighted match snippet
  is_duplicate: boolean;
}
```

---

## 🤖 ML Pipeline

### `get_ml_status`
```typescript
// Input: none
// Output: MlPipelineStatus | null
interface MlPipelineStatus {
  initialized: boolean;
  model_profile: 'lite' | 'standard' | 'pro';
  embedding_dim: number;
  supports_mrl: boolean;
  total_chunks_indexed: number;
  last_indexed_at?: number;
}
```

### `init_ml_pipeline`
```typescript
// Input:
interface InitMlPipelineRequest {
  model_profile?: 'lite' | 'standard' | 'pro';  // default: 'standard'
  force_reinit?: boolean;                        // default: false
}
// Output: MlPipelineStatus
// Downloads/verifies model if needed, initializes ONNX session
```

### `embed_text`
```typescript
// Input:
interface EmbedTextRequest {
  text: string;
}
// Output: number[] (embedding vector)
```

### `reindex_with_ml`
```typescript
// Input: none
// Output: MlReindexResult
interface MlReindexResult {
  files_processed: number;
  chunks_created: number;
  embeddings_generated: number;
  duration_ms: number;
  errors: string[];
}
```

---

## 🔄 Duplicates

### `get_duplicates`
```typescript
// Input:
interface GetDuplicatesRequest {
  stage?: 1 | 2 | 3;  // optional: filter by stage
}

// Output: DuplicateGroup[]
interface DuplicateGroup {
  id: string;
  stage: 1 | 2 | 3;
  files: DuplicateFile[];
  reclaimable_bytes: number;
}

interface DuplicateFile {
  file_id: number;
  name: string;
  path: string;
  size: number;
  modified: number;
  is_keeper: boolean;
  similarity?: number;  // for stage 2 & 3
}
```

---

## 💾 Storage

### `get_storage_stats`
```typescript
// Input: none
// Output: StorageStats
interface StorageStats {
  total_size: number;
  file_count: number;
  folder_count: number;
  reclaimable_space: number;
  largest_files: FileSizeInfo[];
  largest_folders: FolderSizeInfo[];
  extension_breakdown: ExtensionStat[];
}

interface FileSizeInfo {
  file_id: number;
  name: string;
  path: string;
  size: number;
}

interface FolderSizeInfo {
  folder_id: number;
  name: string;
  path: string;
  size: number;
  file_count: number;
}

interface ExtensionStat {
  extension: string;
  count: number;
  total_size: number;
}
```

---

## 🧠 Clusters

### `get_clusters`
```typescript
// Input: none
// Output: ClusterInfo[]
interface ClusterInfo {
  id: number;
  label: string;
  top_keywords: string[];
  centroid_vec?: number[];
  file_count: number;
  is_user_renamed: boolean;
  updated_at: number;
}
```

---

## 📁 Folder Recommendations

### `get_folder_recommendations`
```typescript
// Input:
interface GetFolderRecommendationsRequest {
  file_id: number;
  limit?: number;  // default: 3
}

// Output: FolderRecommendation[]
interface FolderRecommendation {
  folder_id: number;
  folder_name: string;
  folder_path: string;
  confidence: number;      // 0.0 - 1.0
  explanation: string;     // e.g., "Similar to 4 PDFs in /Projects/Tax (89%)"
  score_breakdown: {
    centroid_similarity: number;
    knn_vote: number;
    extension_affinity: number;
    name_overlap: number;
  };
}
```

---

## ⚡ Actions

### `execute_action_plan`
```typescript
// Input:
interface ExecuteActionPlanRequest {
  plan: ActionPlanRequest;
  dry_run: boolean;
}

interface ActionPlanRequest {
  operations: OperationRequest[];
  description: string;
}

interface OperationRequest {
  op_type: 'move' | 'rename' | 'delete' | 'create_shortcut';
  source: string;
  destination?: string;    // required for move/rename/shortcut
  size_bytes: number;
  reason: string;
}

// Output:
interface DryRunResponse {
  changes: DryRunChange[];
  total_affected_files: number;
  total_reclaimed_bytes: number;
  estimated_duration_ms: number;
  warnings: string[];
}

interface DryRunChange {
  operation: OperationRequest;
  source_exists: boolean;
  dest_exists: boolean;
  dest_conflict: boolean;
  conflict_resolution?: string;  // e.g., "file (1).txt"
}
```

### `rollback_action`
```typescript
// Input:
interface RollbackActionRequest {
  tx_id: string;
}
// Output: void
// Replays transaction in reverse, verifies BLAKE3 hashes
```

### `get_action_history`
```typescript
// Input:
interface GetActionHistoryRequest {
  limit?: number;  // default: 50
}

// Output: ActionHistoryEntry[]
interface ActionHistoryEntry {
  tx_id: string;
  timestamp: number;
  summary: string;
  operation_count: number;
  status: 'completed' | 'rolled_back' | 'failed';
  rolled_back_at?: number;
}
```

---

## ⚙️ Settings

### `get_settings`
```typescript
// Input: none
// Output: Settings
interface Settings {
  model_profile: 'lite' | 'standard' | 'pro';
  ocr_enabled: boolean;
  local_llm_endpoint?: string;
  excluded_folders: string[];
  portable_mode: boolean;
  theme: 'light' | 'dark' | 'system';
}
```

### `update_settings`
```typescript
// Input:
interface UpdateSettingsRequest {
  model_profile?: 'lite' | 'standard' | 'pro';
  ocr_enabled?: boolean;
  local_llm_endpoint?: string;
  excluded_folders?: string[];
  theme?: 'light' | 'dark' | 'system';
}
// Output: Settings (updated)
```

---

## 📢 Events (Backend → Frontend)

| Event | Payload | Description |
|-------|---------|-------------|
| `scan_progress` | `{ root_id: number, files_scanned: number, total_files?: number, bytes_scanned: number, phase?: string }` | Periodic scan updates |
| `scan_paused` | `{ root_id?: number }` | Scan paused by user |
| `scan_resumed` | `{ root_id?: number }` | Scan resumed by user |
| `scan_completed` | `{ root_id: number, files_scanned: number, bytes_scanned: number, duration_ms: number }` | Scan finished |
| `reindex_progress` | `{ files_processed: number, total_files: number, chunks_created: number, current_file?: string }` | ML indexing & clustering updates |
| `filemind://deep-action` | `{ action: 'search_folder' \| 'triage_folder' \| 'inspect_file', path: string }` | Deep action from Windows Explorer context menu or CLI |
| `duplicate_found` | `DuplicateGroup` | Real-time duplicate detection |
| `error` | `{ code: string, message: string }` | Error notifications |

---

## 🔐 Error Codes

| Code | HTTP-like | Description |
|------|-----------|-------------|
| `NOT_INITIALIZED` | 400 | ML pipeline not initialized |
| `MODEL_MISMATCH` | 409 | DB embedding dim ≠ loaded model |
| `PATH_NOT_REGISTERED` | 403 | Path outside watched roots |
| `SYMLINK_REFUSED` | 403 | Symlink/reparse point detected |
| `HARDLINK_SAME_INODE` | 409 | Hardlink safety check failed |
| `TRASH_FAILED` | 500 | OS Trash operation failed |
| `ROLLBACK_HASH_MISMATCH` | 500 | Hash verification failed during rollback |
| `DB_LOCKED` | 503 | SQLite busy, retry |
| `IO_ERROR` | 500 | Filesystem I/O error |

---

## 📝 TypeScript Types (Frontend)

All types are auto-generated from Rust structs via `ts-rs` or manually mirrored in `src/types/tauri.ts`. See [src/types/tauri.ts](../src/types/tauri.ts) for complete definitions.