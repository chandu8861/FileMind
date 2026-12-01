//! Tree-sitter language configurations for code extraction

use tree_sitter::Language;

/// Get tree-sitter language for file extension
pub fn get_language_for_extension(ext: &str) -> Option<Language> {
    match ext.to_lowercase().as_str() {
        "rs" => Some(tree_sitter_rust::LANGUAGE.into()),
        "py" => Some(tree_sitter_python::LANGUAGE.into()),
        "js" | "jsx" | "ts" | "tsx" => Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
        "java" => Some(tree_sitter_java::LANGUAGE.into()),
        "cpp" | "cc" | "cxx" | "hpp" | "h" => Some(tree_sitter_cpp::LANGUAGE.into()),
        "c" => Some(tree_sitter_c::LANGUAGE.into()),
        "go" => Some(tree_sitter_go::LANGUAGE.into()),
        "rb" => Some(tree_sitter_ruby::LANGUAGE.into()),
        "php" => Some(tree_sitter_php::LANGUAGE_PHP.into()),
        "cs" => Some(tree_sitter_c_sharp::LANGUAGE.into()),
        // "swift" => Some(tree_sitter_swift::LANGUAGE.into()),  // Incompatible version
        // "kt" | "kts" => Some(tree_sitter_kotlin::LANGUAGE.into()),  // Incompatible version
        // "scala" => Some(tree_sitter_scala::LANGUAGE.into()),  // Incompatible version
        // "r" => Some(tree_sitter_r::LANGUAGE.into()),  // Incompatible version
        "lua" => Some(tree_sitter_lua::LANGUAGE.into()),
        // "sql" => Some(tree_sitter_sql::LANGUAGE.into()),  // No LANGUAGE constant
        "sh" | "bash" => Some(tree_sitter_bash::LANGUAGE.into()),
        "html" => Some(tree_sitter_html::LANGUAGE.into()),
        "css" => Some(tree_sitter_css::LANGUAGE.into()),
        "json" => Some(tree_sitter_json::LANGUAGE.into()),
        // "toml" => Some(tree_sitter_toml::LANGUAGE.into()),  // Incompatible version
        // "yaml" | "yml" => Some(tree_sitter_yaml::LANGUAGE.into()),  // Incompatible version
        // "xml" => Some(tree_sitter_xml::LANGUAGE.into()),  // Incompatible version
        _ => None,
    }
}

/// Check if extension is supported for code extraction
pub fn is_supported_extension(ext: &str) -> bool {
    get_language_for_extension(ext).is_some()
}

/// Supported languages list
pub fn supported_languages() -> Vec<&'static str> {
    vec![
        "rs", "py", "js", "jsx", "ts", "tsx", "java", "cpp", "cc", "cxx", "hpp", "h", "c", "go",
        "rb", "php", "cs", "lua", "sh", "bash", "html", "css", "json",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rust_language() {
        assert!(get_language_for_extension("rs").is_some());
    }

    #[test]
    fn test_python_language() {
        assert!(get_language_for_extension("py").is_some());
    }

    #[test]
    fn test_unsupported() {
        assert!(get_language_for_extension("xyz").is_none());
    }

    #[test]
    fn test_is_supported() {
        assert!(is_supported_extension("rs"));
        assert!(is_supported_extension("py"));
        assert!(!is_supported_extension("xyz"));
    }
}
