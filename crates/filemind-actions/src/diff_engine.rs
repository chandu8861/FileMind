//! Diff Engine - Dry-run preview of file operations

use crate::action_plan::{ActionPlan, ActionStep, ActionType};
use filemind_core::Result;
use filemind_store::Store;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::fs;

/// Result of a dry-run preview
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffResult {
    pub plan_id: String,
    pub file_diffs: Vec<FileDiff>,
    pub summary: DiffSummary,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

/// Summary of diff results
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiffSummary {
    pub total_files: usize,
    pub files_to_create: usize,
    pub files_to_modify: usize,
    pub files_to_delete: usize,
    pub files_to_move: usize,
    pub total_size_change: i64,
    pub estimated_duration_ms: u64,
}

/// Individual file diff
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: PathBuf,
    pub diff_type: DiffType,
    pub old_path: Option<PathBuf>,
    pub new_path: Option<PathBuf>,
    pub size_before: i64,
    pub size_after: i64,
    pub metadata_changes: HashMap<String, MetadataChange>,
    pub conflicts: Vec<Conflict>,
}

/// Type of diff
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiffType {
    Create,
    Modify,
    Delete,
    Move,
    Rename,
    TagChange,
    MetadataChange,
    NoChange,
    Copy,
}

/// Metadata change
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataChange {
    pub old_value: Option<String>,
    pub new_value: Option<String>,
}

/// Conflict detected during diff
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conflict {
    pub conflict_type: ConflictType,
    pub description: String,
    pub severity: ConflictSeverity,
    pub suggested_resolution: Option<String>,
}

/// Type of conflict
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictType {
    FileExists,
    DirectoryNotEmpty,
    PermissionDenied,
    PathTooLong,
    CircularMove,
    CrossDeviceMove,
    InsufficientSpace,
    TrashUnavailable,
}

/// Conflict severity
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictSeverity {
    Info,
    Warning,
    Error,
    Critical,
}

/// Diff engine for previewing file operations
pub struct DiffEngine {
    _store: Arc<Store>,
}

impl DiffEngine {
    pub fn new(store: Arc<Store>) -> Self {
        Self { _store: store }
    }

    /// Preview an action plan without executing
    pub async fn preview(&self, plan: &ActionPlan) -> Result<DiffResult> {
        let mut file_diffs = Vec::new();
        let mut warnings = Vec::new();
        let mut errors = Vec::new();
        let mut path_states: HashMap<PathBuf, PathState> = HashMap::new();

        for step in &plan.steps {
            match self.preview_step(step, &mut path_states).await {
                Ok(mut diffs) => file_diffs.append(&mut diffs),
                Err(e) => {
                    errors.push(format!("Step {}: {}", step.id, e));
                }
            }
        }

        // Check for conflicts
        self.detect_conflicts(&mut file_diffs, &mut warnings, &mut errors);

        let summary = self.compute_summary(&file_diffs);

        Ok(DiffResult {
            plan_id: plan.id.clone(),
            file_diffs,
            summary,
            warnings,
            errors,
        })
    }

    async fn preview_step(
        &self,
        step: &ActionStep,
        path_states: &mut HashMap<PathBuf, PathState>,
    ) -> Result<Vec<FileDiff>> {
        let mut diffs = Vec::new();

        match &step.action_type {
            ActionType::Move { from, to } => {
                diffs.extend(self.preview_move(from, to, path_states).await?);
            }
            ActionType::Copy { from, to } => {
                diffs.extend(self.preview_copy(from, to, path_states).await?);
            }
            ActionType::Delete { path } => {
                diffs.extend(self.preview_delete(path, path_states).await?);
            }
            ActionType::Rename { from, to } => {
                diffs.extend(self.preview_rename(from, to, path_states).await?);
            }
            ActionType::CreateDir { path } => {
                diffs.extend(self.preview_create_dir(path, path_states).await?);
            }
            ActionType::CreateShortcut { from, to } => {
                diffs.extend(self.preview_create_shortcut(from, to, path_states).await?);
            }
            ActionType::Tag { path, tags } => {
                diffs.extend(self.preview_tag(path, tags, path_states).await?);
            }
            ActionType::Untag { path, tags } => {
                diffs.extend(self.preview_untag(path, tags, path_states).await?);
            }
            ActionType::UpdateMetadata { path, metadata } => {
                diffs.extend(self.preview_metadata(path, metadata, path_states).await?);
            }
            ActionType::Custom { command, args } => {
                diffs.push(FileDiff {
                    path: PathBuf::from("custom"),
                    diff_type: DiffType::Modify,
                    old_path: None,
                    new_path: None,
                    size_before: 0,
                    size_after: 0,
                    metadata_changes: HashMap::new(),
                    conflicts: vec![Conflict {
                        conflict_type: ConflictType::FileExists,
                        description: format!("Custom command: {} {}", command, args.join(" ")),
                        severity: ConflictSeverity::Info,
                        suggested_resolution: None,
                    }],
                });
            }
            // OS integration actions - no filesystem changes, just execute
            ActionType::OpenFile { path } => {
                diffs.push(FileDiff {
                    path: path.clone(),
                    diff_type: DiffType::Modify,
                    old_path: None,
                    new_path: None,
                    size_before: 0,
                    size_after: 0,
                    metadata_changes: HashMap::new(),
                    conflicts: vec![Conflict {
                        conflict_type: ConflictType::FileExists,
                        description: format!("Open file with default application: {:?}", path),
                        severity: ConflictSeverity::Info,
                        suggested_resolution: None,
                    }],
                });
            }
            ActionType::RevealInExplorer { path } => {
                diffs.push(FileDiff {
                    path: path.clone(),
                    diff_type: DiffType::Modify,
                    old_path: None,
                    new_path: None,
                    size_before: 0,
                    size_after: 0,
                    metadata_changes: HashMap::new(),
                    conflicts: vec![Conflict {
                        conflict_type: ConflictType::FileExists,
                        description: format!("Reveal in file explorer: {:?}", path),
                        severity: ConflictSeverity::Info,
                        suggested_resolution: None,
                    }],
                });
            }
            ActionType::CopyPath { path } => {
                diffs.push(FileDiff {
                    path: path.clone(),
                    diff_type: DiffType::Modify,
                    old_path: None,
                    new_path: None,
                    size_before: 0,
                    size_after: 0,
                    metadata_changes: HashMap::new(),
                    conflicts: vec![Conflict {
                        conflict_type: ConflictType::FileExists,
                        description: format!("Copy path to clipboard: {:?}", path),
                        severity: ConflictSeverity::Info,
                        suggested_resolution: None,
                    }],
                });
            }
            ActionType::OpenWith { path, application } => {
                diffs.push(FileDiff {
                    path: path.clone(),
                    diff_type: DiffType::Modify,
                    old_path: None,
                    new_path: None,
                    size_before: 0,
                    size_after: 0,
                    metadata_changes: HashMap::new(),
                    conflicts: vec![Conflict {
                        conflict_type: ConflictType::FileExists,
                        description: format!("Open with {}: {:?}", application, path),
                        severity: ConflictSeverity::Info,
                        suggested_resolution: None,
                    }],
                });
            }
        }

        Ok(diffs)
    }

    async fn get_path_state(
        &self,
        path: &Path,
        path_states: &mut HashMap<PathBuf, PathState>,
    ) -> PathState {
        if let Some(state) = path_states.get(path) {
            state.clone()
        } else {
            let state = PathState::from_path(path).await.unwrap_or_default();
            path_states.insert(path.to_path_buf(), state.clone());
            state
        }
    }

    async fn preview_move(
        &self,
        from: &Path,
        to: &Path,
        path_states: &mut HashMap<PathBuf, PathState>,
    ) -> Result<Vec<FileDiff>> {
        let mut diffs = Vec::new();
        let from_state = self.get_path_state(from, path_states).await;
        let to_state = self.get_path_state(to, path_states).await;

        let size = from_state.size;
        let mut conflicts = Vec::new();

        if to_state.exists {
            conflicts.push(Conflict {
                conflict_type: ConflictType::FileExists,
                description: format!("Destination {:?} already exists", to),
                severity: ConflictSeverity::Error,
                suggested_resolution: Some(
                    "Rename destination or use different target".to_string(),
                ),
            });
        }

        if from_state.is_dir && to_state.exists && !to_state.is_dir {
            conflicts.push(Conflict {
                conflict_type: ConflictType::DirectoryNotEmpty,
                description: "Cannot move directory onto file".to_string(),
                severity: ConflictSeverity::Error,
                suggested_resolution: None,
            });
        }

        // Check for circular move
        if to.starts_with(from) {
            conflicts.push(Conflict {
                conflict_type: ConflictType::CircularMove,
                description: "Cannot move directory into itself".to_string(),
                severity: ConflictSeverity::Critical,
                suggested_resolution: None,
            });
        }

        // Update path states
        path_states.insert(from.to_path_buf(), PathState::default());
        let mut new_to_state = from_state.clone();
        new_to_state.exists = true;
        path_states.insert(to.to_path_buf(), new_to_state);

        diffs.push(FileDiff {
            path: from.to_path_buf(),
            diff_type: DiffType::Move,
            old_path: Some(from.to_path_buf()),
            new_path: Some(to.to_path_buf()),
            size_before: size,
            size_after: size,
            metadata_changes: HashMap::new(),
            conflicts,
        });

        Ok(diffs)
    }

    async fn preview_copy(
        &self,
        from: &Path,
        to: &Path,
        path_states: &mut HashMap<PathBuf, PathState>,
    ) -> Result<Vec<FileDiff>> {
        let mut diffs = Vec::new();
        let from_state = self.get_path_state(from, path_states).await;
        let to_state = self.get_path_state(to, path_states).await;

        let size = from_state.size;
        let mut conflicts = Vec::new();

        if to_state.exists {
            conflicts.push(Conflict {
                conflict_type: ConflictType::FileExists,
                description: format!("Destination {:?} already exists", to),
                severity: ConflictSeverity::Error,
                suggested_resolution: Some(
                    "Rename destination or use different target".to_string(),
                ),
            });
        }

        // Update path states
        let mut new_to_state = from_state.clone();
        new_to_state.exists = true;
        path_states.insert(to.to_path_buf(), new_to_state);

        diffs.push(FileDiff {
            path: from.to_path_buf(),
            diff_type: DiffType::Copy,
            old_path: Some(from.to_path_buf()),
            new_path: Some(to.to_path_buf()),
            size_before: size,
            size_after: size,
            metadata_changes: HashMap::new(),
            conflicts,
        });

        Ok(diffs)
    }

    async fn preview_delete(
        &self,
        path: &Path,
        path_states: &mut HashMap<PathBuf, PathState>,
    ) -> Result<Vec<FileDiff>> {
        let mut diffs = Vec::new();
        let state = self.get_path_state(path, path_states).await;

        if !state.exists {
            diffs.push(FileDiff {
                path: path.to_path_buf(),
                diff_type: DiffType::NoChange,
                old_path: None,
                new_path: None,
                size_before: 0,
                size_after: 0,
                metadata_changes: HashMap::new(),
                conflicts: vec![Conflict {
                    conflict_type: ConflictType::FileExists,
                    description: "File does not exist".to_string(),
                    severity: ConflictSeverity::Warning,
                    suggested_resolution: None,
                }],
            });
            return Ok(diffs);
        }

        let size = state.size;
        let conflicts = Vec::new();

        if state.is_dir {
            // Check if directory is empty
        }

        // Update path states
        path_states.insert(path.to_path_buf(), PathState::default());

        diffs.push(FileDiff {
            path: path.to_path_buf(),
            diff_type: DiffType::Delete,
            old_path: Some(path.to_path_buf()),
            new_path: None,
            size_before: size,
            size_after: 0,
            metadata_changes: HashMap::new(),
            conflicts,
        });

        Ok(diffs)
    }

    async fn preview_rename(
        &self,
        from: &Path,
        to: &Path,
        path_states: &mut HashMap<PathBuf, PathState>,
    ) -> Result<Vec<FileDiff>> {
        // Similar to move but within same directory
        self.preview_move(from, to, path_states).await
    }

    async fn preview_create_dir(
        &self,
        path: &Path,
        path_states: &mut HashMap<PathBuf, PathState>,
    ) -> Result<Vec<FileDiff>> {
        let mut diffs = Vec::new();
        let state = self.get_path_state(path, path_states).await;

        let mut conflicts = Vec::new();
        if state.exists {
            conflicts.push(Conflict {
                conflict_type: ConflictType::FileExists,
                description: format!("Path {:?} already exists", path),
                severity: ConflictSeverity::Error,
                suggested_resolution: None,
            });
        }

        // Update path states
        path_states.insert(
            path.to_path_buf(),
            PathState {
                exists: true,
                is_dir: true,
                size: 0,
                metadata: HashMap::new(),
            },
        );

        diffs.push(FileDiff {
            path: path.to_path_buf(),
            diff_type: DiffType::Create,
            old_path: None,
            new_path: Some(path.to_path_buf()),
            size_before: 0,
            size_after: 0,
            metadata_changes: HashMap::new(),
            conflicts,
        });

        Ok(diffs)
    }

    async fn preview_create_shortcut(
        &self,
        from: &Path,
        to: &Path,
        path_states: &mut HashMap<PathBuf, PathState>,
    ) -> Result<Vec<FileDiff>> {
        let mut diffs = Vec::new();
        let state = self.get_path_state(to, path_states).await;

        let mut conflicts = Vec::new();
        if state.exists {
            conflicts.push(Conflict {
                conflict_type: ConflictType::FileExists,
                description: format!("Path {:?} already exists", to),
                severity: ConflictSeverity::Error,
                suggested_resolution: None,
            });
        }

        let from_state = self.get_path_state(from, path_states).await;
        let size = if from_state.exists {
            from_state.size
        } else {
            0
        };

        // Update path states
        path_states.insert(
            to.to_path_buf(),
            PathState {
                exists: true,
                is_dir: false,
                size,
                metadata: HashMap::new(),
            },
        );

        diffs.push(FileDiff {
            path: to.to_path_buf(),
            diff_type: DiffType::Create,
            old_path: None,
            new_path: Some(to.to_path_buf()),
            size_before: 0,
            size_after: size,
            metadata_changes: HashMap::new(),
            conflicts,
        });

        Ok(diffs)
    }

    async fn preview_tag(
        &self,
        path: &Path,
        tags: &[String],
        path_states: &mut HashMap<PathBuf, PathState>,
    ) -> Result<Vec<FileDiff>> {
        let mut diffs = Vec::new();
        let state = self.get_path_state(path, path_states).await;

        if !state.exists {
            return Ok(diffs);
        }

        let size = state.size;
        let mut metadata_changes = HashMap::new();
        for tag in tags {
            metadata_changes.insert(
                format!("tag:{}", tag),
                MetadataChange {
                    old_value: None,
                    new_value: Some("true".to_string()),
                },
            );
        }

        // Update path states
        let mut new_state = state;
        new_state.metadata.extend(metadata_changes.clone());
        path_states.insert(path.to_path_buf(), new_state);

        diffs.push(FileDiff {
            path: path.to_path_buf(),
            diff_type: DiffType::TagChange,
            old_path: Some(path.to_path_buf()),
            new_path: Some(path.to_path_buf()),
            size_before: size,
            size_after: size,
            metadata_changes,
            conflicts: Vec::new(),
        });

        Ok(diffs)
    }

    async fn preview_untag(
        &self,
        path: &Path,
        tags: &[String],
        path_states: &mut HashMap<PathBuf, PathState>,
    ) -> Result<Vec<FileDiff>> {
        let mut diffs = Vec::new();
        let state = self.get_path_state(path, path_states).await;

        if !state.exists {
            return Ok(diffs);
        }

        let size = state.size;
        let mut metadata_changes = HashMap::new();
        for tag in tags {
            metadata_changes.insert(
                format!("tag:{}", tag),
                MetadataChange {
                    old_value: Some("true".to_string()),
                    new_value: None,
                },
            );
        }

        // Update path states
        let mut new_state = state;
        for tag in tags {
            new_state.metadata.remove(&format!("tag:{}", tag));
        }
        path_states.insert(path.to_path_buf(), new_state);

        diffs.push(FileDiff {
            path: path.to_path_buf(),
            diff_type: DiffType::TagChange,
            old_path: Some(path.to_path_buf()),
            new_path: Some(path.to_path_buf()),
            size_before: size,
            size_after: size,
            metadata_changes,
            conflicts: Vec::new(),
        });

        Ok(diffs)
    }

    async fn preview_metadata(
        &self,
        path: &Path,
        metadata: &HashMap<String, String>,
        path_states: &mut HashMap<PathBuf, PathState>,
    ) -> Result<Vec<FileDiff>> {
        let mut diffs = Vec::new();
        let state = self.get_path_state(path, path_states).await;

        if !state.exists {
            return Ok(diffs);
        }

        let size = state.size;
        let mut metadata_changes = HashMap::new();
        for (key, value) in metadata {
            let old_value = state
                .metadata
                .get(key)
                .and_then(|mc| mc.old_value.clone())
                .or_else(|| state.metadata.get(key).and_then(|mc| mc.new_value.clone()));
            metadata_changes.insert(
                key.clone(),
                MetadataChange {
                    old_value,
                    new_value: Some(value.clone()),
                },
            );
        }

        // Update path states
        let mut new_state = state;
        // Convert metadata to MetadataChange format
        let metadata_as_changes: HashMap<String, MetadataChange> = metadata
            .iter()
            .map(|(k, v)| {
                let old = new_state
                    .metadata
                    .get(k)
                    .and_then(|mc| mc.old_value.clone())
                    .or_else(|| {
                        new_state
                            .metadata
                            .get(k)
                            .and_then(|mc| mc.new_value.clone())
                    });
                (
                    k.clone(),
                    MetadataChange {
                        old_value: old,
                        new_value: Some(v.clone()),
                    },
                )
            })
            .collect();
        new_state.metadata.extend(metadata_as_changes);
        path_states.insert(path.to_path_buf(), new_state);

        diffs.push(FileDiff {
            path: path.to_path_buf(),
            diff_type: DiffType::MetadataChange,
            old_path: Some(path.to_path_buf()),
            new_path: Some(path.to_path_buf()),
            size_before: size,
            size_after: size,
            metadata_changes,
            conflicts: Vec::new(),
        });

        Ok(diffs)
    }

    fn detect_conflicts(
        &self,
        file_diffs: &mut [FileDiff],
        _warnings: &mut Vec<String>,
        errors: &mut Vec<String>,
    ) {
        // Check for duplicate target paths
        let mut target_paths: HashMap<PathBuf, Vec<usize>> = HashMap::new();
        for (i, diff) in file_diffs.iter().enumerate() {
            if let Some(ref new_path) = diff.new_path {
                target_paths.entry(new_path.clone()).or_default().push(i);
            }
        }

        for (path, indices) in target_paths {
            if indices.len() > 1 {
                for &i in &indices {
                    file_diffs[i].conflicts.push(Conflict {
                        conflict_type: ConflictType::FileExists,
                        description: format!("Multiple operations target {:?}", path),
                        severity: ConflictSeverity::Error,
                        suggested_resolution: Some(
                            "Consolidate operations or use different targets".to_string(),
                        ),
                    });
                }
                errors.push(format!("Multiple operations target {:?}", path));
            }
        }

        // Check for path too long (Windows MAX_PATH = 260)
        #[cfg(windows)]
        for diff in file_diffs {
            if let Some(ref new_path) = diff.new_path {
                let path_str = new_path.to_string_lossy();
                if path_str.len() > 260 {
                    diff.conflicts.push(Conflict {
                        conflict_type: ConflictType::PathTooLong,
                        description: format!("Path exceeds 260 characters: {:?}", new_path),
                        severity: ConflictSeverity::Error,
                        suggested_resolution: Some(
                            "Use shorter paths or enable long path support".to_string(),
                        ),
                    });
                    errors.push(format!("Path too long: {:?}", new_path));
                }
            }
        }
    }

    fn compute_summary(&self, file_diffs: &[FileDiff]) -> DiffSummary {
        let mut summary = DiffSummary::default();

        for diff in file_diffs {
            summary.total_files += 1;
            summary.total_size_change += diff.size_after - diff.size_before;

            match diff.diff_type {
                DiffType::Create => summary.files_to_create += 1,
                DiffType::Modify => summary.files_to_modify += 1,
                DiffType::Delete => summary.files_to_delete += 1,
                DiffType::Move => summary.files_to_move += 1,
                DiffType::Rename => summary.files_to_move += 1,
                DiffType::Copy => summary.files_to_create += 1,
                _ => {}
            }
        }

        // Rough estimate: 10ms per file + 1ms per MB
        summary.estimated_duration_ms = (summary.total_files as u64 * 10)
            + ((summary.total_size_change.abs() / 1_000_000) as u64);

        summary
    }
}

/// Internal path state for diff tracking
#[derive(Debug, Clone, Default)]
struct PathState {
    exists: bool,
    is_dir: bool,
    size: i64,
    metadata: HashMap<String, MetadataChange>,
}

impl PathState {
    async fn from_path(path: &Path) -> Result<Self> {
        let metadata = fs::metadata(path).await.ok();
        let exists = metadata.is_some();
        let is_dir = metadata.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size = metadata.map(|m| m.len() as i64).unwrap_or(0);

        Ok(Self {
            exists,
            is_dir,
            size,
            metadata: HashMap::new(),
        })
    }
}
