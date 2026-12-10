// Tauri API types for FileMind

export interface WatchedFolder {
  id: number;
  path: string;
  label?: string;
  enabled: boolean;
  last_scan_at?: number;
  total_size: number;
  file_count: number;
}

export interface SearchRequest {
  query: string;
  mode?: 'hybrid' | 'semantic' | 'keyword';
  scope?: 'watched' | 'pc';
  filters?: SearchFilters;
  limit?: number;
  offset?: number;
}

export interface SearchFilters {
  extensions?: string[];
  size_min?: number;
  size_max?: number;
  date_from?: number;
  date_to?: number;
  folder?: string;
  tags?: string[];
}

export interface SearchResult {
  file_id: number;
  path: string;
  name: string;
  size: number;
  extension?: string;
  modified: number;
  category?: string;
  tags: string[];
  summary?: string;
  score: number;
  snippet?: string;
  is_duplicate: boolean;
}

export interface DuplicateFile {
  file_id: number;
  path: string;
  name: string;
  size: number;
  modified: number;
  similarity?: number;
  is_keeper: boolean;
}

export interface DuplicateGroup {
  group_id: string;
  stage: number; // 1=exact, 2=near, 3=cross-format
  files: DuplicateFile[];
  reclaimable_bytes: number;
  suggested_keeper: number;
}

export interface StorageStats {
  total_size: number;
  file_count: number;
  folder_count: number;
  largest_files: FileEntry[];
  largest_folders: FolderEntry[];
  extension_breakdown: ExtensionStat[];
  reclaimable_space: number;
}

export interface FileEntry {
  file_id: number;
  path: string;
  name: string;
  size: number;
}

export interface FolderEntry {
  path: string;
  name: string;
  size: number;
  file_count: number;
}

export interface ExtensionStat {
  extension: string;
  count: number;
  total_size: number;
}

export interface ClusterInfo {
  id: number;
  label: string;
  keywords: string[];
  file_count: number;
  is_user_renamed: boolean;
  virtual_folder_id?: number | null;
  parent_cluster_id?: number | null;
  depth: number;
}

export interface FolderRecommendation {
  folder_path: string;
  folder_name: string;
  confidence: number;
  explanation: string;
}

export interface ActionOperation {
  op_type: 'move' | 'rename' | 'delete' | 'create_shortcut' | 'open_file' | 'reveal_in_explorer';
  source_path: string;
  target_path?: string;
  reason: string;
}

export interface ActionPlanRequest {
  operations: ActionOperation[];
  mode: 'move' | 'shortcut';
}

export interface DryRunResponse {
  tx_id: string;
  operations: ActionOperation[];
  affected_files: number;
  reclaimed_space: number;
  warnings: string[];
}

export interface ActionHistoryEntry {
  tx_id: string;
  timestamp: number;
  operation_count: number;
  status: 'completed' | 'rolled_back' | 'partial';
  summary: string;
}

// ----- Index Health / Diagnostics -----

export interface IndexHealthReport {
  db_size_bytes: number;
  file_count: number;
  chunk_count: number;
  vector_count: number;
  fts_size: number;
  orphan_chunks: number;
  integrity_ok: boolean;
  model_id?: string;
  embedding_dim?: number;
  wal_size_bytes?: number;
  ml_engine_status?: 'healthy' | 'degraded' | 'unavailable';
  model_sha256?: string;
  last_checkpoint_at?: number;
}

export interface IndexProgressSummary {
  total_files: number;
  discovered: number;
  extracting: number;
  embedding: number;
  indexed: number;
  error: number;
}

export interface FileIndexState {
  file_id: number;
  state: string;
  current_step?: string;
  progress_percent: number;
  error_msg?: string;
  updated_at: number;
  created_at: number;
}

export type MlStatusKind = 'healthy' | 'degraded' | 'error' | 'not_initialized';

export interface MlEngineStatus {
  engine: string;
  status: MlStatusKind;
  model_sha256?: string;
  version?: string;
}

// ----- Semantic Links (A-MEM) -----

export interface SemanticLink {
  id: number;
  source_type: string;
  source_id: number;
  target_type: string;
  target_id: number;
  link_type: string;
  strength: number;
  provenance?: string;
  metadata_json?: string;
  created_at: number;
  updated_at: number;
}

export interface RelatedFile {
  file_id: number;
  name: string;
  path: string;
  similarity: number;
}

// ----- Folder Recommendations & Feedback -----

export interface UserFeedback {
  file_id: number;
  action: 'accept' | 'dismiss';
  folder_path?: string;
  confidence?: number;
  created_at?: number;
}

export interface UserFeedbackResult {
  recorded: boolean;
  file_id: number;
  action: string;
}

export interface Settings {
  model_profile: string;
  ocr_enabled: boolean;
  local_llm_endpoint?: string;
  excluded_folders: string[];
  portable_mode: boolean;
}

export interface UpdateSettingsRequest {
  model_profile?: string;
  ocr_enabled?: boolean;
  local_llm_endpoint?: string;
  excluded_folders?: string[];
}

export interface MlPipelineStatus {
  initialized: boolean;
  model_profile: string;
  embedding_dim: number;
  status?: MlStatusKind;
  engine?: string;
  engine_status?: 'ready' | 'degraded' | 'unavailable';
  engine_active_tier?: string | null;
  engine_reason?: string | null;
  model_sha256?: string;
  last_checkpoint_at?: number;
}

export interface MlReindexResult {
  files_processed: number;
  chunks_embedded: number;
  duplicates_found: number;
  clusters_created: number;
  duration_ms: number;
}

// Triage
export interface TriageFolder {
  path: string;
  name: string;
  file_count: number;
  total_size: number;
  extension_count: number;
  top_extensions: [string, number][];
  oldest_file_age_days: number;
  newest_file_age_days: number;
  duplicate_count: number;
  reclaimable_bytes: number;
  score: number;
  reasons: string[];
}

export interface TriageSuggestion {
  file_id: number;
  file_name: string;
  file_path: string;
  file_size: number;
  action: string;
  target_folder: string | null;
  confidence: number;
  reason: string;
}

export interface TriageAction {
  file_id: number;
  file_name: string;
  file_path: string;
  action: string;
  target_folder: string | null;
}

// ----- Windows Explorer Integration -----

export type DeepActionType = 'search_folder' | 'triage_folder' | 'inspect_file';

export interface DeepActionPayload {
  action: DeepActionType;
  path: string;
}

export interface ExplorerIntegrationStatus {
  registered: boolean;
  portable_mode: boolean;
}

export interface DirectoryEntry {
  name: string;
  path: string;
  is_dir: boolean;
  size: number;
  modified: number;
  extension?: string;
  category?: string;
  tags: string[];
  file_id?: number;
  summary?: string;
  indexed: boolean;
}

export interface DirectoryListing {
  current_path: string;
  parent_path?: string;
  entries: DirectoryEntry[];
}

export interface UserFolderEntry {
  name: string;
  path: string;
  is_drive: boolean;
  parent_path?: string;
}

export interface PlaygroundSetupResult {
  folder_id: number;
  folder_path: string;
  files_created: number;
  files_indexed: number;
  clusters_created: number;
}

export interface PlaygroundCheckItem {
  name: string;
  passed: boolean;
  detail: string;
  duration_ms: number;
}

export interface PlaygroundE2EReport {
  folder_path: string;
  all_passed: boolean;
  checks: PlaygroundCheckItem[];
  total_duration_ms: number;
}