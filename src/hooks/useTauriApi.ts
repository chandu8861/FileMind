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
} from '../types/tauri';

// Watched Folders
export async function getWatchedFolders(): Promise<WatchedFolder[]> {
  return invoke('get_watched_folders');
}

export async function addWatchedFolder(path: string, label?: string): Promise<WatchedFolder> {
  return invoke('add_watched_folder', { path, label });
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

// Recommendations
export async function getFolderRecommendations(fileId: number): Promise<FolderRecommendation[]> {
  return invoke('get_folder_recommendations', { file_id: fileId });
}

// Actions
export async function executeActionPlan(plan: ActionPlanRequest, dryRun: boolean): Promise<DryRunResponse> {
  return invoke('execute_action_plan', { plan, dry_run: dryRun });
}

export async function rollbackAction(txId: string): Promise<void> {
  return invoke('rollback_action', { tx_id: txId });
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
  return invoke('get_messy_folders', { min_file_count: minFileCount, min_score: minScore });
}

export async function getTriageSuggestions(folderPath: string): Promise<TriageSuggestion[]> {
  return invoke('get_triage_suggestions', { folder_path: folderPath });
}

export async function executeTriagePlan(actions: TriageAction[]): Promise<void> {
  return invoke('execute_triage_plan', { actions });
}