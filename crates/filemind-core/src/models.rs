//! Domain models for FileMind

use serde::{Deserialize, Serialize};
use std::fmt;

/// File status in the indexing pipeline
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    #[default]
    Discovered,
    Extracting,
    Extracted,
    Embedding,
    Indexed,
    Error,
    Skipped,
}

impl fmt::Display for FileStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FileStatus::Discovered => write!(f, "discovered"),
            FileStatus::Extracting => write!(f, "extracting"),
            FileStatus::Extracted => write!(f, "extracted"),
            FileStatus::Embedding => write!(f, "embedding"),
            FileStatus::Indexed => write!(f, "indexed"),
            FileStatus::Error => write!(f, "error"),
            FileStatus::Skipped => write!(f, "skipped"),
        }
    }
}

/// File category classification
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum FileCategory {
    Documents,
    Spreadsheets,
    Presentations,
    Code,
    Images,
    Videos,
    Audio,
    Archives,
    Executables,
    Fonts,
    Data,
    Notes,
    Email,
    Database,
    System,
    #[default]
    Other,
}

/// Deduplication stage
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DedupStage {
    #[default]
    Exact,
    Near,
    CrossFormat,
}

/// Action operation type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionOpType {
    Move,
    Rename,
    Delete,
    CreateShortcut,
    CreateSymlink,
}

/// Action plan transaction status
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionStatus {
    Pending,
    Executing,
    Completed,
    RolledBack,
    Failed,
}

/// Watched folder root
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Root {
    pub id: i64,
    pub abs_path: String,
    pub label: Option<String>,
    pub volume_id: Option<String>,
    pub enabled: i32,
    pub last_scan_at: Option<i64>,
}

/// File metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct File {
    pub id: i64,
    pub root_id: i64,
    pub rel_path: String,
    pub abs_path: String,
    pub parent_rel_path: String,
    pub filename: String,
    pub extension: Option<String>,
    pub size_bytes: i64,
    pub mtime_ns: i64,
    pub ctime_ns: Option<i64>,
    pub inode_id: Option<String>,
    pub device_id: Option<String>,
    pub blake3_hash: Option<String>,
    pub simhash64: Option<i64>,
    pub minhash_sig: Option<Vec<u8>>,
    pub text_preview: Option<String>,
    pub extractive_summary: Option<String>,
    pub keywords_json: Option<String>,
    pub doc_vector: Option<Vec<u8>>,
    pub cluster_id: Option<i64>,
    pub primary_category: Option<String>,
    pub category_confidence: Option<f32>,
    pub status: String,
    pub indexed_model: Option<String>,
    pub last_indexed_at: Option<i64>,
    pub error_msg: Option<String>,
}

/// Text chunk with embedding
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chunk {
    pub id: i64,
    pub file_id: i64,
    pub chunk_index: i32,
    pub start_offset: i32,
    pub end_offset: i32,
    pub section_label: Option<String>,
    pub content: String,
    pub vector_f32: Option<Vec<f32>>,
}

/// Document cluster
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cluster {
    pub id: i64,
    pub label: String,
    pub top_keywords_json: Option<String>,
    pub centroid_vec: Option<Vec<u8>>,
    pub file_count: i32,
    pub is_user_renamed: i32,
    pub updated_at: i64,
    pub virtual_folder_id: Option<i64>,
    pub parent_cluster_id: Option<i64>,
    pub depth: i32,
}

/// Tag
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub description_keywords: Option<String>,
    pub prototype_vec: Option<Vec<u8>>,
    pub is_system: i32,
}

/// File-Tag association
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileTag {
    pub file_id: i64,
    pub tag_id: i64,
    pub confidence: f32,
    pub source: String,
}

/// User feedback for classifier training
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserFeedback {
    pub id: i64,
    pub file_id: i64,
    pub action_type: String,
    pub predicted_target: Option<String>,
    pub chosen_target: String,
    pub created_at: i64,
}

/// Semantic link between files (A-MEM associative memory)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticLink {
    pub id: i64,
    pub source_type: String,
    pub source_id: i64,
    pub target_type: String,
    pub target_id: i64,
    pub link_type: String,
    pub strength: f32,
    pub provenance: Option<String>,
    pub metadata_json: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Co-access edge (A-MEM)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoAccessEdge {
    pub id: i64,
    pub file_id_1: i64,
    pub file_id_2: i64,
    pub access_count: i64,
    pub last_accessed_at: i64,
    pub first_accessed_at: i64,
}

/// Virtual folder (Smart Folder) with shortcut support
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VirtualFolder {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub query_json: String,
    pub is_shortcut: i32,
    pub target_path: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub sort_order: i32,
    pub created_at: i64,
    pub updated_at: i64,
    pub owner_root_id: Option<i64>,
}

/// Action log entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionLogEntry {
    pub tx_id: String,
    pub step_idx: i32,
    pub op_type: String,
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub blake3_hash: Option<String>,
    pub status: String,
    pub executed_at: i64,
    pub rolled_back_at: Option<i64>,
}

/// Search query parameters
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchQuery {
    pub query: String,
    pub mode: SearchMode,
    pub filters: SearchFilters,
    pub limit: usize,
    pub offset: usize,
}

/// Search mode
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SearchMode {
    #[default]
    Hybrid,
    Semantic,
    Keyword,
}

/// Search filters
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchFilters {
    pub extensions: Option<Vec<String>>,
    pub size_min: Option<i64>,
    pub size_max: Option<i64>,
    pub date_from: Option<i64>,
    pub date_to: Option<i64>,
    pub folder: Option<String>,
    pub tags: Option<Vec<String>>,
    pub categories: Option<Vec<String>>,
    pub has_duplicates: Option<bool>,
}

/// Search result
#[derive(Debug, Clone, Serialize, Deserialize)]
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

/// Duplicate group
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub group_id: String,
    pub stage: u8,
    pub files: Vec<DuplicateFile>,
    pub reclaimable_bytes: i64,
    pub suggested_keeper: i64,
}

/// File in duplicate group
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateFile {
    pub file_id: i64,
    pub path: String,
    pub name: String,
    pub size: i64,
    pub modified: i64,
    pub similarity: Option<f32>,
    pub is_keeper: bool,
}

/// Folder recommendation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderRecommendation {
    pub folder_path: String,
    pub folder_name: String,
    pub confidence: f32,
    pub explanation: String,
}

/// Action plan for file operations
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionPlan {
    pub tx_id: String,
    pub operations: Vec<ActionOperation>,
    pub mode: ActionMode,
    pub created_at: i64,
}

/// Action operation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionOperation {
    pub op_type: ActionOpType,
    pub source_path: String,
    pub target_path: Option<String>,
    pub reason: String,
    pub size_bytes: i64,
}

/// Action mode
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionMode {
    Move,
    Shortcut,
}

/// Dry run response
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DryRunResponse {
    pub tx_id: String,
    pub operations: Vec<ActionOperation>,
    pub affected_files: i64,
    pub reclaimed_space: i64,
    pub warnings: Vec<String>,
}

/// Storage statistics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageStats {
    pub total_size: i64,
    pub file_count: i64,
    pub folder_count: i64,
    pub largest_files: Vec<FileEntry>,
    pub largest_folders: Vec<FolderEntry>,
    pub extension_breakdown: Vec<ExtensionStat>,
    pub reclaimable_space: i64,
}

/// File entry for largest files
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    pub file_id: i64,
    pub path: String,
    pub name: String,
    pub size: i64,
}

/// Folder entry for largest folders
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderEntry {
    pub path: String,
    pub name: String,
    pub size: i64,
    pub file_count: i64,
}

/// Extension statistics
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionStat {
    pub extension: String,
    pub count: i64,
    pub total_size: i64,
}

/// Action history entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionHistoryEntry {
    pub tx_id: String,
    pub timestamp: i64,
    pub operation_count: i64,
    pub status: String,
    pub summary: String,
}

/// Model profile
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ModelProfile {
    Lite,
    #[default]
    Standard,
    Pro,
}

impl ModelProfile {
    pub fn model_id(&self) -> &'static str {
        match self {
            Self::Lite => "model2vec-static",
            Self::Standard => "bge-small-en-v1.5-int8",
            Self::Pro => "nomic-embed-text-v1.5-int8",
        }
    }

    pub fn embedding_dim(&self) -> usize {
        match self {
            Self::Lite => 256,
            Self::Standard => 384,
            Self::Pro => 768,
        }
    }

    pub fn supports_mrl(&self) -> bool {
        matches!(self, Self::Pro)
    }

    pub fn mrl_dimensions(&self) -> Vec<usize> {
        match self {
            Self::Pro => vec![256, 512, 768],
            _ => vec![],
        }
    }
}

impl std::fmt::Display for ModelProfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Lite => write!(f, "lite"),
            Self::Standard => write!(f, "standard"),
            Self::Pro => write!(f, "pro"),
        }
    }
}

impl std::str::FromStr for ModelProfile {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "lite" => Ok(Self::Lite),
            "standard" => Ok(Self::Standard),
            "pro" => Ok(Self::Pro),
            _ => Err(format!("Invalid model profile: {}", s)),
        }
    }
}
