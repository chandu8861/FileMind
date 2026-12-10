//! Tauri IPC command handlers

use crate::state::AppState;
use filemind_core::models::{File, FileCategory};
use filemind_extract::{ChunkMetadata, ChunkType, DocumentChunk};
use filemind_ml::classification::{ClassificationLayer, Classifier};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use tauri::State;

#[derive(Debug, Serialize, Deserialize)]
pub struct WatchedFolderResponse {
    pub id: i64,
    pub path: String,
    pub label: Option<String>,
    pub enabled: bool,
    pub last_scan_at: Option<i64>,
    pub total_size: i64,
    pub file_count: i64,
}

#[tauri::command]
pub async fn get_watched_folders(
    state: State<'_, AppState>,
) -> Result<Vec<WatchedFolderResponse>, String> {
    let roots = state.store.get_roots().await.map_err(|e| e.to_string())?;
    let mut results = Vec::new();
    for root in roots {
        // Get files for this root
        let files = state
            .store
            .get_files_by_root(root.id)
            .await
            .map_err(|e| e.to_string())?;
        let total_size: i64 = files.iter().map(|f| f.size_bytes).sum();
        let file_count = files.len() as i64;
        results.push(WatchedFolderResponse {
            id: root.id,
            path: root.abs_path,
            label: root.label,
            enabled: root.enabled != 0,
            last_scan_at: root.last_scan_at,
            total_size,
            file_count,
        });
    }
    Ok(results)
}

#[tauri::command]
pub async fn add_watched_folder(
    state: State<'_, AppState>,
    path: String,
    label: Option<String>,
) -> Result<WatchedFolderResponse, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Folder path cannot be empty".to_string());
    }
    let dir_path = Path::new(trimmed);
    if !dir_path.exists() {
        return Err(format!("Folder path does not exist: {}", trimmed));
    }
    if !dir_path.is_dir() {
        return Err(format!("Path is not a directory: {}", trimmed));
    }
    let root = state
        .store
        .add_root(trimmed, label.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    Ok(WatchedFolderResponse {
        id: root.id,
        path: root.abs_path,
        label: root.label,
        enabled: root.enabled != 0,
        last_scan_at: root.last_scan_at,
        total_size: 0,
        file_count: 0,
    })
}

#[tauri::command]
pub async fn update_watched_folder(
    state: State<'_, AppState>,
    id: i64,
    path: String,
    label: Option<String>,
) -> Result<WatchedFolderResponse, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Folder path cannot be empty".to_string());
    }
    let dir_path = Path::new(trimmed);
    if !dir_path.exists() {
        return Err(format!("Folder path does not exist: {}", trimmed));
    }
    if !dir_path.is_dir() {
        return Err(format!("Path is not a directory: {}", trimmed));
    }
    let clean_label = label
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let root = state
        .store
        .update_root(id, trimmed, clean_label.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    let files = state.store.get_files_by_root(id).await.unwrap_or_default();
    let total_size: i64 = files.iter().map(|f| f.size_bytes).sum();
    Ok(WatchedFolderResponse {
        id: root.id,
        path: root.abs_path,
        label: root.label,
        enabled: root.enabled != 0,
        last_scan_at: root.last_scan_at,
        total_size,
        file_count: files.len() as i64,
    })
}

#[tauri::command]
pub async fn pick_folder_dialog(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tokio::task::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
        .await
        .map_err(|e| e.to_string())?;
    Ok(picked.map(|p| p.to_string()))
}

#[tauri::command]
pub async fn remove_watched_folder(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> Result<(), String> {
    use tauri::Emitter;
    // Cancel any active scan for this root first
    {
        let cancels = state.active_root_cancels.lock().await;
        if let Some(flag) = cancels.get(&id) {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    state
        .store
        .remove_root(id)
        .await
        .map_err(|e| e.to_string())?;

    // If no active roots remain, reset scan/pause state cleanly
    let remaining_roots = state.store.get_roots().await.unwrap_or_default();
    if remaining_roots.is_empty() {
        state
            .is_paused
            .store(false, std::sync::atomic::Ordering::SeqCst);
        let mut scan_state = state.scan_state.write().await;
        scan_state.is_scanning = false;
        scan_state.current_root = None;
        let _ = app.emit(
            "scan_completed",
            serde_json::json!({
                "root_id": id,
                "files_discovered": 0,
                "bytes_total": 0,
                "duration_ms": 0,
                "all_done": true,
                "cancelled": true,
                "error": serde_json::Value::Null,
            }),
        );
    }

    Ok(())
}

use crate::state::ScanCommand;

#[tauri::command]
pub async fn start_scan(state: State<'_, AppState>) -> Result<(), String> {
    let roots: Vec<_> = state
        .store
        .get_roots()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|r| r.enabled != 0)
        .collect();
    if roots.is_empty() {
        return Err("No watched folders to scan. Add a folder first.".to_string());
    }
    {
        let mut scan_state = state.scan_state.write().await;
        if scan_state.is_scanning {
            return Err("A scan is already in progress.".to_string());
        }
        scan_state.is_scanning = true;
        scan_state.files_scanned = 0;
        scan_state.bytes_scanned = 0;
        scan_state.started_at = Some(chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0));
    }
    state
        .is_paused
        .store(false, std::sync::atomic::Ordering::SeqCst);
    for root in roots {
        if let Err(e) = state.scan_tx.send(ScanCommand::Start {
            root_id: root.id,
            root_path: root.abs_path,
        }) {
            state.scan_state.write().await.is_scanning = false;
            return Err(e.to_string());
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn pause_scan(state: State<'_, AppState>) -> Result<(), String> {
    if !state.scan_state.read().await.is_scanning {
        return Err("No active scan to pause.".to_string());
    }
    state
        .scan_tx
        .send(ScanCommand::Pause)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn resume_scan(state: State<'_, AppState>) -> Result<(), String> {
    let roots = state.store.get_roots().await.map_err(|e| e.to_string())?;
    if roots.iter().all(|r| r.enabled == 0) {
        return Err("No watched folders to resume.".to_string());
    }
    if !state.is_paused.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("No paused scan to resume.".to_string());
    }
    state
        .scan_tx
        .send(ScanCommand::Resume)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ScanStatusResponse {
    pub is_scanning: bool,
    pub is_paused: bool,
    pub current_root: Option<i64>,
    pub files_scanned: u64,
    pub bytes_scanned: u64,
}

#[tauri::command]
pub async fn get_scan_status(state: State<'_, AppState>) -> Result<ScanStatusResponse, String> {
    let scan_state = state.scan_state.read().await;
    Ok(ScanStatusResponse {
        is_scanning: scan_state.is_scanning,
        is_paused: state.is_paused.load(std::sync::atomic::Ordering::SeqCst),
        current_root: scan_state.current_root,
        files_scanned: scan_state.files_scanned,
        bytes_scanned: scan_state.bytes_scanned,
    })
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SearchRequest {
    pub query: String,
    pub mode: Option<String>,  // "hybrid" | "semantic" | "keyword"
    pub scope: Option<String>, // "watched" | "pc"
    pub filters: Option<SearchFilters>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct SearchFilters {
    pub extensions: Option<Vec<String>>,
    pub size_min: Option<i64>,
    pub size_max: Option<i64>,
    pub date_from: Option<i64>,
    pub date_to: Option<i64>,
    pub folder: Option<String>,
    pub tags: Option<Vec<String>>,
}

/// Apply search filters to a file
fn apply_filters(file: &filemind_core::models::File, filters: &SearchFilters) -> bool {
    // Extension filter
    if let Some(exts) = &filters.extensions {
        if let Some(ext) = &file.extension {
            if !exts.iter().any(|e| e.eq_ignore_ascii_case(ext)) {
                return false;
            }
        } else {
            return false;
        }
    }

    // Size filters
    if let Some(min) = filters.size_min {
        if file.size_bytes < min {
            return false;
        }
    }
    if let Some(max) = filters.size_max {
        if file.size_bytes > max {
            return false;
        }
    }

    // Date filters
    if let Some(from) = filters.date_from {
        if file.mtime_ns < from {
            return false;
        }
    }
    if let Some(to) = filters.date_to {
        if file.mtime_ns > to {
            return false;
        }
    }

    // Folder filter
    if let Some(folder) = &filters.folder {
        if !file
            .abs_path
            .to_lowercase()
            .contains(&folder.to_lowercase())
        {
            return false;
        }
    }

    // Tag filter would require fetching tags - skip for now
    // if let Some(tags) = &filters.tags {
    //     // TODO: fetch and check tags
    // }

    true
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SearchResult {
    pub file_id: i64,
    pub path: String,
    pub name: String,
    pub size: i64,
    pub extension: Option<String>,
    pub modified: i64,
    pub category: Option<String>,
    pub tags: Vec<String>,
    pub summary: Option<String>,
    pub score: f32,
    pub snippet: Option<String>,
    pub is_duplicate: bool,
}

/// Search files with hybrid/semantic/keyword modes
#[tauri::command]
pub async fn search_files(
    state: State<'_, AppState>,
    request: SearchRequest,
) -> Result<Vec<SearchResult>, String> {
    let mode = request.mode.as_deref().unwrap_or("hybrid");
    let scope = request.scope.as_deref().unwrap_or("watched");
    let limit = request.limit.unwrap_or(50);

    // Parse inline filters from query
    let (clean_query, inline_filters) = parse_inline_filters(&request.query);
    let mut filters = request.filters.unwrap_or_default();
    merge_inline_filters(&mut filters, inline_filters);

    let mut results = if clean_query.trim().is_empty() {
        let has_filters = filters.extensions.is_some()
            || filters.size_min.is_some()
            || filters.size_max.is_some()
            || filters.date_from.is_some()
            || filters.date_to.is_some()
            || filters.folder.is_some()
            || filters.tags.is_some();
        if !has_filters {
            return Ok(Vec::new());
        }
        let store = &state.store;
        let all_files = store.get_all_files().await.map_err(|e| e.to_string())?;
        let mut filter_results = Vec::new();
        for file in all_files {
            if !apply_filters(&file, &filters) {
                continue;
            }
            let tags = store.get_file_tags(file.id).await.unwrap_or_default();
            let snippet = generate_snippet(&file, "");
            let is_duplicate = check_duplicate(store, file.id).await.unwrap_or(false);
            filter_results.push(SearchResult {
                file_id: file.id,
                path: file.abs_path,
                name: file.filename,
                size: file.size_bytes,
                extension: file.extension,
                modified: file.mtime_ns,
                category: file.primary_category,
                tags,
                summary: file.extractive_summary,
                score: 1.0,
                snippet,
                is_duplicate,
            });
            if filter_results.len() >= limit {
                break;
            }
        }
        filter_results
    } else {
        match mode {
            "semantic" => search_semantic(&state, &clean_query, limit, &filters).await?,
            "keyword" => search_keyword(&state, &clean_query, limit, &filters).await?,
            _ => search_hybrid(&state, &clean_query, limit, &filters).await?,
        }
    };

    if matches!(scope, "pc" | "all") && mode != "semantic" {
        let fs_results = run_filesystem_search(&state.store, &request.query, None, limit).await?;
        let mut seen: std::collections::HashSet<String> =
            results.iter().map(|r| r.path.to_lowercase()).collect();
        for item in fs_results {
            if seen.insert(item.path.to_lowercase()) {
                results.push(item);
                if results.len() >= limit {
                    break;
                }
            }
        }
    }

    Ok(results)
}

/// Parse inline search operators from query string
/// Supported: ext:pdf, size:>10mb, size:<5kb, date:>2024-01-01, date:<2024-12-31, folder:Documents, tag:important
fn parse_inline_filters(query: &str) -> (String, SearchFilters) {
    let mut filters = SearchFilters::default();
    let mut clean_parts = Vec::new();

    for part in query.split_whitespace() {
        if let Some((key, value)) = part.split_once(':') {
            match key.to_lowercase().as_str() {
                "ext" | "extension" => {
                    if let Some(ext) = filters.extensions.as_mut() {
                        ext.push(value.to_lowercase());
                    } else {
                        filters.extensions = Some(vec![value.to_lowercase()]);
                    }
                }
                "size" => {
                    if let Some(stripped) = value.strip_prefix('>') {
                        if let Ok(bytes) = parse_size(stripped) {
                            filters.size_min = Some(bytes);
                        }
                    } else if let Some(stripped) = value.strip_prefix('<') {
                        if let Ok(bytes) = parse_size(stripped) {
                            filters.size_max = Some(bytes);
                        }
                    } else if let Ok(bytes) = parse_size(value) {
                        filters.size_min = Some(bytes);
                        filters.size_max = Some(bytes);
                    }
                }
                "date" | "after" | "before" => {
                    if value.starts_with('>') || key == "after" {
                        let date_str = value.strip_prefix('>').unwrap_or(value);
                        if let Ok(timestamp) = parse_date(date_str) {
                            filters.date_from = Some(timestamp);
                        }
                    } else if value.starts_with('<') || key == "before" {
                        let date_str = value.strip_prefix('<').unwrap_or(value);
                        if let Ok(timestamp) = parse_date(date_str) {
                            filters.date_to = Some(timestamp);
                        }
                    }
                }
                "folder" | "path" => {
                    filters.folder = Some(value.to_string());
                }
                "tag" | "tags" => {
                    if let Some(tags) = filters.tags.as_mut() {
                        tags.push(value.to_string());
                    } else {
                        filters.tags = Some(vec![value.to_string()]);
                    }
                }
                _ => {
                    clean_parts.push(part);
                }
            }
        } else {
            clean_parts.push(part);
        }
    }

    (clean_parts.join(" "), filters)
}

/// Merge inline filters into existing filters (inline takes precedence)
fn merge_inline_filters(existing: &mut SearchFilters, inline: SearchFilters) {
    if inline.extensions.is_some() {
        existing.extensions = inline.extensions;
    }
    if inline.size_min.is_some() {
        existing.size_min = inline.size_min;
    }
    if inline.size_max.is_some() {
        existing.size_max = inline.size_max;
    }
    if inline.date_from.is_some() {
        existing.date_from = inline.date_from;
    }
    if inline.date_to.is_some() {
        existing.date_to = inline.date_to;
    }
    if inline.folder.is_some() {
        existing.folder = inline.folder;
    }
    if inline.tags.is_some() {
        existing.tags = inline.tags;
    }
}

/// Parse size string like "10mb", "5kb", "1gb" to bytes
fn parse_size(s: &str) -> Result<i64, String> {
    let s = s.to_lowercase();
    let (num_str, unit) = if s.ends_with("kb") {
        (&s[..s.len() - 2], 1024)
    } else if s.ends_with("mb") {
        (&s[..s.len() - 2], 1024 * 1024)
    } else if s.ends_with("gb") {
        (&s[..s.len() - 2], 1024 * 1024 * 1024)
    } else if s.ends_with('b') {
        (&s[..s.len() - 1], 1)
    } else {
        (s.as_str(), 1)
    };
    num_str
        .parse::<f64>()
        .map(|n| (n * unit as f64) as i64)
        .map_err(|_| format!("Invalid size: {}", s))
}

/// Parse date string like "2024-01-01" to timestamp (millis)
fn parse_date(s: &str) -> Result<i64, String> {
    use chrono::{NaiveDate, TimeZone, Utc};
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map(|d| {
            Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap())
                .timestamp_millis()
        })
        .map_err(|_| format!("Invalid date: {}", s))
}

/// Semantic search using ML embeddings
async fn search_semantic(
    state: &AppState,
    query: &str,
    limit: usize,
    filters: &SearchFilters,
) -> Result<Vec<SearchResult>, String> {
    // Initialize ML pipeline if needed
    let pipeline = state.get_ml_pipeline().await?;

    // Embed the query
    let query_embedding = pipeline
        .embed_text(query)
        .await
        .map_err(|e| e.to_string())?;

    // Search using vector similarity
    let store = &state.store;
    let results = store
        .search_vectors(&query_embedding, limit * 3) // Get more to allow filtering
        .await
        .map_err(|e| e.to_string())?;

    // Convert to search results with filtering
    let mut search_results = Vec::new();
    for (file_id, score) in results {
        if let Some(file) = store.get_file(file_id).await.map_err(|e| e.to_string())? {
            if !apply_filters(&file, filters) {
                continue;
            }
            let tags = store
                .get_file_tags(file_id)
                .await
                .map_err(|e| e.to_string())?;
            let snippet = generate_snippet(&file, query);
            let is_duplicate = check_duplicate(store, file_id).await.unwrap_or(false);
            search_results.push(SearchResult {
                file_id: file.id,
                path: file.abs_path,
                name: file.filename,
                size: file.size_bytes,
                extension: file.extension,
                modified: file.mtime_ns,
                category: file.primary_category,
                tags,
                summary: file.extractive_summary,
                score,
                snippet,
                is_duplicate,
            });
            if search_results.len() >= limit {
                break;
            }
        }
    }

    Ok(search_results)
}

/// Keyword search using FTS5
async fn search_keyword(
    state: &AppState,
    query: &str,
    limit: usize,
    filters: &SearchFilters,
) -> Result<Vec<SearchResult>, String> {
    let store = &state.store;
    let results = match store.search_keyword(query, limit * 3).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("Keyword search failed, returning empty results: {}", e);
            Vec::new()
        }
    };

    let mut search_results = Vec::new();
    for file in results {
        if !apply_filters(&file, filters) {
            continue;
        }
        let tags = store
            .get_file_tags(file.id)
            .await
            .map_err(|e| e.to_string())?;
        let snippet = generate_snippet(&file, query);
        let is_duplicate = check_duplicate(store, file.id).await.unwrap_or(false);
        search_results.push(SearchResult {
            file_id: file.id,
            path: file.abs_path,
            name: file.filename,
            size: file.size_bytes,
            extension: file.extension,
            modified: file.mtime_ns,
            category: file.primary_category,
            tags,
            summary: file.extractive_summary,
            score: 1.0, // Keyword search doesn't have scores
            snippet,
            is_duplicate,
        });
        if search_results.len() >= limit {
            break;
        }
    }

    Ok(search_results)
}

/// Hybrid search combining semantic and keyword (RRF)
async fn search_hybrid(
    state: &AppState,
    query: &str,
    limit: usize,
    filters: &SearchFilters,
) -> Result<Vec<SearchResult>, String> {
    let store = &state.store;

    // Try semantic search (auto-initializing ML pipeline if needed; fall back to keyword-only on error)
    let semantic_results = match state.get_ml_pipeline().await {
        Ok(pipeline) => {
            let query_embedding = pipeline
                .embed_text(query)
                .await
                .map_err(|e| e.to_string())?;
            store
                .search_vectors(&query_embedding, limit * 3)
                .await
                .map_err(|e| e.to_string())?
        }
        Err(e) => {
            tracing::warn!(
                "Hybrid search falling back to keyword-only (ML unavailable: {})",
                e
            );
            Vec::new()
        }
    };

    // Keyword search (graceful fallback on error so semantic results still surface)
    let keyword_results = match store.search_keyword(query, limit * 3).await {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!(
                "Hybrid keyword search failed, continuing with semantic only: {}",
                e
            );
            Vec::new()
        }
    };

    // Combine using RRF (Reciprocal Rank Fusion)
    let mut combined: std::collections::HashMap<i64, (f32, filemind_core::models::File)> =
        std::collections::HashMap::new();

    // Add semantic results with RRF score
    for (rank, (file_id, _score)) in semantic_results.into_iter().enumerate() {
        if let Some(file) = store.get_file(file_id).await.map_err(|e| e.to_string())? {
            if !apply_filters(&file, filters) {
                continue;
            }
            let rrf_score = 1.0 / (rank as f32 + 60.0 + 1.0); // k=60
            combined.insert(file_id, (rrf_score, file));
        }
    }

    // Add keyword results with RRF score
    for (rank, file) in keyword_results.into_iter().enumerate() {
        if !apply_filters(&file, filters) {
            continue;
        }
        let rrf_score = 1.0 / (rank as f32 + 60.0 + 1.0);
        combined
            .entry(file.id)
            .and_modify(|(score, _)| *score += rrf_score)
            .or_insert((rrf_score, file));
    }

    // Sort by combined score
    let mut sorted: Vec<_> = combined.into_iter().collect();
    sorted.sort_by(|a, b| {
        b.1 .0
            .partial_cmp(&a.1 .0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Convert to search results
    let mut search_results = Vec::new();
    for (_, (score, file)) in sorted.into_iter().take(limit) {
        let tags = state
            .store
            .get_file_tags(file.id)
            .await
            .map_err(|e| e.to_string())?;
        let snippet = generate_snippet(&file, query);
        let is_duplicate = check_duplicate(&state.store, file.id)
            .await
            .unwrap_or(false);
        search_results.push(SearchResult {
            file_id: file.id,
            path: file.abs_path,
            name: file.filename,
            size: file.size_bytes,
            extension: file.extension,
            modified: file.mtime_ns,
            category: file.primary_category,
            tags,
            summary: file.extractive_summary,
            score,
            snippet,
            is_duplicate,
        });
    }

    Ok(search_results)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub group_id: String,
    pub stage: u8, // 1=exact, 2=near, 3=cross-format
    pub files: Vec<DuplicateFile>,
    pub reclaimable_bytes: i64,
    pub suggested_keeper: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DuplicateFile {
    pub file_id: i64,
    pub path: String,
    pub name: String,
    pub size: i64,
    pub modified: i64,
    pub similarity: Option<f32>,
    pub is_keeper: bool,
}

/// Get duplicates with stage filter (1=exact, 2=near, 3=cross-format)
#[tauri::command]
pub async fn get_duplicates(
    state: State<'_, AppState>,
    stage: Option<u8>,
) -> Result<Vec<DuplicateGroup>, String> {
    let store = &state.store;

    match stage.unwrap_or(1) {
        1 => {
            // Exact duplicates
            let duplicate_groups = store
                .get_exact_duplicates()
                .await
                .map_err(|e| e.to_string())?;

            let mut results = Vec::new();
            for (idx, group) in duplicate_groups.into_iter().enumerate() {
                if group.len() < 2 {
                    continue;
                }
                let first_file = group[0].clone();
                let total_size: i64 = group.iter().map(|f| f.size_bytes).sum();
                let reclaimable = total_size - first_file.size_bytes;

                let files: Vec<DuplicateFile> = group
                    .into_iter()
                    .enumerate()
                    .map(|(i, f)| DuplicateFile {
                        file_id: f.id,
                        path: f.abs_path,
                        name: f.filename,
                        size: f.size_bytes,
                        modified: f.mtime_ns,
                        similarity: if i == 0 { None } else { Some(1.0) },
                        is_keeper: i == 0,
                    })
                    .collect();

                results.push(DuplicateGroup {
                    group_id: format!("exact_{}", idx),
                    stage: 1,
                    files,
                    reclaimable_bytes: reclaimable,
                    suggested_keeper: first_file.id,
                });
            }

            Ok(results)
        }
        2 => {
            // Near duplicates (simhash) - not yet implemented
            Ok(Vec::new())
        }
        3 => {
            // Cross-format semantic duplicates - not yet implemented
            Ok(Vec::new())
        }
        _ => Ok(Vec::new()),
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StorageStats {
    pub total_size: i64,
    pub file_count: i64,
    pub folder_count: i64,
    pub largest_files: Vec<FileEntry>,
    pub largest_folders: Vec<FolderEntry>,
    pub extension_breakdown: Vec<ExtensionStat>,
    pub reclaimable_space: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FileEntry {
    pub file_id: i64,
    pub path: String,
    pub name: String,
    pub size: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FolderEntry {
    pub path: String,
    pub name: String,
    pub size: i64,
    pub file_count: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ExtensionStat {
    pub extension: String,
    pub count: i64,
    pub total_size: i64,
}

#[tauri::command]
pub async fn get_storage_stats(state: State<'_, AppState>) -> Result<StorageStats, String> {
    let stats = state
        .store
        .get_storage_stats()
        .await
        .map_err(|e| e.to_string())?;
    Ok(StorageStats {
        total_size: stats.total_size,
        file_count: stats.file_count,
        folder_count: stats.folder_count,
        largest_files: stats
            .largest_files
            .into_iter()
            .map(|f| FileEntry {
                file_id: f.file_id,
                path: f.path,
                name: f.name,
                size: f.size,
            })
            .collect(),
        largest_folders: stats
            .largest_folders
            .into_iter()
            .map(|f| FolderEntry {
                path: f.path,
                name: f.name,
                size: f.size,
                file_count: f.file_count,
            })
            .collect(),
        extension_breakdown: stats
            .extension_breakdown
            .into_iter()
            .map(|e| ExtensionStat {
                extension: e.extension,
                count: e.count,
                total_size: e.total_size,
            })
            .collect(),
        reclaimable_space: stats.reclaimable_space,
    })
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ClusterInfo {
    pub id: i64,
    pub label: String,
    pub keywords: Vec<String>,
    pub file_count: i64,
    pub is_user_renamed: bool,
    pub virtual_folder_id: Option<i64>,
    pub parent_cluster_id: Option<i64>,
    pub depth: i32,
}

#[tauri::command]
pub async fn get_clusters(state: State<'_, AppState>) -> Result<Vec<ClusterInfo>, String> {
    let clusters = state
        .store
        .get_clusters()
        .await
        .map_err(|e| e.to_string())?;
    Ok(clusters
        .into_iter()
        .map(|c| ClusterInfo {
            id: c.id,
            label: c.label,
            keywords: c
                .top_keywords_json
                .map(|k| serde_json::from_str(&k).unwrap_or_default())
                .unwrap_or_default(),
            file_count: c.file_count as i64,
            is_user_renamed: c.is_user_renamed != 0,
            virtual_folder_id: c.virtual_folder_id,
            parent_cluster_id: c.parent_cluster_id,
            depth: c.depth,
        })
        .collect())
}

#[tauri::command]
pub async fn get_cluster_files(
    state: State<'_, AppState>,
    cluster_id: i64,
) -> Result<Vec<SearchResult>, String> {
    let store = &state.store;
    let files = store
        .get_cluster_files(cluster_id)
        .await
        .map_err(|e| e.to_string())?;
    let mut results = Vec::with_capacity(files.len());
    for file in files {
        let tags = store.get_file_tags(file.id).await.unwrap_or_default();
        let snippet = generate_snippet(&file, "");
        let is_duplicate = check_duplicate(store, file.id).await.unwrap_or(false);
        results.push(SearchResult {
            file_id: file.id,
            path: file.abs_path,
            name: file.filename,
            size: file.size_bytes,
            extension: file.extension,
            modified: file.mtime_ns,
            category: file.primary_category,
            tags,
            summary: file.extractive_summary,
            score: 1.0,
            snippet,
            is_duplicate,
        });
    }
    Ok(results)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FolderRecommendation {
    pub folder_path: String,
    pub folder_name: String,
    pub confidence: f32,
    pub explanation: String,
}

/// Build a `DocumentChunk` view of a file for classification and cluster labeling.
fn file_to_chunk(file: &File) -> DocumentChunk {
    let mut parts: Vec<String> = Vec::new();
    let stem = Path::new(&file.filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&file.filename);
    let clean_name: String = stem
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    if !clean_name.trim().is_empty() {
        parts.push(clean_name);
    }
    if let Some(ref cat) = file.primary_category {
        if !cat.trim().is_empty() {
            parts.push(cat.clone());
        }
    }
    if let Some(ref kw_json) = file.keywords_json {
        if let Ok(kws) = serde_json::from_str::<Vec<String>>(kw_json) {
            if !kws.is_empty() {
                parts.push(kws.join(" "));
            }
        }
    }
    if let Some(ref summary) = file.extractive_summary {
        if !summary.trim().is_empty() {
            parts.push(summary.clone());
        }
    }
    if let Some(ref preview) = file.text_preview {
        if !preview.trim().is_empty() {
            parts.push(preview.clone());
        }
    }
    let text = parts.join(" ");
    DocumentChunk {
        id: file.filename.clone(),
        text: text.clone(),
        token_count: text.split_whitespace().count(),
        char_count: text.len(),
        start_char: 0,
        end_char: text.len(),
        page_number: None,
        section_path: Vec::new(),
        chunk_type: ChunkType::Paragraph,
        metadata: ChunkMetadata {
            language: None,
            function_name: Some(file.filename.clone()),
            class_name: None,
            heading_level: None,
            is_continuation: false,
        },
    }
}

/// Classify a file with the 3-layer classifier, returning (category, confidence, layer).
fn classify_file(classifier: &Classifier, file: &File) -> (FileCategory, f32, ClassificationLayer) {
    let result = classifier.classify_single(&file_to_chunk(file), None);
    (result.category, result.confidence, result.layer)
}

/// Top-3 folder recommender.
///
/// Wired to the real 3-layer classifier (`filemind-ml`): the target file is
/// classified (semantic prototype -> kNN -> keyword rules with abstention), then
/// every existing folder is profiled by the categories of the files it already
/// contains. Folders are scored by category affinity + folder purity and the
/// best three are returned with a human-readable explanation.
#[tauri::command]
pub async fn get_folder_recommendations(
    state: State<'_, AppState>,
    file_id: i64,
) -> Result<Vec<FolderRecommendation>, String> {
    let target = state
        .store
        .get_file(file_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("File {} not found", file_id))?;

    // Prefer the initialized pipeline's classifier (may carry semantic prototypes
    // and kNN examples); fall back to a fresh rule-based 3-layer classifier when
    // the ML pipeline/models are unavailable (still the real classifier, layer 3).
    let pipeline = state.get_ml_pipeline().await.ok();
    let default_classifier = Classifier::new();
    let classifier: &Classifier = pipeline
        .as_ref()
        .map(|p| &p.classifier)
        .unwrap_or(&default_classifier);

    let (target_category, target_conf, target_layer) = classify_file(classifier, &target);

    // Profile every folder by the categories of the files it contains.
    let all_files = state
        .store
        .get_all_files()
        .await
        .map_err(|e| e.to_string())?;

    let mut folder_categories: BTreeMap<String, std::collections::HashMap<FileCategory, usize>> =
        BTreeMap::new();
    for f in &all_files {
        let (cat, _, _) = classify_file(classifier, f);
        *folder_categories
            .entry(f.parent_rel_path.clone())
            .or_default()
            .entry(cat)
            .or_default() += 1;
    }

    let mut recs: Vec<FolderRecommendation> = folder_categories
        .into_iter()
        .map(|(path, cats)| {
            let total: usize = cats.values().sum();
            let (dom_cat, dom_count) = cats
                .iter()
                .max_by(|a, b| a.1.cmp(b.1))
                .map(|(c, n)| (*c, *n))
                .unwrap_or((FileCategory::Other, 0));
            let purity = if total > 0 {
                dom_count as f32 / total as f32
            } else {
                0.0
            };
            let cat_match = if dom_cat == target_category { 1.0 } else { 0.0 };
            let confidence = (0.7 * cat_match + 0.3 * purity).clamp(0.0, 1.0);
            let folder_name = path
                .rsplit(['/', '\\'])
                .find(|s| !s.is_empty())
                .unwrap_or(&path)
                .to_string();
            let explanation = format!(
                "{:.0}% of {} files here are {:?}; target is {:?} (layer {:?}, conf {:.2})",
                purity * 100.0,
                total,
                dom_cat,
                target_category,
                target_layer,
                target_conf
            );
            FolderRecommendation {
                folder_path: path,
                folder_name,
                confidence,
                explanation,
            }
        })
        .collect();

    recs.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    recs.truncate(3);
    Ok(recs)
}

/// Record user feedback for the classifier training loop (schema v6).
#[tauri::command]
pub async fn record_user_feedback(
    state: State<'_, AppState>,
    file_id: i64,
    action_type: String,
    predicted_target: Option<String>,
    chosen_target: String,
) -> Result<i64, String> {
    state
        .store
        .record_user_feedback(
            file_id,
            &action_type,
            predicted_target.as_deref(),
            &chosen_target,
        )
        .await
        .map_err(|e| e.to_string())
}

/// Triage folder analysis result
#[derive(Debug, Serialize, Deserialize)]
pub struct TriageFolder {
    pub path: String,
    pub name: String,
    pub file_count: usize,
    pub total_size: u64,
    pub extension_count: usize,
    pub top_extensions: Vec<(String, usize)>,
    pub oldest_file_age_days: u32,
    pub newest_file_age_days: u32,
    pub duplicate_count: usize,
    pub reclaimable_bytes: u64,
    pub score: f32, // 0-1, higher = messier
    pub reasons: Vec<String>,
}

/// File action suggestion for triage
#[derive(Debug, Serialize, Deserialize)]
pub struct TriageSuggestion {
    pub file_id: i64,
    pub file_name: String,
    pub file_path: String,
    pub file_size: u64,
    pub action: String, // "move", "delete", "archive", "tag", "keep"
    pub target_folder: Option<String>,
    pub confidence: f32,
    pub reason: String,
}

/// Get messy folders that need triage (high entropy, many files, mixed types)
#[tauri::command]
pub async fn get_messy_folders(
    state: State<'_, AppState>,
    min_file_count: Option<usize>,
    min_score: Option<f32>,
) -> Result<Vec<TriageFolder>, String> {
    let store = &state.store;
    let conn = store.read_conn().await.map_err(|e| e.to_string())?;
    let conn = conn.conn();

    let min_count = min_file_count.unwrap_or(3);
    let min_s = min_score.unwrap_or(0.25);

    // Get folders with many files
    let mut stmt = conn
        .prepare(
            "SELECT parent_rel_path, COUNT(*) as file_count, SUM(size_bytes) as total_size,
                COUNT(DISTINCT extension) as ext_count,
                MIN(mtime_ns) as oldest_mtime,
                MAX(mtime_ns) as newest_mtime
         FROM files 
         WHERE status != 'deleted' AND parent_rel_path IS NOT NULL AND parent_rel_path != ''
         GROUP BY parent_rel_path
         HAVING file_count >= ?1
         ORDER BY file_count DESC
         LIMIT 50",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([min_count as i64], |row| {
            let path: String = row.get(0)?;
            let file_count: i64 = row.get(1)?;
            let total_size: i64 = row.get(2)?;
            let ext_count: i64 = row.get(3)?;
            let oldest_mtime: i64 = row.get(4)?;
            let newest_mtime: i64 = row.get(5)?;
            Ok((
                path,
                file_count,
                total_size,
                ext_count,
                oldest_mtime,
                newest_mtime,
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut folders = Vec::new();
    let now = chrono::Utc::now().timestamp_millis();

    for row in rows {
        let (path, file_count, total_size, ext_count, oldest_mtime, newest_mtime) =
            row.map_err(|e| e.to_string())?;

        // Get top extensions for this folder
        let mut ext_stmt = conn
            .prepare(
                "SELECT extension, COUNT(*) as cnt FROM files 
             WHERE parent_rel_path = ?1 AND status != 'deleted' AND extension IS NOT NULL
             GROUP BY extension ORDER BY cnt DESC LIMIT 5",
            )
            .map_err(|e| e.to_string())?;

        let top_exts: Vec<(String, usize)> = ext_stmt
            .query_map([&path], |row| {
                let ext: String = row.get(0)?;
                let cnt: i64 = row.get(1)?;
                Ok((ext, cnt as usize))
            })
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .collect();

        // Get duplicate count for this folder (exact BLAKE3 or SimHash)
        let dup_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM files WHERE parent_rel_path = ?1 AND status != 'deleted' AND (
                (blake3_hash IS NOT NULL AND blake3_hash IN (
                    SELECT blake3_hash FROM files WHERE status != 'deleted' AND blake3_hash IS NOT NULL GROUP BY blake3_hash HAVING COUNT(*) > 1
                ))
                OR
                (simhash64 IS NOT NULL AND simhash64 IN (
                    SELECT simhash64 FROM files WHERE status != 'deleted' AND simhash64 IS NOT NULL GROUP BY simhash64 HAVING COUNT(*) > 1
                ))
            )",
            [&path],
            |r| r.get(0)
        ).unwrap_or(0);

        // Calculate reclaimable bytes (size of duplicates in folder)
        let reclaimable: i64 = conn.query_row(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM files WHERE parent_rel_path = ?1 AND status != 'deleted' AND (
                (blake3_hash IS NOT NULL AND blake3_hash IN (
                    SELECT blake3_hash FROM files WHERE status != 'deleted' AND blake3_hash IS NOT NULL GROUP BY blake3_hash HAVING COUNT(*) > 1
                ))
                OR
                (simhash64 IS NOT NULL AND simhash64 IN (
                    SELECT simhash64 FROM files WHERE status != 'deleted' AND simhash64 IS NOT NULL GROUP BY simhash64 HAVING COUNT(*) > 1
                ))
            )",
            [&path],
            |r| r.get(0)
        ).unwrap_or(0);

        let oldest_age = if oldest_mtime > 0 {
            ((now - oldest_mtime) / (1000 * 60 * 60 * 24)) as u32
        } else {
            0
        };
        let newest_age = if newest_mtime > 0 {
            ((now - newest_mtime) / (1000 * 60 * 60 * 24)) as u32
        } else {
            0
        };

        // Calculate messiness score
        let mut score: f32 = 0.0;
        let mut reasons = Vec::new();

        // High file count
        if file_count > 100 {
            score += 0.25;
            reasons.push(format!("{} files", file_count));
        } else if file_count >= 3 {
            score += 0.1;
            reasons.push(format!("{} files", file_count));
        }

        // Many extensions (mixed types)
        if ext_count > 10 {
            score += 0.25;
            reasons.push(format!("{} file types", ext_count));
        } else if ext_count >= 2 {
            score += 0.15;
            reasons.push(format!("{} file types", ext_count));
        }

        // Commonly cluttered folder names
        let lower_path = path.to_lowercase();
        if lower_path.contains("download")
            || lower_path.contains("desktop")
            || lower_path.contains("temp")
        {
            score += 0.15;
            reasons.push("Commonly unsorted folder".to_string());
        }

        // Old files
        if oldest_age > 365 {
            score += 0.2;
            reasons.push("Files older than 1 year".to_string());
        }

        // Has duplicates
        if dup_count > 0 {
            score += 0.3;
            reasons.push(format!("{} duplicates", dup_count));
        }

        // Large size
        if total_size > 100 * 1024 * 1024 * 1024 {
            // 100GB
            score += 0.2;
            reasons.push("Very large folder".to_string());
        }

        score = score.min(1.0);

        if score >= min_s {
            let name = std::path::Path::new(&path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&path)
                .to_string();

            folders.push(TriageFolder {
                path: path.clone(),
                name,
                file_count: file_count as usize,
                total_size: total_size as u64,
                extension_count: ext_count as usize,
                top_extensions: top_exts,
                oldest_file_age_days: oldest_age,
                newest_file_age_days: newest_age,
                duplicate_count: dup_count as usize,
                reclaimable_bytes: reclaimable as u64,
                score,
                reasons,
            });
        }
    }

    // Sort by score descending
    folders.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());

    Ok(folders)
}

/// Get triage suggestions for a specific folder
#[tauri::command]
pub async fn get_triage_suggestions(
    state: State<'_, AppState>,
    folder_path: String,
) -> Result<Vec<TriageSuggestion>, String> {
    let store = &state.store;
    let conn = store.read_conn().await.map_err(|e| e.to_string())?;
    let conn = conn.conn();

    let mut stmt = conn.prepare(
        "SELECT id, filename, abs_path, size_bytes, extension, mtime_ns, primary_category, simhash64, blake3_hash
         FROM files 
         WHERE parent_rel_path = ?1 AND status != 'deleted'
         ORDER BY size_bytes DESC
         LIMIT 200"
    ).map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([&folder_path], |row| {
            let id: i64 = row.get(0)?;
            let filename: String = row.get(1)?;
            let abs_path: String = row.get(2)?;
            let size: i64 = row.get(3)?;
            let ext: Option<String> = row.get(4)?;
            let mtime: i64 = row.get(5)?;
            let category: Option<String> = row.get(6)?;
            let simhash: Option<String> = row.get(7)?;
            let blake3: Option<String> = row.get(8)?;
            Ok((
                id, filename, abs_path, size, ext, mtime, category, simhash, blake3,
            ))
        })
        .map_err(|e| e.to_string())?;

    let now = chrono::Utc::now().timestamp_millis();
    let mut suggestions = Vec::new();

    // Track seen hashes for duplicate detection
    let mut seen_blake3: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut seen_simhash: std::collections::HashSet<String> = std::collections::HashSet::new();

    for row in rows {
        let (id, filename, abs_path, size, ext, mtime, category, simhash, blake3) =
            row.map_err(|e| e.to_string())?;

        let age_days = if mtime > 0 {
            ((now - mtime) / (1000 * 60 * 60 * 24)) as u32
        } else {
            0
        };
        let ext_str = ext.unwrap_or_default();

        let mut action = "keep";
        let mut target_folder = None;
        let mut confidence = 0.5;
        let mut reason = "No action needed".to_string();

        // Check for exact duplicate (blake3)
        let is_duplicate = if let Some(b3) = &blake3 {
            if seen_blake3.contains(b3) {
                true
            } else {
                seen_blake3.insert(b3.clone());
                false
            }
        } else if let Some(sh) = &simhash {
            if seen_simhash.contains(sh) {
                true
            } else {
                seen_simhash.insert(sh.clone());
                false
            }
        } else {
            false
        };

        if is_duplicate {
            action = "delete";
            confidence = 0.95;
            reason = "Exact duplicate found".to_string();
        } else if age_days > 730 && size > 100 * 1024 * 1024 {
            // >2 years, >100MB
            action = "archive";
            target_folder = Some("Archive".to_string());
            confidence = 0.7;
            reason = format!(
                "Old large file ({} days, {})",
                age_days,
                format_bytes(size as u64)
            );
        } else if age_days > 365 && ext_str.matches(&['e', 'x', 'e']).count() > 0 {
            // old executables
            action = "archive";
            target_folder = Some("Archive".to_string());
            confidence = 0.6;
            reason = "Old executable file".to_string();
        } else if matches!(ext_str.as_str(), "tmp" | "temp" | "log" | "bak" | "cache")
            && age_days > 30
        {
            action = "delete";
            confidence = 0.8;
            reason = "Temporary/cache file".to_string();
        } else if let Some(cat) = category {
            target_folder = Some(
                match cat.as_str() {
                    "Code" => "Code",
                    "Document" => "Documents",
                    "Image" => "Images",
                    "Video" => "Videos",
                    "Audio" => "Audio",
                    "Archive" => "Archives",
                    "Spreadsheet" => "Spreadsheets",
                    "Presentation" => "Presentations",
                    "Database" => "Databases",
                    "Config" => "Config",
                    _ => "Other",
                }
                .to_string(),
            );
            if target_folder != Some("Other".to_string()) {
                action = "move";
                confidence = 0.8;
                reason = format!("Categorized as {}", cat);
            }
        } else if matches!(ext_str.as_str(), "pdf" | "doc" | "docx" | "txt" | "md") {
            action = "move";
            target_folder = Some("Documents".to_string());
            confidence = 0.7;
            reason = "Document file".to_string();
        } else if matches!(
            ext_str.as_str(),
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg"
        ) {
            action = "move";
            target_folder = Some("Images".to_string());
            confidence = 0.7;
            reason = "Image file".to_string();
        } else if matches!(ext_str.as_str(), "mp4" | "mkv" | "mov" | "avi" | "webm") {
            action = "move";
            target_folder = Some("Videos".to_string());
            confidence = 0.7;
            reason = "Video file".to_string();
        } else if matches!(ext_str.as_str(), "mp3" | "wav" | "flac" | "ogg" | "m4a") {
            action = "move";
            target_folder = Some("Audio".to_string());
            confidence = 0.7;
            reason = "Audio file".to_string();
        } else if matches!(ext_str.as_str(), "zip" | "rar" | "7z" | "tar" | "gz") {
            action = "move";
            target_folder = Some("Archives".to_string());
            confidence = 0.7;
            reason = "Archive file".to_string();
        }

        if action != "keep" {
            suggestions.push(TriageSuggestion {
                file_id: id,
                file_name: filename,
                file_path: abs_path,
                file_size: size as u64,
                action: action.to_string(),
                target_folder,
                confidence,
                reason,
            });
        }
    }

    // Sort by confidence descending, then by size descending
    suggestions.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap()
            .then_with(|| b.file_size.cmp(&a.file_size))
    });

    Ok(suggestions)
}

/// Execute triage plan (move/delete files)
#[tauri::command]
pub async fn execute_triage_plan(
    state: State<'_, AppState>,
    actions: Vec<TriageAction>,
) -> Result<TriageResult, String> {
    use filemind_actions::action_plan::{ActionPlanBuilder, ExecutionMode};
    use std::path::PathBuf;

    let actionable_count = actions
        .iter()
        .filter(|a| matches!(a.action.as_str(), "move" | "delete" | "archive" | "tag"))
        .count();
    if actionable_count == 0 {
        return Ok(TriageResult {
            success: true,
            files_processed: 0,
            bytes_affected: 0,
            error: None,
        });
    }
    let store = state.store.clone();
    let _ = &store;

    let mut plan = ActionPlanBuilder::new(
        "Triage Plan".to_string(),
        "Auto-generated triage plan".to_string(),
        ExecutionMode::Interactive,
    );

    for action in actions {
        let path = PathBuf::from(&action.file_path);
        match action.action.as_str() {
            "move" => {
                if let Some(target) = action.target_folder {
                    // For simplicity, move to a subfolder with the target name
                    let target_path = path
                        .parent()
                        .unwrap_or_else(|| Path::new("."))
                        .join(&target)
                        .join(&action.file_name);
                    plan.add_move(
                        path,
                        target_path,
                        Some(format!("Move {} to {}", action.file_name, target)),
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
            "delete" => {
                plan.add_delete(path, Some(format!("Delete duplicate {}", action.file_name)))
                    .map_err(|e| e.to_string())?;
            }
            "archive" => {
                let target_path = path
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join("Archive")
                    .join(&action.file_name);
                plan.add_move(
                    path,
                    target_path,
                    Some(format!("Archive {}", action.file_name)),
                )
                .map_err(|e| e.to_string())?;
            }
            "tag" => {
                if let Some(target) = action.target_folder {
                    let tag_name = target.clone();
                    plan.add_tag(
                        path,
                        vec![tag_name],
                        Some(format!("Tag {} as {}", action.file_name, target)),
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
            _ => {}
        }
    }

    let mut built_plan = plan.build().map_err(|e| e.to_string())?;
    built_plan.set_status(filemind_actions::PlanStatus::Approved);
    let result = state
        .actions
        .execute_plan(built_plan)
        .await
        .map_err(|e| e.to_string())?;

    Ok(TriageResult {
        success: result.success,
        files_processed: result.total_files_affected,
        bytes_affected: result.total_bytes_affected,
        error: result.error_message,
    })
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TriageAction {
    pub file_id: i64,
    pub file_name: String,
    pub file_path: String,
    pub action: String,
    pub target_folder: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TriageResult {
    pub success: bool,
    pub files_processed: usize,
    pub bytes_affected: i64,
    pub error: Option<String>,
}

fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_string();
    }
    let k = 1024.0;
    let sizes = ["B", "KB", "MB", "GB", "TB"];
    let i = (bytes as f64).log(k).floor() as usize;
    format!("{:.1} {}", bytes as f64 / k.powi(i as i32), sizes[i])
}

/// Get index health report
#[tauri::command]
#[allow(dead_code)]
pub async fn get_index_health(
    state: State<'_, AppState>,
) -> Result<filemind_store::repository::IndexHealthReport, String> {
    let store = &state.store;
    let conn = store.read_conn().await.map_err(|e| e.to_string())?;
    filemind_store::repository::IndexHealthRepo::get_health_report(conn.conn())
        .map_err(|e| e.to_string())
}

/// Get index progress summary
#[tauri::command]
#[allow(dead_code)]
pub async fn get_index_progress(
    state: State<'_, AppState>,
) -> Result<filemind_store::repository::IndexProgressSummary, String> {
    let store = &state.store;
    let conn = store.read_conn().await.map_err(|e| e.to_string())?;
    filemind_store::repository::FileIndexStateRepo::get_progress_summary(conn.conn())
        .map_err(|e| e.to_string())
}

/// Get files needing resume (crash recovery)
#[tauri::command]
#[allow(dead_code)]
pub async fn get_files_to_resume(
    state: State<'_, AppState>,
) -> Result<Vec<filemind_store::repository::FileIndexState>, String> {
    let store = &state.store;
    let conn = store.read_conn().await.map_err(|e| e.to_string())?;
    filemind_store::repository::FileIndexStateRepo::get_files_to_resume(conn.conn())
        .map_err(|e| e.to_string())
}

/// Optimize and compact database (VACUUM)
#[tauri::command]
#[allow(dead_code)]
pub async fn optimize_database(state: State<'_, AppState>) -> Result<(), String> {
    let store = &state.store;
    let conn = store.read_conn().await.map_err(|e| e.to_string())?;
    conn.conn()
        .execute("VACUUM", [])
        .map_err(|e| e.to_string())?;
    conn.conn()
        .execute("ANALYZE", [])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Export diagnostic bundle (no file contents)
#[tauri::command]
#[allow(dead_code)]
pub async fn export_diagnostic_bundle(state: State<'_, AppState>) -> Result<String, String> {
    let health = get_index_health(state.clone()).await?;
    let progress = get_index_progress(state.clone()).await?;
    let stats = get_storage_stats(state.clone()).await?;

    let bundle = serde_json::json!({
        "timestamp": chrono::Utc::now().timestamp_millis(),
        "health": health,
        "progress": progress,
        "storage_stats": stats,
        "version": env!("CARGO_PKG_VERSION"),
    });

    serde_json::to_string_pretty(&bundle).map_err(|e| e.to_string())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ActionPlanRequest {
    pub operations: Vec<ActionOperation>,
    pub mode: String, // "move" | "shortcut"
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ActionOperation {
    pub op_type: String, // "move" | "rename" | "delete" | "create_shortcut"
    pub source_path: String,
    pub target_path: Option<String>,
    pub reason: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DryRunResponse {
    pub tx_id: String,
    pub operations: Vec<ActionOperation>,
    pub affected_files: i64,
    pub reclaimed_space: i64,
    pub warnings: Vec<String>,
}

#[tauri::command]
pub async fn execute_action_plan(
    state: State<'_, AppState>,
    plan: ActionPlanRequest,
    dry_run: bool,
) -> Result<DryRunResponse, String> {
    // Create action plan
    let exec_mode = if dry_run {
        filemind_actions::ExecutionMode::DryRun
    } else if plan.mode == "shortcut" {
        filemind_actions::ExecutionMode::VirtualOnly
    } else {
        filemind_actions::ExecutionMode::Automatic
    };
    let mut action_plan = filemind_actions::ActionPlan::new(
        "User Plan".to_string(),
        "Plan from UI".to_string(),
        exec_mode,
    );
    if !dry_run {
        action_plan.set_status(filemind_actions::PlanStatus::Approved);
    }

    // Add steps from request
    for op in &plan.operations {
        let action_type = match op.op_type.as_str() {
            "move" => filemind_actions::ActionType::Move {
                from: std::path::PathBuf::from(&op.source_path),
                to: std::path::PathBuf::from(op.target_path.as_deref().unwrap_or("")),
            },
            "copy" => filemind_actions::ActionType::Copy {
                from: std::path::PathBuf::from(&op.source_path),
                to: std::path::PathBuf::from(op.target_path.as_deref().unwrap_or("")),
            },
            "delete" => filemind_actions::ActionType::Delete {
                path: std::path::PathBuf::from(&op.source_path),
            },
            "rename" => filemind_actions::ActionType::Rename {
                from: std::path::PathBuf::from(&op.source_path),
                to: std::path::PathBuf::from(op.target_path.as_deref().unwrap_or("")),
            },
            "create_shortcut" => filemind_actions::ActionType::CreateShortcut {
                from: std::path::PathBuf::from(&op.source_path),
                to: std::path::PathBuf::from(op.target_path.as_deref().unwrap_or("")),
            },
            "open_file" => filemind_actions::ActionType::OpenFile {
                path: std::path::PathBuf::from(&op.source_path),
            },
            "reveal_in_explorer" => filemind_actions::ActionType::RevealInExplorer {
                path: std::path::PathBuf::from(&op.source_path),
            },
            _ => continue,
        };
        let step = filemind_actions::ActionStep::new(action_type, op.reason.clone());
        action_plan.add_step(step);
    }

    if dry_run {
        // Preview the plan
        let diff_result = state
            .actions
            .preview_plan(&action_plan)
            .await
            .map_err(|e| e.to_string())?;
        Ok(DryRunResponse {
            tx_id: action_plan.id,
            operations: plan.operations,
            affected_files: diff_result.summary.total_files as i64,
            reclaimed_space: diff_result.summary.total_size_change,
            warnings: diff_result.warnings,
        })
    } else {
        // Execute the plan
        let result = state
            .actions
            .execute_plan(action_plan)
            .await
            .map_err(|e| e.to_string())?;
        Ok(DryRunResponse {
            tx_id: result.id,
            operations: plan.operations,
            affected_files: result.total_files_affected as i64,
            reclaimed_space: result.total_bytes_affected,
            warnings: if result.success {
                vec![]
            } else {
                vec![result.error_message.unwrap_or_default()]
            },
        })
    }
}

#[tauri::command]
pub async fn rollback_action(state: State<'_, AppState>, tx_id: String) -> Result<(), String> {
    state
        .actions
        .rollback(&tx_id)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ActionHistoryEntry {
    pub tx_id: String,
    pub timestamp: i64,
    pub operation_count: i64,
    pub status: String, // "completed" | "rolled_back" | "partial"
    pub summary: String,
}

#[tauri::command]
pub async fn get_action_history(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<ActionHistoryEntry>, String> {
    let history = state.actions.get_history(limit).await;
    Ok(history
        .into_iter()
        .map(|r| ActionHistoryEntry {
            tx_id: r.id,
            timestamp: r.started_at.timestamp_nanos_opt().unwrap_or(0),
            operation_count: r.step_results.len() as i64,
            status: if r.success { "completed" } else { "partial" }.to_string(),
            summary: format!("{} ({} steps)", r.plan_name, r.step_results.len()),
        })
        .collect())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SettingsResponse {
    pub model_profile: String, // "lite" | "standard" | "pro"
    pub ocr_enabled: bool,
    pub local_llm_endpoint: Option<String>,
    pub excluded_folders: Vec<String>,
    pub portable_mode: bool,
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<SettingsResponse, String> {
    let config = state.config.read().await;
    Ok(SettingsResponse {
        model_profile: config.model.profile.to_string(),
        ocr_enabled: config.ocr.enabled,
        local_llm_endpoint: config.llm.endpoint.clone(),
        excluded_folders: config.scanner.excluded_folders.clone(),
        portable_mode: state.paths.is_portable,
    })
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UpdateSettingsRequest {
    pub model_profile: Option<String>,
    pub ocr_enabled: Option<bool>,
    pub local_llm_endpoint: Option<String>,
    pub excluded_folders: Option<Vec<String>>,
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, AppState>,
    request: UpdateSettingsRequest,
) -> Result<SettingsResponse, String> {
    {
        let mut config = state.config.write().await;
        if let Some(profile) = request.model_profile {
            config.model.profile = profile
                .parse()
                .unwrap_or(filemind_core::models::ModelProfile::Standard);
        }
        if let Some(enabled) = request.ocr_enabled {
            config.ocr.enabled = enabled;
        }
        if let Some(endpoint) = request.local_llm_endpoint {
            config.llm.endpoint = Some(endpoint);
        }
        if let Some(folders) = request.excluded_folders {
            config.scanner.excluded_folders = folders;
        }
        config
            .save(&state.paths.config_path)
            .map_err(|e| e.to_string())?;
    }
    get_settings(state).await
}

/// ML Pipeline status response
#[derive(Debug, Serialize, Deserialize)]
pub struct MlPipelineStatus {
    pub initialized: bool,
    pub model_profile: String,
    pub embedding_dim: usize,
    /// Engine health: "ready" | "degraded" | "unavailable".
    pub engine_status: String,
    /// Tier actually serving when `engine_status == "degraded"` (e.g. "lite").
    pub engine_active_tier: Option<String>,
    /// Human-readable degradation reason when `engine_status == "degraded"`.
    pub engine_reason: Option<String>,
}

/// Get ML pipeline status
#[tauri::command]
pub async fn get_ml_status(state: State<'_, AppState>) -> Result<MlPipelineStatus, String> {
    let config = state.config.read().await;
    let pipeline = state.ml_pipeline.read().await;

    let (engine_status, engine_active_tier, engine_reason) = match pipeline.as_ref() {
        Some(p) => {
            let s = p.engine_status();
            (
                s.as_str().to_string(),
                s.active_tier().map(|t| t.to_string()),
                s.reason().map(|r| r.to_string()),
            )
        }
        None => (
            filemind_ml::embeddings::EngineStatus::Unavailable
                .as_str()
                .to_string(),
            None,
            None,
        ),
    };

    Ok(MlPipelineStatus {
        initialized: pipeline.is_some(),
        model_profile: config.model.profile.to_string(),
        embedding_dim: config.model.profile.embedding_dim(),
        engine_status,
        engine_active_tier,
        engine_reason,
    })
}

/// Initialize ML pipeline
#[tauri::command]
pub async fn init_ml_pipeline(state: State<'_, AppState>) -> Result<MlPipelineStatus, String> {
    state.init_ml_pipeline().await?;
    get_ml_status(state).await
}

/// Embed text using ML pipeline
#[tauri::command]
pub async fn embed_text(state: State<'_, AppState>, text: String) -> Result<Vec<f32>, String> {
    let pipeline = state.get_ml_pipeline().await?;
    pipeline.embed_text(&text).await.map_err(|e| e.to_string())
}

/// Trigger ML re-indexing of all files
#[tauri::command]
pub async fn reindex_with_ml(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<MlReindexResult, String> {
    use tauri::Emitter;
    let start = std::time::Instant::now();

    // Initialize ML pipeline
    state.init_ml_pipeline().await.map_err(|e| e.to_string())?;
    let pipeline = state.get_ml_pipeline().await?;

    // Get all files that need embedding
    let store = &state.store;
    let files = store
        .get_files_without_embeddings()
        .await
        .map_err(|e| e.to_string())?;

    let total_files = files.len();
    let mut files_processed = 0;
    let mut chunks_embedded = 0;

    let _ = app.emit(
        "reindex_progress",
        serde_json::json!({
            "processed": 0,
            "total": total_files,
            "percent": if total_files == 0 { 90.0 } else { 0.0 },
            "phase": if total_files == 0 { "clustering" } else { "indexing" },
            "current_file": serde_json::Value::Null,
            "elapsed_ms": start.elapsed().as_millis() as u64,
            "eta_ms": serde_json::Value::Null,
        }),
    );

    for (idx, file) in files.into_iter().enumerate() {
        let elapsed_ms = start.elapsed().as_millis() as u64;
        let eta_ms = if idx > 0 {
            let avg_per_file = elapsed_ms as f64 / idx as f64;
            Some(((total_files - idx) as f64 * avg_per_file) as u64)
        } else {
            None
        };
        let pct = if total_files > 0 {
            (idx as f32 / total_files as f32) * 90.0
        } else {
            90.0
        };
        let _ = app.emit(
            "reindex_progress",
            serde_json::json!({
                "processed": idx,
                "total": total_files,
                "percent": pct,
                "phase": "indexing",
                "current_file": file.filename,
                "elapsed_ms": elapsed_ms,
                "eta_ms": eta_ms,
            }),
        );

        match classify_indexing_tier(file.extension.as_deref(), file.size_bytes) {
            IndexingTier::ApplicationMetadata(category)
            | IndexingTier::LargeOrModelBinary(category) => {
                let mut updated = file.clone();
                updated.status = "metadata_only".to_string();
                updated.primary_category = Some(category.to_string());
                let kw = extract_filename_keywords(&file.filename);
                updated.keywords_json = Some(serde_json::to_string(&kw).unwrap_or_default());
                store
                    .update_file(&updated)
                    .await
                    .map_err(|e| e.to_string())?;
                store
                    .set_file_index_state(
                        file.id,
                        "metadata_only",
                        Some("metadata_indexed"),
                        100.0,
                        None,
                    )
                    .await
                    .map_err(|e| e.to_string())?;
                files_processed += 1;
                continue;
            }
            IndexingTier::FullContent => {}
        }

        // Checkpoint: extracting
        store
            .set_file_index_state(file.id, "extracting", Some("text_extraction"), 10.0, None)
            .await
            .map_err(|e| e.to_string())?;

        // Extract text content from disk if text_preview is not yet populated
        let mut text = file.text_preview.clone().unwrap_or_default();
        if text.trim().is_empty() {
            let abs_path = file.abs_path.clone();
            text = tokio::task::spawn_blocking(move || {
                let path = Path::new(&abs_path);
                if path.is_file() {
                    let registry = filemind_extract::ExtractorRegistry::new();
                    if let Ok(extracted) = registry.extract(path) {
                        return extracted.text;
                    }
                }
                String::new()
            })
            .await
            .unwrap_or_default();
        }
        if text.trim().is_empty() {
            // Fall back to filename + path metadata so binary/non-text files still get indexed
            text = format!("{} {}", file.filename, file.rel_path);
        }

        // Chunk the text using simple chunking (cap to 4 representative chunks for fast doc embedding)
        let chunk_result =
            filemind_extract::chunker::chunk_text_simple(&text).map_err(|e| e.to_string())?;

        // Convert to DocumentChunks
        let doc_chunks: Vec<filemind_extract::DocumentChunk> = chunk_result
            .chunks
            .into_iter()
            .take(4)
            .enumerate()
            .map(|(i, chunk)| filemind_extract::DocumentChunk {
                id: format!("{}-chunk-{}", file.id, i),
                text: chunk.text,
                token_count: chunk.token_count,
                char_count: chunk.char_count,
                start_char: chunk.start_char,
                end_char: chunk.end_char,
                page_number: chunk.page_number,
                section_path: chunk.section_path,
                chunk_type: chunk.chunk_type,
                metadata: chunk.metadata,
            })
            .collect();

        // Checkpoint: embedding
        store
            .set_file_index_state(
                file.id,
                "embedding",
                Some("embedding_generation"),
                30.0,
                None,
            )
            .await
            .map_err(|e| e.to_string())?;

        // Process through ML pipeline
        let processed = pipeline
            .process_chunks(&doc_chunks)
            .await
            .map_err(|e| e.to_string())?;

        // Store embeddings and updates - use first chunk embedding for file
        if let Some(first) = processed.first() {
            store
                .update_file_embedding(file.id, &first.embedding)
                .await
                .map_err(|e| e.to_string())?;

            // Checkpoint: classifying
            store
                .set_file_index_state(file.id, "classifying", Some("classification"), 60.0, None)
                .await
                .map_err(|e| e.to_string())?;

            // Update file with category, summary, keywords, etc.
            if let Some(file_record) = store.get_file(file.id).await.map_err(|e| e.to_string())? {
                let mut updated = file_record.clone();
                if let Some(cat) = first.category {
                    updated.primary_category = Some(format!("{:?}", cat));
                }
                updated.extractive_summary = first.summary.clone();
                updated.keywords_json =
                    Some(serde_json::to_string(&first.keywords).unwrap_or_default());
                store
                    .update_file(&updated)
                    .await
                    .map_err(|e| e.to_string())?;
            }

            // Checkpoint: clustered (after full pipeline)
            store
                .set_file_index_state(file.id, "indexed", Some("finalizing"), 90.0, None)
                .await
                .map_err(|e| e.to_string())?;

            chunks_embedded += processed.len();
        }

        // Final checkpoint: indexed
        store
            .set_file_index_state(file.id, "indexed", Some("completed"), 100.0, None)
            .await
            .map_err(|e| e.to_string())?;

        files_processed += 1;
    }

    // Run deduplication
    let duplicates_found = store.count_duplicate_groups().await.unwrap_or(0);

    let _ = app.emit(
        "reindex_progress",
        serde_json::json!({
            "processed": total_files,
            "total": total_files,
            "percent": 92.0,
            "phase": "clustering",
            "current_file": "Grouping into Smart Folders...",
            "elapsed_ms": start.elapsed().as_millis() as u64,
            "eta_ms": serde_json::Value::Null,
        }),
    );

    // Run clustering per watched folder and persist hierarchical Smart Folders
    if let Ok(indexed_vecs) = store.get_indexed_file_vectors().await {
        let master_vf = store.ensure_master_smart_folders_root().await.ok();
        let roots = store.get_roots().await.unwrap_or_default();
        for root in roots {
            let root_vecs: Vec<(File, Vec<f32>)> = indexed_vecs
                .iter()
                .filter(|(f, _)| f.root_id == root.id)
                .cloned()
                .collect();
            if root_vecs.len() < 2 {
                continue;
            }
            let folder_name = root.label.clone().unwrap_or_else(|| {
                Path::new(&root.abs_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Folder")
                    .to_string()
            });
            let parent_label = format!("{} (Smart Folder)", folder_name);
            let base_id = store.next_cluster_id().await.unwrap_or(1);
            if let Some((clusters, assignments)) = build_smart_folders(
                &root_vecs,
                None,
                None,
                master_vf,
                Some(&folder_name),
                base_id,
            )
            .await
            {
                let _ = store
                    .replace_folder_clusters(&parent_label, clusters, assignments)
                    .await;
            }
        }
    }

    let clusters_created = store.count_clusters().await.unwrap_or(0);

    let duration_ms = start.elapsed().as_millis() as u64;

    let _ = app.emit(
        "reindex_progress",
        serde_json::json!({
            "processed": total_files,
            "total": total_files,
            "percent": 100.0,
            "phase": "completed",
            "current_file": serde_json::Value::Null,
            "elapsed_ms": duration_ms,
            "eta_ms": 0,
        }),
    );

    Ok(MlReindexResult {
        files_processed,
        chunks_embedded,
        duplicates_found,
        clusters_created,
        duration_ms,
    })
}

fn title_case_word(w: &str) -> String {
    let mut chars = w.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

fn format_semantic_cluster_label(
    top_terms: &[(String, f32)],
    files_in_cluster: &[&File],
) -> String {
    let generic = [
        "file",
        "files",
        "document",
        "documents",
        "copy",
        "final",
        "new",
    ];
    let clean_terms: Vec<String> = top_terms
        .iter()
        .map(|(t, _)| t.trim().to_lowercase())
        .filter(|t| t.len() >= 2 && !generic.contains(&t.as_str()))
        .take(3)
        .map(|t| title_case_word(&t))
        .collect();

    if !clean_terms.is_empty() {
        return clean_terms.join(" & ");
    }

    let mut cat_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for f in files_in_cluster {
        if let Some(ref cat) = f.primary_category {
            *cat_counts.entry(cat.clone()).or_default() += 1;
        } else if let Some(ref ext) = f.extension {
            *cat_counts
                .entry(format!("{} Files", ext.to_uppercase()))
                .or_default() += 1;
        }
    }
    cat_counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(k, _)| k)
        .unwrap_or_else(|| "General Documents".to_string())
}

async fn build_smart_folders(
    indexed_vecs: &[(File, Vec<f32>)],
    min_cluster_size_override: Option<usize>,
    max_clusters_override: Option<usize>,
    master_virtual_folder_id: Option<i64>,
    parent_folder_name: Option<&str>,
    base_id: i64,
) -> Option<(Vec<filemind_core::models::Cluster>, Vec<(i64, Option<i64>)>)> {
    if indexed_vecs.len() < 2 {
        return None;
    }

    let embeddings: Vec<Vec<f32>> = indexed_vecs.iter().map(|(_, v)| v.clone()).collect();
    let cluster_chunks: Vec<filemind_extract::DocumentChunk> =
        indexed_vecs.iter().map(|(f, _)| file_to_chunk(f)).collect();

    let default_min = if indexed_vecs.len() < 50 { 2 } else { 3 };
    let min_cluster_size = min_cluster_size_override.unwrap_or(default_min).max(2);
    let clusterer = filemind_ml::clustering::Clusterer::with_params(
        filemind_ml::clustering::ClusteringAlgorithm::Auto,
        min_cluster_size,
        2,
        max_clusters_override,
    )
    .with_seed(42);

    let labels = clusterer.get_labels(&embeddings).await.ok()?;
    let labeled = clusterer.label_clusters(&cluster_chunks, &labels).ok()?;

    let mut files_by_cluster: std::collections::HashMap<i32, Vec<&File>> =
        std::collections::HashMap::new();
    for ((f, _), &lbl) in indexed_vecs.iter().zip(labels.iter()) {
        if lbl >= 0 {
            files_by_cluster.entry(lbl).or_default().push(f);
        }
    }

    let now_ms = chrono::Utc::now().timestamp_millis();
    let has_parent = parent_folder_name.is_some();
    let parent_id = base_id;
    let child_start_id = if has_parent { base_id + 1 } else { base_id };

    let mut id_map: std::collections::HashMap<i32, i64> = std::collections::HashMap::new();
    let mut child_clusters: Vec<filemind_core::models::Cluster> = Vec::new();
    let mut next_cid = child_start_id;

    for cl in labeled {
        let cluster_files = match files_by_cluster.get(&cl.cluster_id) {
            Some(v) if !v.is_empty() => v,
            _ => continue,
        };
        let assigned_id = next_cid;
        next_cid += 1;
        id_map.insert(cl.cluster_id, assigned_id);

        let semantic_label = format_semantic_cluster_label(&cl.top_terms, cluster_files);
        let kw_list: Vec<String> = cl.top_terms.iter().map(|(t, _)| t.clone()).collect();
        child_clusters.push(filemind_core::models::Cluster {
            id: assigned_id,
            label: semantic_label,
            top_keywords_json: Some(serde_json::to_string(&kw_list).unwrap_or_default()),
            centroid_vec: None,
            file_count: cluster_files.len() as i32,
            is_user_renamed: 0,
            updated_at: now_ms,
            virtual_folder_id: master_virtual_folder_id,
            parent_cluster_id: if has_parent { Some(parent_id) } else { None },
            depth: if has_parent { 1 } else { 0 },
        });
    }

    if child_clusters.is_empty() {
        return None;
    }

    let assignments: Vec<(i64, Option<i64>)> = indexed_vecs
        .iter()
        .zip(labels.iter())
        .map(|((f, _), &lbl)| (f.id, id_map.get(&lbl).copied()))
        .collect();

    let total_assigned = assignments.iter().filter(|(_, cid)| cid.is_some()).count() as i32;
    let mut all_clusters = Vec::with_capacity(child_clusters.len() + 1);
    if let Some(folder_name) = parent_folder_name {
        all_clusters.push(filemind_core::models::Cluster {
            id: parent_id,
            label: format!("{} (Smart Folder)", folder_name),
            top_keywords_json: Some("[]".to_string()),
            centroid_vec: None,
            file_count: total_assigned,
            is_user_renamed: 0,
            updated_at: now_ms,
            virtual_folder_id: master_virtual_folder_id,
            parent_cluster_id: None,
            depth: 0,
        });
    }
    all_clusters.extend(child_clusters);

    Some((all_clusters, assignments))
}

#[tauri::command]
pub async fn clear_smart_folders_data(state: State<'_, AppState>) -> Result<(), String> {
    state
        .store
        .clear_smart_folders_data()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_clusters(state: State<'_, AppState>, ids: Vec<i64>) -> Result<usize, String> {
    state
        .store
        .delete_clusters(ids)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn create_smart_folders_with_params(
    state: State<'_, AppState>,
    folder_ids: Option<Vec<i64>>,
    min_cluster_size: Option<usize>,
    max_clusters: Option<usize>,
) -> Result<Vec<ClusterInfo>, String> {
    let store = &state.store;
    let mut indexed_vecs = store
        .get_indexed_file_vectors()
        .await
        .map_err(|e| e.to_string())?;

    if let Some(ref fids) = folder_ids {
        if !fids.is_empty() {
            indexed_vecs.retain(|(f, _)| fids.contains(&f.root_id));
        }
    }

    if indexed_vecs.len() < 2 {
        return Err(
            "At least 2 indexed files are required to create Smart Folders. Run Re-index first."
                .to_string(),
        );
    }

    let master_vf = store
        .ensure_master_smart_folders_root()
        .await
        .map_err(|e| e.to_string())?;

    let folder_name = if let Some(ref fids) = folder_ids {
        if fids.len() == 1 {
            let roots = store.get_roots().await.unwrap_or_default();
            roots
                .into_iter()
                .find(|r| r.id == fids[0])
                .map(|r| {
                    r.label.unwrap_or_else(|| {
                        Path::new(&r.abs_path)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("Folder")
                            .to_string()
                    })
                })
                .unwrap_or_else(|| "Selected Folder".to_string())
        } else {
            "All Indexed Folders".to_string()
        }
    } else {
        "All Indexed Folders".to_string()
    };

    let base_id = store.next_cluster_id().await.unwrap_or(1);
    let (clusters, assignments) = build_smart_folders(
        &indexed_vecs,
        min_cluster_size,
        max_clusters,
        Some(master_vf),
        Some(&folder_name),
        base_id,
    )
    .await
    .ok_or_else(|| {
        "No clusters met the minimum cluster size threshold. Try lowering min cluster size."
            .to_string()
    })?;

    let parent_label = format!("{} (Smart Folder)", folder_name);
    store
        .replace_folder_clusters(&parent_label, clusters, assignments)
        .await
        .map_err(|e| e.to_string())?;

    get_clusters(state).await
}

/// ML Re-indexing result
#[derive(Debug, Serialize, Deserialize)]
pub struct MlReindexResult {
    pub files_processed: usize,
    pub chunks_embedded: usize,
    pub duplicates_found: usize,
    pub clusters_created: usize,
    pub duration_ms: u64,
}

/// Generate a snippet from file content for search results
fn generate_snippet(file: &filemind_core::models::File, query: &str) -> Option<String> {
    file.text_preview.as_ref().map(|preview| {
        // Simple snippet: find query terms in preview and show context
        let query_lower = query.to_lowercase();
        let preview_lower = preview.to_lowercase();
        if let Some(pos) = preview_lower.find(&query_lower) {
            let start = pos.saturating_sub(50);
            let end = (pos + query.len() + 50).min(preview.len());
            format!("...{}...", &preview[start..end])
        } else {
            // Return first 150 chars
            let end = 150.min(preview.len());
            format!("{}...", &preview[..end])
        }
    })
}

/// Check if a file is a duplicate
async fn check_duplicate(store: &Arc<filemind_store::Store>, file_id: i64) -> Result<bool, String> {
    // Check if file has a simhash that matches other files
    if let Ok(Some(file)) = store.get_file(file_id).await {
        if let Some(simhash) = file.simhash64 {
            // Search for other files with same simhash
            let duplicates = store.write_blocking(move |conn| {
                filemind_store::repository::FilesRepo::get_by_simhash(conn, simhash, 0)
            });
            if let Ok(duplicates) = duplicates {
                return Ok(duplicates.len() > 1);
            }
        }
    }
    Ok(false)
}

// ============================================================================
// Diagnostics Commands (already defined above, just need to be exposed)
// ============================================================================

// ============================================================================
// Virtual Folders / Shortcuts Commands
// ============================================================================

/// Get all virtual folders (smart folders + shortcuts)
#[tauri::command]
pub async fn get_virtual_folders(
    state: State<'_, AppState>,
) -> Result<Vec<filemind_core::models::VirtualFolder>, String> {
    state
        .store
        .get_virtual_folders()
        .await
        .map_err(|e| e.to_string())
}

/// Create a virtual folder (saved search)
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_virtual_folder(
    state: State<'_, AppState>,
    name: String,
    description: Option<String>,
    query_json: String,
    icon: Option<String>,
    color: Option<String>,
    sort_order: i32,
    owner_root_id: Option<i64>,
) -> Result<i64, String> {
    state
        .store
        .create_virtual_folder(
            &name,
            description.as_deref(),
            &query_json,
            icon.as_deref(),
            color.as_deref(),
            sort_order,
            owner_root_id,
        )
        .await
        .map_err(|e| e.to_string())
}

/// Create a shortcut (alias to existing path)
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_shortcut(
    state: State<'_, AppState>,
    name: String,
    target_path: String,
    icon: Option<String>,
    color: Option<String>,
    sort_order: i32,
    owner_root_id: Option<i64>,
) -> Result<i64, String> {
    state
        .store
        .create_shortcut(
            &name,
            &target_path,
            icon.as_deref(),
            color.as_deref(),
            sort_order,
            owner_root_id,
        )
        .await
        .map_err(|e| e.to_string())
}

/// Update a virtual folder
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn update_virtual_folder(
    state: State<'_, AppState>,
    id: i64,
    name: Option<String>,
    description: Option<String>,
    query_json: Option<String>,
    is_shortcut: Option<bool>,
    target_path: Option<String>,
    icon: Option<String>,
    color: Option<String>,
    sort_order: Option<i32>,
    owner_root_id: Option<i64>,
) -> Result<(), String> {
    state
        .store
        .update_virtual_folder(
            id,
            name.as_deref(),
            description.as_deref(),
            query_json.as_deref(),
            is_shortcut,
            target_path.as_deref(),
            icon.as_deref(),
            color.as_deref(),
            sort_order,
            owner_root_id,
        )
        .await
        .map_err(|e| e.to_string())
}

/// Delete a virtual folder
#[tauri::command]
pub async fn delete_virtual_folder(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state
        .store
        .delete_virtual_folder(id)
        .await
        .map_err(|e| e.to_string())
}

/// Resolve a shortcut to its target path
#[tauri::command]
pub async fn resolve_shortcut(
    state: State<'_, AppState>,
    id: i64,
) -> Result<Option<String>, String> {
    state
        .store
        .resolve_shortcut(id)
        .await
        .map_err(|e| e.to_string())
}

// ============================================================================
// Semantic Links (A-MEM) Commands
// ============================================================================

/// Create a semantic link (A-MEM)
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn create_semantic_link(
    state: State<'_, AppState>,
    source_type: String,
    source_id: i64,
    target_type: String,
    target_id: i64,
    link_type: String,
    strength: f32,
    provenance: Option<String>,
    metadata_json: Option<String>,
) -> Result<i64, String> {
    state
        .store
        .create_semantic_link(
            &source_type,
            source_id,
            &target_type,
            target_id,
            &link_type,
            strength,
            provenance.as_deref(),
            metadata_json.as_deref(),
        )
        .await
        .map_err(|e| e.to_string())
}

/// Get semantic links from a source
#[tauri::command]
pub async fn get_semantic_links_from(
    state: State<'_, AppState>,
    source_type: String,
    source_id: i64,
    limit: usize,
) -> Result<Vec<filemind_core::models::SemanticLink>, String> {
    state
        .store
        .get_semantic_links_from(&source_type, source_id, limit)
        .await
        .map_err(|e| e.to_string())
}

/// Get semantic links to a target
#[tauri::command]
pub async fn get_semantic_links_to(
    state: State<'_, AppState>,
    target_type: String,
    target_id: i64,
    limit: usize,
) -> Result<Vec<filemind_core::models::SemanticLink>, String> {
    state
        .store
        .get_semantic_links_to(&target_type, target_id, limit)
        .await
        .map_err(|e| e.to_string())
}

/// Get all semantic links for a file (bidirectional)
#[tauri::command]
pub async fn get_semantic_links_for_file(
    state: State<'_, AppState>,
    file_id: i64,
    limit: usize,
) -> Result<Vec<filemind_core::models::SemanticLink>, String> {
    state
        .store
        .get_semantic_links_for_file(file_id, limit)
        .await
        .map_err(|e| e.to_string())
}

/// Get semantic links by type
#[tauri::command]
pub async fn get_semantic_links_by_type(
    state: State<'_, AppState>,
    link_type: String,
    limit: usize,
) -> Result<Vec<filemind_core::models::SemanticLink>, String> {
    state
        .store
        .get_semantic_links_by_type(&link_type, limit)
        .await
        .map_err(|e| e.to_string())
}

/// Delete a semantic link
#[tauri::command]
pub async fn delete_semantic_link(
    state: State<'_, AppState>,
    source_type: String,
    source_id: i64,
    target_type: String,
    target_id: i64,
    link_type: String,
) -> Result<(), String> {
    state
        .store
        .delete_semantic_link(&source_type, source_id, &target_type, target_id, &link_type)
        .await
        .map_err(|e| e.to_string())
}

// ============================================================================
// Co-Access Edges (A-MEM) Commands
// ============================================================================

/// Record co-access between two files (A-MEM)
#[tauri::command]
pub async fn record_co_access(
    state: State<'_, AppState>,
    file_a: i64,
    file_b: i64,
) -> Result<(), String> {
    state
        .store
        .record_co_access(file_a, file_b)
        .await
        .map_err(|e| e.to_string())
}

/// Get top co-accessed files for a file
#[tauri::command]
pub async fn get_top_co_accessed(
    state: State<'_, AppState>,
    file_id: i64,
    limit: usize,
) -> Result<Vec<(i64, i64)>, String> {
    state
        .store
        .get_top_co_accessed(file_id, limit)
        .await
        .map_err(|e| e.to_string())
}

/// Get co-access edges
#[tauri::command]
pub async fn get_co_access_edges(
    state: State<'_, AppState>,
    limit: usize,
) -> Result<Vec<filemind_core::models::CoAccessEdge>, String> {
    state
        .store
        .get_co_access_edges(limit)
        .await
        .map_err(|e| e.to_string())
}

/// Get co-access edge between two files
#[tauri::command]
pub async fn get_co_access_edge(
    state: State<'_, AppState>,
    file_a: i64,
    file_b: i64,
) -> Result<Option<filemind_core::models::CoAccessEdge>, String> {
    state
        .store
        .get_co_access_edge(file_a, file_b)
        .await
        .map_err(|e| e.to_string())
}

// ============================================================================
// Windows Explorer Integration Commands
// ============================================================================

#[derive(Debug, Serialize, Deserialize)]
pub struct ExplorerIntegrationStatus {
    pub registered: bool,
    pub portable_mode: bool,
}

/// Get current Windows Explorer integration status
#[tauri::command]
pub async fn get_explorer_integration_status(
    state: State<'_, AppState>,
) -> Result<ExplorerIntegrationStatus, String> {
    let registered = crate::explorer_integration::is_explorer_menu_registered();
    Ok(ExplorerIntegrationStatus {
        registered,
        portable_mode: state.paths.is_portable,
    })
}

/// Enable or disable Windows Explorer context menu integration
#[tauri::command]
pub async fn set_explorer_integration(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<ExplorerIntegrationStatus, String> {
    if enabled {
        crate::explorer_integration::register_explorer_menu()?;
    } else {
        crate::explorer_integration::unregister_explorer_menu()?;
    }
    let registered = crate::explorer_integration::is_explorer_menu_registered();
    Ok(ExplorerIntegrationStatus {
        registered,
        portable_mode: state.paths.is_portable,
    })
}

/// Consume and return any pending deep action from startup or single-instance routing
#[tauri::command]
pub async fn consume_pending_deep_action(
    state: State<'_, AppState>,
) -> Result<Option<crate::explorer_integration::DeepActionPayload>, String> {
    let mut action_lock = state.startup_deep_action.lock().await;
    let action = action_lock.take();
    Ok(action)
}

/// List directory contents with FileMind metadata (indexed files show category, tags, etc.)
#[tauri::command]
pub async fn list_directory_contents(
    state: State<'_, AppState>,
    path: String,
) -> Result<DirectoryListing, String> {
    let path_buf = std::path::PathBuf::from(&path);

    if !path_buf.exists() {
        return Err(format!("Path does not exist: {}", path));
    }

    if !path_buf.is_dir() {
        return Err(format!("Path is not a directory: {}", path));
    }

    let mut entries = Vec::new();
    let store = &state.store;

    // Read directory entries
    let read_dir = std::fs::read_dir(&path_buf).map_err(|e| e.to_string())?;

    for entry in read_dir {
        let entry = entry.map_err(|e| e.to_string())?;
        let entry_path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();

        let is_dir = entry_path.is_dir();
        let size = if is_dir {
            0
        } else {
            entry.metadata().map(|m| m.len()).unwrap_or(0) as i64
        };
        let modified = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        let extension = if is_dir {
            None
        } else {
            entry_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_lowercase())
        };

        // Check if file is indexed in database
        let mut category = None;
        let mut tags = Vec::new();
        let mut file_id = None;
        let mut summary = None;
        let mut indexed = false;

        if !is_dir {
            // Try to find file in database by absolute path
            if let Ok(Some(file)) = store.get_file_by_path(&entry_path.to_string_lossy()).await {
                indexed = true;
                file_id = Some(file.id);
                category = file.primary_category;
                tags = store.get_file_tags(file.id).await.unwrap_or_default();
                summary = file.extractive_summary;
            }
        }

        entries.push(DirectoryEntry {
            name,
            path: entry_path.to_string_lossy().to_string(),
            is_dir,
            size,
            modified,
            extension,
            category,
            tags,
            file_id,
            summary,
            indexed,
        });
    }

    // Sort: directories first, then files, both alphabetically
    entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    });

    Ok(DirectoryListing {
        current_path: path_buf.to_string_lossy().to_string(),
        parent_path: path_buf.parent().map(|p| p.to_string_lossy().to_string()),
        entries,
    })
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DirectoryEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: i64,
    pub modified: i64,
    pub extension: Option<String>,
    pub category: Option<String>,
    pub tags: Vec<String>,
    pub file_id: Option<i64>,
    pub summary: Option<String>,
    pub indexed: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct DirectoryListing {
    pub current_path: String,
    pub parent_path: Option<String>,
    pub entries: Vec<DirectoryEntry>,
}

/// Indexing tier for smart file-type handling
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexingTier {
    FullContent,
    ApplicationMetadata(&'static str),
    LargeOrModelBinary(&'static str),
}

const LARGE_BINARY_THRESHOLD_BYTES: i64 = 25 * 1024 * 1024;

/// Classify a file into its indexing tier so applications, model weights,
/// archives, and huge opaque binaries get metadata+FTS5 indexing without wasting
/// ONNX embedding cycles.
pub fn classify_indexing_tier(extension: Option<&str>, size_bytes: i64) -> IndexingTier {
    let ext = extension
        .unwrap_or("")
        .trim_start_matches('.')
        .to_lowercase();

    if matches!(
        ext.as_str(),
        "exe"
            | "msi"
            | "msix"
            | "appx"
            | "lnk"
            | "bat"
            | "cmd"
            | "app"
            | "dmg"
            | "pkg"
            | "deb"
            | "rpm"
    ) {
        return IndexingTier::ApplicationMetadata("Applications");
    }

    if matches!(
        ext.as_str(),
        "onnx" | "safetensors" | "gguf" | "ggml" | "pt" | "pth" | "ckpt" | "h5" | "pb" | "tflite"
    ) {
        return IndexingTier::LargeOrModelBinary("Models");
    }

    if matches!(
        ext.as_str(),
        "zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "bz2" | "tgz"
    ) {
        return IndexingTier::LargeOrModelBinary("Archives");
    }

    if matches!(ext.as_str(), "iso" | "img" | "vmdk" | "vhdx") {
        return IndexingTier::LargeOrModelBinary("Disk Images");
    }

    if matches!(ext.as_str(), "dll" | "so" | "dylib" | "pdb" | "lib" | "bin") {
        return IndexingTier::LargeOrModelBinary("Binaries");
    }

    if matches!(
        ext.as_str(),
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "mp3" | "wav" | "flac" | "ogg" | "m4a"
    ) {
        return IndexingTier::LargeOrModelBinary("Media");
    }

    let is_document = matches!(
        ext.as_str(),
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "rtf"
    );
    if !is_document && size_bytes > LARGE_BINARY_THRESHOLD_BYTES {
        return IndexingTier::LargeOrModelBinary("Large Data");
    }

    IndexingTier::FullContent
}

fn extract_filename_keywords(filename: &str) -> Vec<String> {
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    stem.split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.len() >= 2)
        .map(|s| s.to_lowercase())
        .collect()
}

fn should_skip_live_walk_dir(name: &str) -> bool {
    let lower = name.to_lowercase();
    matches!(
        lower.as_str(),
        "windows"
            | "$recycle.bin"
            | "system volume information"
            | "winsxs"
            | "node_modules"
            | ".git"
            | "target"
            | "__pycache__"
            | ".venv"
            | "venv"
            | "package cache"
            | "packages"
    )
}

/// Live bounded filesystem search across any directory (or user home by default)
#[tauri::command]
pub async fn search_filesystem(
    state: State<'_, AppState>,
    query: String,
    root_path: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<SearchResult>, String> {
    run_filesystem_search(
        &state.store,
        &query,
        root_path.as_deref(),
        limit.unwrap_or(100),
    )
    .await
}

async fn run_filesystem_search(
    store: &Arc<filemind_store::Store>,
    query: &str,
    root_path: Option<&str>,
    limit: usize,
) -> Result<Vec<SearchResult>, String> {
    let (clean_query, filters) = parse_inline_filters(query);
    let terms: Vec<String> = clean_query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();

    let has_filters = filters.extensions.is_some()
        || filters.size_min.is_some()
        || filters.size_max.is_some()
        || filters.folder.is_some();

    if terms.is_empty() && !has_filters {
        return Ok(Vec::new());
    }

    let walk_root = match root_path {
        Some(p) if !p.trim().is_empty() => std::path::PathBuf::from(p),
        _ => std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| std::path::PathBuf::from("C:\\")),
    };

    if !walk_root.exists() {
        return Ok(Vec::new());
    }

    #[derive(Clone)]
    struct FsCandidate {
        path_str: String,
        name: String,
        size: i64,
        ext: Option<String>,
        modified: i64,
    }

    let limit = limit.clamp(1, 200);
    let candidates = tokio::task::spawn_blocking(move || {
        use ignore::WalkBuilder;
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Mutex,
        };
        use std::time::Instant;

        let found: Arc<Mutex<Vec<FsCandidate>>> = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let start = Instant::now();
        let max_duration = std::time::Duration::from_millis(2000);

        WalkBuilder::new(&walk_root)
            .hidden(true)
            .git_ignore(false)
            .git_global(false)
            .git_exclude(false)
            .max_depth(Some(8))
            .threads(4)
            .filter_entry(|entry| {
                if entry.depth() == 0 {
                    return true;
                }
                if entry.file_type().is_some_and(|ft| ft.is_dir()) {
                    if let Some(name) = entry.file_name().to_str() {
                        return !should_skip_live_walk_dir(name);
                    }
                }
                true
            })
            .build_parallel()
            .run(|| {
                let found = Arc::clone(&found);
                let stop = Arc::clone(&stop);
                let terms = terms.clone();
                let ext_filter = filters.extensions.clone();
                let size_min = filters.size_min;
                let size_max = filters.size_max;
                let folder_filter = filters.folder.clone();

                Box::new(move |res| {
                    if stop.load(Ordering::Relaxed) || start.elapsed() > max_duration {
                        stop.store(true, Ordering::Relaxed);
                        return ignore::WalkState::Quit;
                    }

                    let Ok(entry) = res else {
                        return ignore::WalkState::Continue;
                    };
                    if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                        return ignore::WalkState::Continue;
                    }

                    let path = entry.path();
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string();
                    let path_str = path.to_string_lossy().to_string();
                    let lower_name = name.to_lowercase();
                    let lower_path = path_str.to_lowercase();

                    if !terms
                        .iter()
                        .all(|t| lower_name.contains(t) || lower_path.contains(t))
                    {
                        return ignore::WalkState::Continue;
                    }

                    let ext = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_lowercase());
                    if let Some(ref allowed) = ext_filter {
                        if !ext
                            .as_ref()
                            .is_some_and(|e| allowed.iter().any(|a| a.eq_ignore_ascii_case(e)))
                        {
                            return ignore::WalkState::Continue;
                        }
                    }
                    if let Some(ref f) = folder_filter {
                        if !lower_path.contains(&f.to_lowercase()) {
                            return ignore::WalkState::Continue;
                        }
                    }

                    let Ok(meta) = entry.metadata() else {
                        return ignore::WalkState::Continue;
                    };
                    let size = meta.len() as i64;
                    if let Some(min) = size_min {
                        if size < min {
                            return ignore::WalkState::Continue;
                        }
                    }
                    if let Some(max) = size_max {
                        if size > max {
                            return ignore::WalkState::Continue;
                        }
                    }
                    let modified = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(0);

                    if let Ok(mut guard) = found.lock() {
                        if guard.len() < limit {
                            guard.push(FsCandidate {
                                path_str,
                                name,
                                size,
                                ext,
                                modified,
                            });
                            if guard.len() >= limit {
                                stop.store(true, Ordering::Relaxed);
                                return ignore::WalkState::Quit;
                            }
                        } else {
                            stop.store(true, Ordering::Relaxed);
                            return ignore::WalkState::Quit;
                        }
                    }

                    ignore::WalkState::Continue
                })
            });

        found.lock().map(|g| g.clone()).unwrap_or_default()
    })
    .await
    .map_err(|e| e.to_string())?;

    let mut results = Vec::with_capacity(candidates.len());
    for (
        idx,
        FsCandidate {
            path_str,
            name,
            size,
            ext,
            modified,
        },
    ) in candidates.into_iter().enumerate()
    {
        if let Ok(Some(file)) = store.get_file_by_path(&path_str).await {
            let tags = store.get_file_tags(file.id).await.unwrap_or_default();
            let snippet = generate_snippet(&file, &clean_query);
            let is_duplicate = check_duplicate(store, file.id).await.unwrap_or(false);
            results.push(SearchResult {
                file_id: file.id,
                path: file.abs_path,
                name: file.filename,
                size: file.size_bytes,
                extension: file.extension,
                modified: file.mtime_ns,
                category: file.primary_category,
                tags,
                summary: file.extractive_summary,
                score: 0.75,
                snippet,
                is_duplicate,
            });
        } else {
            let tier_cat = match classify_indexing_tier(ext.as_deref(), size) {
                IndexingTier::ApplicationMetadata(cat) | IndexingTier::LargeOrModelBinary(cat) => {
                    Some(cat.to_string())
                }
                IndexingTier::FullContent => None,
            };
            results.push(SearchResult {
                file_id: -((idx + 1) as i64),
                path: path_str,
                name,
                size,
                extension: ext,
                modified,
                category: tier_cat,
                tags: Vec::new(),
                summary: None,
                score: 0.5,
                snippet: Some("On disk (outside watched folders)".to_string()),
                is_duplicate: false,
            });
        }
    }

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_indexing_tier() {
        assert_eq!(
            classify_indexing_tier(Some("exe"), 1024),
            IndexingTier::ApplicationMetadata("Applications")
        );
        assert_eq!(
            classify_indexing_tier(Some("onnx"), 10_000_000),
            IndexingTier::LargeOrModelBinary("Models")
        );
        assert_eq!(
            classify_indexing_tier(Some("zip"), 1024),
            IndexingTier::LargeOrModelBinary("Archives")
        );
        assert_eq!(
            classify_indexing_tier(Some("csv"), 30 * 1024 * 1024),
            IndexingTier::LargeOrModelBinary("Large Data")
        );
        assert_eq!(
            classify_indexing_tier(Some("pdf"), 30 * 1024 * 1024),
            IndexingTier::FullContent
        );
        assert_eq!(
            classify_indexing_tier(Some("txt"), 512),
            IndexingTier::FullContent
        );
    }

    #[tokio::test]
    async fn test_run_filesystem_search_finds_matching_files() {
        let dir = std::env::temp_dir().join(format!("fm_fs_search_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("test.db");
        let store = Arc::new(
            filemind_store::Store::new(&db_path, filemind_core::Config::default()).unwrap(),
        );
        let sub = dir.join("Apps");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("MyCoolInstaller.exe"), b"MZ").unwrap();
        std::fs::write(sub.join("notes.txt"), b"hello").unwrap();

        let res = run_filesystem_search(&store, "MyCoolInstaller", Some(dir.to_str().unwrap()), 10)
            .await
            .unwrap();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].name, "MyCoolInstaller.exe");
        assert_eq!(res[0].category.as_deref(), Some("Applications"));

        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn test_cluster_indexed_files_creates_smart_folders() {
        let make_file = |id: i64, name: &str, preview: &str| File {
            id,
            root_id: 1,
            rel_path: name.to_string(),
            abs_path: format!("C:\\docs\\{}", name),
            parent_rel_path: String::new(),
            filename: name.to_string(),
            extension: Some("txt".to_string()),
            size_bytes: 100,
            mtime_ns: 0,
            ctime_ns: None,
            inode_id: None,
            device_id: None,
            blake3_hash: None,
            simhash64: None,
            minhash_sig: None,
            text_preview: Some(preview.to_string()),
            extractive_summary: None,
            keywords_json: None,
            doc_vector: None,
            cluster_id: None,
            primary_category: None,
            category_confidence: None,
            status: "indexed".to_string(),
            indexed_model: None,
            last_indexed_at: None,
            error_msg: None,
        };

        let items = vec![
            (
                make_file(
                    1,
                    "resume.txt",
                    "software engineer resume skills experience",
                ),
                vec![1.0, 0.0, 0.0, 0.0],
            ),
            (
                make_file(
                    2,
                    "cv_2026.txt",
                    "curriculum vitae software engineer projects",
                ),
                vec![0.98, 0.05, 0.0, 0.0],
            ),
            (
                make_file(3, "invoice_jan.txt", "invoice payment total amount billing"),
                vec![0.0, 1.0, 0.0, 0.0],
            ),
            (
                make_file(4, "invoice_feb.txt", "monthly invoice receipt payment due"),
                vec![0.05, 0.98, 0.0, 0.0],
            ),
            (
                make_file(5, "tax_receipt.txt", "tax invoice financial statement"),
                vec![0.02, 0.95, 0.0, 0.0],
            ),
        ];

        let (clusters, assignments) =
            build_smart_folders(&items, None, None, None, Some("Docs"), 1)
                .await
                .expect("expected clusters");
        assert!(
            clusters.len() >= 3,
            "expected parent container + at least 2 child smart folders, got {}",
            clusters.len()
        );
        assert_eq!(clusters[0].label, "Docs (Smart Folder)");
        assert_eq!(clusters[0].depth, 0);
        assert_eq!(clusters[0].file_count, 5);
        assert!(clusters
            .iter()
            .skip(1)
            .all(|c| c.parent_cluster_id == Some(1) && c.depth == 1));
        assert!(clusters
            .iter()
            .skip(1)
            .all(|c| !c.label.starts_with("cluster_")));
        assert_eq!(assignments.len(), 5);
        assert!(assignments.iter().all(|(_, cid)| cid.is_some()));
    }
}

use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize)]
pub struct UserFolderEntry {
    pub name: String,
    pub path: String,
    pub is_drive: bool,
    pub parent_path: Option<String>,
}

#[tauri::command]
pub async fn list_user_folders() -> Result<Vec<UserFolderEntry>, String> {
    let mut entries = Vec::new();

    #[cfg(target_os = "windows")]
    {
        // Known folders on Windows
        let known_folders = vec![
            ("Desktop", dirs::desktop_dir()),
            ("Documents", dirs::document_dir()),
            ("Downloads", dirs::download_dir()),
            ("Pictures", dirs::picture_dir()),
            ("Music", dirs::audio_dir()),
            ("Videos", dirs::video_dir()),
        ];

        for (name, path_opt) in known_folders {
            if let Some(path) = path_opt {
                if path.exists() && path.is_dir() {
                    entries.push(UserFolderEntry {
                        name: name.to_string(),
                        path: path.to_string_lossy().to_string(),
                        is_drive: false,
                        parent_path: path.parent().map(|p| p.to_string_lossy().to_string()),
                    });
                }
            }
        }

        // Drives
        for letter in b'C'..=b'Z' {
            let drive_letter = letter as char;
            let path = format!("{}:\\", drive_letter);
            let path_buf = PathBuf::from(&path);
            if path_buf.exists() && path_buf.is_dir() {
                entries.push(UserFolderEntry {
                    name: format!("{} Drive", drive_letter),
                    path,
                    is_drive: true,
                    parent_path: None,
                });
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        // Unix-like: home directory + common subdirs + mount points
        if let Some(home) = dirs::home_dir() {
            entries.push(UserFolderEntry {
                name: "Home".to_string(),
                path: home.to_string_lossy().to_string(),
                is_drive: false,
                parent_path: home.parent().map(|p| p.to_string_lossy().to_string()),
            });

            let common = vec![
                "Desktop",
                "Documents",
                "Downloads",
                "Pictures",
                "Music",
                "Videos",
            ];
            for name in common {
                let path = home.join(name);
                if path.exists() && path.is_dir() {
                    entries.push(UserFolderEntry {
                        name: name.to_string(),
                        path: path.to_string_lossy().to_string(),
                        is_drive: false,
                        parent_path: Some(home.to_string_lossy().to_string()),
                    });
                }
            }
        }

        // Mount points
        for mount in ["/media", "/mnt", "/Volumes"] {
            let path = PathBuf::from(mount);
            if path.exists() && path.is_dir() {
                if let Ok(read_dir) = std::fs::read_dir(&path) {
                    for entry in read_dir.flatten() {
                        let entry_path = entry.path();
                        if entry_path.is_dir() {
                            entries.push(UserFolderEntry {
                                name: entry.file_name().to_string_lossy().to_string(),
                                path: entry_path.to_string_lossy().to_string(),
                                is_drive: true,
                                parent_path: Some(mount.to_string()),
                            });
                        }
                    }
                }
            }
        }
    }

    Ok(entries)
}

// ============================================================================
// Sample Playground & Live E2E Self-Check Commands
// ============================================================================

#[derive(Debug, Serialize, Deserialize)]
pub struct PlaygroundSetupResult {
    pub folder_id: i64,
    pub folder_path: String,
    pub files_created: usize,
    pub files_indexed: usize,
    pub clusters_created: usize,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PlaygroundCheckItem {
    pub name: String,
    pub passed: bool,
    pub detail: String,
    pub duration_ms: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PlaygroundE2EReport {
    pub folder_path: String,
    pub all_passed: bool,
    pub checks: Vec<PlaygroundCheckItem>,
    pub total_duration_ms: u64,
}

fn write_sample_playground_files(root: &Path) -> Result<usize, String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let invoice_jan = "Invoice #2026-01\nVendor: CloudCompute Corp\nTotal Due: $1,250.00\nBilling Period: January 2026\nPayment Terms: Net 30 days.";
    let samples: Vec<(&str, &[u8])> = vec![
        (
            "Research_ML_Transformers.txt",
            b"Transformer neural networks rely on multi-head self-attention mechanisms for natural language processing and deep learning sequence modeling.",
        ),
        (
            "Deep_Learning_Survey.md",
            b"# Deep Learning Survey\n\nConvolutional neural networks, gradient descent optimization, and attention architectures in modern artificial intelligence research.",
        ),
        ("Invoice_January_2026.txt", invoice_jan.as_bytes()),
        ("Invoice_January_2026_Copy.txt", invoice_jan.as_bytes()),
        (
            "Invoice_February_2026.txt",
            b"Invoice #2026-02\nVendor: CloudCompute Corp\nTotal Due: $1,420.00\nBilling Period: February 2026\nAccounting ledger receipt.",
        ),
        (
            "Team_Meeting_Notes.md",
            b"# Sprint Planning Meeting Notes\n\nAction items: finalize quarterly roadmap, review pull requests, schedule architecture sync.",
        ),
        (
            "AppInstaller_Mock.exe",
            b"MZ\x90\x00SampleExecutableMetadataOnly",
        ),
    ];

    for (name, bytes) in &samples {
        std::fs::write(root.join(name), bytes).map_err(|e| e.to_string())?;
    }
    Ok(samples.len())
}

#[tauri::command]
pub async fn create_sample_playground(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<PlaygroundSetupResult, String> {
    let playground_dir = std::env::temp_dir().join("FileMind_Sample_Playground");
    let files_created = write_sample_playground_files(&playground_dir)?;
    let folder_path = playground_dir.to_string_lossy().to_string();

    let existing_roots = state.store.get_roots().await.map_err(|e| e.to_string())?;
    let root = if let Some(found) = existing_roots
        .into_iter()
        .find(|r| r.abs_path.eq_ignore_ascii_case(&folder_path))
    {
        found
    } else {
        state
            .store
            .add_root(&folder_path, Some("Sample Playground"))
            .await
            .map_err(|e| e.to_string())?
    };

    // Scan synchronously so files are immediately available in DB
    let scanner_cfg = state.config.read().await.scanner.clone();
    let scanner = filemind_scanner::scanner::DiskScanner::new(state.store.clone(), scanner_cfg);
    let _scan_summary = scanner
        .scan_root(root.id, &folder_path)
        .await
        .map_err(|e| e.to_string())?;

    // Index & cluster
    let reindex_res = reindex_with_ml(app, state).await?;

    Ok(PlaygroundSetupResult {
        folder_id: root.id,
        folder_path,
        files_created,
        files_indexed: reindex_res.files_processed,
        clusters_created: reindex_res.clusters_created,
    })
}

#[tauri::command]
pub async fn run_playground_e2e_check(
    state: State<'_, AppState>,
    folder_path: String,
) -> Result<PlaygroundE2EReport, String> {
    let total_start = std::time::Instant::now();
    let mut checks = Vec::new();
    let store = &state.store;

    // 1. Watched folder & scan persistence check
    let t1 = std::time::Instant::now();
    let roots = store.get_roots().await.map_err(|e| e.to_string())?;
    let root_opt = roots
        .into_iter()
        .find(|r| r.abs_path.eq_ignore_ascii_case(&folder_path));
    let (scan_ok, scan_detail, root_id_opt) = if let Some(r) = root_opt {
        let files = store.get_files_by_root(r.id).await.unwrap_or_default();
        (
            files.len() >= 7,
            format!("Root #{} has {} scanned files in SQLite", r.id, files.len()),
            Some(r.id),
        )
    } else {
        (
            false,
            format!("Watched folder not found: {}", folder_path),
            None,
        )
    };
    checks.push(PlaygroundCheckItem {
        name: "Watched Folder & Disk Scan".to_string(),
        passed: scan_ok,
        detail: scan_detail,
        duration_ms: t1.elapsed().as_millis() as u64,
    });

    // 2. ML embeddings & metadata-only tier check
    let t2 = std::time::Instant::now();
    let ml_res = state.get_ml_pipeline().await;
    let (ml_ok, ml_detail) = match ml_res {
        Ok(_) => {
            if let Some(rid) = root_id_opt {
                let files = store.get_files_by_root(rid).await.unwrap_or_default();
                let embedded_count = files.iter().filter(|f| f.doc_vector.is_some()).count();
                let exe_meta_only = files
                    .iter()
                    .any(|f| f.filename == "AppInstaller_Mock.exe" && f.status == "metadata_only");
                (
                    embedded_count >= 6 && exe_meta_only,
                    format!(
                        "{} files embedded with ML vectors; .exe marked metadata_only={}",
                        embedded_count, exe_meta_only
                    ),
                )
            } else {
                (false, "No playground root to inspect".to_string())
            }
        }
        Err(e) => (false, format!("ML pipeline unavailable: {}", e)),
    };
    checks.push(PlaygroundCheckItem {
        name: "ML Embeddings & Smart Filtering".to_string(),
        passed: ml_ok,
        detail: ml_detail,
        duration_ms: t2.elapsed().as_millis() as u64,
    });

    // 3. Keyword search (FTS5)
    let t3 = std::time::Instant::now();
    let kw_res = search_keyword(&state, "invoice", 20, &SearchFilters::default()).await;
    let (kw_ok, kw_detail) = match kw_res {
        Ok(list) => {
            let hit = list.iter().any(|r| r.name.contains("Invoice_"));
            (
                hit,
                format!("Keyword 'invoice' returned {} matches", list.len()),
            )
        }
        Err(e) => (false, e),
    };
    checks.push(PlaygroundCheckItem {
        name: "Keyword Search (FTS5)".to_string(),
        passed: kw_ok,
        detail: kw_detail,
        duration_ms: t3.elapsed().as_millis() as u64,
    });

    // 4. Semantic search (Vector similarity)
    let t4 = std::time::Instant::now();
    let sem_res = search_semantic(
        &state,
        "artificial intelligence neural networks",
        20,
        &SearchFilters::default(),
    )
    .await;
    let (sem_ok, sem_detail) = match sem_res {
        Ok(list) => {
            let hit = list
                .iter()
                .any(|r| r.name.contains("Research_ML") || r.name.contains("Deep_Learning"));
            (
                hit,
                format!(
                    "Semantic query returned {} matches (top: {})",
                    list.len(),
                    list.first().map(|r| r.name.as_str()).unwrap_or("none")
                ),
            )
        }
        Err(e) => (false, e),
    };
    checks.push(PlaygroundCheckItem {
        name: "Semantic Search (Embeddings)".to_string(),
        passed: sem_ok,
        detail: sem_detail,
        duration_ms: t4.elapsed().as_millis() as u64,
    });

    // 5. Hybrid search (RRF)
    let t5 = std::time::Instant::now();
    let hyb_res = search_hybrid(&state, "billing payment", 20, &SearchFilters::default()).await;
    let (hyb_ok, hyb_detail) = match hyb_res {
        Ok(list) => (
            !list.is_empty(),
            format!("Hybrid RRF returned {} ranked results", list.len()),
        ),
        Err(e) => (false, e),
    };
    checks.push(PlaygroundCheckItem {
        name: "Hybrid Search (RRF)".to_string(),
        passed: hyb_ok,
        detail: hyb_detail,
        duration_ms: t5.elapsed().as_millis() as u64,
    });

    // 6. Duplicate detection
    let t6 = std::time::Instant::now();
    let dup_groups = store.get_exact_duplicates().await.unwrap_or_default();
    let dup_hit = dup_groups.iter().any(|g| {
        g.iter().any(|f| {
            f.filename == "Invoice_January_2026.txt"
                || f.filename == "Invoice_January_2026_Copy.txt"
        })
    });
    checks.push(PlaygroundCheckItem {
        name: "Duplicate Detection".to_string(),
        passed: dup_hit,
        detail: format!("Found {} exact duplicate group(s)", dup_groups.len()),
        duration_ms: t6.elapsed().as_millis() as u64,
    });

    // 7. Smart Folders clustering & exact file count match
    let t7 = std::time::Instant::now();
    let clusters = store.get_clusters().await.unwrap_or_default();
    let pg_parent = clusters
        .iter()
        .find(|c| c.label.contains("Sample Playground") && c.parent_cluster_id.is_none());
    let (cluster_ok, cluster_detail) = if let Some(parent) = pg_parent {
        let children: Vec<_> = clusters
            .iter()
            .filter(|c| c.parent_cluster_id == Some(parent.id))
            .collect();
        let mut counts_match = !children.is_empty();
        for ch in &children {
            let actual = store.get_cluster_files(ch.id).await.unwrap_or_default();
            if actual.len() as i32 != ch.file_count {
                counts_match = false;
            }
        }
        (
            counts_match,
            format!(
                "Parent '{}' has {} semantic child clusters; exact counts match={}",
                parent.label,
                children.len(),
                counts_match
            ),
        )
    } else {
        (
            false,
            "Sample Playground Smart Folder not created yet".to_string(),
        )
    };
    checks.push(PlaygroundCheckItem {
        name: "Smart Folders & Exact File Counts".to_string(),
        passed: cluster_ok,
        detail: cluster_detail,
        duration_ms: t7.elapsed().as_millis() as u64,
    });

    let all_passed = checks.iter().all(|c| c.passed);
    Ok(PlaygroundE2EReport {
        folder_path,
        all_passed,
        checks,
        total_duration_ms: total_start.elapsed().as_millis() as u64,
    })
}

#[tauri::command]
pub async fn cleanup_sample_playground(
    state: State<'_, AppState>,
    folder_path: String,
) -> Result<(), String> {
    let roots = state.store.get_roots().await.map_err(|e| e.to_string())?;
    for root in roots {
        if root.abs_path.eq_ignore_ascii_case(&folder_path) {
            let parent_name = root
                .label
                .clone()
                .unwrap_or_else(|| "Sample Playground".to_string());
            let parent_label = format!("{} (Smart Folder)", parent_name);
            let _ = state
                .store
                .replace_folder_clusters(&parent_label, Vec::new(), Vec::new())
                .await;
            state
                .store
                .remove_root(root.id)
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    let path = Path::new(&folder_path);
    if path.exists() && folder_path.contains("FileMind_Sample_Playground") {
        let _ = std::fs::remove_dir_all(path);
    }
    Ok(())
}
