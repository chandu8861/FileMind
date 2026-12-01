//! FileMind Extract - Pure-Rust document extractors and structure-aware chunking

pub mod chunker;
pub mod extractors;
pub mod language;

use filemind_core::Result;

/// Initialize extractors
pub fn init_extractors() -> Result<()> {
    Ok(())
}

pub use extractors::{
    CodeChunk, CodeExtractor, DocumentMetadata, ExtractedContent, Extractor, ExtractorRegistry,
    OfficeExtractor, PageContent, PdfExtractor, TextExtractor,
};

pub use chunker::{
    compute_document_centroid, ChunkConfig, ChunkMetadata, ChunkType, Chunker, ChunkingResult,
    DocumentChunk,
};

pub use language::{get_language_for_extension, is_supported_extension, supported_languages};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extractors_init() {
        assert!(init_extractors().is_ok());
    }
}
