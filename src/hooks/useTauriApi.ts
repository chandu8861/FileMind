// Tauri API hooks for FileMind

import { invoke } from '@tauri-apps/api/core';
import type {
  WatchedFolder,
  SearchRequest,
  SearchResult,
  DuplicateGroup,
  StorageStats,
  ClusterInfo,
  FolderRecommendation,
  ActionPlanRequest,
  DryRunResponse,
  ActionHistoryEntry,
  Settings,
  UpdateSettingsRequest,
  MlPipelineStatus,
  MlReindexResult,
  TriageFolder,
  TriageSuggestion,
  TriageAction,
  IndexHealthReport,
  IndexProgressSummary,
  FileIndexState,
  SemanticLink,
  UserFeedback,
  UserFeedbackResult,
  ExplorerIntegrationStatus,
  DeepActionPayload,
  DirectoryListing,
  UserFolderEntry,
  PlaygroundSetupResult,
  PlaygroundE2EReport,
} from '../types/tauri';

// Watched Folders
export async function getWatchedFolders(): Promise<WatchedFolder[]> {
  return invoke('get_watched_folders');
}

export async function addWatchedFolder(path: string, label?: string): Promise<WatchedFolder> {
  return invoke('add_watched_folder', { path, label });
}

export async function updateWatchedFolder(
  id: number,
  path: string,
  label?: string
): Promise<WatchedFolder> {
  return invoke('update_watched_folder', { id, path, label });
}

export async function pickFolderDialog(): Promise<string | null> {
  return invoke('pick_folder_dialog');
}

export async function removeWatchedFolder(id: number): Promise<void> {
  return invoke('remove_watched_folder', { id });
}

export async function startScan(): Promise<void> {
  return invoke('start_scan');
}

export async function pauseScan(): Promise<void> {
  return invoke('pause_scan');
}

export async function resumeScan(): Promise<void> {
  return invoke('resume_scan');
}

export async function getScanStatus(): Promise<{
  is_scanning: boolean;
  is_paused: boolean;
  current_root: number | null;
  files_scanned: number;
  bytes_scanned: number;
}> {
  return invoke('get_scan_status');
}

// Search
export async function searchFiles(request: SearchRequest): Promise<SearchResult[]> {
  return invoke('search_files', { request });
}

// Duplicates
export async function getDuplicates(stage?: number): Promise<DuplicateGroup[]> {
  return invoke('get_duplicates', { stage });
}

// Storage
export async function getStorageStats(): Promise<StorageStats> {
  return invoke('get_storage_stats');
}

// Clusters
export async function getClusters(): Promise<ClusterInfo[]> {
  return invoke('get_clusters');
}

export async function getClusterFiles(clusterId: number): Promise<SearchResult[]> {
  return invoke('get_cluster_files', { clusterId });
}

export async function clearSmartFoldersData(): Promise<void> {
  return invoke('clear_smart_folders_data');
}

export async function deleteClusters(ids: number[]): Promise<number> {
  return invoke('delete_clusters', { ids });
}

export async function createSmartFoldersWithParams(
  folderIds?: number[],
  minClusterSize?: number,
  maxClusters?: number
): Promise<ClusterInfo[]> {
  return invoke('create_smart_folders_with_params', {
    folderIds,
    minClusterSize,
    maxClusters,
  });
}

// Recommendations
export async function getFolderRecommendations(fileId: number): Promise<FolderRecommendation[]> {
  return invoke('get_folder_recommendations', { fileId });
}

// Actions
export async function executeActionPlan(plan: ActionPlanRequest, dryRun: boolean): Promise<DryRunResponse> {
  return invoke('execute_action_plan', { plan, dryRun });
}

export async function rollbackAction(txId: string): Promise<void> {
  return invoke('rollback_action', { txId });
}

export async function getActionHistory(limit?: number): Promise<ActionHistoryEntry[]> {
  return invoke('get_action_history', { limit });
}

// Settings
export async function getSettings(): Promise<Settings> {
  return invoke('get_settings');
}

export async function updateSettings(request: UpdateSettingsRequest): Promise<Settings> {
  return invoke('update_settings', { request });
}

// ML Pipeline
export async function getMlStatus(): Promise<MlPipelineStatus> {
  return invoke('get_ml_status');
}

export async function initMlPipeline(): Promise<MlPipelineStatus> {
  return invoke('init_ml_pipeline');
}

export async function embedText(text: string): Promise<number[]> {
  return invoke('embed_text', { text });
}

export async function reindexWithMl(): Promise<MlReindexResult> {
  return invoke('reindex_with_ml');
}

// Triage
export async function getMessyFolders(minFileCount?: number, minScore?: number): Promise<TriageFolder[]> {
  return invoke('get_messy_folders', { minFileCount, minScore });
}

export async function getTriageSuggestions(folderPath: string): Promise<TriageSuggestion[]> {
  return invoke('get_triage_suggestions', { folderPath });
}

export async function executeTriagePlan(actions: TriageAction[]): Promise<void> {
  return invoke('execute_triage_plan', { actions });
}

// Index Health & Diagnostics
export async function getIndexHealth(): Promise<IndexHealthReport> {
  return invoke('get_index_health');
}

export async function getIndexProgress(): Promise<IndexProgressSummary> {
  return invoke('get_index_progress');
}

export async function getFilesToResume(): Promise<FileIndexState[]> {
  return invoke('get_files_to_resume');
}

export async function optimizeDatabase(): Promise<void> {
  return invoke('optimize_database');
}

export async function exportDiagnosticBundle(): Promise<string> {
  return invoke('export_diagnostic_bundle');
}

// Semantic Links
export async function getSemanticLinksForFile(fileId: number, limit = 10): Promise<SemanticLink[]> {
  return invoke('get_semantic_links_for_file', { fileId, limit });
}

// Folder Recommendations & User Feedback
export async function recordUserFeedback(feedback: UserFeedback): Promise<UserFeedbackResult> {
  return invoke('record_user_feedback', {
    fileId: feedback.file_id,
    actionType: feedback.action,
    predictedTarget: null,
    chosenTarget: feedback.folder_path ?? '',
  });
}

export async function openFileInOs(path: string): Promise<void> {
  await executeActionPlan(
    {
      operations: [{ op_type: 'open_file', source_path: path, reason: 'Open file from UI' }],
      mode: 'move',
    },
    false
  );
}

export async function revealInOsExplorer(path: string): Promise<void> {
  await executeActionPlan(
    {
      operations: [{ op_type: 'reveal_in_explorer', source_path: path, reason: 'Reveal file from UI' }],
      mode: 'move',
    },
    false
  );
}

// Windows Explorer Integration
export async function getExplorerIntegrationStatus(): Promise<ExplorerIntegrationStatus> {
  return invoke('get_explorer_integration_status');
}

export async function setExplorerIntegration(enabled: boolean): Promise<ExplorerIntegrationStatus> {
  return invoke('set_explorer_integration', { enabled });
}

export async function consumePendingDeepAction(): Promise<DeepActionPayload | null> {
  return invoke('consume_pending_deep_action');
}

export async function listDirectoryContents(path: string): Promise<DirectoryListing> {
  return invoke('list_directory_contents', { path });
}

export async function searchFilesystem(
  query: string,
  rootPath?: string,
  limit?: number
): Promise<SearchResult[]> {
  return invoke('search_filesystem', { query, rootPath, limit });
}

export async function listUserFolders(): Promise<UserFolderEntry[]> {
  return invoke('list_user_folders');
}

export async function createSamplePlayground(): Promise<PlaygroundSetupResult> {
  return invoke('create_sample_playground');
}

export async function runPlaygroundE2ECheck(folderPath: string): Promise<PlaygroundE2EReport> {
  return invoke('run_playground_e2e_check', { folderPath });
}

export async function cleanupSamplePlayground(folderPath: string): Promise<void> {
  return invoke('cleanup_sample_playground', { folderPath });
}