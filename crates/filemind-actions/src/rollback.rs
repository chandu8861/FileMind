//! Rollback Manager - Atomic rollback with transaction support

use crate::action_plan::{ActionPlan, RollbackData};
use chrono::{DateTime, Utc};
use filemind_core::{FileMindError, Result};
use filemind_store::{
    repository::{ActionLogRepo, FilesRepo},
    Store,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::fs;
use tokio::sync::Mutex;
use tracing::{debug, error, info, warn};

// Re-export store types
pub use filemind_store::repository::{RollbackPoint, RollbackResult, StepRollback};

/// Internal rollback point for a transaction (used before persistence)
#[derive(Debug, Clone, Serialize, Deserialize)]
struct InternalRollbackPoint {
    id: String,
    transaction_id: String,
    plan_id: String,
    plan_name: String,
    created_at: DateTime<Utc>,
    step_rollbacks: Vec<InternalStepRollback>,
    metadata: HashMap<String, String>,
}

/// Internal rollback data for a single step
#[derive(Debug, Clone, Serialize, Deserialize)]
struct InternalStepRollback {
    step_id: String,
    action_type: String,
    rollback_data: RollbackData,
    applied: bool,
}

/// Rollback manager
pub struct RollbackManager {
    store: Arc<Store>,
    rollback_points: Arc<Mutex<HashMap<String, InternalRollbackPoint>>>,
}

impl RollbackManager {
    pub fn new(store: Arc<Store>) -> Self {
        Self {
            store,
            rollback_points: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Create a rollback point before execution
    pub async fn create_point(&self, plan: &ActionPlan) -> Result<RollbackPoint> {
        let transaction_id = uuid::Uuid::new_v4().to_string();
        let internal_point = InternalRollbackPoint {
            id: uuid::Uuid::new_v4().to_string(),
            transaction_id: transaction_id.clone(),
            plan_id: plan.id.clone(),
            plan_name: plan.name.clone(),
            created_at: Utc::now(),
            step_rollbacks: Vec::new(),
            metadata: HashMap::new(),
        };

        // Convert to store type for return
        let store_point = internal_to_store_rollback_point(&internal_point);

        // Store in memory
        let mut points = self.rollback_points.lock().await;
        points.insert(transaction_id.clone(), internal_point);

        Ok(store_point)
    }

    /// Store a rollback point after execution (with step rollback data)
    pub async fn store_point(&self, point: RollbackPoint) -> Result<()> {
        let transaction_id = point.transaction_id.clone();
        // Clone point for the closure
        let point_for_db = point.clone();

        // Persist to database
        let store = self.store.clone();
        store
            .write_blocking(move |conn| ActionLogRepo::store_rollback_point(conn, &point_for_db))?;

        // Update in-memory cache - convert to internal type
        let internal_point = store_to_internal_rollback_point(&point);
        let mut points = self.rollback_points.lock().await;
        points.insert(transaction_id, internal_point);

        Ok(())
    }

    /// Update rollback point with step data
    pub async fn add_step_rollback(
        &self,
        transaction_id: &str,
        step_rollback: StepRollback,
    ) -> Result<()> {
        let mut points = self.rollback_points.lock().await;
        if let Some(point) = points.get_mut(transaction_id) {
            // Convert StepRollback to InternalStepRollback
            // Deserialize rollback_data from serde_json::Value to RollbackData
            let rollback_data: RollbackData =
                serde_json::from_value(step_rollback.rollback_data.clone()).unwrap_or_default();
            let internal_step = InternalStepRollback {
                step_id: step_rollback.step_id.clone(),
                action_type: step_rollback.action_type.clone(),
                rollback_data,
                applied: step_rollback.applied,
            };
            point.step_rollbacks.push(internal_step);
        }
        Ok(())
    }

    /// Rollback a transaction
    pub async fn rollback(&self, transaction_id: &str) -> Result<RollbackResult> {
        let started_at = Utc::now();
        info!("Starting rollback for transaction: {}", transaction_id);

        let internal_point = {
            let points = self.rollback_points.lock().await;
            points.get(transaction_id).cloned()
        };

        let internal_point = internal_point.ok_or_else(|| {
            FileMindError::not_found(format!("Rollback point not found: {}", transaction_id))
        })?;

        // Convert to store type for return
        let mut result = RollbackResult {
            transaction_id: transaction_id.to_string(),
            success: true,
            steps_rolled_back: 0,
            steps_failed: 0,
            errors: Vec::new(),
            started_at,
            completed_at: Utc::now(),
            duration_ms: 0,
        };

        // Rollback steps in reverse order
        for step_rollback in internal_point.step_rollbacks.iter().rev() {
            if step_rollback.applied {
                continue; // Already rolled back
            }

            match self.rollback_step(step_rollback).await {
                Ok(_) => {
                    result.steps_rolled_back += 1;
                    // Mark as applied
                    let mut points = self.rollback_points.lock().await;
                    if let Some(p) = points.get_mut(transaction_id) {
                        if let Some(sr) = p
                            .step_rollbacks
                            .iter_mut()
                            .find(|sr| sr.step_id == step_rollback.step_id)
                        {
                            sr.applied = true;
                        }
                    }
                }
                Err(e) => {
                    result.steps_failed += 1;
                    result
                        .errors
                        .push(format!("Step {}: {}", step_rollback.step_id, e));
                    error!("Failed to rollback step {}: {}", step_rollback.step_id, e);
                }
            }
        }

        result.success = result.steps_failed == 0;
        result.completed_at = Utc::now();
        result.duration_ms = (result.completed_at - result.started_at).num_milliseconds() as u64;

        // Update in database - clone needed fields for closure
        let transaction_id = result.transaction_id.clone();
        let success = result.success;
        let steps_rolled_back = result.steps_rolled_back;
        let steps_failed = result.steps_failed;
        let errors = result.errors.clone();
        let started_at = result.started_at;
        let completed_at = result.completed_at;
        let duration_ms = result.duration_ms;

        let store = self.store.clone();
        store.write_blocking(move |conn| {
            let rollback_result = RollbackResult {
                transaction_id,
                success,
                steps_rolled_back,
                steps_failed,
                errors,
                started_at,
                completed_at,
                duration_ms,
            };
            ActionLogRepo::record_rollback(conn, &rollback_result)
        })?;

        info!(
            "Rollback completed: success={}, rolled_back={}, failed={}",
            result.success, result.steps_rolled_back, result.steps_failed
        );

        Ok(result)
    }

    /// Rollback a single step
    async fn rollback_step(&self, step_rollback: &InternalStepRollback) -> Result<()> {
        let rollback_data = &step_rollback.rollback_data;

        match rollback_data.original_path.as_ref() {
            Some(original_path) => {
                if let Some(backup_path) = &rollback_data.backup_path {
                    // Move backup back to original location
                    if backup_path.exists() {
                        if let Some(parent) = original_path.parent() {
                            fs::create_dir_all(parent).await?;
                        }
                        fs::rename(backup_path, original_path).await?;
                        debug!("Restored {:?} from {:?}", original_path, backup_path);
                    }
                } else if let Some(trash_id) = &rollback_data.trash_id {
                    // Restore from trash
                    // Note: trash crate doesn't support direct restore by ID
                    // This would need platform-specific implementation
                    warn!("Trash restore not fully implemented for ID: {}", trash_id);
                }
            }
            None => {
                // No original path - might be a create operation
                if let Some(backup_path) = &rollback_data.backup_path {
                    // Delete the created file/directory
                    if backup_path.exists() {
                        let meta = fs::metadata(backup_path).await?;
                        if meta.is_dir() {
                            fs::remove_dir_all(backup_path).await?;
                        } else {
                            fs::remove_file(backup_path).await?;
                        }
                        debug!("Removed created path: {:?}", backup_path);
                    }
                }
            }
        }

        // Restore metadata if needed
        if let Some(original_metadata) = &rollback_data.original_metadata {
            if let Some(original_path) = &rollback_data.original_path {
                let store = self.store.clone();
                let path_str = original_path.to_string_lossy().to_string();
                let meta_owned = original_metadata.clone();
                // Clone path_str for error message
                let path_str_for_error = path_str.clone();

                let file = store
                    .write_blocking(move |conn| FilesRepo::get_by_abs_path(conn, &path_str))?
                    .ok_or_else(|| {
                        FileMindError::not_found(format!("File not found: {}", path_str_for_error))
                    })?;

                let file_id = file.id;
                let store2 = self.store.clone();
                let meta_owned2 = meta_owned.clone();

                store2.write_blocking(move |conn| {
                    FilesRepo::update_metadata(conn, file_id, &meta_owned2)
                })?;
            }
        }

        Ok(())
    }

    /// Get rollback point by transaction ID
    pub async fn get_point(&self, transaction_id: &str) -> Option<RollbackPoint> {
        let points = self.rollback_points.lock().await;
        points
            .get(transaction_id)
            .map(internal_to_store_rollback_point)
    }

    /// List all rollback points
    pub async fn list_points(&self) -> Vec<RollbackPoint> {
        let points = self.rollback_points.lock().await;
        points
            .values()
            .map(internal_to_store_rollback_point)
            .collect()
    }

    /// Clean up old rollback points
    pub async fn cleanup_old_points(&self, max_age_days: u32) -> Result<usize> {
        let cutoff = Utc::now() - chrono::Duration::days(max_age_days as i64);
        let mut points = self.rollback_points.lock().await;

        let to_remove: Vec<String> = points
            .iter()
            .filter(|(_, p)| p.created_at < cutoff)
            .map(|(k, _)| k.clone())
            .collect();

        let count = to_remove.len();
        for id in to_remove {
            points.remove(&id);
        }

        // Also clean from database
        let store = self.store.clone();
        store.write_blocking(move |conn| ActionLogRepo::cleanup_rollback_points(conn, cutoff))?;

        Ok(count)
    }
}

/// Convert internal rollback point to store type
fn internal_to_store_rollback_point(internal: &InternalRollbackPoint) -> RollbackPoint {
    RollbackPoint {
        id: internal.id.clone(),
        transaction_id: internal.transaction_id.clone(),
        plan_id: internal.plan_id.clone(),
        plan_name: internal.plan_name.clone(),
        created_at: internal.created_at,
        step_rollbacks: internal
            .step_rollbacks
            .iter()
            .map(|sr| StepRollback {
                step_id: sr.step_id.clone(),
                action_type: sr.action_type.clone(),
                rollback_data: serde_json::to_value(&sr.rollback_data)
                    .unwrap_or(serde_json::Value::Null),
                applied: sr.applied,
            })
            .collect(),
        metadata: internal.metadata.clone(),
    }
}

/// Convert store rollback point to internal type
fn store_to_internal_rollback_point(store: &RollbackPoint) -> InternalRollbackPoint {
    InternalRollbackPoint {
        id: store.id.clone(),
        transaction_id: store.transaction_id.clone(),
        plan_id: store.plan_id.clone(),
        plan_name: store.plan_name.clone(),
        created_at: store.created_at,
        step_rollbacks: store
            .step_rollbacks
            .iter()
            .map(|sr| InternalStepRollback {
                step_id: sr.step_id.clone(),
                action_type: sr.action_type.clone(),
                rollback_data: serde_json::from_value(sr.rollback_data.clone()).unwrap_or_default(),
                applied: sr.applied,
            })
            .collect(),
        metadata: store.metadata.clone(),
    }
}
