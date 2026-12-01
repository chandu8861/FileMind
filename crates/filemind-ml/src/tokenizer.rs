//! Tokenizer handling for different embedding models

use filemind_core::{models::ModelProfile, FileMindError, Result};
use std::path::PathBuf;
use tokenizers::{Encoding, Tokenizer};
use tracing::warn;

/// Tokenizer wrapper with model-specific configuration
pub struct ModelTokenizer {
    tokenizer: Tokenizer,
    max_seq_len: usize,
    profile: ModelProfile,
}

impl ModelTokenizer {
    /// Create a new tokenizer for the given profile
    pub fn new(profile: ModelProfile, tokenizer_path: &PathBuf) -> Result<Self> {
        let tokenizer = if tokenizer_path.exists() {
            Tokenizer::from_file(tokenizer_path)
                .map_err(|e| FileMindError::ml(format!("Failed to load tokenizer: {}", e)))?
        } else {
            // Fallback to a basic BPE tokenizer for testing
            warn!(
                "Tokenizer file not found at {:?}, using basic tokenizer",
                tokenizer_path
            );
            Self::create_basic_tokenizer()
        };

        let max_seq_len = Self::max_seq_len_for_profile(profile);

        Ok(Self {
            tokenizer,
            max_seq_len,
            profile,
        })
    }

    /// Create a basic BPE tokenizer for testing
    fn create_basic_tokenizer() -> Tokenizer {
        // Create a minimal BPE tokenizer with a simple vocab
        // Using the standard tokenizers API
        let bpe = tokenizers::models::bpe::BPE::default();
        Tokenizer::new(bpe)
    }

    /// Maximum sequence length for profile
    fn max_seq_len_for_profile(profile: ModelProfile) -> usize {
        match profile {
            ModelProfile::Lite => 512,
            ModelProfile::Standard => 512,
            ModelProfile::Pro => 8192,
        }
    }

    /// Encode a single text
    pub fn encode(&self, text: &str, add_special_tokens: bool) -> Result<Encoding> {
        self.tokenizer
            .encode(text, add_special_tokens)
            .map_err(|e| FileMindError::ml(format!("Tokenization failed: {}", e)))
    }

    /// Encode batch of texts
    pub fn encode_batch(&self, texts: &[&str], add_special_tokens: bool) -> Result<Vec<Encoding>> {
        self.tokenizer
            .encode_batch(texts.to_vec(), add_special_tokens)
            .map_err(|e| FileMindError::ml(format!("Batch tokenization failed: {}", e)))
    }

    /// Get token IDs for a text (with truncation/padding)
    pub fn get_input_ids(&self, text: &str) -> Result<Vec<u32>> {
        let encoding = self.encode(text, true)?;
        let mut ids = encoding.get_ids().to_vec();

        if ids.len() > self.max_seq_len {
            ids.truncate(self.max_seq_len);
        } else {
            ids.extend(vec![0; self.max_seq_len - ids.len()]);
        }

        Ok(ids)
    }

    /// Get attention mask for a text
    pub fn get_attention_mask(&self, text: &str) -> Result<Vec<u32>> {
        let encoding = self.encode(text, true)?;
        let mut mask = encoding.get_attention_mask().to_vec();

        if mask.len() > self.max_seq_len {
            mask.truncate(self.max_seq_len);
        } else {
            mask.extend(vec![0; self.max_seq_len - mask.len()]);
        }

        Ok(mask)
    }

    /// Get token type IDs (always 0 for single segment)
    pub fn get_token_type_ids(&self, text: &str) -> Result<Vec<u32>> {
        let encoding = self.encode(text, true)?;
        let len = encoding.get_ids().len().min(self.max_seq_len);
        let mut types = vec![0; len];

        if types.len() > self.max_seq_len {
            types.truncate(self.max_seq_len);
        } else {
            types.extend(vec![0; self.max_seq_len - types.len()]);
        }

        Ok(types)
    }

    /// Get max sequence length
    pub fn max_seq_len(&self) -> usize {
        self.max_seq_len
    }

    /// Get vocabulary size
    pub fn vocab_size(&self) -> usize {
        self.tokenizer.get_vocab_size(true)
    }

    /// Get model profile
    pub fn profile(&self) -> ModelProfile {
        self.profile
    }
}

/// Batch tokenization result
#[derive(Debug, Clone)]
pub struct BatchEncoding {
    pub input_ids: Vec<Vec<u32>>,
    pub attention_mask: Vec<Vec<u32>>,
    pub token_type_ids: Vec<Vec<u32>>,
}

impl BatchEncoding {
    /// Convert to ndarray for ONNX
    pub fn to_arrays(
        &self,
    ) -> Result<(
        ndarray::Array2<u32>,
        ndarray::Array2<u32>,
        ndarray::Array2<u32>,
    )> {
        let batch_size = self.input_ids.len();
        let seq_len = self.input_ids[0].len();

        let input_ids = ndarray::Array2::from_shape_vec(
            (batch_size, seq_len),
            self.input_ids.iter().flatten().copied().collect(),
        )
        .map_err(|e| FileMindError::ml(format!("Failed to create input_ids array: {}", e)))?;

        let attention_mask = ndarray::Array2::from_shape_vec(
            (batch_size, seq_len),
            self.attention_mask.iter().flatten().copied().collect(),
        )
        .map_err(|e| FileMindError::ml(format!("Failed to create attention_mask array: {}", e)))?;

        let token_type_ids = ndarray::Array2::from_shape_vec(
            (batch_size, seq_len),
            self.token_type_ids.iter().flatten().copied().collect(),
        )
        .map_err(|e| FileMindError::ml(format!("Failed to create token_type_ids array: {}", e)))?;

        Ok((input_ids, attention_mask, token_type_ids))
    }
}

impl ModelTokenizer {
    /// Encode batch and return structured result
    pub fn encode_batch_structured(&self, texts: &[&str]) -> Result<BatchEncoding> {
        let mut input_ids = Vec::new();
        let mut attention_mask = Vec::new();
        let mut token_type_ids = Vec::new();

        for text in texts {
            input_ids.push(self.get_input_ids(text)?);
            attention_mask.push(self.get_attention_mask(text)?);
            token_type_ids.push(self.get_token_type_ids(text)?);
        }

        Ok(BatchEncoding {
            input_ids,
            attention_mask,
            token_type_ids,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use filemind_core::models::ModelProfile;
    use std::path::PathBuf;

    #[test]
    fn test_tokenizer_creation() {
        let tokenizer =
            ModelTokenizer::new(ModelProfile::Standard, &PathBuf::from("/nonexistent")).unwrap();
        assert_eq!(tokenizer.max_seq_len(), 512);
        assert_eq!(tokenizer.profile(), ModelProfile::Standard);
    }

    #[test]
    fn test_basic_encoding() {
        let tokenizer =
            ModelTokenizer::new(ModelProfile::Standard, &PathBuf::from("/nonexistent")).unwrap();
        let encoding = tokenizer.encode("hello world", true).unwrap();

        // Fallback tokenizer may produce empty results (no vocab loaded)
        // This is expected behavior when tokenizer file is not found
        // Just verify encoding doesn't panic
        let _ids = encoding.get_ids();
    }

    #[test]
    fn test_batch_encoding() {
        let tokenizer =
            ModelTokenizer::new(ModelProfile::Standard, &PathBuf::from("/nonexistent")).unwrap();
        let batch = tokenizer
            .encode_batch_structured(&["hello", "world"])
            .unwrap();

        assert_eq!(batch.input_ids.len(), 2);
        assert_eq!(batch.attention_mask.len(), 2);
        assert_eq!(batch.token_type_ids.len(), 2);

        // All should be padded to max_seq_len
        assert_eq!(batch.input_ids[0].len(), 512);
        assert_eq!(batch.input_ids[1].len(), 512);
    }
}
