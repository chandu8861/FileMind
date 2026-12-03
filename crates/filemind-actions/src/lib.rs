//! FileMind Actions - Safe ActionPlan queue, Dry-Run diff engine, shortcut mode, OS trash, atomic rollback

use chrono::Utc;
use filemind_core::{models::*, FileMindError, Result};
use filemind_store::{repository::*, Store};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};

pub mod action_plan;
pub mod dedup;
pub mod diff_engine;
pub mod executor;
pub mod rollback;
pub mod safety;
pub mod shortcuts;
pub mod trash_integration;

pub use action_plan::{
    ActionPlan, ActionPlanBuilder, ActionStep, ActionType, ExecutionMode, PlanStatus,
};
pub use dedup::reclaimable_bytes;
pub use diff_engine::{DiffEngine, DiffResult, FileDiff};
pub use executor::{ActionExecutor, ExecutionResult, StepResult};
pub use rollback::{RollbackManager, RollbackPoint, RollbackResult};
pub use safety::{
    create_shortcut, disambiguate_destination, ensure_within_root, hash_file, reject_symlink,
};
pub use shortcuts::{ShortcutEngine, ShortcutMatch, ShortcutRule};
pub use trash_integration::{TrashManager, TrashResult};

/// Main actions coordinator
pub struct ActionsService {
    store: Arc<Store>,
    executor: ActionExecutor,
    rollback_mgr: RollbackManager,
    trash_mgr: TrashManager,
    shortcut_engine: ShortcutEngine,
    pending_plans: Arc<RwLock<HashMap<String, ActionPlan>>>,
    execution_history: Arc<Mutex<Vec<ExecutionResult>>>,
}

impl ActionsService {
    pub fn new(store: Arc<Store>) -> Self {
        let executor = ActionExecutor::new(store.clone());
        let rollback_mgr = RollbackManager::new(store.clone());
        let trash_mgr = TrashManager::new();
        let shortcut_engine = ShortcutEngine::new();

        Self {
            store,
            executor,
            rollback_mgr,
            trash_mgr,
            shortcut_engine,
            pending_plans: Arc::new(RwLock::new(HashMap::new())),
            execution_history: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Create a new action plan (empty, steps can be added later)
    pub async fn create_plan(
        &self,
        name: String,
        description: String,
        mode: ExecutionMode,
    ) -> Result<ActionPlan> {
        let plan = ActionPlan::new(name, description, mode);
        let plan_id = plan.id.clone();

        let mut plans = self.pending_plans.write().await;
        plans.insert(plan_id, plan.clone());

        Ok(plan)
    }

    /// Add a step to an existing plan
    pub async fn add_step(&self, plan_id: &str, step: ActionStep) -> Result<()> {
        let mut plans = self.pending_plans.write().await;
        if let Some(plan) = plans.get_mut(plan_id) {
            plan.add_step(step);
            Ok(())
        } else {
            Err(FileMindError::not_found("Plan not found"))
        }
    }

    /// Get a plan by ID
    pub async fn get_plan(&self, plan_id: &str) -> Result<ActionPlan> {
        let plans = self.pending_plans.read().await;
        plans
            .get(plan_id)
            .cloned()
            .ok_or_else(|| FileMindError::not_found("Plan not found"))
    }

    /// Preview a plan (dry-run)
    pub async fn preview_plan(&self, plan: &ActionPlan) -> Result<DiffResult> {
        let diff_engine = DiffEngine::new(self.store.clone());
        diff_engine.preview(plan).await
    }

    /// Execute a plan.
    ///
    /// A dry-run preview is **mandatory** before any physical mutation: the plan
    /// is diffed first and execution is refused if the preview reports hard
    /// errors (e.g. duplicate targets, path-too-long). Dry-run and virtual plans
    /// never touch the filesystem's originals.
    pub async fn execute_plan(&self, plan: ActionPlan) -> Result<ExecutionResult> {
        // Mandatory dry-run generation prior to any mutation.
        let preview = self.preview_plan(&plan).await?;
        if !preview.errors.is_empty() {
            return Err(FileMindError::validation(format!(
                "Dry-run reported blocking errors; refusing to execute: {:?}",
                preview.errors
            )));
        }

        // Create rollback point before execution.
        let rollback_point = self.rollback_mgr.create_point(&plan).await?;

        // Execute the plan.
        let result = self.executor.execute(&plan).await?;

        // Store rollback point if execution succeeded.
        if result.success {
            self.rollback_mgr.store_point(rollback_point).await?;
        }

        // Record in history
        let mut history = self.execution_history.lock().await;
        history.push(result.clone());

        // Persist to database
        let conn = self.store.read_conn().await?;
        ActionLogRepo::get_recent(conn.conn(), 1)?; // Just to verify connection

        // Clone fields needed for closure
        let tx_id = result.id.clone();
        let success = result.success;
        let completed_at = result
            .completed_at
            .unwrap_or_else(Utc::now)
            .timestamp_millis();

        self.store.write_blocking(move |conn| {
            ActionLogRepo::log_step(
                conn,
                &ActionLogEntry {
                    tx_id,
                    step_idx: 0,
                    op_type: "execute_plan".to_string(),
                    old_path: None,
                    new_path: None,
                    blake3_hash: None,
                    status: if success {
                        "completed".to_string()
                    } else {
                        "failed".to_string()
                    },
                    executed_at: completed_at,
                    rolled_back_at: None,
                },
            )
        })?;

        Ok(result)
    }

    /// Rollback a transaction
    pub async fn rollback(&self, transaction_id: &str) -> Result<RollbackResult> {
        self.rollback_mgr.rollback(transaction_id).await
    }

    /// Move files to trash
    pub async fn trash_files(&self, paths: Vec<PathBuf>) -> Result<Vec<TrashResult>> {
        self.trash_mgr.trash(paths).await
    }

    /// Restore from trash
    pub async fn restore_from_trash(&self, trash_ids: Vec<String>) -> Result<Vec<PathBuf>> {
        self.trash_mgr.restore(trash_ids).await
    }

    /// Register a shortcut rule
    pub fn register_shortcut(&mut self, rule: ShortcutRule) {
        self.shortcut_engine.register(rule);
    }

    /// Check for shortcut matches
    pub fn check_shortcuts(&self, file: &File) -> Vec<ShortcutMatch> {
        self.shortcut_engine.match_file(file)
    }

    /// Get execution history
    pub async fn get_history(&self, limit: Option<usize>) -> Vec<ExecutionResult> {
        let history = self.execution_history.lock().await;
        let limit = limit.unwrap_or(history.len());
        history.iter().rev().take(limit).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use filemind_core::config::Config;
    use filemind_store::Store;
    use tempfile::tempdir;

    #[tokio::test]
    async fn test_actions_service_creation() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("test.db");
        let config = Config::default();
        let store = Arc::new(Store::new(&db_path, config).unwrap());
        let service = ActionsService::new(store);

        // Test plan creation
        let plan = service
            .create_plan(
                "Test Plan".to_string(),
                "A test plan".to_string(),
                ExecutionMode::DryRun,
            )
            .await
            .unwrap();

        assert_eq!(plan.name, "Test Plan");
        assert_eq!(plan.mode, ExecutionMode::DryRun);
    }

    #[tokio::test]
    async fn test_plan_with_steps() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("test.db");
        let config = Config::default();
        let store = Arc::new(Store::new(&db_path, config).unwrap());
        let service = ActionsService::new(store);

        // Create a plan with a step
        let plan = service
            .create_plan(
                "Test Plan".to_string(),
                "A test plan".to_string(),
                ExecutionMode::DryRun,
            )
            .await
            .unwrap();

        // Add a step
        let step = ActionStep::new(
            ActionType::CreateDir {
                path: PathBuf::from("/test"),
            },
            "Create test directory".to_string(),
        );
        service.add_step(&plan.id, step).await.unwrap();

        // Get the updated plan
        let plan = service.get_plan(&plan.id).await.unwrap();

        // Execute the plan
        let result = service.execute_plan(plan).await.unwrap();
        assert!(result.success);
    }
}
