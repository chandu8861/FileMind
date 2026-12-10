//! Tauri application state management

use crate::explorer_integration::DeepActionPayload;
use filemind_actions::ActionsService;
use filemind_core::{Config, PortablePaths};
use filemind_ml::{embeddings::Embedder, MlPipeline};
use filemind_store::Store;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{atomic::AtomicBool, Arc};
use tokio::sync::{broadcast, Mutex, RwLock};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanState {
    pub is_scanning: bool,
    pub current_root: Option<i64>,
    pub files_scanned: u64,
    pub bytes_scanned: u64,
    pub started_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub enum ScanCommand {
    Start {
        root_id: i64,
        root_path: String,
    },
    Pause,
    Resume,
    #[expect(dead_code)]
    Stop,
}

pub struct AppState {
    pub store: Arc<Store>,
    pub config: Arc<RwLock<Config>>,
    pub paths: PortablePaths,
    pub ml_pipeline: Arc<RwLock<Option<Arc<MlPipeline<Embedder>>>>>,
    pub actions: Arc<ActionsService>,
    pub scan_state: Arc<RwLock<ScanState>>,
    pub scan_tx: broadcast::Sender<ScanCommand>,
    pub is_paused: Arc<AtomicBool>,
    pub active_root_cancels: Arc<Mutex<HashMap<i64, Arc<AtomicBool>>>>,
    pub startup_deep_action: Arc<Mutex<Option<DeepActionPayload>>>,
}

impl AppState {
    pub fn new(store: Store, config: Config, paths: PortablePaths) -> Self {
        let store_arc = Arc::new(store);
        let actions = Arc::new(ActionsService::new(store_arc.clone()));
        let (scan_tx, _scan_rx) = broadcast::channel(32);
        Self {
            store: store_arc,
            config: Arc::new(RwLock::new(config)),
            paths,
            ml_pipeline: Arc::new(RwLock::new(None)),
            actions,
            scan_state: Arc::new(RwLock::new(ScanState::default())),
            scan_tx,
            is_paused: Arc::new(AtomicBool::new(false)),
            active_root_cancels: Arc::new(Mutex::new(HashMap::new())),
            startup_deep_action: Arc::new(Mutex::new(None)),
        }
    }

    /// Initialize ML pipeline if not already initialized
    pub async fn init_ml_pipeline(&self) -> Result<(), String> {
        let mut pipeline_lock = self.ml_pipeline.write().await;
        if pipeline_lock.is_none() {
            let config = self.config.read().await;
            let mut model_cfg = config.model.clone();
            if model_cfg.model_dir.is_none() {
                model_cfg.model_dir = Some(self.paths.models_dir.clone());
            }
            let pipeline: MlPipeline<Embedder> =
                MlPipeline::<Embedder>::new_with_config(&model_cfg)
                    .await
                    .map_err(|e| e.to_string())?;
            *pipeline_lock = Some(Arc::new(pipeline));
        }
        Ok(())
    }

    /// Get ML pipeline, initializing if needed
    pub async fn get_ml_pipeline(&self) -> Result<Arc<MlPipeline<Embedder>>, String> {
        {
            let pipeline_lock = self.ml_pipeline.read().await;
            if let Some(pipeline) = pipeline_lock.as_ref() {
                return Ok(pipeline.clone());
            }
        }
        // Not initialized, try to initialize
        self.init_ml_pipeline().await?;
        let pipeline_lock = self.ml_pipeline.read().await;
        pipeline_lock
            .as_ref()
            .cloned()
            .ok_or_else(|| "ML pipeline not initialized".to_string())
    }
}
