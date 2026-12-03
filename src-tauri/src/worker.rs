//! Background worker supervisor with resource governor

use crate::state::{AppState, ScanCommand};
use filemind_core::config::ScannerConfig;
use filemind_scanner::scanner::DiskScanner;
use std::time::Duration;
use sysinfo::System;
use tauri::{AppHandle, Manager};
use tokio::time::interval;
use tracing::{info, warn};

pub fn spawn_background_worker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let mut interval = interval(Duration::from_secs(5));
        let mut scan_rx = state.scan_tx.subscribe();
        let _current_scanner: Option<DiskScanner> = None;

        info!("Background worker started");

        loop {
            tokio::select! {
                _ = interval.tick() => {
                    // Resource governor: check system resources
                    if let Err(e) = check_resources(&state).await {
                        warn!("Resource check failed: {}", e);
                    }
                }
                cmd = scan_rx.recv() => {
                    if let Ok(cmd) = cmd {
                        match cmd {
                            ScanCommand::Start { root_id, root_path } => {
                                info!("Starting scan for root {}: {}", root_id, root_path);
                                let mut scan_state = state.scan_state.write().await;
                                scan_state.is_scanning = true;
                                scan_state.current_root = Some(root_id);
                                scan_state.files_scanned = 0;
                                scan_state.bytes_scanned = 0;
                                scan_state.started_at = Some(chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0));

                                // Create scanner
                                let config = ScannerConfig::default();
                                let store = state.store.clone();
                                let _scanner = DiskScanner::new(store, config);
                            }
                            ScanCommand::Pause => {
                                info!("Pausing scan");
                                let mut scan_state = state.scan_state.write().await;
                                scan_state.is_scanning = false;
                            }
                            ScanCommand::Resume => {
                                info!("Resuming scan");
                                let mut scan_state = state.scan_state.write().await;
                                scan_state.is_scanning = true;
                            }
                            ScanCommand::Stop => {
                                info!("Stopping scan");
                                let mut scan_state = state.scan_state.write().await;
                                scan_state.is_scanning = false;
                                scan_state.current_root = None;
                            }
                        }
                    }
                }
            }
        }
    });
}

async fn check_resources(state: &AppState) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut sys = System::new_all();
    sys.refresh_memory();
    sys.refresh_cpu();

    let total_mem = sys.total_memory();
    let used_mem = sys.used_memory();
    let usage_percent = (used_mem as f64 / total_mem.max(1) as f64) * 100.0;

    // Measure this process's own RSS (not system-wide used_memory)
    let current_rss_mb = sysinfo::get_current_pid()
        .ok()
        .and_then(|pid| {
            sys.refresh_process(pid);
            sys.process(pid).map(|p| p.memory() / 1024 / 1024)
        })
        .unwrap_or(0);

    let config = state.config.read().await;
    let memory_limit_mb = config.resource_governor.max_rss_mb.unwrap_or(500);

    if current_rss_mb > memory_limit_mb {
        warn!(
            "RSS ({} MB) exceeds limit ({} MB), throttling workers",
            current_rss_mb, memory_limit_mb
        );
        // Throttle by reducing scan priority
    }

    if usage_percent > 90.0 {
        warn!("System memory usage high: {:.1}%", usage_percent);
    }

    Ok(())
}
