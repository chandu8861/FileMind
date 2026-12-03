//! FileMind - Tauri 2.x Desktop Entry Point

use filemind_core::{Config, PortablePaths};
use filemind_store::Store;

mod commands;
mod state;
mod worker;

use state::AppState;

fn detect_portable_mode() -> bool {
    // Check for portable.flag file next to executable
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(parent) = exe_path.parent() {
            let flag_path = parent.join("portable.flag");
            // Only activate if portable.flag exists AND is a file (not a directory)
            // NEVER auto-create on first run
            if flag_path.is_file() {
                return true;
            }
        }
    }
    // Check for --portable CLI flag
    std::env::args().any(|arg| arg == "--portable")
}

pub fn run() {
    // Initialize tracing
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    // Detect portable mode
    let portable = detect_portable_mode();
    let paths = PortablePaths::resolve(portable);

    // Ensure data directories exist
    std::fs::create_dir_all(&paths.data_dir).expect("Failed to create data directory");
    std::fs::create_dir_all(&paths.models_dir).expect("Failed to create models directory");

    // Load or create config
    let config = Config::load_or_default(&paths.config_path);

    // Initialize database store
    let store =
        Store::new(&paths.db_path, config.clone()).expect("Failed to initialize database store");

    // Build Tauri app
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::new(store, config, paths))
        .invoke_handler(tauri::generate_handler![
            commands::get_watched_folders,
            commands::add_watched_folder,
            commands::remove_watched_folder,
            commands::start_scan,
            commands::pause_scan,
            commands::resume_scan,
            commands::search_files,
            commands::get_duplicates,
            commands::get_storage_stats,
            commands::get_clusters,
            commands::get_folder_recommendations,
            commands::record_user_feedback,
            commands::get_messy_folders,
            commands::get_triage_suggestions,
            commands::execute_triage_plan,
            commands::execute_action_plan,
            commands::rollback_action,
            commands::get_action_history,
            commands::get_settings,
            commands::update_settings,
            commands::get_ml_status,
            commands::init_ml_pipeline,
            commands::embed_text,
            commands::reindex_with_ml,
            // Diagnostics commands
            commands::get_index_health,
            commands::get_index_progress,
            commands::get_files_to_resume,
            commands::optimize_database,
            commands::export_diagnostic_bundle,
            // Virtual folders / shortcuts
            commands::get_virtual_folders,
            commands::create_virtual_folder,
            commands::create_shortcut,
            commands::update_virtual_folder,
            commands::delete_virtual_folder,
            commands::resolve_shortcut,
            // Semantic links (A-MEM)
            commands::create_semantic_link,
            commands::get_semantic_links_from,
            commands::get_semantic_links_to,
            commands::get_semantic_links_for_file,
            commands::get_semantic_links_by_type,
            commands::delete_semantic_link,
            // Co-access edges (A-MEM)
            commands::record_co_access,
            commands::get_top_co_accessed,
            commands::get_co_access_edges,
            commands::get_co_access_edge,
        ])
        .setup(|app| {
            // Start background worker
            worker::spawn_background_worker(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

fn main() {
    run();
}
