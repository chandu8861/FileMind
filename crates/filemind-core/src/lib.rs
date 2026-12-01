//! FileMind Core - Domain models, configuration, portable path resolution, and error types

pub mod config;
pub mod error;
pub mod models;
pub mod paths;

pub use config::{
    Config, LlmConfig, ModelConfig, OcrConfig, ResourceGovernorConfig, ScannerConfig,
};
pub use error::{FileMindError, Result};
pub use models::*;
pub use paths::PortablePaths;

/// Current database schema version
pub const SCHEMA_VERSION: i32 = 5;

/// Default embedding dimension for standard models (bge-small-en-v1.5, all-MiniLM-L6-v2)
pub const DEFAULT_EMBEDDING_DIM: usize = 384;

/// Default model ID for standard profile
pub const DEFAULT_MODEL_ID: &str = "bge-small-en-v1.5-int8";

/// Application name
pub const APP_NAME: &str = "FileMind";

/// Portable mode flag filename
pub const PORTABLE_FLAG: &str = "portable.flag";
