//! Configuration management for FileMind

use crate::error::{FileMindError, Result};
use crate::models::ModelProfile;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Main application configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    pub model: ModelConfig,
    pub scanner: ScannerConfig,
    pub ocr: OcrConfig,
    pub llm: LlmConfig,
    pub resource_governor: ResourceGovernorConfig,
    pub ui: UiConfig,
}

impl Config {
    /// Load configuration from file, or create default if not exists
    pub fn load_or_default(path: &PathBuf) -> Self {
        if path.exists() {
            match std::fs::read_to_string(path) {
                Ok(content) => match toml::from_str(&content) {
                    Ok(config) => return config,
                    Err(e) => {
                        tracing::warn!("Failed to parse config file, using defaults: {}", e);
                    }
                },
                Err(e) => {
                    tracing::warn!("Failed to read config file, using defaults: {}", e);
                }
            }
        }
        Self::default()
    }

    /// Save configuration to file
    pub fn save(&self, path: &PathBuf) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(FileMindError::Io)?;
        }
        let content = toml::to_string_pretty(self).map_err(FileMindError::TomlSer)?;
        std::fs::write(path, content).map_err(FileMindError::Io)?;
        Ok(())
    }
}

/// Model configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelConfig {
    pub profile: ModelProfile,
    pub model_dir: Option<PathBuf>,
    pub cache_dir: Option<PathBuf>,
    pub verify_sha256: bool,
    pub deterministic_test_mode: bool,
}

impl Default for ModelConfig {
    fn default() -> Self {
        Self {
            profile: ModelProfile::Standard,
            model_dir: None,
            cache_dir: None,
            verify_sha256: true,
            deterministic_test_mode: false,
        }
    }
}

/// Scanner configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannerConfig {
    pub excluded_folders: Vec<String>,
    pub excluded_extensions: Vec<String>,
    pub max_file_size_mb: u64,
    pub follow_symlinks: bool,
    pub scan_hidden: bool,
    pub parallel_workers: Option<usize>,
    pub debounce_ms: u64,
}

impl Default for ScannerConfig {
    fn default() -> Self {
        Self {
            excluded_folders: vec![
                ".git".to_string(),
                "node_modules".to_string(),
                "target".to_string(),
                "__pycache__".to_string(),
                ".venv".to_string(),
                "venv".to_string(),
                ".env".to_string(),
                "$RECYCLE.BIN".to_string(),
                "System Volume Information".to_string(),
                ".Trash".to_string(),
                ".Trashes".to_string(),
            ],
            excluded_extensions: vec![
                "tmp".to_string(),
                "temp".to_string(),
                "log".to_string(),
                "cache".to_string(),
                "swp".to_string(),
                "swo".to_string(),
                "DS_Store".to_string(),
            ],
            max_file_size_mb: 500,
            follow_symlinks: false,
            scan_hidden: false,
            parallel_workers: None, // Use all available
            debounce_ms: 500,
        }
    }
}

/// OCR configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrConfig {
    pub enabled: bool,
    pub tesseract_path: Option<PathBuf>,
    pub languages: Vec<String>,
    pub max_pages: u32,
    pub dpi: u32,
}

impl Default for OcrConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            tesseract_path: None,
            languages: vec!["eng".to_string()],
            max_pages: 10,
            dpi: 300,
        }
    }
}

/// Local LLM configuration for abstractive summarization
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmConfig {
    pub endpoint: Option<String>,
    pub model: Option<String>,
    pub timeout_seconds: u64,
    pub max_context_tokens: usize,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            endpoint: None,
            model: None,
            timeout_seconds: 60,
            max_context_tokens: 4096,
        }
    }
}

/// Resource governor configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceGovernorConfig {
    pub max_rss_mb: Option<u64>,
    pub battery_throttle_enabled: bool,
    pub cpu_throttle_threshold: f32,
    pub check_interval_seconds: u64,
}

impl Default for ResourceGovernorConfig {
    fn default() -> Self {
        Self {
            max_rss_mb: Some(500),
            battery_throttle_enabled: true,
            cpu_throttle_threshold: 80.0,
            check_interval_seconds: 5,
        }
    }
}

/// UI configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    pub theme: Theme,
    pub language: String,
    pub show_hidden_files: bool,
    pub compact_mode: bool,
    pub auto_refresh_interval_seconds: u64,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            language: "en".to_string(),
            show_hidden_files: false,
            compact_mode: false,
            auto_refresh_interval_seconds: 30,
        }
    }
}

/// UI theme
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
    #[default]
    System,
}
