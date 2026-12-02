// Zustand stores for FileMind

import { create } from 'zustand';
import type {
  WatchedFolder,
  SearchResult,
  DuplicateGroup,
  StorageStats,
  ClusterInfo,
  ActionHistoryEntry,
  Settings,
  MlPipelineStatus,
  MlReindexResult,
  UpdateSettingsRequest,
  IndexHealthReport,
  IndexProgressSummary,
  FileIndexState,
  SemanticLink,
  FolderRecommendation,
  UserFeedback,
  ActionOperation,
  ActionPlanRequest,
  DryRunResponse,
} from '../types/tauri';

// Watched Folders Store
interface WatchedFoldersState {
  folders: WatchedFolder[];
  loading: boolean;
  error: string | null;
  fetch: () => Promise<void>;
  add: (path: string, label?: string) => Promise<void>;
  remove: (id: number) => Promise<void>;
  startScan: () => Promise<void>;
  pauseScan: () => Promise<void>;
  resumeScan: () => Promise<void>;
}

export const useWatchedFoldersStore = create<WatchedFoldersState>((set, _get) => ({
  folders: [],
  loading: false,
  error: null,
  
  fetch: async () => {
    set({ loading: true, error: null });
    try {
      const { getWatchedFolders } = await import('../hooks/useTauriApi');
      const folders = await getWatchedFolders();
      set({ folders, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },
  
  add: async (path: string, label?: string) => {
    set({ loading: true, error: null });
    try {
      const { addWatchedFolder } = await import('../hooks/useTauriApi');
      const folder = await addWatchedFolder(path, label);
      set(state => ({ folders: [...state.folders, folder], loading: false }));
    } catch (e) {
      set({ error: String(e), loading: false });
      throw e;
    }
  },
  
  remove: async (id: number) => {
    set({ loading: true, error: null });
    try {
      const { removeWatchedFolder } = await import('../hooks/useTauriApi');
      await removeWatchedFolder(id);
      set(state => ({ folders: state.folders.filter(f => f.id !== id), loading: false }));
    } catch (e) {
      set({ error: String(e), loading: false });
      throw e;
    }
  },
  
  startScan: async () => {
    set({ loading: true, error: null });
    try {
      const { startScan } = await import('../hooks/useTauriApi');
      await startScan();
      set({ loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
      throw e;
    }
  },
  
  pauseScan: async () => {
    set({ loading: true, error: null });
    try {
      const { pauseScan } = await import('../hooks/useTauriApi');
      await pauseScan();
      set({ loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
      throw e;
    }
  },
  
  resumeScan: async () => {
    set({ loading: true, error: null });
    try {
      const { resumeScan } = await import('../hooks/useTauriApi');
      await resumeScan();
      set({ loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
      throw e;
    }
  },
}));

// Search Store
interface SearchState {
  query: string;
  mode: 'hybrid' | 'semantic' | 'keyword';
  results: SearchResult[];
  loading: boolean;
  error: string | null;
  setQuery: (query: string) => void;
  setMode: (mode: 'hybrid' | 'semantic' | 'keyword') => void;
  search: () => Promise<void>;
  clear: () => void;
}

export const useSearchStore = create<SearchState>((set, get) => ({
  query: '',
  mode: 'hybrid',
  results: [],
  loading: false,
  error: null,
  
  setQuery: (query: string) => set({ query }),
  
  setMode: (mode: 'hybrid' | 'semantic' | 'keyword') => set({ mode }),
  
  search: async () => {
    const { query, mode } = get();
    if (!query.trim()) return;
    
    set({ loading: true, error: null });
    try {
      const { searchFiles } = await import('../hooks/useTauriApi');
      const results = await searchFiles({ query, mode });
      set({ results, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false, results: [] });
    }
  },
  
  clear: () => set({ results: [], query: '', error: null }),
}));

// ML Pipeline Store
interface MlPipelineState {
  status: MlPipelineStatus | null;
  loading: boolean;
  error: string | null;
  fetchStatus: () => Promise<void>;
  initPipeline: () => Promise<void>;
  embedText: (text: string) => Promise<number[]>;
  reindex: () => Promise<MlReindexResult>;
}

export const useMlPipelineStore = create<MlPipelineState>((set, _get) => ({
  status: null,
  loading: false,
  error: null,
  
  fetchStatus: async () => {
    set({ loading: true, error: null });
    try {
      const { getMlStatus } = await import('../hooks/useTauriApi');
      const status = await getMlStatus();
      set({ status, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },
  
  initPipeline: async () => {
    set({ loading: true, error: null });
    try {
      const { initMlPipeline } = await import('../hooks/useTauriApi');
      const status = await initMlPipeline();
      set({ status, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
      throw e;
    }
  },
  
  embedText: async (text: string) => {
    try {
      const { embedText } = await import('../hooks/useTauriApi');
      return await embedText(text);
    } catch (e) {
      set({ error: String(e) });
      throw e;
    }
  },
  
  reindex: async () => {
    set({ loading: true, error: null });
    try {
      const { reindexWithMl } = await import('../hooks/useTauriApi');
      const result = await reindexWithMl();
      set({ loading: false });
      return result;
    } catch (e) {
      set({ error: String(e), loading: false });
      throw e;
    }
  },
}));

// Settings Store
interface SettingsState {
  settings: Settings | null;
  loading: boolean;
  error: string | null;
  fetch: () => Promise<void>;
  update: (request: Partial<Settings>) => Promise<void>;
}

export const useSettingsStore = create<SettingsState>((set, _get) => ({
  settings: null,
  loading: false,
  error: null,
  
  fetch: async () => {
    set({ loading: true, error: null });
    try {
      const { getSettings } = await import('../hooks/useTauriApi');
      const settings = await getSettings();
      set({ settings, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },
  
  update: async (request: Partial<Settings>) => {
    set({ loading: true, error: null });
    try {
      const { updateSettings } = await import('../hooks/useTauriApi');
      const settings = await updateSettings(request as UpdateSettingsRequest);
      set({ settings, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
      throw e;
    }
  },
}));

// Duplicates Store
interface DuplicatesState {
  groups: DuplicateGroup[];
  loading: boolean;
  error: string | null;
  fetch: (stage?: number) => Promise<void>;
}

export const useDuplicatesStore = create<DuplicatesState>((set, _get) => ({
  groups: [],
  loading: false,
  error: null,
  
  fetch: async (stage?: number) => {
    set({ loading: true, error: null });
    try {
      const { getDuplicates } = await import('../hooks/useTauriApi');
      const groups = await getDuplicates(stage);
      set({ groups, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },
}));

// Storage Store
interface StorageState {
  stats: StorageStats | null;
  loading: boolean;
  error: string | null;
  fetch: () => Promise<void>;
}

export const useStorageStore = create<StorageState>((set, _get) => ({
  stats: null,
  loading: false,
  error: null,
  
  fetch: async () => {
    set({ loading: true, error: null });
    try {
      const { getStorageStats } = await import('../hooks/useTauriApi');
      const stats = await getStorageStats();
      set({ stats, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },
}));

// Clusters Store
interface ClustersState {
  clusters: ClusterInfo[];
  loading: boolean;
  error: string | null;
  fetch: () => Promise<void>;
}

export const useClustersStore = create<ClustersState>((set, _get) => ({
  clusters: [],
  loading: false,
  error: null,
  
  fetch: async () => {
    set({ loading: true, error: null });
    try {
      const { getClusters } = await import('../hooks/useTauriApi');
      const clusters = await getClusters();
      set({ clusters, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },
}));

// History Store
interface HistoryState {
  history: ActionHistoryEntry[];
  loading: boolean;
  error: string | null;
  fetch: (limit?: number) => Promise<void>;
}

export const useHistoryStore = create<HistoryState>((set, _get) => ({
  history: [],
  loading: false,
  error: null,
  
  fetch: async (limit?: number) => {
    set({ loading: true, error: null });
    try {
      const { getActionHistory } = await import('../hooks/useTauriApi');
      const history = await getActionHistory(limit);
      set({ history, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },
}));

// Triage Types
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

// Triage Store
interface TriageState {
  folders: TriageFolder[];
  loading: boolean;
  error: string | null;
  suggestions: TriageSuggestion[];
  suggestionsLoading: boolean;
  fetchFolders: () => Promise<void>;
  fetchSuggestions: (path: string) => Promise<void>;
  execute: (actions: TriageAction[]) => Promise<void>;
}

export const useTriageStore = create<TriageState>((set, _get) => ({
  folders: [],
  loading: false,
  error: null,
  suggestions: [],
  suggestionsLoading: false,
  
  fetchFolders: async () => {
    set({ loading: true, error: null });
    try {
      const { getMessyFolders } = await import('../hooks/useTauriApi');
      const folders = await getMessyFolders();
      set({ folders, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },
  
  fetchSuggestions: async (path: string) => {
    set({ suggestionsLoading: true, error: null });
    try {
      const { getTriageSuggestions } = await import('../hooks/useTauriApi');
      const suggestions = await getTriageSuggestions(path);
      set({ suggestions, suggestionsLoading: false });
    } catch (e) {
      set({ error: String(e), suggestionsLoading: false, suggestions: [] });
    }
  },
  
  execute: async (actions: TriageAction[]) => {
    set({ loading: true, error: null });
    try {
      const { executeTriagePlan } = await import('../hooks/useTauriApi');
      await executeTriagePlan(actions);
      set({ loading: false, suggestions: [] });
    } catch (e) {
      set({ error: String(e), loading: false });
      throw e;
    }
  },
}));

// ----- Index Health & Diagnostics Store -----

interface DiagnosticsState {
  health: IndexHealthReport | null;
  progress: IndexProgressSummary | null;
  filesToResume: FileIndexState[];
  loading: boolean;
  error: string | null;
  optimizeResult: 'idle' | 'ok' | 'error' | null;
  exportResult: 'idle' | 'ok' | 'error' | null;
  bundle: string | null;
  fetch: () => Promise<void>;
  optimize: () => Promise<void>;
  exportBundle: () => Promise<void>;
}

export const useDiagnosticsStore = create<DiagnosticsState>((set, _get) => ({
  health: null,
  progress: null,
  filesToResume: [],
  loading: false,
  error: null,
  optimizeResult: null,
  exportResult: null,
  bundle: null,

  fetch: async () => {
    set({ loading: true, error: null });
    try {
      const { getIndexHealth, getIndexProgress, getFilesToResume } = await import('../hooks/useTauriApi');
      const [health, progress, filesToResume] = await Promise.all([
        getIndexHealth(),
        getIndexProgress(),
        getFilesToResume(),
      ]);
      set({ health, progress, filesToResume, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },

  optimize: async () => {
    set({ optimizeResult: null });
    try {
      const { optimizeDatabase } = await import('../hooks/useTauriApi');
      await optimizeDatabase();
      set({ optimizeResult: 'ok' });
      await _get().fetch();
    } catch (e) {
      set({ optimizeResult: 'error', error: String(e) });
    }
  },

  exportBundle: async () => {
    set({ exportResult: null, bundle: null });
    try {
      const { exportDiagnosticBundle } = await import('../hooks/useTauriApi');
      const bundle = await exportDiagnosticBundle();
      set({ bundle, exportResult: 'ok' });
    } catch (e) {
      set({ exportResult: 'error', error: String(e) });
    }
  },
}));

// ----- File Inspector / Semantic Links Store -----

interface FileInspectorState {
  selectedFile: SearchResult | null;
  links: SemanticLink[];
  recommendations: FolderRecommendation[];
  feedback: Map<number, { action: 'accept' | 'dismiss'; folderPath?: string; confidence?: number }>;
  loading: boolean;
  error: string | null;
  selectFile: (file: SearchResult | null) => void;
  loadLinks: (fileId: number) => Promise<void>;
  loadRecommendations: (fileId: number) => Promise<void>;
  recordFeedback: (fileId: number, action: 'accept' | 'dismiss', folderPath?: string, confidence?: number) => Promise<void>;
  clearSelection: () => void;
}

export const useFileInspectorStore = create<FileInspectorState>((set, _get) => ({
  selectedFile: null,
  links: [],
  recommendations: [],
  feedback: new Map(),
  loading: false,
  error: null,

  selectFile: (file) => set({ selectedFile: file, links: [], recommendations: [], error: null }),

  loadLinks: async (fileId) => {
    set({ loading: true, error: null });
    try {
      const { getSemanticLinksForFile } = await import('../hooks/useTauriApi');
      const links = await getSemanticLinksForFile(fileId);
      set({ links, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false, links: [] });
    }
  },

  loadRecommendations: async (fileId) => {
    set({ loading: true, error: null });
    try {
      const { getFolderRecommendations } = await import('../hooks/useTauriApi');
      const recommendations = await getFolderRecommendations(fileId);
      set({ recommendations: recommendations.slice(0, 3), loading: false });
    } catch (e) {
      set({ error: String(e), loading: false, recommendations: [] });
    }
  },

  recordFeedback: async (fileId, action, folderPath, confidence) => {
    try {
      const { recordUserFeedback } = await import('../hooks/useTauriApi');
      const feedback: UserFeedback = { file_id: fileId, action, folder_path: folderPath, confidence };
      await recordUserFeedback(feedback)
      set(state => {
        const next = new Map(state.feedback)
        next.set(fileId, { action, folderPath, confidence })
        return { feedback: next }
      })
    } catch (e) {
      set({ error: String(e) })
      throw e
    }
  },

  clearSelection: () => set({ selectedFile: null, links: [], recommendations: [], feedback: new Map() }),
}));

// ----- Dry Run / Action Plan Store -----

interface DryRunState {
  mode: 'shortcut' | 'move';
  plan: ActionPlanRequest | null;
  dryRun: DryRunResponse | null;
  executing: boolean;
  error: string | null;
  setMode: (mode: 'shortcut' | 'move') => void;
  setPlan: (operations: ActionOperation[]) => void;
  runDryRun: () => Promise<void>;
  executePlan: () => Promise<void>;
  reset: () => void;
}

export const useDryRunStore = create<DryRunState>((set, _get) => ({
  mode: 'shortcut',
  plan: null,
  dryRun: null,
  executing: false,
  error: null,

  setMode: (mode) => set({ mode }),

  setPlan: (operations) => set({ plan: { operations, mode: _get().mode }, dryRun: null, error: null }),

  runDryRun: async () => {
    const { plan } = _get();
    if (!plan) return;
    set({ executing: true, error: null });
    try {
      const { executeActionPlan } = await import('../hooks/useTauriApi');
      const dryRun = await executeActionPlan(plan, true);
      set({ dryRun, executing: false });
    } catch (e) {
      set({ error: String(e), executing: false, dryRun: null });
    }
  },

  executePlan: async () => {
    const { plan } = _get();
    if (!plan) return;
    set({ executing: true, error: null });
    try {
      const { executeActionPlan } = await import('../hooks/useTauriApi');
      await executeActionPlan(plan, false);
      set({ executing: false });
    } catch (e) {
      set({ error: String(e), executing: false });
    }
  },

  reset: () => set({ mode: 'shortcut', plan: null, dryRun: null, executing: false, error: null }),
}));