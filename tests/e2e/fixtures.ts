import { test as base, expect } from '@playwright/test';

/**
 * Shared E2E fixture that mocks the Tauri IPC bridge.
 *
 * The real FileMind backend is a Rust/Tauri process; for fast, deterministic,
 * CI-friendly UI tests we run the plain Vite dev server and replace
 * `window.__TAURI_INTERNALS__.invoke` with an in-memory mock. Every
 * `#[tauri::command]` the frontend calls (see `src/hooks/useTauriApi.ts`) is
 * answered with a type-correct payload so the React views render their real
 * empty / default states.
 *
 * The mock is stateful for watched folders (add/remove) so the corresponding
 * spec can exercise the full add → list → remove flow.
 */

function installTauriMock() {
  // In-memory state shared across invokes within a single page session.
  const state: {
    folders: Array<Record<string, unknown>>;
    settings: Record<string, unknown>;
    nextFolderId: number;
  } = {
    folders: [],
    settings: {
      model_profile: 'standard',
      ocr_enabled: false,
      local_llm_endpoint: '',
      excluded_folders: [],
      portable_mode: true,
    },
    nextFolderId: 1,
  };

  const emptyStorageStats = {
    total_size: 0,
    file_count: 0,
    folder_count: 0,
    largest_files: [],
    largest_folders: [],
    extension_breakdown: [],
    reclaimable_space: 0,
  };

  const handler = (cmd: string, args: Record<string, unknown>) => {
    switch (cmd) {
      // ---- Watched folders (stateful) ----
      case 'get_watched_folders':
        // Return a copy so the store never shares the live mock array (sharing it
        // would let a later add push mutate the store's state behind its back).
        return state.folders.map((f) => ({ ...f }));
      case 'list_user_folders':
        // Mock user folders for testing
        return [
          { name: 'Desktop', path: 'C:\\Users\\Test\\Desktop', is_drive: false, parent_path: 'C:\\Users\\Test' },
          { name: 'Documents', path: 'C:\\Users\\Test\\Documents', is_drive: false, parent_path: 'C:\\Users\\Test' },
          { name: 'Downloads', path: 'C:\\Users\\Test\\Downloads', is_drive: false, parent_path: 'C:\\Users\\Test' },
          { name: 'C Drive', path: 'C:\\', is_drive: true, parent_path: undefined },
        ];
      case 'add_watched_folder': {
        const folder = {
          id: state.nextFolderId++,
          path: String(args.path ?? ''),
          label: args.label ? String(args.label) : undefined,
          enabled: true,
          total_size: 0,
          file_count: 0,
        };
        state.folders.push(folder);
        return { ...folder };
      }
      case 'update_watched_folder': {
        const idx = state.folders.findIndex((f) => f.id === args.id);
        if (idx >= 0) {
          state.folders[idx] = {
            ...state.folders[idx],
            path: String(args.path ?? state.folders[idx].path),
            label: args.label ? String(args.label) : undefined,
          };
          return { ...state.folders[idx] };
        }
        return null;
      }
      case 'pick_folder_dialog':
        return 'C:\\Users\\Test\\Documents';
      case 'remove_watched_folder':
        state.folders = state.folders.filter((f) => f.id !== args.id);
        return null;
      case 'start_scan':
      case 'pause_scan':
      case 'resume_scan':
        return null;

      // ---- Search ----
      case 'search_files':
        return [];

      // ---- Duplicates / Storage / Clusters / History ----
      case 'get_duplicates':
        return [];
      case 'get_storage_stats':
        return emptyStorageStats;
      case 'get_clusters':
        return [];
      case 'get_cluster_files':
        return [];
      case 'create_sample_playground':
        return {
          folder_id: 99,
          folder_path: 'C:\\Temp\\FileMind_Sample_Playground',
          files_created: 7,
          files_indexed: 7,
          clusters_created: 3,
        };
      case 'run_playground_e2e_check':
        return {
          folder_path: String(args.folderPath ?? ''),
          all_passed: true,
          checks: [],
          total_duration_ms: 10,
        };
      case 'cleanup_sample_playground':
        return undefined;
      case 'clear_smart_folders_data':
        return undefined;
      case 'delete_clusters':
        return Array.isArray(args.ids) ? args.ids.length : 0;
      case 'create_smart_folders_with_params':
        return [];
      case 'get_action_history':
        return [];

      // ---- Actions / Dry run ----
      case 'execute_action_plan': {
        const plan = (args.plan ?? {}) as { operations?: unknown[] };
        const ops = Array.isArray(plan.operations) ? plan.operations : [];
        return {
          tx_id: 'mock-tx-0001',
          operations: ops,
          affected_files: ops.length,
          reclaimed_space: 0,
          warnings: [],
        };
      }
      case 'rollback_action':
        return null;

      // ---- Settings ----
      case 'get_settings':
        return state.settings;
      case 'update_settings':
        state.settings = { ...state.settings, ...(args.request as Record<string, unknown>) };
        return state.settings;

      // ---- ML pipeline ----
      case 'get_ml_status':
        return {
          initialized: false,
          model_profile: 'standard',
          embedding_dim: 384,
          status: 'not_initialized',
        };
      case 'init_ml_pipeline':
        return {
          initialized: true,
          model_profile: 'standard',
          embedding_dim: 384,
          status: 'healthy',
          engine: 'standard-int8-onnx',
          engine_status: 'ready',
        };
      case 'embed_text':
        return [0, 0, 0];
      case 'reindex_with_ml':
        return {
          files_processed: 0,
          chunks_embedded: 0,
          duplicates_found: 0,
          clusters_created: 0,
          duration_ms: 0,
        };

      // ---- Triage ----
      case 'get_messy_folders':
        return [];
      case 'get_triage_suggestions':
        return [];
      case 'execute_triage_plan':
        return null;

      // ---- Index health / diagnostics ----
      case 'get_index_health':
        return {
          db_size_bytes: 0,
          file_count: 0,
          chunk_count: 0,
          vector_count: 0,
          fts_size: 0,
          orphan_chunks: 0,
          integrity_ok: true,
          ml_engine_status: 'unavailable',
        };
      case 'get_index_progress':
        return {
          total_files: 0,
          discovered: 0,
          extracting: 0,
          embedding: 0,
          indexed: 0,
          error: 0,
        };
      case 'get_files_to_resume':
        return [];
      case 'optimize_database':
        return null;
      case 'export_diagnostic_bundle':
        return '{}';

      // ---- Semantic links / recommendations / feedback ----
      case 'get_semantic_links_for_file':
        return [];
      case 'get_folder_recommendations':
        return [];
      case 'record_user_feedback':
        return {
          recorded: true,
          file_id: args.file_id,
          action: args.action,
        };

      default:
        return null;
    }
  };

  const internals = {
    invoke: (cmd: string, args?: Record<string, unknown>) =>
      Promise.resolve(handler(cmd, args ?? {})),
    transformCallback: (cb: (...a: unknown[]) => unknown) => {
      const id = Math.floor(Math.random() * 1_000_000);
      (window as unknown as Record<string, unknown>)[`_${id}`] = cb;
      return id;
    },
  };

  (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = internals;
}

export const test = base.extend({
  page: async ({ page }, use) => {
    await page.addInitScript(installTauriMock);
    await use(page);
  },
});

export { expect };