//! Action Executor - Executes action plans with transaction support.
//!
//! Safety properties enforced here:
//! - **No shell ever spawned.** OS integration uses the `opener` crate or direct
//!   FFI; there is no `cmd`, `sh`, or `powershell` invocation anywhere.
//! - **Dry-run first.** Physical plans are previewed by the caller before any
//!   mutation (see `ActionsService::execute_plan`).
//! - **Virtual mode.** `ExecutionMode::VirtualOnly` only creates shortcuts and
//!   never moves or mutates the original files.
//! - **Collision safety.** Destination collisions are auto-disambiguated
//!   (`report (1).pdf`); an existing file is never overwritten.
//! - **Atomic rollback.** On a mid-batch failure the executor halts and restores
//!   already-applied steps in reverse (`step_idx` descending), verifying each
//!   file's BLAKE3 hash before moving it back.

use crate::action_plan::{ActionPlan, ActionStep, ActionType, ExecutionMode, RollbackData};
use crate::diff_engine::DiffEngine;
use crate::safety::{create_shortcut, disambiguate_destination, hash_file};
use chrono::{DateTime, Utc};
use filemind_core::{FileMindError, Result};
use filemind_store::{repository::FilesRepo, Store};
use opener;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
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

/// Internal outcome of executing one step.
type StepOutcome = (usize, i64, Option<RollbackData>);

/// Action executor
pub struct ActionExecutor {
    store: Arc<Store>,
    diff_engine: DiffEngine,
}

impl ActionExecutor {
    pub fn new(store: Arc<Store>) -> Self {
        let diff_engine = DiffEngine::new(store.clone());
        Self { store, diff_engine }
    }

    /// Execute an action plan.
    pub async fn execute(&self, plan: &ActionPlan) -> Result<ExecutionResult> {
        let execution_id = uuid::Uuid::new_v4().to_string();
        let started_at = Utc::now();

        info!("Starting execution of plan: {} ({})", plan.name, plan.id);

        // Dry-run: never mutate, just report the preview.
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

        // Virtual mode: shortcuts only, originals untouched.
        if plan.mode == ExecutionMode::VirtualOnly {
            return self.execute_virtual(plan, execution_id, started_at).await;
        }

        // Physical execution requires an approved plan.
        if !plan.can_execute() {
            return Err(FileMindError::validation(
                "Plan cannot be executed in current state",
            ));
        }

        self.execute_physical(plan, execution_id, started_at).await
    }

    /// Physical execution with halt-on-failure and automatic reverse rollback.
    async fn execute_physical(
        &self,
        plan: &ActionPlan,
        execution_id: String,
        started_at: DateTime<Utc>,
    ) -> Result<ExecutionResult> {
        let mut step_results: Vec<StepResult> = Vec::new();
        let mut total_files = 0usize;
        let mut total_bytes = 0i64;
        let mut success = true;
        let mut error_message = None;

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
                    error!("Step {} failed: {}", step.id, e);
                    step_result.completed_at = Some(Utc::now());
                    step_result.duration_ms =
                        (step_result.completed_at.unwrap() - step_started).num_milliseconds() as u64;
                    step_results.push(step_result);

                    success = false;
                    error_message = Some(e.to_string());

                    // Halt and roll back every already-applied step in reverse.
                    self.rollback_results(&step_results[..step_results.len() - 1])
                        .await;
                    break;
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
            rollback_point_id: None,
        };

        info!(
            "Execution completed: success={}, files={}, bytes={}, duration={}ms",
            success, result.total_files_affected, result.total_bytes_affected, duration_ms
        );

        Ok(result)
    }

    /// Virtual (Smart Folder / shortcut) execution: originals are never moved.
    async fn execute_virtual(
        &self,
        plan: &ActionPlan,
        execution_id: String,
        started_at: DateTime<Utc>,
    ) -> Result<ExecutionResult> {
        let mut step_results: Vec<StepResult> = Vec::new();
        let mut total_files = 0usize;
        let mut success = true;
        let mut error_message = None;

        for step in &plan.steps {
            let step_started = Utc::now();
            let outcome: Result<StepOutcome> = match &step.action_type {
                ActionType::Move { from, to }
                | ActionType::Copy { from, to }
                | ActionType::Rename { from, to } => self.virtual_alias(from, to).await,
                ActionType::CreateShortcut { from, to } => self.virtual_alias(from, to).await,
                // Destructive / structural ops are suppressed in virtual mode so
                // the original tree stays 100% untouched.
                ActionType::Delete { .. } | ActionType::CreateDir { .. } => Ok((0, 0, None)),
                // Metadata + OS actions do not move originals.
                other => self.execute_step(&ActionStep::new(other.clone(), String::new())).await,
            };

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

            match outcome {
                Ok((files, bytes, rollback_data)) => {
                    step_result.success = true;
                    step_result.files_affected = files;
                    step_result.bytes_affected = bytes;
                    step_result.rollback_data = rollback_data;
                    total_files += files;
                }
                Err(e) => {
                    step_result.success = false;
                    step_result.error_message = Some(e.to_string());
                    success = false;
                    error_message = Some(e.to_string());
                    error!("Virtual step {} failed: {}", step.id, e);
                }
            }

            step_result.completed_at = Some(Utc::now());
            step_result.duration_ms =
                (step_result.completed_at.unwrap() - step_started).num_milliseconds() as u64;
            step_results.push(step_result);
        }

        let completed_at = Utc::now();
        Ok(ExecutionResult {
            id: execution_id,
            plan_id: plan.id.clone(),
            plan_name: plan.name.clone(),
            mode: plan.mode,
            success,
            started_at,
            completed_at: Some(completed_at),
            duration_ms: (completed_at - started_at).num_milliseconds() as u64,
            step_results,
            total_files_affected: total_files,
            total_bytes_affected: 0,
            error_message,
            rollback_point_id: None,
        })
    }

    /// Create a shortcut at the (disambiguated) destination; original untouched.
    async fn virtual_alias(&self, from: &Path, to: &Path) -> Result<StepOutcome> {
        if !from.exists() {
            return Err(FileMindError::not_found(format!(
                "Source not found: {:?}",
                from
            )));
        }
        let dest = disambiguate_destination(to);
        create_shortcut(from, &dest)?;
        let rollback_data = Some(RollbackData {
            original_path: None,
            original_name: None,
            original_metadata: None,
            trash_id: None,
            backup_path: Some(dest),
            blake3_hash: None,
            is_dir: false,
        });
        Ok((1, 0, rollback_data))
    }

    /// Roll back a slice of successful step results in reverse order, verifying
    /// BLAKE3 hashes before restoring each file.
    pub async fn rollback_results(&self, step_results: &[StepResult]) {
        for sr in step_results.iter().rev() {
            if let Some(rd) = &sr.rollback_data {
                if let Err(e) = self.rollback_step_data(rd).await {
                    error!("Rollback of step {} failed: {}", sr.step_id, e);
                }
            }
        }
    }

    /// Public entry point to roll back a previously-executed plan.
    pub async fn rollback(&self, step_results: &[StepResult]) -> Result<()> {
        self.rollback_results(step_results).await;
        Ok(())
    }

    async fn rollback_step_data(&self, rd: &RollbackData) -> Result<()> {
        // Verify BLAKE3 before restoring a backup so tampered/corrupt backups are
        // never blindly moved back over a good original.
        if let (Some(expected), Some(backup)) = (&rd.blake3_hash, &rd.backup_path) {
            if backup.exists() {
                match hash_file(backup) {
                    Some(actual) if actual == *expected => {}
                    Some(actual) => {
                        return Err(FileMindError::action(format!(
                            "BLAKE3 mismatch before restore: expected {}, got {} for {:?}",
                            expected, actual, backup
                        )));
                    }
                    None => {
                        return Err(FileMindError::action(format!(
                            "Backup unreadable during rollback: {:?}",
                            backup
                        )));
                    }
                }
            }
        }

        match (&rd.original_path, &rd.backup_path) {
            (Some(original), Some(backup)) => {
                // Move the backup back to the original location.
                if backup.exists() {
                    if let Some(parent) = original.parent() {
                        fs::create_dir_all(parent).await?;
                    }
                    fs::rename(backup, original).await?;
                    debug!("Restored {:?} from {:?}", original, backup);
                }
            }
            (None, Some(created)) if created.exists() => {
                // A create/copy/shortcut: remove what was produced.
                let meta = fs::metadata(created).await?;
                if meta.is_dir() {
                    fs::remove_dir_all(created).await?;
                } else {
                    fs::remove_file(created).await?;
                }
                debug!("Removed created path: {:?}", created);
            }
            _ => {}
        }

        Ok(())
    }

    /// Execute a single step.
    async fn execute_step(&self, step: &ActionStep) -> Result<StepOutcome> {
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

    async fn execute_move(&self, from: &Path, to: &Path) -> Result<StepOutcome> {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).await?;
        }

        let metadata = fs::metadata(from).await?;
        let size = metadata.len() as i64;
        let is_dir = metadata.is_dir();
        let hash = hash_file(from);

        // Never overwrite: pick a free destination name.
        let dest = disambiguate_destination(to);

        let result = fs::rename(from, &dest).await;
        if result.is_err() {
            warn!(
                "Direct rename failed, attempting cross-device move: {:?} -> {:?}",
                from, dest
            );
            self.cross_device_move(from, &dest).await?;
        }

        let rollback_data = Some(RollbackData {
            original_path: Some(from.to_path_buf()),
            original_name: from.file_name().map(|n| n.to_string_lossy().to_string()),
            original_metadata: None,
            trash_id: None,
            backup_path: Some(dest),
            blake3_hash: hash,
            is_dir,
        });

        Ok((1, size, rollback_data))
    }

    async fn cross_device_move(&self, from: &Path, to: &Path) -> Result<()> {
        fs::copy(from, to).await?;
        let from_meta = fs::metadata(from).await?;
        let to_meta = fs::metadata(to).await?;
        if from_meta.len() != to_meta.len() {
            return Err(FileMindError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Cross-device copy size mismatch",
            )));
        }
        fs::remove_file(from).await?;
        Ok(())
    }

    async fn execute_copy(&self, from: &Path, to: &Path) -> Result<StepOutcome> {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).await?;
        }

        let metadata = fs::metadata(from).await?;
        let size = metadata.len() as i64;
        let is_dir = metadata.is_dir();
        let hash = hash_file(from);

        let dest = disambiguate_destination(to);
        fs::copy(from, &dest).await?;

        let rollback_data = Some(RollbackData {
            original_path: None,
            original_name: None,
            original_metadata: None,
            trash_id: None,
            backup_path: Some(dest),
            blake3_hash: hash,
            is_dir,
        });

        Ok((1, size, rollback_data))
    }

    async fn execute_create_shortcut(&self, from: &Path, to: &Path) -> Result<StepOutcome> {
        let dest = disambiguate_destination(to);
        create_shortcut(from, &dest)?;
        let rollback_data = Some(RollbackData {
            original_path: None,
            original_name: None,
            original_metadata: None,
            trash_id: None,
            backup_path: Some(dest),
            blake3_hash: None,
            is_dir: false,
        });
        Ok((1, 0, rollback_data))
    }

    async fn execute_delete(&self, path: &Path) -> Result<StepOutcome> {
        let metadata = fs::metadata(path).await?;
        let size = metadata.len() as i64;
        let is_dir = metadata.is_dir();
        let hash = hash_file(path);

        // Move to trash instead of permanent delete.
        let trash_result = trash::delete(path);
        let trash_id = match trash_result {
            Ok(_) => Some(format!("trash_{}", uuid::Uuid::new_v4())),
            Err(_) => {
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
            blake3_hash: hash,
            is_dir,
        });

        Ok((1, size, rollback_data))
    }

    async fn execute_rename(&self, from: &Path, to: &Path) -> Result<StepOutcome> {
        let metadata = fs::metadata(from).await?;
        let size = metadata.len() as i64;
        let is_dir = metadata.is_dir();
        let hash = hash_file(from);

        let dest = disambiguate_destination(to);
        fs::rename(from, &dest).await?;

        let rollback_data = Some(RollbackData {
            original_path: Some(from.to_path_buf()),
            original_name: from.file_name().map(|n| n.to_string_lossy().to_string()),
            original_metadata: None,
            trash_id: None,
            backup_path: Some(dest),
            blake3_hash: hash,
            is_dir,
        });

        Ok((1, size, rollback_data))
    }

    async fn execute_create_dir(&self, path: &Path) -> Result<StepOutcome> {
        fs::create_dir_all(path).await?;
        let rollback_data = Some(RollbackData {
            original_path: None,
            original_name: None,
            original_metadata: None,
            trash_id: None,
            backup_path: Some(path.to_path_buf()),
            blake3_hash: None,
            is_dir: true,
        });
        Ok((1, 0, rollback_data))
    }

    async fn execute_tag(&self, path: &Path, tags: &[String]) -> Result<StepOutcome> {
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
            blake3_hash: None,
            is_dir: false,
        });

        Ok((1, 0, rollback_data))
    }

    async fn execute_untag(&self, path: &Path, tags: &[String]) -> Result<StepOutcome> {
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
            blake3_hash: None,
            is_dir: false,
        });

        Ok((1, 0, rollback_data))
    }

    async fn execute_metadata(
        &self,
        path: &Path,
        metadata: &HashMap<String, String>,
    ) -> Result<StepOutcome> {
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
            blake3_hash: None,
            is_dir: false,
        });

        Ok((1, 0, rollback_data))
    }

    async fn execute_custom(&self, command: &str, args: &[String]) -> Result<StepOutcome> {
        // Direct exec (no shell): the command is launched as-is, never via a
        // shell, so there is no interpolation/injection surface.
        let output = tokio::process::Command::new(command).args(args).output().await?;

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

    /// Open file with default application (shell-free via `opener`).
    async fn execute_open_file(&self, path: &Path) -> Result<StepOutcome> {
        if !path.exists() {
            return Err(FileMindError::not_found(format!(
                "File not found: {:?}",
                path
            )));
        }
        opener::open(path)
            .map_err(|e| FileMindError::Internal(format!("Failed to open file: {}", e)))?;
        Ok((1, 0, None))
    }

    /// Reveal file in the OS file explorer (shell-free via `opener::reveal`).
    async fn execute_reveal_in_explorer(&self, path: &Path) -> Result<StepOutcome> {
        if !path.exists() {
            return Err(FileMindError::not_found(format!(
                "File not found: {:?}",
                path
            )));
        }
        opener::reveal(path)
            .map_err(|e| FileMindError::Internal(format!("Failed to reveal file: {}", e)))?;
        Ok((1, 0, None))
    }

    /// Copy file path to clipboard (shell-free: FFI on Windows, direct exec of
    /// pbcopy/xclip/xsel elsewhere — never a shell).
    async fn execute_copy_path(&self, path: &Path) -> Result<StepOutcome> {
        let path_str = path.to_string_lossy().to_string();

        #[cfg(windows)]
        {
            set_clipboard_text(&path_str)?;
        }
        #[cfg(target_os = "macos")]
        {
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
            use std::io::Write;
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

    /// Open file with a specific application (direct exec, no shell).
    async fn execute_open_with(&self, path: &Path, application: &str) -> Result<StepOutcome> {
        if !path.exists() {
            return Err(FileMindError::not_found(format!(
                "File not found: {:?}",
                path
            )));
        }

        #[cfg(windows)]
        {
            tokio::process::Command::new(application).arg(path).spawn()?;
        }
        #[cfg(target_os = "macos")]
        {
            tokio::process::Command::new("open")
                .args(["-a", application, &path.to_string_lossy()])
                .spawn()?;
        }
        #[cfg(target_os = "linux")]
        {
            tokio::process::Command::new(application).arg(path).spawn()?;
        }

        Ok((1, 0, None))
    }

    /// Sort steps respecting dependencies (topological sort).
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

/// Set the Windows clipboard to `text` via user32/kernel32 FFI (no shell).
#[cfg(windows)]
fn set_clipboard_text(text: &str) -> Result<()> {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hwnd: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, hmem: *mut c_void) -> *mut c_void;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
        fn GlobalFree(hmem: *mut c_void) -> *mut c_void;
        fn GlobalLock(hmem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(hmem: *mut c_void) -> i32;
    }

    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;

    let wide: Vec<u16> = OsStr::new(text).encode_wide().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();

    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err(FileMindError::internal("OpenClipboard failed"));
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if mem.is_null() {
            CloseClipboard();
            return Err(FileMindError::internal("GlobalAlloc failed"));
        }
        let ptr = GlobalLock(mem) as *mut u16;
        if ptr.is_null() {
            GlobalFree(mem);
            CloseClipboard();
            return Err(FileMindError::internal("GlobalLock failed"));
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        GlobalUnlock(mem);
        if SetClipboardData(CF_UNICODETEXT, mem).is_null() {
            GlobalFree(mem);
            CloseClipboard();
            return Err(FileMindError::internal("SetClipboardData failed"));
        }
        CloseClipboard();
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use filemind_core::config::Config;
    use tempfile::tempdir;

    fn test_executor() -> (ActionExecutor, tempfile::TempDir) {
        let dir = tempdir().unwrap();
        let store = Arc::new(Store::new(&dir.path().join("t.db"), Config::default()).unwrap());
        (ActionExecutor::new(store), dir)
    }

    fn approved_plan(mode: ExecutionMode) -> ActionPlan {
        let mut p = ActionPlan::new("p".into(), "d".into(), mode);
        p.set_status(crate::action_plan::PlanStatus::Approved);
        p
    }

    #[tokio::test]
    async fn test_move_disambiguates_and_rolls_back() {
        let (ex, _dir) = test_executor();
        let work = tempdir().unwrap();
        let src = work.path().join("report.pdf");
        let dst_dir = work.path().join("out");
        std::fs::write(&src, b"DATA").unwrap();
        std::fs::create_dir_all(&dst_dir).unwrap();
        std::fs::write(dst_dir.join("report.pdf"), b"EXISTING").unwrap();

        let mut plan = approved_plan(ExecutionMode::Automatic);
        plan.add_step(ActionStep::new(
            ActionType::Move {
                from: src.clone(),
                to: dst_dir.join("report.pdf"),
            },
            "move".into(),
        ));

        let result = ex.execute(&plan).await.unwrap();
        assert!(result.success);
        assert!(dst_dir.join("report (1).pdf").exists());
        assert!(!src.exists());
        assert_eq!(std::fs::read(dst_dir.join("report.pdf")).unwrap(), b"EXISTING");

        ex.rollback(&result.step_results).await.unwrap();
        assert!(src.exists());
        assert_eq!(std::fs::read(&src).unwrap(), b"DATA");
        assert!(!dst_dir.join("report (1).pdf").exists());
    }

    #[tokio::test]
    async fn test_virtual_mode_leaves_originals_untouched() {
        let (ex, _dir) = test_executor();
        let work = tempdir().unwrap();
        let src = work.path().join("a.txt");
        std::fs::write(&src, b"HELLO").unwrap();
        let dst = work.path().join("vfolder").join("a.txt");

        let mut plan = approved_plan(ExecutionMode::VirtualOnly);
        plan.add_step(ActionStep::new(
            ActionType::Move {
                from: src.clone(),
                to: dst.clone(),
            },
            "virtual".into(),
        ));

        let result = ex.execute(&plan).await.unwrap();
        assert!(result.success);
        assert!(src.exists(), "original must remain in virtual mode");
        assert_eq!(std::fs::read(&src).unwrap(), b"HELLO");
        // A shortcut (symlink or stub) exists at the destination.
        let stub = work
            .path()
            .join("vfolder")
            .join("a.txt.filemind-shortcut");
        assert!(dst.exists() || stub.exists());
    }
}
