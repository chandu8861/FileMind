//! Shortcut Engine - Pattern-based automatic file organization

use crate::action_plan::ActionPlanBuilder;
use filemind_core::models::File;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use tracing::info;

/// Shortcut rule for automatic file organization
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutRule {
    pub id: String,
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub priority: i32,
    pub conditions: Vec<ShortcutCondition>,
    pub actions: Vec<ShortcutAction>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// Condition for matching files
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ShortcutCondition {
    /// Match file extension
    Extension {
        extensions: Vec<String>,
        case_sensitive: bool,
    },
    /// Match filename pattern (glob)
    FilenamePattern {
        pattern: String,
        case_sensitive: bool,
    },
    /// Match filename regex
    FilenameRegex { pattern: String },
    /// Match file size range
    SizeRange {
        min_bytes: Option<i64>,
        max_bytes: Option<i64>,
    },
    /// Match file age
    AgeRange {
        min_days: Option<i64>,
        max_days: Option<i64>,
    },
    /// Match MIME type
    MimeType { types: Vec<String> },
    /// Match tags
    Tags { tags: Vec<String>, match_all: bool },
    /// Match parent directory
    ParentDirectory {
        paths: Vec<PathBuf>,
        recursive: bool,
    },
    /// Custom condition (evaluated as expression)
    Custom { expression: String },
}

/// Action to take when conditions match
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ShortcutAction {
    /// Move to directory
    Move {
        destination: PathBuf,
        create_dirs: bool,
    },
    /// Copy to directory
    Copy {
        destination: PathBuf,
        create_dirs: bool,
    },
    /// Add tags
    Tag { tags: Vec<String> },
    /// Remove tags
    Untag { tags: Vec<String> },
    /// Rename with pattern
    Rename { pattern: String },
    /// Run custom command
    Custom { command: String, args: Vec<String> },
    /// Send notification
    Notify { title: String, message: String },
}

/// Match result for a shortcut rule
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutMatch {
    pub rule_id: String,
    pub rule_name: String,
    pub matched_conditions: Vec<String>,
    pub suggested_actions: Vec<ShortcutAction>,
    pub confidence: f32,
}

/// Shortcut engine for automatic file organization
pub struct ShortcutEngine {
    rules: Arc<RwLock<Vec<ShortcutRule>>>,
    compiled_patterns: Arc<RwLock<HashMap<String, CompiledRule>>>,
}

/// Compiled rule with regex patterns
#[derive(Debug, Clone)]
struct CompiledRule {
    rule: ShortcutRule,
    filename_regex: Option<Regex>,
    extension_set: Option<std::collections::HashSet<String>>,
}

impl ShortcutEngine {
    pub fn new() -> Self {
        Self {
            rules: Arc::new(RwLock::new(Vec::new())),
            compiled_patterns: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Register a new shortcut rule
    pub fn register(&self, rule: ShortcutRule) {
        let mut rules = self.rules.write().unwrap();
        rules.push(rule.clone());
        rules.sort_by_key(|b| std::cmp::Reverse(b.priority));

        // Compile patterns
        let mut compiled = self.compiled_patterns.write().unwrap();
        compiled.insert(rule.id.clone(), CompiledRule::from_rule(&rule));

        info!("Registered shortcut rule: {} ({})", rule.name, rule.id);
    }

    /// Unregister a rule by ID
    pub fn unregister(&self, rule_id: &str) -> bool {
        let mut rules = self.rules.write().unwrap();
        let removed = rules.iter().position(|r| r.id == rule_id).is_some();
        rules.retain(|r| r.id != rule_id);

        let mut compiled = self.compiled_patterns.write().unwrap();
        compiled.remove(rule_id);

        removed
    }

    /// Get all rules
    pub fn get_rules(&self) -> Vec<ShortcutRule> {
        self.rules.read().unwrap().clone()
    }

    /// Get enabled rules
    pub fn get_enabled_rules(&self) -> Vec<ShortcutRule> {
        self.rules
            .read()
            .unwrap()
            .iter()
            .filter(|r| r.enabled)
            .cloned()
            .collect()
    }

    /// Check a file against all rules
    pub fn match_file(&self, file: &File) -> Vec<ShortcutMatch> {
        let compiled = self.compiled_patterns.read().unwrap();
        let mut matches = Vec::new();

        for compiled_rule in compiled.values() {
            if !compiled_rule.rule.enabled {
                continue;
            }

            let match_result = compiled_rule.match_file(file);
            if let Some(m) = match_result {
                matches.push(m);
            }
        }

        // Sort by priority (higher first) then confidence
        let rules = self.rules.read().unwrap();
        matches.sort_by(|a, b| {
            let rule_a = rules.iter().find(|r| r.id == a.rule_id);
            let rule_b = rules.iter().find(|r| r.id == b.rule_id);
            let priority_a = rule_a.map(|r| r.priority).unwrap_or(0);
            let priority_b = rule_b.map(|r| r.priority).unwrap_or(0);
            priority_b.cmp(&priority_a).then(
                b.confidence
                    .partial_cmp(&a.confidence)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
        });

        matches
    }

    /// Create action plan from shortcut matches
    pub fn create_plan_from_matches(
        &self,
        file: &File,
        matches: &[ShortcutMatch],
    ) -> crate::action_plan::ActionPlan {
        use crate::action_plan::{ActionPlan, ExecutionMode};

        let mut builder = ActionPlanBuilder::new(
            format!("Shortcut actions for {:?}", file.abs_path),
            format!("Auto-generated from {} shortcut matches", matches.len()),
            ExecutionMode::Automatic,
        );

        for m in matches {
            for action in &m.suggested_actions {
                match action {
                    ShortcutAction::Move {
                        destination,
                        create_dirs: _,
                    } => {
                        let dest = if destination.is_dir() {
                            destination
                                .join(Path::new(&file.abs_path).file_name().unwrap_or_default())
                        } else {
                            destination.clone()
                        };
                        let _ = builder.add_move(
                            PathBuf::from(&file.abs_path),
                            dest,
                            Some(format!("Shortcut: {}", m.rule_name)),
                        );
                    }
                    ShortcutAction::Copy {
                        destination,
                        create_dirs: _,
                    } => {
                        let dest = if destination.is_dir() {
                            destination
                                .join(Path::new(&file.abs_path).file_name().unwrap_or_default())
                        } else {
                            destination.clone()
                        };
                        let _ = builder.add_copy(
                            PathBuf::from(&file.abs_path),
                            dest,
                            Some(format!("Shortcut: {}", m.rule_name)),
                        );
                    }
                    ShortcutAction::Tag { tags } => {
                        let _ = builder.add_tag(
                            PathBuf::from(&file.abs_path),
                            tags.clone(),
                            Some(format!("Shortcut: {}", m.rule_name)),
                        );
                    }
                    ShortcutAction::Untag { tags } => {
                        let _ = builder.add_untag(
                            PathBuf::from(&file.abs_path),
                            tags.clone(),
                            Some(format!("Shortcut: {}", m.rule_name)),
                        );
                    }
                    ShortcutAction::Rename { pattern } => {
                        // Apply pattern to filename
                        let new_name = apply_rename_pattern(&file.abs_path, pattern);
                        if let Some(parent) = Path::new(&file.abs_path).parent() {
                            let new_path = parent.join(new_name);
                            let _ = builder.add_rename(
                                PathBuf::from(&file.abs_path),
                                new_path,
                                Some(format!("Shortcut: {}", m.rule_name)),
                            );
                        }
                    }
                    _ => {
                        // Custom, Notify - handled differently
                    }
                }
            }
        }

        match builder.build() {
            Ok(plan) => plan,
            Err(_) => ActionPlan::new(
                "Empty shortcut plan".to_string(),
                "No valid actions".to_string(),
                ExecutionMode::Automatic,
            ),
        }
    }
}

impl CompiledRule {
    fn from_rule(rule: &ShortcutRule) -> Self {
        let mut filename_regex = None;
        let mut extension_set = None;

        for condition in &rule.conditions {
            match condition {
                ShortcutCondition::FilenameRegex { pattern } => {
                    if let Ok(re) = Regex::new(pattern) {
                        filename_regex = Some(re);
                    }
                }
                ShortcutCondition::Extension {
                    extensions,
                    case_sensitive,
                } => {
                    let mut set = std::collections::HashSet::new();
                    for ext in extensions {
                        let ext = if *case_sensitive {
                            ext.clone()
                        } else {
                            ext.to_lowercase()
                        };
                        set.insert(ext);
                    }
                    extension_set = Some(set);
                }
                _ => {}
            }
        }

        Self {
            rule: rule.clone(),
            filename_regex,
            extension_set,
        }
    }

    fn match_file(&self, file: &File) -> Option<ShortcutMatch> {
        let mut matched_conditions = Vec::new();
        let mut total_conditions = 0;
        let mut matched_count = 0;

        for condition in &self.rule.conditions {
            total_conditions += 1;
            let matched = match condition {
                ShortcutCondition::Extension {
                    extensions,
                    case_sensitive,
                } => {
                    if let Some(ext) = file.extension.as_ref() {
                        let ext = if *case_sensitive {
                            ext.clone()
                        } else {
                            ext.to_lowercase()
                        };
                        if let Some(ref set) = self.extension_set {
                            set.contains(&ext)
                        } else {
                            extensions.iter().any(|e| {
                                let e = if *case_sensitive {
                                    e.clone()
                                } else {
                                    e.to_lowercase()
                                };
                                e == ext
                            })
                        }
                    } else {
                        false
                    }
                }
                ShortcutCondition::FilenamePattern {
                    pattern,
                    case_sensitive,
                } => {
                    let filename = &file.filename;
                    let pattern = if *case_sensitive {
                        pattern.clone()
                    } else {
                        pattern.to_lowercase()
                    };
                    let filename = if *case_sensitive {
                        filename.clone()
                    } else {
                        filename.to_lowercase()
                    };
                    Self::glob_match(&pattern, &filename)
                }
                ShortcutCondition::FilenameRegex { pattern: _ } => {
                    if let Some(ref re) = self.filename_regex {
                        re.is_match(&file.filename)
                    } else {
                        false
                    }
                }
                ShortcutCondition::SizeRange {
                    min_bytes,
                    max_bytes,
                } => {
                    let size = file.size_bytes;
                    let min_ok = min_bytes.map(|m| size >= m).unwrap_or(true);
                    let max_ok = max_bytes.map(|m| size <= m).unwrap_or(true);
                    min_ok && max_ok
                }
                ShortcutCondition::AgeRange { min_days, max_days } => {
                    let age_days = (chrono::Utc::now().timestamp_millis() - file.mtime_ns)
                        / (1000 * 60 * 60 * 24);
                    let min_ok = min_days.map(|m| age_days >= m).unwrap_or(true);
                    let max_ok = max_days.map(|m| age_days <= m).unwrap_or(true);
                    min_ok && max_ok
                }
                ShortcutCondition::MimeType { types } => {
                    // File doesn't have mime_type, use extension as proxy
                    if let Some(ref ext) = file.extension {
                        types.iter().any(|t| {
                            // Simple mime type matching via extension
                            match t.as_str() {
                                "text/" => [
                                    "txt", "md", "rs", "py", "js", "ts", "json", "xml", "html",
                                    "css",
                                ]
                                .contains(&ext.as_str()),
                                "image/" => ["jpg", "jpeg", "png", "gif", "bmp", "webp", "svg"]
                                    .contains(&ext.as_str()),
                                "video/" => {
                                    ["mp4", "avi", "mkv", "mov", "webm"].contains(&ext.as_str())
                                }
                                "audio/" => {
                                    ["mp3", "wav", "flac", "ogg", "m4a"].contains(&ext.as_str())
                                }
                                "application/" => {
                                    ["pdf", "doc", "docx", "xls", "xlsx", "zip", "tar", "gz"]
                                        .contains(&ext.as_str())
                                }
                                _ => false,
                            }
                        })
                    } else {
                        false
                    }
                }
                ShortcutCondition::Tags { tags, match_all } => {
                    // We don't have tags in File struct directly
                    // Would need to query from database
                    if *match_all {
                        tags.iter().all(|_t| false)
                    } else {
                        tags.iter().any(|_t| false)
                    }
                }
                ShortcutCondition::ParentDirectory { paths, recursive } => {
                    let parent = Path::new(&file.abs_path).parent();
                    paths.iter().any(|p| {
                        if *recursive {
                            Path::new(&file.abs_path).starts_with(p)
                        } else {
                            parent == Some(p.as_path())
                        }
                    })
                }
                ShortcutCondition::Custom { expression } => {
                    // Simple expression evaluation
                    file.abs_path.contains(expression)
                }
            };

            if matched {
                matched_count += 1;
                matched_conditions.push(format!("{:?}", condition));
            }
        }

        if matched_count == 0 {
            return None;
        }

        let confidence = matched_count as f32 / total_conditions as f32;

        Some(ShortcutMatch {
            rule_id: self.rule.id.clone(),
            rule_name: self.rule.name.clone(),
            matched_conditions,
            suggested_actions: self.rule.actions.clone(),
            confidence,
        })
    }

    fn glob_match(pattern: &str, text: &str) -> bool {
        // Simple glob matching: * matches any chars, ? matches single char
        let mut p_chars = pattern.chars().peekable();
        let mut t_chars = text.chars().peekable();

        while let Some(p) = p_chars.next() {
            match p {
                '*' => {
                    // * matches zero or more characters
                    while t_chars.peek().is_some() {
                        // Try to match rest of pattern
                        let rest_pattern: String = p_chars.clone().collect();
                        let rest_text: String = t_chars.clone().collect();
                        if Self::glob_match(&rest_pattern, &rest_text) {
                            return true;
                        }
                        t_chars.next();
                    }
                    // Try matching zero characters
                    let rest_pattern: String = p_chars.collect();
                    let rest_text: String = t_chars.collect();
                    return Self::glob_match(&rest_pattern, &rest_text);
                }
                '?' => {
                    // ? matches exactly one character
                    if t_chars.next().is_none() {
                        return false;
                    }
                }
                _ => {
                    if t_chars.next() != Some(p) {
                        return false;
                    }
                }
            }
        }

        // Pattern exhausted - text must also be exhausted
        t_chars.next().is_none()
    }
}

fn apply_rename_pattern(path: &str, pattern: &str) -> String {
    let path_obj = Path::new(path);
    let stem = path_obj.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let ext = path_obj.extension().and_then(|e| e.to_str()).unwrap_or("");

    let mut result = pattern.replace("{name}", stem);
    result = result.replace("{ext}", ext);
    result = result.replace("{date}", &chrono::Utc::now().format("%Y%m%d").to_string());
    result = result.replace("{time}", &chrono::Utc::now().format("%H%M%S").to_string());
    result = result.replace(
        "{datetime}",
        &chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string(),
    );

    if ext.is_empty() {
        result
    } else {
        format!("{}.{}", result, ext)
    }
}

impl Default for ShortcutEngine {
    fn default() -> Self {
        Self::new()
    }
}
