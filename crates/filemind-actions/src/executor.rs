//! Action Executor - Executes action plans with transaction support

use crate::action_plan::{ActionPlan, ActionStep, ActionType, ExecutionMode, RollbackData};
use crate::diff_engine::DiffEngine;
use chrono::{DateTime, Utc};
use filemind_core::{FileMindError, Result};
use filemind_store::{repository::FilesRepo, Store};
use opener;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::fs;
use tracing::{debug, error, info, warn};

/// Result of plan execution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionResult {
    pub id: String,
    pub plan_id: String,
    pub plan_name: String,
    pub mode: ExecutionMode,
    pub success: bool,
    pub started_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub duration_ms: u64,
    pub step_results: Vec<StepResult>,
    pub total_files_affected: usize,
    pub total_bytes_affected: i64,
    pub error_message: Option<String>,
    pub rollback_point_id: Option<String>,
}

/// Result of a single step execution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepResult {
    pub step_id: String,
    pub success: bool,
    pub started_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub duration_ms: u64,
    pub files_affected: usize,
    pub bytes_affected: i64,
    pub error_message: Option<String>,
    pub rollback_data: Option<RollbackData>,
}

/// Action executor
pub struct ActionExecutor {
    store: Arc<Store>,
    diff_engine: DiffEngine,
    // For simulating cross-device moves
    _temp_dir: PathBuf,
}

impl ActionExecutor {
    pub fn new(store: Arc<Store>) -> Self {
        let diff_engine = DiffEngine::new(store.clone());
        let temp_dir = std::env::temp_dir().join("filemind_actions");
        Self {
            store,
            diff_engine,
            _temp_dir: temp_dir,
        }
    }

    /// Execute an action plan
    pub async fn execute(&self, plan: &ActionPlan) -> Result<ExecutionResult> {
        let execution_id = uuid::Uuid::new_v4().to_string();
        let started_at = Utc::now();
        let mut step_results = Vec::new();
        let mut total_files = 0;
        let mut total_bytes = 0;
        let mut success = true;
        let mut error_message = None;

        info!("Starting execution of plan: {} ({})", plan.name, plan.id);

        // For dry-run, just return preview
        if plan.mode == ExecutionMode::DryRun {
            let preview = self.diff_engine.preview(plan).await?;
            return Ok(ExecutionResult {
                id: execution_id,
                plan_id: plan.id.clone(),
                plan_name: plan.name.clone(),
                mode: plan.mode,
                success: true,
                started_at,
                completed_at: Some(Utc::now()),
                duration_ms: 0,
                step_results: Vec::new(),
                total_files_affected: preview.summary.total_files,
                total_bytes_affected: preview.summary.total_size_change,
                error_message: None,
                rollback_point_id: None,
            });
        }

        // Check if plan can execute
        if !plan.can_execute() {
            return Err(FileMindError::validation(
                "Plan cannot be executed in current state",
            ));
        }

        // Execute steps in order (respecting dependencies)
        let sorted_steps = self.sort_steps_by_dependencies(&plan.steps)?;

        for step in sorted_steps {
            let step_started = Utc::now();
            let mut step_result = StepResult {
                step_id: step.id.clone(),
                success: false,
                started_at: step_started,
                completed_at: None,
                duration_ms: 0,
                files_affected: 0,
                bytes_affected: 0,
                error_message: None,
                rollback_data: None,
            };

            match self.execute_step(step).await {
                Ok((files, bytes, rollback_data)) => {
                    step_result.success = true;
                    step_result.files_affected = files;
                    step_result.bytes_affected = bytes;
                    step_result.rollback_data = rollback_data;
                    total_files += files;
                    total_bytes += bytes;
                }
                Err(e) => {
                    step_result.success = false;
                    step_result.error_message = Some(e.to_string());
                    success = false;
                    error_message = Some(e.to_string());
                    error!("Step {} failed: {}", step.id, e);
                    break; // Stop on first failure
                }
            }

            step_result.completed_at = Some(Utc::now());
            step_result.duration_ms =
                (step_result.completed_at.unwrap() - step_started).num_milliseconds() as u64;
            step_results.push(step_result);
        }

        let completed_at = Utc::now();
        let duration_ms = (completed_at - started_at).num_milliseconds() as u64;

        let result = ExecutionResult {
            id: execution_id,
            plan_id: plan.id.clone(),
            plan_name: plan.name.clone(),
            mode: plan.mode,
            success,
            started_at,
            completed_at: Some(completed_at),
            duration_ms,
            step_results,
            total_files_affected: total_files,
            total_bytes_affected: total_bytes,
            error_message,
            rollback_point_id: None, // Will be set by rollback manager
        };

        info!(
            "Execution completed: success={}, files={}, bytes={}, duration={}ms",
            success, total_files, total_bytes, duration_ms
        );

        Ok(result)
    }

    /// Execute a single step
    async fn execute_step(&self, step: &ActionStep) -> Result<(usize, i64, Option<RollbackData>)> {
        debug!("Executing step: {} - {:?}", step.id, step.action_type);

        match &step.action_type {
            ActionType::Move { from, to } => self.execute_move(from, to).await,
            ActionType::Copy { from, to } => self.execute_copy(from, to).await,
            ActionType::Delete { path } => self.execute_delete(path).await,
            ActionType::Rename { from, to } => self.execute_rename(from, to).await,
            ActionType::CreateDir { path } => self.execute_create_dir(path).await,
            ActionType::CreateShortcut { from, to } => self.execute_create_shortcut(from, to).await,
            ActionType::Tag { path, tags } => self.execute_tag(path, tags).await,
            ActionType::Untag { path, tags } => self.execute_untag(path, tags).await,
            ActionType::UpdateMetadata { path, metadata } => {
                self.execute_metadata(path, metadata).await
            }
            ActionType::Custom { command, args } => self.execute_custom(command, args).await,
            ActionType::OpenFile { path } => self.execute_open_file(path).await,
            ActionType::RevealInExplorer { path } => self.execute_reveal_in_explorer(path).await,
            ActionType::CopyPath { path } => self.execute_copy_path(path).await,
            ActionType::OpenWith { path, application } => {
                self.execute_open_with(path, application).await
            }
        }
    }

    async fn execute_move(
        &self,
        from: &Path,
        to: &Path,
    ) -> Result<(usize, i64, Option<RollbackData>)> {
        // Ensure parent directory exists
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).await?;
        }

        // Get file size before move
        let metadata = fs::metadata(from).await?;
        let size = metadata.len() as i64;

        // Try direct rename first (fast, same filesystem)
        let result = fs::rename(from, to).await;

        let rollback_data = if result.is_ok() {
            Some(RollbackData {
                original_path: Some(from.to_path_buf()),
                original_name: from.file_name().map(|n| n.to_string_lossy().to_string()),
                original_metadata: None,
                trash_id: None,
                backup_path: None,
            })
        } else {
            // Cross-device move: copy then delete
            warn!(
                "Direct rename failed, attempting cross-device move: {:?} -> {:?}",
                from, to
            );
            self.cross_device_move(from, to).await?;
            Some(RollbackData {
                original_path: Some(from.to_path_buf()),
                original_name: from.file_name().map(|n| n.to_string_lossy().to_string()),
                original_metadata: None,
                trash_id: None,
                backup_path: Some(to.to_path_buf()),
            })
        };

        result?;

        Ok((1, size, rollback_data))
    }

    async fn cross_device_move(&self, from: &Path, to: &Path) -> Result<()> {
        // Copy file
        fs::copy(from, to).await?;
        // Verify copy
        let from_meta = fs::metadata(from).await?;
        let to_meta = fs::metadata(to).await?;
        if from_meta.len() != to_meta.len() {
            return Err(FileMindError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Cross-device copy size mismatch",
            )));
        }
        // Delete original
        fs::remove_file(from).await?;
        Ok(())
    }

    async fn execute_copy(
        &self,
        from: &Path,
        to: &Path,
    ) -> Result<(usize, i64, Option<RollbackData>)> {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).await?;
        }

        let metadata = fs::metadata(from).await?;
        let size = metadata.len() as i64;

        fs::copy(from, to).await?;

        let rollback_data = Some(RollbackData {
            original_path: None,
            original_name: None,
            original_metadata: None,
            trash_id: None,
            backup_path: Some(to.to_path_buf()),
        });

        Ok((1, size, rollback_data))
    }

    async fn execute_create_shortcut(
        &self,
        from: &Path,
        to: &Path,
    ) -> Result<(usize, i64, Option<RollbackData>)> {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).await?;
        }

        // Create symlink (or .lnk on Windows)
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(from, to)?;
        }
        #[cfg(windows)]
        {
            // On Windows, create a .lnk file or directory junction
            // For now, use directory junction for directories, symlink for files
            let metadata = fs::metadata(from).await?;
            if metadata.is_dir() {
                // Use directory junction
                std::os::windows::fs::symlink_dir(from, to)?;
            } else {
                std::os::windows::fs::symlink_file(from, to)?;
            }
        }

        let rollback_data = Some(RollbackData {
            original_path: None,
            original_name: None,
            original_metadata: None,
            trash_id: None,
            backup_path: Some(to.to_path_buf()),
        });

        Ok((1, 0, rollback_data)) // Size 0 for shortcut
    }

    async fn execute_delete(&self, path: &Path) -> Result<(usize, i64, Option<RollbackData>)> {
        let metadata = fs::metadata(path).await?;
        let size = metadata.len() as i64;
        let is_dir = metadata.is_dir();

        // Move to trash instead of permanent delete
        let trash_result = trash::delete(path);
        let trash_id = match trash_result {
            Ok(_) => Some(format!("trash_{}", uuid::Uuid::new_v4())),
            Err(_) => {
                // Fallback: permanent delete if trash fails
                if is_dir {
                    fs::remove_dir_all(path).await?;
                } else {
                    fs::remove_file(path).await?;
                }
                None
            }
        };

        let rollback_data = Some(RollbackData {
            original_path: Some(path.to_path_buf()),
            original_name: path.file_name().map(|n| n.to_string_lossy().to_string()),
            original_metadata: None,
            trash_id,
            backup_path: None,
        });

        Ok((1, size, rollback_data))
    }

    async fn execute_rename(
        &self,
        from: &Path,
        to: &Path,
    ) -> Result<(usize, i64, Option<RollbackData>)> {
        let metadata = fs::metadata(from).await?;
        let size = metadata.len() as i64;

        fs::rename(from, to).await?;

        let rollback_data = Some(RollbackData {
            original_path: Some(from.to_path_buf()),
            original_name: from.file_name().map(|n| n.to_string_lossy().to_string()),
            original_metadata: None,
            trash_id: None,
            backup_path: None,
        });

        Ok((1, size, rollback_data))
    }

    async fn execute_create_dir(&self, path: &Path) -> Result<(usize, i64, Option<RollbackData>)> {
        fs::create_dir_all(path).await?;

        let rollback_data = Some(RollbackData {
            original_path: None,
            original_name: None,
            original_metadata: None,
            trash_id: None,
            backup_path: Some(path.to_path_buf()),
        });

        Ok((1, 0, rollback_data))
    }

    async fn execute_tag(
        &self,
        path: &Path,
        tags: &[String],
    ) -> Result<(usize, i64, Option<RollbackData>)> {
        // Update database with tags - first get file by path
        let store = self.store.clone();
        let path_str = path.to_string_lossy().to_string();
        let path_str_for_error = path_str.clone();
        let tags_owned = tags.to_vec();

        let file = store
            .write_blocking(move |conn| FilesRepo::get_by_abs_path(conn, &path_str))?
            .ok_or_else(|| {
                FileMindError::not_found(format!("File not found: {}", path_str_for_error))
            })?;

        let file_id = file.id;
        let store2 = self.store.clone();
        let tags_owned2 = tags_owned.clone();

        store2.write_blocking(move |conn| FilesRepo::update_tags(conn, file_id, &tags_owned2))?;

        let mut meta = HashMap::new();
        meta.insert("tags".to_string(), serde_json::to_string(tags)?);

        let rollback_data = Some(RollbackData {
            original_path: Some(path.to_path_buf()),
            original_name: None,
            original_metadata: Some(meta),
            trash_id: None,
            backup_path: None,
        });

        Ok((1, 0, rollback_data))
    }

    async fn execute_untag(
        &self,
        path: &Path,
        tags: &[String],
    ) -> Result<(usize, i64, Option<RollbackData>)> {
        let store = self.store.clone();
        let path_str = path.to_string_lossy().to_string();
        let path_str_for_error = path_str.clone();
        let tags_owned = tags.to_vec();

        let file = store
            .write_blocking(move |conn| FilesRepo::get_by_abs_path(conn, &path_str))?
            .ok_or_else(|| {
                FileMindError::not_found(format!("File not found: {}", path_str_for_error))
            })?;

        let file_id = file.id;
        let store2 = self.store.clone();
        let tags_owned2 = tags_owned.clone();

        store2.write_blocking(move |conn| FilesRepo::remove_tags(conn, file_id, &tags_owned2))?;

        let mut meta = HashMap::new();
        meta.insert("tags".to_string(), serde_json::to_string(tags)?);

        let rollback_data = Some(RollbackData {
            original_path: Some(path.to_path_buf()),
            original_name: None,
            original_metadata: Some(meta),
            trash_id: None,
            backup_path: None,
        });

        Ok((1, 0, rollback_data))
    }

    async fn execute_metadata(
        &self,
        path: &Path,
        metadata: &HashMap<String, String>,
    ) -> Result<(usize, i64, Option<RollbackData>)> {
        let store = self.store.clone();
        let path_str = path.to_string_lossy().to_string();
        let path_str_for_error = path_str.clone();
        let metadata_owned = metadata.clone();

        let file = store
            .write_blocking(move |conn| FilesRepo::get_by_abs_path(conn, &path_str))?
            .ok_or_else(|| {
                FileMindError::not_found(format!("File not found: {}", path_str_for_error))
            })?;

        let file_id = file.id;
        let store2 = self.store.clone();
        let metadata_owned2 = metadata_owned.clone();

        store2.write_blocking(move |conn| {
            FilesRepo::update_metadata(conn, file_id, &metadata_owned2)
        })?;

        let rollback_data = Some(RollbackData {
            original_path: Some(path.to_path_buf()),
            original_name: None,
            original_metadata: Some(metadata.clone()),
            trash_id: None,
            backup_path: None,
        });

        Ok((1, 0, rollback_data))
    }

    async fn execute_custom(
        &self,
        command: &str,
        args: &[String],
    ) -> Result<(usize, i64, Option<RollbackData>)> {
        let output = tokio::process::Command::new(command)
            .args(args)
            .output()
            .await?;

        if !output.status.success() {
            return Err(FileMindError::Io(std::io::Error::other(format!(
                "Command failed: {} {:?} - {}",
                command,
                args,
                String::from_utf8_lossy(&output.stderr)
            ))));
        }

        Ok((0, 0, None))
    }

    /// Open file with default application
    async fn execute_open_file(&self, path: &Path) -> Result<(usize, i64, Option<RollbackData>)> {
        if !path.exists() {
            return Err(FileMindError::not_found(format!(
                "File not found: {:?}",
                path
            )));
        }

        // Use opener crate for shell-free file opening (prevents shell injection)
        opener::open(path)
            .map_err(|e| FileMindError::Internal(format!("Failed to open file: {}", e)))?;

        Ok((1, 0, None))
    }

    /// Reveal file in OS file explorer (selects the file)
    async fn execute_reveal_in_explorer(
        &self,
        path: &Path,
    ) -> Result<(usize, i64, Option<RollbackData>)> {
        if !path.exists() {
            return Err(FileMindError::not_found(format!(
                "File not found: {:?}",
                path
            )));
        }

        #[cfg(windows)]
        {
            // Use explorer /select to select the file
            tokio::process::Command::new("explorer")
                .args(["/select,", &path.to_string_lossy()])
                .spawn()?;
        }
        #[cfg(target_os = "macos")]
        {
            // Use open -R to reveal in Finder
            tokio::process::Command::new("open")
                .args(["-R", &path.to_string_lossy()])
                .spawn()?;
        }
        #[cfg(target_os = "linux")]
        {
            // Use dbus to show in file manager, fallback to opening parent directory
            let parent = path.parent().unwrap_or(path);
            tokio::process::Command::new("xdg-open")
                .arg(parent)
                .spawn()?;
        }

        Ok((1, 0, None))
    }

    /// Copy file path to clipboard
    async fn execute_copy_path(&self, path: &Path) -> Result<(usize, i64, Option<RollbackData>)> {
        let path_str = path.to_string_lossy().to_string();

        #[cfg(windows)]
        {
            // Use PowerShell to set clipboard
            tokio::process::Command::new("powershell")
                .args([
                    "-Command",
                    &format!("Set-Clipboard -Value '{}'", path_str.replace("'", "''")),
                ])
                .spawn()?;
        }
        #[cfg(target_os = "macos")]
        {
            // Use pbcopy
            use std::io::Write;
            let mut child = tokio::process::Command::new("pbcopy")
                .stdin(std::process::Stdio::piped())
                .spawn()?;
            if let Some(stdin) = child.stdin.as_mut() {
                stdin.write_all(path_str.as_bytes()).await?;
            }
            child.wait().await?;
        }
        #[cfg(target_os = "linux")]
        {
            // Try xclip first, then xsel
            let mut child = tokio::process::Command::new("xclip")
                .args(["-selection", "clipboard"])
                .stdin(std::process::Stdio::piped())
                .spawn();
            if child.is_err() {
                child = tokio::process::Command::new("xsel")
                    .args(["--clipboard", "--input"])
                    .stdin(std::process::Stdio::piped())
                    .spawn();
            }
            if let Ok(mut child) = child {
                if let Some(stdin) = child.stdin.as_mut() {
                    stdin.write_all(path_str.as_bytes()).await?;
                }
                child.wait().await?;
            }
        }

        Ok((1, 0, None))
    }

    /// Open file with specific application
    async fn execute_open_with(
        &self,
        path: &Path,
        application: &str,
    ) -> Result<(usize, i64, Option<RollbackData>)> {
        if !path.exists() {
            return Err(FileMindError::not_found(format!(
                "File not found: {:?}",
                path
            )));
        }

        #[cfg(windows)]
        {
            tokio::process::Command::new(application)
                .arg(path)
                .spawn()?;
        }
        #[cfg(target_os = "macos")]
        {
            tokio::process::Command::new("open")
                .args(["-a", application, &path.to_string_lossy()])
                .spawn()?;
        }
        #[cfg(target_os = "linux")]
        {
            tokio::process::Command::new(application)
                .arg(path)
                .spawn()?;
        }

        Ok((1, 0, None))
    }

    /// Sort steps respecting dependencies (topological sort)
    fn sort_steps_by_dependencies<'a>(
        &self,
        steps: &'a [ActionStep],
    ) -> Result<Vec<&'a ActionStep>> {
        let mut sorted = Vec::new();
        let mut visited = HashMap::new();
        let mut visiting = HashMap::new();
        let step_map: HashMap<_, _> = steps.iter().map(|s| (s.id.as_str(), s)).collect();

        for step in steps {
            visit_recursive(
                &step.id,
                &step_map,
                &mut visited,
                &mut visiting,
                &mut sorted,
            )?;
        }

        Ok(sorted)
    }
}

// Standalone recursive function for topological sort
fn visit_recursive<'a>(
    step_id: &str,
    step_map: &HashMap<&str, &'a ActionStep>,
    visited: &mut HashMap<String, bool>,
    visiting: &mut HashMap<String, bool>,
    sorted: &mut Vec<&'a ActionStep>,
) -> Result<()> {
    if visiting.get(step_id).copied().unwrap_or(false) {
        return Err(FileMindError::validation(format!(
            "Circular dependency detected involving {}",
            step_id
        )));
    }
    if visited.get(step_id).copied().unwrap_or(false) {
        return Ok(());
    }

    visiting.insert(step_id.to_string(), true);

    if let Some(step) = step_map.get(step_id) {
        for dep_id in &step.depends_on {
            visit_recursive(dep_id, step_map, visited, visiting, sorted)?;
        }
    }

    visiting.insert(step_id.to_string(), false);
    visited.insert(step_id.to_string(), true);

    if let Some(step) = step_map.get(step_id) {
        sorted.push(*step);
    }

    Ok(())
}
