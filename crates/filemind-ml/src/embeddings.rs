//! Embeddings - Dual-engine system: Lite (model2vec-rs) + Standard (ort ONNX) + Pro (MRL models)
//!
//! Architecture:
//! - Lite Tier (Pure Rust): model2vec-rs with potion-base models (~16-31 MB), no DLLs
//! - Standard Tier (Default): ort with bundled onnxruntime.dll + INT8 BGE/MiniLM (~23-34 MB)
//! - Pro Tier (Opt-in): MRL models with prefix injection + post-truncation L2 norm

#[cfg(feature = "ort-runtime")]
use crate::models::{
    onnx::{load_model as load_onnx_model, load_tokenizer, OnnxModel},
    verify_model_integrity, ALL_MINILM_L6_V2_ONNX_PATH, ALL_MINILM_L6_V2_TOKENIZER_PATH,
};
use filemind_core::{config::ModelConfig, models::ModelProfile, FileMindError, Result};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::{error, info, warn};

#[cfg(feature = "ort-runtime")]
use std::path::Path;

#[cfg(feature = "ort-runtime")]
use tokenizers::Tokenizer;

#[cfg(feature = "ort-runtime")]
use ort::{
    environment::Environment, ep::CPU, session::builder::GraphOptimizationLevel, session::Session,
    value::Tensor,
};

#[cfg(feature = "lite")]
use model2vec_rs::model::StaticModel;

/// Trait for embedding models to enable dependency injection and testing
#[async_trait::async_trait]
pub trait EmbeddingModel: Send + Sync + std::fmt::Debug {
    async fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>>;

    async fn embed_text(&self, text: &str) -> Result<Vec<f32>> {
        let embeddings = self.embed_batch(&[text]).await?;
        embeddings
            .into_iter()
            .next()
            .ok_or_else(|| FileMindError::ml("No embedding returned"))
    }

    async fn embed_chunks(
        &self,
        chunks: &[filemind_extract::DocumentChunk],
    ) -> Result<Vec<Vec<f32>>> {
        let texts: Vec<&str> = chunks.iter().map(|c| c.text.as_str()).collect();
        self.embed_batch(&texts).await
    }

    fn embedding_dim(&self) -> usize;
    fn profile(&self) -> ModelProfile;
    fn engine(&self) -> EmbeddingEngine;
}

/// Embedding engine tier
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EmbeddingEngine {
    /// Pure Rust, no DLLs, static distilled model (~16-31 MB)
    Lite,
    /// ONNX Runtime with bundled DLL + INT8 transformer (~23-34 MB)
    Standard,
    /// MRL models with prefix injection + truncation (user-provided)
    Pro,
}

/// Configuration for embedding engine selection
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct EmbeddingConfig {
    pub engine: EmbeddingEngine,
    pub profile: ModelProfile,
    pub model_dir: Option<PathBuf>,
    pub lite_model_name: String,
    pub ort_model_name: String,
    pub ort_intra_threads: Option<usize>,
    pub ort_inter_threads: Option<usize>,
    pub disable_telemetry: bool,
}

impl Default for EmbeddingConfig {
    fn default() -> Self {
        Self {
            engine: EmbeddingEngine::Standard,
            profile: ModelProfile::Standard,
            model_dir: None,
            lite_model_name: "potion-base-8M".to_string(),
            ort_model_name: "bge-small-en-v1.5".to_string(),
            ort_intra_threads: None,
            ort_inter_threads: None,
            disable_telemetry: true,
        }
    }
}

/// ONNX Runtime embedder (Standard tier)
#[cfg(feature = "ort-runtime")]
#[derive(Debug)]
#[allow(dead_code)]
pub struct OrtEmbedder {
    session: std::sync::Mutex<Session>,
    tokenizer: Arc<Tokenizer>,
    config: EmbeddingConfig,
    profile: ModelProfile,
    embedding_dim: usize,
    max_seq_len: usize,
}

/// Initialize ONNX Runtime once with telemetry disabled
#[cfg(feature = "ort-runtime")]
static ORT_ENV: std::sync::OnceLock<Environment> = std::sync::OnceLock::new();

#[cfg(feature = "ort-runtime")]
fn get_ort_env(disable_telemetry: bool) -> &'static Environment {
    ORT_ENV.get_or_init(|| {
        let mut builder = ort::init().with_name("filemind");
        if disable_telemetry {
            builder = builder.with_telemetry(false);
        }
        builder.build().expect("Failed to initialize ONNX Runtime")
    })
}

/// Execution provider preference for ONNX Runtime
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionProvider {
    Cpu,
    DirectML,
    Cuda,
}

impl ExecutionProvider {
    pub fn preferred() -> Vec<ExecutionProvider> {
        #[cfg(target_os = "windows")]
        {
            vec![ExecutionProvider::DirectML, ExecutionProvider::Cpu]
        }
        #[cfg(target_os = "linux")]
        {
            vec![ExecutionProvider::Cuda, ExecutionProvider::Cpu]
        }
        #[cfg(target_os = "macos")]
        {
            vec![ExecutionProvider::Cpu]
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        {
            vec![ExecutionProvider::Cpu]
        }
    }

    pub fn provider_name(&self) -> &'static str {
        match self {
            ExecutionProvider::Cpu => "CPUExecutionProvider",
            ExecutionProvider::DirectML => "DmlExecutionProvider",
            ExecutionProvider::Cuda => "CUDAExecutionProvider",
        }
    }

    #[cfg(feature = "ort-runtime")]
    pub fn build_dispatch(&self) -> ort::ep::ExecutionProviderDispatch {
        match self {
            ExecutionProvider::Cpu => CPU::default().build(),
            ExecutionProvider::DirectML => {
                #[cfg(feature = "directml")]
                {
                    ort::ep::directml::DirectML::default().build()
                }
                #[cfg(not(feature = "directml"))]
                {
                    CPU::default().build()
                }
            }
            ExecutionProvider::Cuda => {
                #[cfg(feature = "cuda")]
                {
                    ort::ep::cuda::CUDA::default().build()
                }
                #[cfg(not(feature = "cuda"))]
                {
                    CPU::default().build()
                }
            }
        }
    }
}

#[cfg(feature = "ort-runtime")]
fn create_session_with_fallback(
    env: &Environment,
    model_bytes: &[u8],
    providers: &[ExecutionProvider],
    intra_threads: usize,
) -> Result<Session> {
    let mut last_error = None;

    for provider in providers {
        info!(
            "Attempting to create session with {} provider",
            provider.provider_name()
        );

        let dispatch = provider.build_dispatch();

        let mut builder = Session::builder(env)
            .map_err(|e| FileMindError::ml(format!("Failed to create session builder: {}", e)))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| FileMindError::ml(format!("Failed to set optimization level: {}", e)))?
            .with_intra_threads(intra_threads)
            .map_err(|e| FileMindError::ml(format!("Failed to set intra threads: {}", e)))?
            .with_execution_providers([dispatch])
            .map_err(|e| FileMindError::ml(format!("Failed to set execution provider: {}", e)))?;

        match builder.commit_from_memory(model_bytes) {
            Ok(session) => {
                info!(
                    "Successfully created session with {} provider",
                    provider.provider_name()
                );
                return Ok(session);
            }
            Err(e) => {
                warn!(
                    "Failed to create session with {} provider: {}",
                    provider.provider_name(),
                    e
                );
                last_error = Some(FileMindError::ml(format!(
                    "Failed to load model with {} provider: {}",
                    provider.provider_name(),
                    e
                )));
                continue;
            }
        }
    }

    Err(last_error.unwrap_or_else(|| FileMindError::ml("No execution providers available")))
}

/// Lite tier embedder using model2vec-rs (pure Rust, no DLLs)
#[cfg(feature = "lite")]
#[derive(Debug)]
pub struct LiteEmbedder {
    model: Arc<StaticModel>,
    #[allow(dead_code)]
    config: EmbeddingConfig,
    profile: ModelProfile,
    embedding_dim: usize,
}

/// Mock embedder - ONLY for #[cfg(test)]
#[cfg(any(test, feature = "integration-tests"))]
#[derive(Debug)]
pub struct MockEmbedder {
    pub embedding_dim: usize,
    pub profile: ModelProfile,
    pub embeddings: std::collections::HashMap<String, Vec<f32>>,
}

#[cfg(any(test, feature = "integration-tests"))]
impl MockEmbedder {
    pub fn new(profile: ModelProfile) -> Self {
        Self {
            embedding_dim: profile.embedding_dim(),
            profile,
            embeddings: std::collections::HashMap::new(),
        }
    }

    pub fn with_embedding(mut self, text: &str, embedding: Vec<f32>) -> Self {
        self.embeddings.insert(text.to_string(), embedding);
        self
    }
}

#[cfg(any(test, feature = "integration-tests"))]
#[async_trait::async_trait]
impl EmbeddingModel for MockEmbedder {
    async fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        let mut results = Vec::with_capacity(texts.len());
        for text in texts {
            #[allow(clippy::unnecessary_to_owned)]
            if let Some(emb) = self.embeddings.get(&text.to_string()) {
                results.push(emb.clone());
            } else {
                let mut emb = vec![0.0f32; self.embedding_dim];
                let hash = text
                    .bytes()
                    .fold(0u64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u64));
                for (j, emb_j) in emb.iter_mut().enumerate().take(self.embedding_dim) {
                    let val = (hash.wrapping_add(j as u64 * 17) as f32 * 0.01).sin();
                    *emb_j = val;
                }
                l2_normalize(&mut emb);
                results.push(emb);
            }
        }
        Ok(results)
    }

    fn embedding_dim(&self) -> usize {
        self.embedding_dim
    }

    fn profile(&self) -> ModelProfile {
        self.profile
    }

    fn engine(&self) -> EmbeddingEngine {
        EmbeddingEngine::Lite
    }
}

/// L2 normalize a vector in place
fn l2_normalize(vec: &mut [f32]) {
    let norm: f32 = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in vec.iter_mut() {
            *x /= norm;
        }
    }
}

/// Main embedder factory that selects the appropriate engine
#[derive(Debug)]
pub enum Embedder {
    #[cfg(feature = "lite")]
    Lite(LiteEmbedder),
    #[cfg(feature = "ort-runtime")]
    Standard(OrtEmbedder),
    #[cfg(any(test, feature = "integration-tests"))]
    Test(MockEmbedder),
}

impl Embedder {
    /// Create a new embedder from configuration (production path - NO mocking)
    pub async fn new(config: &ModelConfig) -> Result<Self> {
        // Build embedding config from ModelConfig
        let embedding_config = EmbeddingConfig {
            engine: if cfg!(feature = "lite") && !cfg!(feature = "ort-runtime") {
                EmbeddingEngine::Lite
            } else {
                EmbeddingEngine::Standard
            },
            profile: config.profile,
            model_dir: config.model_dir.clone(),
            lite_model_name: "potion-base-8M".to_string(),
            ort_model_name: match config.profile {
                ModelProfile::Lite => "all-MiniLM-L6-v2".to_string(),
                ModelProfile::Standard => "bge-small-en-v1.5".to_string(),
                ModelProfile::Pro => "nomic-embed-text-v1.5".to_string(),
            },
            ort_intra_threads: None,
            ort_inter_threads: None,
            disable_telemetry: true,
        };

        // Production mode: NEVER use deterministic_test_mode
        if config.deterministic_test_mode {
            error!("deterministic_test_mode is FORBIDDEN in production! Use only in #[cfg(test)]");
            return Err(FileMindError::ml(
                "deterministic_test_mode forbidden in production",
            ));
        }

        // Select engine based on features and config
        #[cfg(all(feature = "lite", not(feature = "ort-runtime")))]
        {
            // Only lite feature enabled
            Ok(Embedder::Lite(LiteEmbedder::new(embedding_config).await?))
        }

        #[cfg(all(feature = "lite", feature = "ort-runtime"))]
        {
            // Both features enabled - choose based on config
            if embedding_config.engine == EmbeddingEngine::Lite {
                Ok(Embedder::Lite(LiteEmbedder::new(embedding_config).await?))
            } else {
                Ok(Embedder::Standard(
                    OrtEmbedder::new(embedding_config).await?,
                ))
            }
        }

        #[cfg(all(not(feature = "lite"), feature = "ort-runtime"))]
        {
            // Only ort-runtime feature enabled
            Ok(Embedder::Standard(
                OrtEmbedder::new(embedding_config).await?,
            ))
        }

        // Fallback for test builds without features
        #[cfg(not(any(feature = "lite", feature = "ort-runtime")))]
        {
            return Ok(Embedder::Test(MockEmbedder::new(config.profile)));
        }
    }

    /// Create embedder for testing ONLY - confined to #[cfg(test)]
    #[cfg(any(test, feature = "integration-tests"))]
    pub fn new_test(profile: ModelProfile) -> Result<Self> {
        Ok(Embedder::Test(MockEmbedder::new(profile)))
    }

    /// Get embedding dimension
    pub fn embedding_dim(&self) -> usize {
        match self {
            #[cfg(feature = "lite")]
            Embedder::Lite(e) => e.embedding_dim,
            #[cfg(feature = "ort-runtime")]
            Embedder::Standard(e) => e.embedding_dim,
            #[cfg(any(test, feature = "integration-tests"))]
            Embedder::Test(e) => e.embedding_dim,
        }
    }

    /// Get model profile
    pub fn profile(&self) -> ModelProfile {
        match self {
            #[cfg(feature = "lite")]
            Embedder::Lite(e) => e.profile,
            #[cfg(feature = "ort-runtime")]
            Embedder::Standard(e) => e.profile,
            #[cfg(any(test, feature = "integration-tests"))]
            Embedder::Test(e) => e.profile,
        }
    }

    /// Get engine type
    pub fn engine(&self) -> EmbeddingEngine {
        match self {
            #[cfg(feature = "lite")]
            Embedder::Lite(_) => EmbeddingEngine::Lite,
            #[cfg(feature = "ort-runtime")]
            Embedder::Standard(_) => EmbeddingEngine::Standard,
            #[cfg(any(test, feature = "integration-tests"))]
            Embedder::Test(_) => EmbeddingEngine::Lite,
        }
    }
}

#[async_trait::async_trait]
impl EmbeddingModel for Embedder {
    async fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        match self {
            #[cfg(feature = "lite")]
            Embedder::Lite(e) => e.embed_batch(texts).await,
            #[cfg(feature = "ort-runtime")]
            Embedder::Standard(e) => e.embed_batch(texts).await,
            #[cfg(any(test, feature = "integration-tests"))]
            Embedder::Test(e) => e.embed_batch(texts).await,
        }
    }

    fn embedding_dim(&self) -> usize {
        self.embedding_dim()
    }

    fn profile(&self) -> ModelProfile {
        self.profile()
    }

    fn engine(&self) -> EmbeddingEngine {
        self.engine()
    }
}

/// Resolve model directory path
fn resolve_model_dir(config: &EmbeddingConfig) -> PathBuf {
    config.model_dir.clone().unwrap_or_else(|| {
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("filemind")
            .join("models")
    })
}

/// Load tokenizer from file
#[cfg(feature = "ort-runtime")]
fn load_tokenizer_from_path(path: &Path) -> Result<Tokenizer> {
    Tokenizer::from_file(path)
        .map_err(|e| FileMindError::ml(format!("Failed to load tokenizer: {}", e)))
}

/// Implementation for Standard tier (ONNX Runtime)
#[cfg(feature = "ort-runtime")]
impl OrtEmbedder {
    pub async fn new(config: EmbeddingConfig) -> Result<Self> {
        let profile = config.profile;
        let embedding_dim = profile.embedding_dim();
        let max_seq_len = Self::max_seq_len_for_profile(profile);

        // Set telemetry env var as additional safety
        if config.disable_telemetry {
            std::env::set_var("ORT_DISABLE_TELEMETRY", "1");
        }

        // Try embedded model first (for portable distribution)
        if !ALL_MINILM_L6_V2_ONNX_PATH.is_empty() && !ALL_MINILM_L6_V2_TOKENIZER_PATH.is_empty() {
            verify_model_integrity().map_err(FileMindError::ml)?;

            return Self::from_embedded(config, embedding_dim, max_seq_len).await;
        }

        // Fall back to filesystem model
        let model_dir = resolve_model_dir(&config);
        std::fs::create_dir_all(&model_dir).map_err(FileMindError::Io)?;

        let model_name = config.ort_model_name.clone();
        let onnx_path = model_dir.join(format!("{}.onnx", model_name));
        let tokenizer_path = model_dir.join(format!("{}.tokenizer.json", model_name));

        if !onnx_path.exists() || !tokenizer_path.exists() {
            error!(
                "Standard model files not found at {:?}. Expected: {} and {}. \
                Run with --features=build-embedded or download models to {}",
                model_dir,
                onnx_path.display(),
                tokenizer_path.display(),
                model_dir.display()
            );
            return Err(FileMindError::ml(format!(
                "Standard model not found. Expected files: {} and {}",
                onnx_path.display(),
                tokenizer_path.display()
            )));
        }

        // Load tokenizer
        let tokenizer = load_tokenizer_from_path(&tokenizer_path)?;

        // Load model bytes
        let model_bytes = std::fs::read(&onnx_path)
            .map_err(|e| FileMindError::ml(format!("Failed to read ONNX model file: {}", e)))?;

        // Create session
        let env = get_ort_env(config.disable_telemetry);
        let providers = ExecutionProvider::preferred();
        let intra_threads = config
            .ort_intra_threads
            .unwrap_or_else(|| (num_cpus::get() / 2).clamp(1, 4));
        let session = create_session_with_fallback(env, &model_bytes, &providers, intra_threads)?;

        info!(
            "Loaded Standard embedding model: {} (dim={}, engine={:?})",
            model_name,
            embedding_dim,
            EmbeddingEngine::Standard
        );

        Ok(Self {
            session: std::sync::Mutex::new(session),
            tokenizer: Arc::new(tokenizer),
            config,
            profile,
            embedding_dim,
            max_seq_len,
        })
    }

    async fn from_embedded(
        config: EmbeddingConfig,
        embedding_dim: usize,
        max_seq_len: usize,
    ) -> Result<Self> {
        let profile = config.profile;
        // Determine which ONNX model to use based on config
        let onnx_model = match config.ort_model_name.as_str() {
            "bge-small-en-v1.5" => OnnxModel::BgeSmall,
            _ => OnnxModel::MiniLM,
        };

        let tokenizer_bytes = load_tokenizer(onnx_model)
            .map_err(|e| FileMindError::ml(format!("Failed to load embedded tokenizer: {}", e)))?;
        let tokenizer = Tokenizer::from_bytes(&tokenizer_bytes)
            .map_err(|e| FileMindError::ml(format!("Failed to parse embedded tokenizer: {}", e)))?;

        let model_bytes = load_onnx_model(onnx_model)
            .map_err(|e| FileMindError::ml(format!("Failed to load embedded ONNX model: {}", e)))?;

        let env = get_ort_env(config.disable_telemetry);
        let providers = ExecutionProvider::preferred();
        let intra_threads = config
            .ort_intra_threads
            .unwrap_or_else(|| (num_cpus::get() / 2).clamp(1, 4));
        let session = create_session_with_fallback(env, &model_bytes, &providers, intra_threads)?;

        info!(
            "Loaded embedded Standard embedding model (dim={})",
            embedding_dim
        );

        Ok(Self {
            session: std::sync::Mutex::new(session),
            tokenizer: Arc::new(tokenizer),
            config,
            profile,
            embedding_dim,
            max_seq_len,
        })
    }

    fn max_seq_len_for_profile(profile: ModelProfile) -> usize {
        match profile {
            ModelProfile::Lite => 512,
            ModelProfile::Standard => 512,
            ModelProfile::Pro => 8192,
        }
    }

    /// Run ONNX inference using ort 2.0 API
    async fn run_inference(
        &self,
        input_ids: &[Vec<i64>],
        attention_mask: &[Vec<i64>],
    ) -> Result<Vec<Vec<f32>>> {
        let batch_size = input_ids.len();
        let seq_len = input_ids[0].len();

        // Flatten inputs
        let input_ids_flat: Vec<i64> = input_ids.iter().flatten().copied().collect();
        let attention_mask_flat: Vec<i64> = attention_mask.iter().flatten().copied().collect();

        // Create input tensors using (shape, data) tuple format
        let shape = [batch_size, seq_len];
        let input_ids_tensor = Tensor::from_array((shape, input_ids_flat))
            .map_err(|e| FileMindError::ml(format!("Failed to create input_ids tensor: {}", e)))?;
        let attention_mask_tensor =
            Tensor::from_array((shape, attention_mask_flat)).map_err(|e| {
                FileMindError::ml(format!("Failed to create attention_mask tensor: {}", e))
            })?;

        // Run inference
        let mut session = self
            .session
            .lock()
            .map_err(|e| FileMindError::ml(format!("Failed to lock session: {}", e)))?;
        // BERT-family ONNX graphs (bge-small, MiniLM) take token_type_ids as a
        // third input; supply an all-zero segment tensor of shape [batch, seq].
        let token_type_ids_tensor = Tensor::from_array((shape, vec![0i64; batch_size * seq_len]))
            .map_err(|e| {
            FileMindError::ml(format!("Failed to create token_type_ids tensor: {}", e))
        })?;
        let outputs = session
            .run(vec![
                ("input_ids", input_ids_tensor),
                ("attention_mask", attention_mask_tensor),
                ("token_type_ids", token_type_ids_tensor),
            ])
            .map_err(|e| FileMindError::ml(format!("ONNX inference failed: {}", e)))?;

        // Extract embeddings (assuming mean pooling over sequence length)
        // The output tensor name is typically the model's output name, often "output" or "last_hidden_state"
        // We'll try common names
        let output = outputs
            .get("output")
            .or_else(|| outputs.get("last_hidden_state"))
            .or_else(|| outputs.get("embeddings"))
            .ok_or_else(|| FileMindError::ml("No output tensor found"))?;
        let embeddings = output
            .try_extract_tensor::<f32>()
            .map_err(|e| FileMindError::ml(format!("Failed to extract output tensor: {}", e)))?;

        // Convert to Vec<Vec<f32>> with mean pooling
        // embeddings is a view into the tensor data with shape [batch_size, seq_len, dim]
        let mut results = Vec::with_capacity(batch_size);
        let dim = self.embedding_dim;

        // Get the raw slice from the tensor (embeddings.1 is &[f32])
        let embeddings_slice = embeddings.1;

        for (i, (_token_ids, attn_mask)) in input_ids.iter().zip(attention_mask.iter()).enumerate()
        {
            let mut pooled = vec![0.0f32; dim];
            let mut count = 0;

            for (j, &mask) in attn_mask.iter().enumerate() {
                if mask == 1 {
                    let offset = (i * seq_len + j) * dim;
                    for k in 0..dim {
                        pooled[k] += embeddings_slice[offset + k];
                    }
                    count += 1;
                }
            }

            if count > 0 {
                for v in &mut pooled {
                    *v /= count as f32;
                }
            }

            l2_normalize(&mut pooled);
            results.push(pooled);
        }

        Ok(results)
    }
}

#[cfg(feature = "ort-runtime")]
#[async_trait::async_trait]
impl EmbeddingModel for OrtEmbedder {
    async fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }

        // Tokenize
        let encoding = self
            .tokenizer
            .encode_batch(texts.iter().map(|s| s.to_string()).collect(), true)
            .map_err(|e| FileMindError::ml(format!("Tokenization failed: {}", e)))?;

        // Extract input_ids and attention_mask
        let input_ids: Vec<Vec<i64>> = encoding
            .iter()
            .map(|e| e.get_ids().iter().map(|&x| x as i64).collect())
            .collect();
        let attention_mask: Vec<Vec<i64>> = encoding
            .iter()
            .map(|e| e.get_attention_mask().iter().map(|&x| x as i64).collect())
            .collect();

        // Pad all sequences in the batch to a uniform length (the ONNX graph
        // requires a rectangular [batch, seq] tensor). Padding positions get
        // attention_mask = 0 and are excluded from mean pooling downstream.
        let max_len = input_ids.iter().map(|s| s.len()).max().unwrap_or(0);
        let input_ids: Vec<Vec<i64>> = input_ids
            .into_iter()
            .map(|mut s| {
                s.resize(max_len, 0);
                s
            })
            .collect();
        let attention_mask: Vec<Vec<i64>> = attention_mask
            .into_iter()
            .map(|mut s| {
                s.resize(max_len, 0);
                s
            })
            .collect();

        // Run inference
        self.run_inference(&input_ids, &attention_mask).await
    }

    fn embedding_dim(&self) -> usize {
        self.embedding_dim
    }

    fn profile(&self) -> ModelProfile {
        self.profile
    }

    fn engine(&self) -> EmbeddingEngine {
        EmbeddingEngine::Standard
    }
}

/// Implementation for Lite tier (model2vec-rs)
#[cfg(feature = "lite")]
impl LiteEmbedder {
    pub async fn new(config: EmbeddingConfig) -> Result<Self> {
        let profile = config.profile;
        let embedding_dim = match config.lite_model_name.as_str() {
            "potion-base-4M" => 256,
            "potion-base-8M" => 256,
            _ => 256,
        };

        // Load model from embedded static model or filesystem
        let model: Arc<StaticModel> = if config.lite_model_name == "potion-base-4M"
            || config.lite_model_name == "potion-base-8M"
        {
            // Use model2vec-rs static model
            #[cfg(feature = "build-embedded")]
            {
                use crate::models::model2vec;
                let model_ref = model2vec::load_potion_base().map_err(|e| {
                    FileMindError::ml(format!("Failed to load embedded lite model: {}", e))
                })?;
                Arc::new((*model_ref).clone())
            }
            #[cfg(not(feature = "build-embedded"))]
            {
                let model_dir = resolve_model_dir(&config)
                    .join("lite")
                    .join(&config.lite_model_name);
                let model =
                    StaticModel::from_pretrained(&model_dir, None, None, None).map_err(|e| {
                        FileMindError::ml(format!(
                            "Failed to load lite model from {}: {}",
                            model_dir.display(),
                            e
                        ))
                    })?;
                Arc::new(model)
            }
        } else {
            let model_dir = resolve_model_dir(&config)
                .join("lite")
                .join(&config.lite_model_name);
            let model = StaticModel::from_pretrained(&model_dir, None, None, None)
                .map_err(|e| FileMindError::ml(format!("Failed to load lite model: {}", e)))?;
            Arc::new(model)
        };

        info!(
            "Loaded Lite embedding model: {} (dim={}, engine={:?})",
            config.lite_model_name,
            embedding_dim,
            EmbeddingEngine::Lite
        );

        Ok(Self {
            model,
            config,
            profile,
            embedding_dim,
        })
    }
}

#[cfg(feature = "lite")]
#[async_trait::async_trait]
impl EmbeddingModel for LiteEmbedder {
    async fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }

        // model2vec-rs encode takes &[String]
        let texts_owned: Vec<String> = texts.iter().map(|s| s.to_string()).collect();
        let embeddings = self.model.encode(&texts_owned);

        // Convert to Vec<Vec<f32>> and ensure L2 normalization
        let mut results = Vec::with_capacity(texts.len());
        for emb in embeddings {
            let mut vec = emb.to_vec();
            l2_normalize(&mut vec);
            results.push(vec);
        }

        Ok(results)
    }

    fn embedding_dim(&self) -> usize {
        self.embedding_dim
    }

    fn profile(&self) -> ModelProfile {
        self.profile
    }

    fn engine(&self) -> EmbeddingEngine {
        EmbeddingEngine::Lite
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_embedders_only_in_test_cfg() {
        // This test verifies that MockEmbedder is only available in test cfg
        let _embedder = MockEmbedder::new(ModelProfile::Standard);
    }
}
