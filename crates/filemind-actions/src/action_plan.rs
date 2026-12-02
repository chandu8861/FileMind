//! Action Plan types and builder

use chrono::{DateTime, Utc};
use filemind_core::{FileMindError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use uuid::Uuid;

/// Execution mode for action plans
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ExecutionMode {
    /// Dry run - preview only, no changes
    #[default]
    DryRun,
    /// Execute with confirmation
    Interactive,
    /// Execute automatically (shortcut mode)
    Automatic,
    /// Batch execute multiple plans
    Batch,
    /// Virtual Smart Folder / OS shortcut mode: originals are never moved or
    /// mutated; only shortcuts/aliases are created at the destinations.
    VirtualOnly,
}

/// Status of an action plan
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PlanStatus {
    /// Plan is being built
    #[default]
    Draft,
    /// Plan is ready for review
    PendingReview,
    /// Plan is approved and ready to execute
    Approved,
    /// Plan is currently executing
    Executing,
    /// Plan completed successfully
    Completed,
    /// Plan failed
    Failed,
    /// Plan was rolled back
    RolledBack,
    /// Plan was cancelled
    Cancelled,
}

/// Type of action step
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActionType {
    /// Move file to new location
    Move { from: PathBuf, to: PathBuf },
    /// Copy file to new location
    Copy { from: PathBuf, to: PathBuf },
    /// Delete file (move to trash)
    Delete { path: PathBuf },
    /// Rename file
    Rename { from: PathBuf, to: PathBuf },
    /// Create directory
    CreateDir { path: PathBuf },
    /// Create shortcut/symlink
    CreateShortcut { from: PathBuf, to: PathBuf },
    /// Apply tags to file
    Tag { path: PathBuf, tags: Vec<String> },
    /// Remove tags from file
    Untag { path: PathBuf, tags: Vec<String> },
    /// Update file metadata
    UpdateMetadata {
        path: PathBuf,
        metadata: HashMap<String, String>,
    },
    /// Run custom command
    Custom { command: String, args: Vec<String> },
    /// Open file with default application
    OpenFile { path: PathBuf },
    /// Reveal file in OS file explorer (selects the file)
    RevealInExplorer { path: PathBuf },
    /// Copy file path to clipboard
    CopyPath { path: PathBuf },
    /// Open file with specific application
    OpenWith { path: PathBuf, application: String },
}

/// Individual step in an action plan
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionStep {
    pub id: String,
    pub action_type: ActionType,
    pub description: String,
    pub depends_on: Vec<String>,
    pub rollback_data: Option<RollbackData>,
    pub estimated_size: Option<i64>,
    pub priority: i32,
}

impl ActionStep {
    pub fn new(action_type: ActionType, description: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            action_type,
            description,
            depends_on: Vec::new(),
            rollback_data: None,
            estimated_size: None,
            priority: 0,
        }
    }

    pub fn with_dependency(mut self, step_id: String) -> Self {
        self.depends_on.push(step_id);
        self
    }

    pub fn with_rollback_data(mut self, data: RollbackData) -> Self {
        self.rollback_data = Some(data);
        self
    }

    pub fn with_priority(mut self, priority: i32) -> Self {
        self.priority = priority;
        self
    }
}

/// Data needed to rollback a step
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RollbackData {
    pub original_path: Option<PathBuf>,
    pub original_name: Option<String>,
    pub original_metadata: Option<HashMap<String, String>>,
    pub trash_id: Option<String>,
    pub backup_path: Option<PathBuf>,
    /// BLAKE3 hash of the file content captured before the mutation. Verified
    /// before restoring during rollback so a corrupted/tampered backup is never
    /// blindly moved back.
    pub blake3_hash: Option<String>,
    /// Whether the affected path is a directory (affects rollback removal).
    pub is_dir: bool,
}

/// Action plan containing multiple steps
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionPlan {
    pub id: String,
    pub name: String,
    pub description: String,
    pub mode: ExecutionMode,
    pub status: PlanStatus,
    pub steps: Vec<ActionStep>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub executed_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub metadata: HashMap<String, String>,
}

impl ActionPlan {
    pub fn new(name: String, description: String, mode: ExecutionMode) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            name,
            description,
            mode,
            status: PlanStatus::Draft,
            steps: Vec::new(),
            created_at: now,
            updated_at: now,
            executed_at: None,
            completed_at: None,
            metadata: HashMap::new(),
        }
    }

    pub fn add_step(&mut self, step: ActionStep) {
        self.steps.push(step);
        self.updated_at = Utc::now();
        // Sort by priority (higher first)
        self.steps.sort_by_key(|b| std::cmp::Reverse(b.priority));
    }

    pub fn remove_step(&mut self, step_id: &str) -> bool {
        let len = self.steps.len();
        self.steps.retain(|s| s.id != step_id);
        if self.steps.len() != len {
            self.updated_at = Utc::now();
            true
        } else {
            false
        }
    }

    pub fn get_step(&self, step_id: &str) -> Option<&ActionStep> {
        self.steps.iter().find(|s| s.id == step_id)
    }

    pub fn get_step_mut(&mut self, step_id: &str) -> Option<&mut ActionStep> {
        self.steps.iter_mut().find(|s| s.id == step_id)
    }

    pub fn total_estimated_size(&self) -> i64 {
        self.steps.iter().filter_map(|s| s.estimated_size).sum()
    }

    pub fn step_count(&self) -> usize {
        self.steps.len()
    }

    pub fn can_execute(&self) -> bool {
        matches!(
            self.status,
            PlanStatus::Approved | PlanStatus::PendingReview
        )
    }

    pub fn set_status(&mut self, status: PlanStatus) {
        self.status = status;
        self.updated_at = Utc::now();
        if status == PlanStatus::Executing {
            self.executed_at = Some(Utc::now());
        } else if status == PlanStatus::Completed || status == PlanStatus::Failed {
            self.completed_at = Some(Utc::now());
        }
    }
}

/// Builder for creating action plans
pub struct ActionPlanBuilder {
    plan: ActionPlan,
}

impl ActionPlanBuilder {
    pub fn new(name: String, description: String, mode: ExecutionMode) -> Self {
        Self {
            plan: ActionPlan::new(name, description, mode),
        }
    }

    pub fn add_move(
        &mut self,
        from: PathBuf,
        to: PathBuf,
        description: Option<String>,
    ) -> Result<()> {
        if !from.exists() {
            return Err(FileMindError::not_found(format!(
                "Source not found: {:?}",
                from
            )));
        }
        let desc = description.unwrap_or_else(|| format!("Move {:?} to {:?}", from, to));
        let step = ActionStep::new(ActionType::Move { from, to }, desc);
        self.plan.add_step(step);
        Ok(())
    }

    pub fn add_copy(
        &mut self,
        from: PathBuf,
        to: PathBuf,
        description: Option<String>,
    ) -> Result<()> {
        if !from.exists() {
            return Err(FileMindError::not_found(format!(
                "Source not found: {:?}",
                from
            )));
        }
        let desc = description.unwrap_or_else(|| format!("Copy {:?} to {:?}", from, to));
        let step = ActionStep::new(ActionType::Copy { from, to }, desc);
        self.plan.add_step(step);
        Ok(())
    }

    pub fn add_delete(&mut self, path: PathBuf, description: Option<String>) -> Result<()> {
        let desc = description.unwrap_or_else(|| format!("Delete {:?}", path));
        let step = ActionStep::new(ActionType::Delete { path }, desc);
        self.plan.add_step(step);
        Ok(())
    }

    pub fn add_rename(
        &mut self,
        from: PathBuf,
        to: PathBuf,
        description: Option<String>,
    ) -> Result<()> {
        let desc = description.unwrap_or_else(|| format!("Rename {:?} to {:?}", from, to));
        let step = ActionStep::new(ActionType::Rename { from, to }, desc);
        self.plan.add_step(step);
        Ok(())
    }

    pub fn add_create_dir(&mut self, path: PathBuf, description: Option<String>) -> Result<()> {
        let desc = description.unwrap_or_else(|| format!("Create directory {:?}", path));
        let step = ActionStep::new(ActionType::CreateDir { path }, desc);
        self.plan.add_step(step);
        Ok(())
    }

    pub fn add_tag(
        &mut self,
        path: PathBuf,
        tags: Vec<String>,
        description: Option<String>,
    ) -> Result<()> {
        let desc = description.unwrap_or_else(|| format!("Tag {:?} with {:?}", path, tags));
        let step = ActionStep::new(ActionType::Tag { path, tags }, desc);
        self.plan.add_step(step);
        Ok(())
    }

    pub fn add_untag(
        &mut self,
        path: PathBuf,
        tags: Vec<String>,
        description: Option<String>,
    ) -> Result<()> {
        let desc = description.unwrap_or_else(|| format!("Remove tags {:?} from {:?}", tags, path));
        let step = ActionStep::new(ActionType::Untag { path, tags }, desc);
        self.plan.add_step(step);
        Ok(())
    }

    pub fn add_open_file(&mut self, path: PathBuf, description: Option<String>) -> Result<()> {
        let desc = description.unwrap_or_else(|| format!("Open file {:?}", path));
        let step = ActionStep::new(ActionType::OpenFile { path }, desc);
        self.plan.add_step(step);
        Ok(())
    }

    pub fn add_reveal_in_explorer(
        &mut self,
        path: PathBuf,
        description: Option<String>,
    ) -> Result<()> {
        let desc = description.unwrap_or_else(|| format!("Reveal {:?} in file explorer", path));
        let step = ActionStep::new(ActionType::RevealInExplorer { path }, desc);
        self.plan.add_step(step);
        Ok(())
    }

    pub fn add_copy_path(&mut self, path: PathBuf, description: Option<String>) -> Result<()> {
        let desc = description.unwrap_or_else(|| format!("Copy path of {:?} to clipboard", path));
        let step = ActionStep::new(ActionType::CopyPath { path }, desc);
        self.plan.add_step(step);
        Ok(())
    }

    pub fn add_open_with(
        &mut self,
        path: PathBuf,
        application: String,
        description: Option<String>,
    ) -> Result<()> {
        let desc = description.unwrap_or_else(|| format!("Open {:?} with {}", path, application));
        let step = ActionStep::new(ActionType::OpenWith { path, application }, desc);
        self.plan.add_step(step);
        Ok(())
    }

    pub fn build(self) -> Result<ActionPlan> {
        if self.plan.steps.is_empty() {
            return Err(FileMindError::validation(
                "Action plan must have at least one step",
            ));
        }
        Ok(self.plan)
    }
}
