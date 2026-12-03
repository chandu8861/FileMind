//! Model asset metadata (no embedded bytes).
//!
//! Models are loaded from the filesystem at runtime (canonical portable layout:
//! `<model_dir>/standard/{model.onnx,tokenizer.json}` and
//! `<model_dir>/lite/{model.safetensors,tokenizer.json,config.json}`). This module
//! only exposes lightweight metadata helpers; no model bytes are embedded in the
//! binary and nothing is downloaded at build time.

/// Model2Vec static model metadata for the Lite tier (pure Rust, no ONNX runtime).
#[cfg(feature = "lite")]
pub mod model2vec {
    /// Dimension of the potion-base-4M static embeddings.
    pub fn potion_base_dim() -> usize {
        256
    }
}

/// ONNX model metadata for the Standard tier (ort + bundled onnxruntime).
#[cfg(feature = "ort-runtime")]
pub mod onnx {
    use sha2::{Digest, Sha256};

    /// Supported ONNX models for the Standard tier.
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

        pub fn expected_dim(&self) -> usize {
            match self {
                OnnxModel::MiniLM => 384,
                OnnxModel::BgeSmall => 384,
            }
        }
    }

    /// Verify a SHA-256 checksum (case-insensitive).
    pub fn verify_checksum(bytes: &[u8], expected: &str) -> Result<(), String> {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let actual = hex::encode(hasher.finalize());
        if actual.eq_ignore_ascii_case(expected) {
            Ok(())
        } else {
            Err(format!(
                "Checksum mismatch: expected {}, got {}",
                expected, actual
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(feature = "ort-runtime")]
    fn test_onnx_checksum_verification() {
        use crate::models::onnx::{verify_checksum, OnnxModel};
        let test_data = b"test data";
        // SHA256 of "test data"
        let expected = "916f0027a575074ce72a331777c3478d6513f786a591bd892da1a577bf2335f9";
        assert!(verify_checksum(test_data, expected).is_ok());

        assert_eq!(OnnxModel::MiniLM.name(), "all-MiniLM-L6-v2");
        assert_eq!(OnnxModel::BgeSmall.name(), "bge-small-en-v1.5");
        assert_eq!(OnnxModel::MiniLM.expected_dim(), 384);
        assert_eq!(OnnxModel::BgeSmall.expected_dim(), 384);
    }
}
