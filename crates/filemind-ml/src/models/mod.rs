//! Embedded model assets

// Include the auto-generated embedded models if the build-embedded feature is enabled
#[cfg(feature = "build-embedded")]
include!(concat!(env!("OUT_DIR"), "/models/embedded_models.rs"));

// Fallback placeholder when models are not embedded
#[cfg(not(feature = "build-embedded"))]
mod placeholder {
    /// Path to the embedded ONNX model (not available)
    pub const ALL_MINILM_L6_V2_ONNX_PATH: &str = "";

    /// Path to the embedded tokenizer (not available)
    pub const ALL_MINILM_L6_V2_TOKENIZER_PATH: &str = "";

    /// Path to the embedded BGE small model (not available)
    pub const BGE_SMALL_EN_V15_ONNX_PATH: &str = "";

    /// Path to the embedded BGE tokenizer (not available)
    pub const BGE_SMALL_EN_V15_TOKENIZER_PATH: &str = "";

    /// Path to the embedded potion-base model (not available)
    pub const POTION_BASE_4M_SAFETENSORS_PATH: &str = "";

    /// Path to the embedded potion-base tokenizer (not available)
    pub const POTION_BASE_4M_TOKENIZER_JSON_PATH: &str = "";

    /// Path to ONNX Runtime (not available)
    pub const ONNX_RUNTIME_PATH: &str = "";

    /// Expected SHA256 checksums (placeholder)
    pub const ALL_MINILM_L6_V2_ONNX_SHA256: &str =
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    pub const ALL_MINILM_L6_V2_TOKENIZER_SHA256: &str =
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    pub const BGE_SMALL_EN_V15_ONNX_SHA256: &str =
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    pub const BGE_SMALL_EN_V15_TOKENIZER_SHA256: &str =
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    pub const POTION_BASE_4M_SAFETENSORS_SHA256: &str =
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    pub const POTION_BASE_4M_TOKENIZER_JSON_SHA256: &str =
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    pub const ONNX_RUNTIME_SHA256: &str =
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

    /// Load model bytes from disk (not available)
    pub fn load_model_bytes(_name: &str) -> Result<Vec<u8>, String> {
        Err("Models not embedded. Run build script with EMBED_MODEL=1 to download and embed models.".into())
    }

    /// Verify model integrity (not available)
    pub fn verify_model_integrity() -> Result<(), String> {
        Err("Models not embedded. Run build script with EMBED_MODEL=1 to download and embed models.".into())
    }

    /// Verify all model checksums (not available)
    pub fn verify_all_models() -> Result<(), String> {
        Err("Models not embedded. Run build script with EMBED_MODEL=1 to download and embed models.".into())
    }
}

#[cfg(not(feature = "build-embedded"))]
pub use placeholder::*;

/// Model2Vec static model for Lite tier (pure Rust, no ONNX runtime)
#[cfg(feature = "lite")]
pub mod model2vec {
    use model2vec_rs::model::StaticModel;
    use std::sync::OnceLock;

    /// Global singleton for the potion-base model
    static MODEL_INSTANCE: OnceLock<Result<StaticModel, String>> = OnceLock::new();

    /// Load the potion-base model from embedded bytes
    /// This is a pure Rust model (~16-31 MB) that doesn't require ONNX runtime
    pub fn load_potion_base() -> Result<&'static StaticModel, String> {
        MODEL_INSTANCE.get_or_init(|| {
            #[cfg(feature = "build-embedded")]
            {
                // The potion-base model uses safetensors format with model2vec-rs
                let model_bytes = include_bytes!(concat!(env!("OUT_DIR"), "/models/potion-base-4M.safetensors"));
                let tokenizer_bytes = include_bytes!(concat!(env!("OUT_DIR"), "/models/potion-base-4M-tokenizer.json"));
                // StaticModel::from_bytes takes 4 args: model, tokenizer, config, normalize
                StaticModel::from_bytes(model_bytes, tokenizer_bytes, tokenizer_bytes, None)
                    .map_err(|e| format!("Failed to load potion-base model: {}", e))
            }
            #[cfg(not(feature = "build-embedded"))]
            {
                Err("potion-base model not embedded. Enable 'build-embedded' feature or download model.".into())
            }
        }).as_ref().map_err(|e| e.clone())
    }

    /// Get the dimension of the potion-base embeddings (256 for 4M, 512 for 8M)
    pub fn potion_base_dim() -> usize {
        256 // potion-base-4M dimension
    }
}

/// ONNX model loader for Standard tier (ort + bundled onnxruntime)
#[cfg(feature = "ort-runtime")]
pub mod onnx {
    use super::{
        load_model_bytes, ALL_MINILM_L6_V2_ONNX_SHA256, ALL_MINILM_L6_V2_TOKENIZER_SHA256,
        BGE_SMALL_EN_V15_ONNX_SHA256, BGE_SMALL_EN_V15_TOKENIZER_SHA256,
    };
    use sha2::{Digest, Sha256};

    /// Supported ONNX models for Standard tier
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum OnnxModel {
        /// all-MiniLM-L6-v2 (~23 MB INT8)
        MiniLM,
        /// BGE-small-en-v1.5 (~34 MB INT8)
        BgeSmall,
    }

    impl OnnxModel {
        pub fn name(&self) -> &'static str {
            match self {
                OnnxModel::MiniLM => "all-MiniLM-L6-v2",
                OnnxModel::BgeSmall => "bge-small-en-v1.5",
            }
        }

        pub fn onnx_sha256(&self) -> &'static str {
            match self {
                OnnxModel::MiniLM => ALL_MINILM_L6_V2_ONNX_SHA256,
                OnnxModel::BgeSmall => BGE_SMALL_EN_V15_ONNX_SHA256,
            }
        }

        pub fn tokenizer_sha256(&self) -> &'static str {
            match self {
                OnnxModel::MiniLM => ALL_MINILM_L6_V2_TOKENIZER_SHA256,
                OnnxModel::BgeSmall => BGE_SMALL_EN_V15_TOKENIZER_SHA256,
            }
        }

        pub fn expected_dim(&self) -> usize {
            match self {
                OnnxModel::MiniLM => 384,
                OnnxModel::BgeSmall => 384,
            }
        }

        pub fn onnx_path(&self) -> &'static str {
            match self {
                OnnxModel::MiniLM => super::ALL_MINILM_L6_V2_ONNX_PATH,
                OnnxModel::BgeSmall => super::BGE_SMALL_EN_V15_ONNX_PATH,
            }
        }

        pub fn tokenizer_path(&self) -> &'static str {
            match self {
                OnnxModel::MiniLM => super::ALL_MINILM_L6_V2_TOKENIZER_PATH,
                OnnxModel::BgeSmall => super::BGE_SMALL_EN_V15_TOKENIZER_PATH,
            }
        }
    }

    /// Verify SHA256 checksum
    pub fn verify_checksum(bytes: &[u8], expected: &str) -> Result<(), String> {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let result = hasher.finalize();
        let actual = hex::encode(result);
        if actual.eq_ignore_ascii_case(expected) {
            Ok(())
        } else {
            Err(format!(
                "Checksum mismatch: expected {}, got {}",
                expected, actual
            ))
        }
    }

    /// Load ONNX model bytes (from embedded or file)
    pub fn load_model(model: OnnxModel) -> Result<Vec<u8>, String> {
        load_model_bytes(model.onnx_path())
    }

    /// Load tokenizer bytes (from embedded or file)
    pub fn load_tokenizer(model: OnnxModel) -> Result<Vec<u8>, String> {
        load_model_bytes(model.tokenizer_path())
    }

    /// Initialize ONNX Runtime with telemetry disabled and bounded threads
    pub fn init_ort() -> Result<ort::session::Session, String> {
        // Kill ONNX telemetry
        std::env::set_var("ORT_DISABLE_TELEMETRY", "1");

        // Bound threads to min(4, num_cpus/2)
        let max_threads = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(1, 4))
            .unwrap_or(2);

        let env = ort::init()
            .with_name("filemind")
            .with_telemetry(false)
            .build()
            .map_err(|e| format!("Failed to initialize ONNX Runtime: {}", e))?;

        // Load model and create session
        let model_bytes = load_model(OnnxModel::MiniLM)?;
        let session = ort::session::Session::builder(&env)
            .map_err(|e| format!("Session builder error: {}", e))?
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)
            .map_err(|e| format!("Optimization level error: {}", e))?
            .with_intra_threads(max_threads)
            .map_err(|e| format!("Failed to set intra threads: {}", e))?
            .commit_from_memory(&model_bytes)
            .map_err(|e| format!("Failed to load model: {}", e))?;

        Ok(session)
    }

    /// Initialize ONNX Runtime for a specific model
    pub fn init_ort_for(model: OnnxModel) -> Result<ort::session::Session, String> {
        std::env::set_var("ORT_DISABLE_TELEMETRY", "1");

        let max_threads = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(1, 4))
            .unwrap_or(2);

        let env = ort::init()
            .with_name("filemind")
            .with_telemetry(false)
            .build()
            .map_err(|e| format!("Failed to initialize ONNX Runtime: {}", e))?;

        let model_bytes = load_model(model)?;
        let session = ort::session::Session::builder(&env)
            .map_err(|e| format!("Session builder error: {}", e))?
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)
            .map_err(|e| format!("Optimization level error: {}", e))?
            .with_intra_threads(max_threads)
            .map_err(|e| format!("Failed to set intra threads: {}", e))?
            .commit_from_memory(&model_bytes)
            .map_err(|e| format!("Failed to load model: {}", e))?;

        Ok(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(feature = "build-embedded"))]
    fn test_model_placeholder() {
        assert!(ALL_MINILM_L6_V2_ONNX_PATH.is_empty());
        assert!(ALL_MINILM_L6_V2_TOKENIZER_PATH.is_empty());
        assert!(load_model_bytes("test").is_err());
        assert!(verify_all_models().is_err());
    }

    #[test]
    #[cfg(feature = "ort-runtime")]
    fn test_onnx_checksum_verification() {
        use crate::models::onnx::{verify_checksum, OnnxModel};
        let test_data = b"test data";
        // SHA256 of "test data" (as computed by sha2 crate)
        let expected = "916f0027a575074ce72a331777c3478d6513f786a591bd892da1a577bf2335f9";
        assert!(verify_checksum(test_data, expected).is_ok());

        // Test BGE model enum
        assert_eq!(OnnxModel::MiniLM.name(), "all-MiniLM-L6-v2");
        assert_eq!(OnnxModel::BgeSmall.name(), "bge-small-en-v1.5");
        assert_eq!(OnnxModel::MiniLM.expected_dim(), 384);
        assert_eq!(OnnxModel::BgeSmall.expected_dim(), 384);
    }
}
