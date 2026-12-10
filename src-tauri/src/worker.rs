//! Background worker supervisor with resource governor

use crate::state::{AppState, ScanCommand};
use filemind_scanner::scanner::DiskScanner;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;
use sysinfo::System;
use tauri::{AppHandle, Emitter, Manager};
use tokio::time::{interval_at, Instant};
use tracing::{info, warn};

pub fn spawn_background_worker(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let mut interval = interval_at(
            Instant::now() + Duration::from_secs(15),
            Duration::from_secs(15),
        );
        let mut scan_rx = state.scan_tx.subscribe();
        let _current_scanner: Option<DiskScanner> = None;
        let active_scans = Arc::new(AtomicUsize::new(0));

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

                                // Run scanner asynchronously so the worker loop stays responsive
                                active_scans.fetch_add(1, Ordering::SeqCst);
                                let cancel_flag = Arc::new(AtomicBool::new(false));
                                {
                                    let mut cancels = state.active_root_cancels.lock().await;
                                    cancels.insert(root_id, cancel_flag.clone());
                                }
                                let pause_flag = state.is_paused.clone();
                                let config = state.config.read().await.scanner.clone();
                                let store = state.store.clone();
                                let app_for_scan = app.clone();
                                let active_scans_done = active_scans.clone();
                                tauri::async_runtime::spawn(async move {
                                    let app_for_prog = app_for_scan.clone();
                                    let cancel_for_prog = cancel_flag.clone();
                                    let scanner = DiskScanner::new(store, config)
                                        .with_pause_flag(pause_flag)
                                        .with_cancel_flag(cancel_flag.clone())
                                        .with_progress(Arc::new(move |prog| {
                                            if cancel_for_prog.load(Ordering::Relaxed) {
                                                return;
                                            }
                                            if let Ok(mut st_guard) = app_for_prog
                                                .state::<AppState>()
                                                .scan_state
                                                .try_write()
                                            {
                                                st_guard.files_scanned = prog.files_scanned as u64;
                                                st_guard.bytes_scanned = prog.bytes_scanned;
                                            }
                                            let _ = app_for_prog.emit(
                                                "scan_progress",
                                                serde_json::json!({
                                                    "root_id": root_id,
                                                    "files_scanned": prog.files_scanned,
                                                    "files_total": prog.files_total,
                                                    "bytes_scanned": prog.bytes_scanned,
                                                    "percent": prog.percent,
                                                    "phase": prog.phase,
                                                    "current_path": prog.current_path,
                                                    "errors": prog.errors,
                                                }),
                                            );
                                        }));
                                    let res = scanner.scan_root(root_id, &root_path).await;
                                    let st = app_for_scan.state::<AppState>();
                                    {
                                        let mut cancels = st.active_root_cancels.lock().await;
                                        cancels.remove(&root_id);
                                    }
                                    let was_cancelled = cancel_flag.load(Ordering::Relaxed);
                                    let mut scan_state = st.scan_state.write().await;
                                    let remaining = active_scans_done
                                        .fetch_sub(1, Ordering::SeqCst)
                                        .saturating_sub(1);
                                    let all_done = remaining == 0;
                                    match res {
                                        Ok(summary) => {
                                            scan_state.files_scanned = summary.files_discovered as u64;
                                            scan_state.bytes_scanned = summary.bytes_total;
                                            info!(
                                                "Scan finished for root {}: {} files ({} bytes) in {}ms",
                                                root_id, summary.files_discovered, summary.bytes_total, summary.duration_ms
                                            );
                                            let _ = app_for_scan.emit(
                                                "scan_completed",
                                                serde_json::json!({
                                                    "root_id": root_id,
                                                    "files_discovered": summary.files_discovered,
                                                    "bytes_total": summary.bytes_total,
                                                    "duration_ms": summary.duration_ms,
                                                    "all_done": all_done,
                                                    "cancelled": false,
                                                    "error": serde_json::Value::Null,
                                                }),
                                            );
                                        }
                                        Err(e) => {
                                            if was_cancelled {
                                                info!("Scan cancelled for deleted/stopped root {}", root_id);
                                            } else {
                                                tracing::error!("Scan failed for root {}: {}", root_id, e);
                                            }
                                            let _ = app_for_scan.emit(
                                                "scan_completed",
                                                serde_json::json!({
                                                    "root_id": root_id,
                                                    "files_discovered": 0,
                                                    "bytes_total": 0,
                                                    "duration_ms": 0,
                                                    "all_done": all_done,
                                                    "cancelled": was_cancelled,
                                                    "error": if was_cancelled { serde_json::Value::Null } else { serde_json::Value::String(e.to_string()) },
                                                }),
                                            );
                                        }
                                    }
                                    if all_done {
                                        scan_state.is_scanning = false;
                                        st.is_paused.store(false, Ordering::SeqCst);
                                    }
                                });
                            }
                            ScanCommand::Pause => {
                                info!("Pausing scan");
                                state.is_paused.store(true, Ordering::SeqCst);
                                let _ = app.emit("scan_paused", serde_json::json!({ "paused": true }));
                            }
                            ScanCommand::Resume => {
                                info!("Resuming scan");
                                state.is_paused.store(false, Ordering::SeqCst);
                                let mut scan_state = state.scan_state.write().await;
                                scan_state.is_scanning = true;
                                let _ = app.emit("scan_resumed", serde_json::json!({ "paused": false }));
                            }
                            ScanCommand::Stop => {
                                info!("Stopping scan");
                                state.is_paused.store(false, Ordering::SeqCst);
                                let cancels = state.active_root_cancels.lock().await;
                                for flag in cancels.values() {
                                    flag.store(true, Ordering::SeqCst);
                                }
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
    let (usage_percent, current_rss_mb) = tokio::task::spawn_blocking(|| {
        let mut sys = System::new();
        sys.refresh_memory();

        let total_mem = sys.total_memory();
        let used_mem = sys.used_memory();
        let usage_percent = (used_mem as f64 / total_mem.max(1) as f64) * 100.0;

        let current_rss_mb = sysinfo::get_current_pid()
            .ok()
            .and_then(|pid| {
                sys.refresh_process(pid);
                sys.process(pid).map(|p| p.memory() / 1024 / 1024)
            })
            .unwrap_or(0);

        (usage_percent, current_rss_mb)
    })
    .await?;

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
