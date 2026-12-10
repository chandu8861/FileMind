//! FileMind - Tauri 2.x Desktop Entry Point

use filemind_core::{Config, PortablePaths};
use filemind_store::Store;

mod commands;
mod explorer_integration;
mod state;
mod worker;

use explorer_integration::parse_deep_action;
use state::AppState;
use tauri::{Emitter, Manager};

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

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize tracing (suppress noisy third-party lopdf object-stream parse spam)
    let env_filter =
        tracing_subscriber::EnvFilter::from_default_env().add_directive("lopdf=off".parse()?);
    tracing_subscriber::fmt().with_env_filter(env_filter).init();

    // Parse any deep action from CLI args (for single-instance routing)
    let args: Vec<String> = std::env::args().collect();
    let startup_deep_action = parse_deep_action(&args);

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

    let app_state = AppState::new(store, config, paths);
    if let Some(action) = startup_deep_action {
        if let Ok(mut guard) = app_state.startup_deep_action.try_lock() {
            *guard = Some(action);
        }
    }

    // Build Tauri app
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // Handle second instance launch from Explorer context menu
            if let Some(payload) = parse_deep_action(&args) {
                let handle = app.app_handle();
                let state = handle.state::<AppState>();
                let action_arc = state.startup_deep_action.clone();
                let payload_for_store = payload.clone();
                let payload_for_emit = payload;
                let handle_clone = handle.clone();
                tauri::async_runtime::spawn(async move {
                    *action_arc.lock().await = Some(payload_for_store);
                    // Emit event to frontend
                    let _ = handle_clone.emit("filemind://deep-action", payload_for_emit);
                });
            }
            // Focus main window
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_focus();
                let _ = window.unminimize();
                let _ = window.show();
            }
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_shortcut("ctrl+shift+space")?
                .with_handler(|app, shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed
                        && shortcut.matches(
                            tauri_plugin_global_shortcut::Modifiers::CONTROL
                                | tauri_plugin_global_shortcut::Modifiers::SHIFT,
                            tauri_plugin_global_shortcut::Code::Space,
                        )
                    {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = if window.is_visible().unwrap_or(false) {
                                window.hide()
                            } else {
                                let _ = window.show();
                                window.set_focus()
                            };
                        }
                    }
                })
                .build(),
        )
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            commands::get_watched_folders,
            commands::add_watched_folder,
            commands::update_watched_folder,
            commands::remove_watched_folder,
            commands::pick_folder_dialog,
            commands::start_scan,
            commands::pause_scan,
            commands::resume_scan,
            commands::get_scan_status,
            commands::search_files,
            commands::get_duplicates,
            commands::get_storage_stats,
            commands::get_clusters,
            commands::get_cluster_files,
            commands::clear_smart_folders_data,
            commands::delete_clusters,
            commands::create_smart_folders_with_params,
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
            // Explorer integration commands
            commands::get_explorer_integration_status,
            commands::set_explorer_integration,
            commands::consume_pending_deep_action,
            commands::list_directory_contents,
            commands::search_filesystem,
            // User folders for Watched Folders dropdown
            commands::list_user_folders,
            // Sample Playground & E2E self-check
            commands::create_sample_playground,
            commands::run_playground_e2e_check,
            commands::cleanup_sample_playground,
        ])
        .setup(move |app| {
            // Initialize system tray
            use tauri::menu::{Menu, MenuItem};
            use tauri::tray::TrayIconBuilder;

            let show_item = MenuItem::with_id(app, "show", "Show FileMind", true, None::<&str>)?;
            let hide_item = MenuItem::with_id(app, "hide", "Hide FileMind", true, None::<&str>)?;
            let search_item =
                MenuItem::with_id(app, "quick_search", "Quick Search", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &hide_item, &search_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new().menu(&menu);
            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "hide" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.hide();
                        }
                    }
                    "quick_search" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                            let _ = window.emit(
                                "filemind://deep-action",
                                serde_json::json!({
                                    "action": "search_folder",
                                    "path": ""
                                }),
                            );
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .build(app)?;

            // Start background worker
            worker::spawn_background_worker(app.handle().clone());

            // Auto-initialize ML pipeline in the background on startup
            let app_for_ml = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let st = app_for_ml.state::<AppState>();
                match st.init_ml_pipeline().await {
                    Ok(()) => tracing::info!("ML pipeline auto-initialized on startup"),
                    Err(e) => tracing::warn!("ML pipeline startup auto-init skipped/failed: {}", e),
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
    Ok(())
}

fn main() {
    run().expect("Failed to run application");
}
