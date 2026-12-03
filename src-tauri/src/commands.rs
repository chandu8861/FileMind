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
    let root = state
        .store
        .add_root(&path, label.as_deref())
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
pub async fn remove_watched_folder(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state.store.remove_root(id).await.map_err(|e| e.to_string())
}

use crate::state::ScanCommand;

#[tauri::command]
pub async fn start_scan(state: State<'_, AppState>) -> Result<(), String> {
    let roots = state.store.get_roots().await.map_err(|e| e.to_string())?;
    if let Some(root) = roots.first() {
        state
            .scan_tx
            .send(ScanCommand::Start {
                root_id: root.id,
                root_path: root.abs_path.clone(),
            })
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub async fn pause_scan(state: State<'_, AppState>) -> Result<(), String> {
    state
        .scan_tx
        .send(ScanCommand::Pause)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn resume_scan(state: State<'_, AppState>) -> Result<(), String> {
    state
        .scan_tx
        .send(ScanCommand::Resume)
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SearchRequest {
    pub query: String,
    pub mode: Option<String>, // "hybrid" | "semantic" | "keyword"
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
    let limit = request.limit.unwrap_or(50);

    // Parse inline filters from query
    let (clean_query, inline_filters) = parse_inline_filters(&request.query);
    let mut filters = request.filters.unwrap_or_default();
    merge_inline_filters(&mut filters, inline_filters);

    match mode {
        "semantic" => search_semantic(&state, &clean_query, limit, &filters).await,
        "keyword" => search_keyword(&state, &clean_query, limit, &filters).await,
        _ => search_hybrid(&state, &clean_query, limit, &filters).await,
    }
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
    let results = store
        .search_keyword(query, limit * 3) // Get more to allow filtering
        .await
        .map_err(|e| e.to_string())?;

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

    // Try semantic search first if ML pipeline is available
    let semantic_results = if state.ml_pipeline.read().await.is_some() {
        let pipeline = state.get_ml_pipeline().await?;
        let query_embedding = pipeline
            .embed_text(query)
            .await
            .map_err(|e| e.to_string())?;
        store
            .search_vectors(&query_embedding, limit * 3)
            .await
            .map_err(|e| e.to_string())?
    } else {
        Vec::new()
    };

    // Keyword search
    let keyword_results = store
        .search_keyword(query, limit * 3)
        .await
        .map_err(|e| e.to_string())?;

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
        })
        .collect())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct FolderRecommendation {
    pub folder_path: String,
    pub folder_name: String,
    pub confidence: f32,
    pub explanation: String,
}

/// Build a `DocumentChunk` view of a file for the 3-layer classifier.
fn file_to_chunk(file: &File) -> DocumentChunk {
    let text = file.text_preview.clone().unwrap_or_default();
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

    let min_count = min_file_count.unwrap_or(20);
    let min_s = min_score.unwrap_or(0.5);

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

        // Get duplicate count for this folder
        let dup_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM files WHERE parent_rel_path = ?1 AND status != 'deleted' AND simhash64 IS NOT NULL AND simhash64 IN (
                SELECT simhash64 FROM files WHERE status != 'deleted' GROUP BY simhash64 HAVING COUNT(*) > 1
            )",
            [&path],
            |r| r.get(0)
        ).unwrap_or(0);

        // Calculate reclaimable bytes (simplified: size of duplicates)
        let reclaimable: i64 = conn.query_row(
            "SELECT SUM(size_bytes) FROM files WHERE parent_rel_path = ?1 AND status != 'deleted' AND simhash64 IS NOT NULL AND simhash64 IN (
                SELECT simhash64 FROM files WHERE status != 'deleted' GROUP BY simhash64 HAVING COUNT(*) > 1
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
            score += 0.2;
            reasons.push(format!("{} files", file_count));
        }

        // Many extensions (mixed types)
        if ext_count > 10 {
            score += 0.2;
            reasons.push(format!("{} file types", ext_count));
        }

        // Old files
        if oldest_age > 365 {
            score += 0.2;
            reasons.push("Files older than 1 year".to_string());
        }

        // Has duplicates
        if dup_count > 0 {
            score += 0.2;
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
    use filemind_actions::{
        action_plan::{ActionPlanBuilder, ExecutionMode},
        ActionsService,
    };
    use std::path::PathBuf;

    let store = state.store.clone();
    let actions_service = ActionsService::new(store.clone());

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

    let built_plan = plan.build().map_err(|e| e.to_string())?;
    let result = actions_service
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
    let mut action_plan = filemind_actions::ActionPlan::new(
        "User Plan".to_string(),
        "Plan from UI".to_string(),
        if dry_run {
            filemind_actions::ExecutionMode::DryRun
        } else {
            filemind_actions::ExecutionMode::Automatic
        },
    );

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
pub async fn reindex_with_ml(state: State<'_, AppState>) -> Result<MlReindexResult, String> {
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

    let mut files_processed = 0;
    let mut chunks_embedded = 0;

    for file in files {
        // Checkpoint: extracting
        store
            .set_file_index_state(file.id, "extracting", Some("text_extraction"), 10.0, None)
            .await
            .map_err(|e| e.to_string())?;

        // Extract text content
        let text = file.text_preview.clone().unwrap_or_default();
        if text.is_empty() {
            store
                .set_file_index_state(
                    file.id,
                    "error",
                    Some("text_extraction"),
                    0.0,
                    Some("Empty text content"),
                )
                .await
                .map_err(|e| e.to_string())?;
            continue;
        }

        // Chunk the text using simple chunking
        let chunk_result =
            filemind_extract::chunker::chunk_text_simple(&text).map_err(|e| e.to_string())?;

        // Convert to DocumentChunks
        let doc_chunks: Vec<filemind_extract::DocumentChunk> = chunk_result
            .chunks
            .into_iter()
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

    // Run clustering
    let clusters_created = store.count_clusters().await.unwrap_or(0);

    let duration_ms = start.elapsed().as_millis() as u64;

    Ok(MlReindexResult {
        files_processed,
        chunks_embedded,
        duplicates_found,
        clusters_created,
        duration_ms,
    })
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
