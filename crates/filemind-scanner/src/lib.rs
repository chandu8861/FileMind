//! FileMind Scanner - Parallel disk scanner with ignore rules, notify watcher, and instant disk analytics

pub mod analytics;
pub mod scanner;
pub mod watcher;

use filemind_core::Result;

/// Initialize scanner
pub fn init_scanner() -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scanner_init() {
        assert!(init_scanner().is_ok());
    }
}
