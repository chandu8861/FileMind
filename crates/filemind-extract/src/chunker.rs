//! Structure-aware chunking with document centroid computation

use crate::extractors::{CodeChunk, DocumentMetadata, ExtractedContent, PageContent};
use filemind_core::{FileMindError, Result};
use std::path::Path;

/// Chunking configuration
#[derive(Debug, Clone)]
pub struct ChunkConfig {
    /// Target chunk size in tokens (approximate)
    pub target_chunk_size: usize,
    /// Maximum chunk size in tokens
    pub max_chunk_size: usize,
    /// Minimum chunk size in tokens
    pub min_chunk_size: usize,
    /// Overlap between chunks in tokens
    pub overlap_tokens: usize,
    /// Whether to preserve semantic boundaries (paragraphs, functions, etc.)
    pub preserve_boundaries: bool,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            target_chunk_size: 512,
            max_chunk_size: 1024,
            min_chunk_size: 128,
            overlap_tokens: 50,
            preserve_boundaries: true,
        }
    }
}

/// A document chunk with metadata
#[derive(Debug, Clone)]
pub struct DocumentChunk {
    pub id: String,
    pub text: String,
    pub token_count: usize,
    pub char_count: usize,
    pub start_char: usize,
    pub end_char: usize,
    pub page_number: Option<usize>,
    pub section_path: Vec<String>, // e.g., ["Chapter 1", "Section 2.1"]
    pub chunk_type: ChunkType,
    pub metadata: ChunkMetadata,
}

/// Chunk type classification
#[derive(Debug, Clone, PartialEq)]
pub enum ChunkType {
    Paragraph,
    Heading,
    CodeBlock,
    Table,
    List,
    Function,
    Class,
    Struct,
    Module,
    Other,
}

/// Additional chunk metadata
#[derive(Debug, Clone, Default)]
pub struct ChunkMetadata {
    pub language: Option<String>,
    pub function_name: Option<String>,
    pub class_name: Option<String>,
    pub heading_level: Option<usize>,
    pub is_continuation: bool,
}

/// Chunking result with document centroid
#[derive(Debug, Clone)]
pub struct ChunkingResult {
    pub chunks: Vec<DocumentChunk>,
    pub centroid_vector: Option<Vec<f32>>,
    pub total_tokens: usize,
    pub chunk_count: usize,
}

/// Structure-aware chunker
pub struct Chunker {
    config: ChunkConfig,
}

impl Chunker {
    pub fn new(config: ChunkConfig) -> Self {
        Self { config }
    }

    /// Chunk extracted document content
    pub fn chunk_document(
        &self,
        content: &ExtractedContent,
        file_path: &Path,
    ) -> Result<ChunkingResult> {
        // Determine chunking strategy based on content type
        if content.pages.len() > 1 || content.metadata.page_count > 1 {
            // Multi-page document - chunk by pages/sections
            self.chunk_multi_page(content, file_path)
        } else if self.is_code_file(file_path) {
            // Source code - use AST-aware chunking
            self.chunk_code(content, file_path)
        } else {
            // Plain text/markdown - use semantic chunking
            self.chunk_text(content)
        }
    }

    /// Check if file is a code file
    fn is_code_file(&self, path: &Path) -> bool {
        crate::language::is_supported_extension(
            path.extension().and_then(|e| e.to_str()).unwrap_or(""),
        )
    }

    /// Chunk multi-page document (PDF, DOCX, etc.)
    fn chunk_multi_page(
        &self,
        content: &ExtractedContent,
        _file_path: &Path,
    ) -> Result<ChunkingResult> {
        let mut chunks = Vec::new();
        let mut current_chunk = String::new();
        let mut current_tokens = 0;
        let mut chunk_id = 0;
        let section_path = Vec::new();

        for page in &content.pages {
            let page_text = &page.text;

            // Split page into paragraphs
            let paragraphs: Vec<&str> = page_text
                .split("\n\n")
                .filter(|p| !p.trim().is_empty())
                .collect();

            for para in paragraphs {
                let para_tokens = self.estimate_tokens(para);

                // Check if adding this paragraph exceeds max chunk size
                if current_tokens + para_tokens > self.config.max_chunk_size
                    && !current_chunk.is_empty()
                {
                    // Finalize current chunk
                    chunks.push(self.create_chunk(
                        chunk_id,
                        &current_chunk,
                        Some(page.page_number),
                        &section_path,
                        ChunkType::Paragraph,
                    ));
                    chunk_id += 1;

                    // Start new chunk with overlap
                    current_chunk = self.get_overlap(&current_chunk);
                    current_tokens = self.estimate_tokens(&current_chunk);
                }

                current_chunk.push_str(para);
                current_chunk.push_str("\n\n");
                current_tokens += para_tokens;
            }
        }

        // Add final chunk if not empty
        if !current_chunk.trim().is_empty() {
            chunks.push(self.create_chunk(
                chunk_id,
                &current_chunk,
                content.pages.last().map(|p| p.page_number),
                &section_path,
                ChunkType::Paragraph,
            ));
        }

        // Compute document centroid
        let centroid = self.compute_centroid(&chunks);

        Ok(ChunkingResult {
            total_tokens: chunks.iter().map(|c| c.token_count).sum(),
            chunk_count: chunks.len(),
            chunks,
            centroid_vector: centroid,
        })
    }

    /// Chunk source code using AST boundaries
    fn chunk_code(&self, content: &ExtractedContent, file_path: &Path) -> Result<ChunkingResult> {
        let ext = file_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        // Try to extract code chunks using tree-sitter
        if let Some(language) = crate::language::get_language_for_extension(&ext) {
            if let Ok(code_chunks) = self.extract_code_chunks(&content.text, language) {
                return self.chunk_code_ast(code_chunks, &ext);
            }
        }

        // Fallback to text chunking
        self.chunk_text(content)
    }

    /// Extract code chunks using tree-sitter
    fn extract_code_chunks(
        &self,
        text: &str,
        language: tree_sitter::Language,
    ) -> Result<Vec<CodeChunk>> {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&language)
            .map_err(|e| FileMindError::extractor(format!("Failed to set language: {}", e)))?;

        let tree = parser
            .parse(text, None)
            .ok_or_else(|| FileMindError::extractor("Failed to parse source code"))?;

        let root = tree.root_node();
        let mut chunks = Vec::new();
        self.extract_chunks_recursive(root, text, &mut chunks);

        Ok(chunks)
    }

    fn extract_chunks_recursive(
        &self,
        node: tree_sitter::Node,
        source: &str,
        chunks: &mut Vec<CodeChunk>,
    ) {
        let kind = node.kind();
        if matches!(
            kind,
            "function_item"
                | "function_definition"
                | "function_declaration"
                | "method_definition"
                | "method_declaration"
                | "constructor_declaration"
                | "struct_item"
                | "struct_specifier"
                | "class_definition"
                | "class_declaration"
                | "class_specifier"
                | "impl_item"
                | "enum_item"
                | "enum_declaration"
                | "trait_item"
                | "mod_item"
                | "module_definition"
                | "namespace_definition"
                | "interface_declaration"
                | "type_declaration"
        ) {
            if let Ok(text) = node.utf8_text(source.as_bytes()) {
                chunks.push(CodeChunk {
                    kind: kind.to_string(),
                    name: self.extract_name(node, source),
                    text: text.to_string(),
                    start_line: node.start_position().row + 1,
                    end_line: node.end_position().row + 1,
                });
            }
        }

        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.extract_chunks_recursive(child, source, chunks);
        }
    }

    fn extract_name(&self, node: tree_sitter::Node, source: &str) -> Option<String> {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if matches!(child.kind(), "identifier" | "type_identifier" | "name") {
                return child
                    .utf8_text(source.as_bytes())
                    .ok()
                    .map(|s| s.to_string());
            }
        }
        None
    }

    /// Chunk code using AST boundaries
    fn chunk_code_ast(
        &self,
        code_chunks: Vec<CodeChunk>,
        language: &str,
    ) -> Result<ChunkingResult> {
        let mut chunks = Vec::new();
        let mut chunk_id = 0;

        for code_chunk in code_chunks {
            let text = code_chunk.text.clone();
            let name = code_chunk.name.clone();
            let kind = code_chunk.kind.clone();
            let tokens = self.estimate_tokens(&text);

            if tokens <= self.config.max_chunk_size {
                // Chunk fits, add as-is
                let section_name = name.clone().unwrap_or_else(|| kind.clone());
                chunks.push(DocumentChunk {
                    id: format!("chunk_{}", chunk_id),
                    text: text.clone(),
                    token_count: tokens,
                    char_count: text.len(),
                    start_char: 0,
                    end_char: text.len(),
                    page_number: None,
                    section_path: vec![section_name],
                    chunk_type: match kind.as_str() {
                        k if k.contains("function") || k.contains("method") => ChunkType::Function,
                        k if k.contains("class") => ChunkType::Class,
                        k if k.contains("struct") => ChunkType::Struct,
                        k if k.contains("module") || k.contains("mod") => ChunkType::Module,
                        _ => ChunkType::CodeBlock,
                    },
                    metadata: ChunkMetadata {
                        language: Some(language.to_string()),
                        function_name: if kind.contains("function") {
                            name.clone()
                        } else {
                            None
                        },
                        class_name: if kind.contains("class") { name } else { None },
                        ..Default::default()
                    },
                });
                chunk_id += 1;
            } else {
                // Too large, split further
                let sub_chunks = self.split_large_chunk(&text, chunk_id, language, &code_chunk);
                chunk_id += sub_chunks.len();
                chunks.extend(sub_chunks);
            }
        }

        let centroid = self.compute_centroid(&chunks);

        Ok(ChunkingResult {
            total_tokens: chunks.iter().map(|c| c.token_count).sum(),
            chunk_count: chunks.len(),
            chunks,
            centroid_vector: centroid,
        })
    }

    /// Chunk plain text/markdown semantically
    fn chunk_text(&self, content: &ExtractedContent) -> Result<ChunkingResult> {
        let text = &content.text;
        let mut chunks = Vec::new();
        let mut current_chunk = String::new();
        let mut current_tokens = 0;
        let mut chunk_id = 0;
        let mut section_path = Vec::new();

        // Split by headings first (markdown)
        let sections = self.split_by_headings(text);

        for (heading, section_text) in sections {
            if let Some(h) = heading.as_ref() {
                section_path.push(h.clone());
            }

            // Split section into paragraphs
            let paragraphs: Vec<&str> = section_text
                .split("\n\n")
                .filter(|p| !p.trim().is_empty())
                .collect();

            for para in paragraphs {
                let para_tokens = self.estimate_tokens(para);

                if current_tokens + para_tokens > self.config.max_chunk_size
                    && !current_chunk.is_empty()
                {
                    chunks.push(self.create_chunk(
                        chunk_id,
                        &current_chunk,
                        None,
                        &section_path,
                        ChunkType::Paragraph,
                    ));
                    chunk_id += 1;

                    current_chunk = self.get_overlap(&current_chunk);
                    current_tokens = self.estimate_tokens(&current_chunk);
                }

                current_chunk.push_str(para);
                current_chunk.push_str("\n\n");
                current_tokens += para_tokens;
            }

            if heading.is_some() {
                section_path.pop();
            }
        }

        if !current_chunk.trim().is_empty() {
            chunks.push(self.create_chunk(
                chunk_id,
                &current_chunk,
                None,
                &section_path,
                ChunkType::Paragraph,
            ));
        }

        let centroid = self.compute_centroid(&chunks);

        Ok(ChunkingResult {
            total_tokens: chunks.iter().map(|c| c.token_count).sum(),
            chunk_count: chunks.len(),
            chunks,
            centroid_vector: centroid,
        })
    }

    /// Split text by markdown headings
    fn split_by_headings(&self, text: &str) -> Vec<(Option<String>, String)> {
        let mut sections = Vec::new();
        let mut current_heading = None;
        let mut current_text = String::new();

        for line in text.lines() {
            if line.starts_with('#') {
                // Save previous section
                if !current_text.trim().is_empty() || current_heading.is_some() {
                    sections.push((current_heading.clone(), current_text.clone()));
                }

                // Start new section
                current_heading = Some(line.trim_start_matches('#').trim().to_string());
                current_text.clear();
            } else {
                current_text.push_str(line);
                current_text.push('\n');
            }
        }

        // Add final section
        if !current_text.trim().is_empty() || current_heading.is_some() {
            sections.push((current_heading, current_text));
        }

        if sections.is_empty() {
            sections.push((None, text.to_string()));
        }

        sections
    }

    /// Split a large chunk into smaller ones
    fn split_large_chunk(
        &self,
        text: &str,
        start_id: usize,
        language: &str,
        code_chunk: &CodeChunk,
    ) -> Vec<DocumentChunk> {
        let mut chunks = Vec::new();
        let lines: Vec<&str> = text.lines().collect();
        let mut current = String::new();
        let mut current_tokens = 0;
        let mut chunk_id = start_id;

        for line in lines {
            let line_tokens = self.estimate_tokens(line);

            if current_tokens + line_tokens > self.config.max_chunk_size && !current.is_empty() {
                chunks.push(DocumentChunk {
                    id: format!("chunk_{}", chunk_id),
                    text: current.clone(),
                    token_count: current_tokens,
                    char_count: current.len(),
                    start_char: 0,
                    end_char: current.len(),
                    page_number: None,
                    section_path: vec![code_chunk
                        .name
                        .clone()
                        .unwrap_or_else(|| code_chunk.kind.clone())],
                    chunk_type: ChunkType::CodeBlock,
                    metadata: ChunkMetadata {
                        language: Some(language.to_string()),
                        is_continuation: chunk_id > start_id,
                        ..Default::default()
                    },
                });
                chunk_id += 1;
                current.clear();
                current_tokens = 0;
            }

            current.push_str(line);
            current.push('\n');
            current_tokens += line_tokens;
        }

        if !current.trim().is_empty() {
            let current_len = current.len();
            chunks.push(DocumentChunk {
                id: format!("chunk_{}", chunk_id),
                text: current,
                token_count: current_tokens,
                char_count: current_len,
                start_char: 0,
                end_char: current_len,
                page_number: None,
                section_path: vec![code_chunk
                    .name
                    .clone()
                    .unwrap_or_else(|| code_chunk.kind.clone())],
                chunk_type: ChunkType::CodeBlock,
                metadata: ChunkMetadata {
                    language: Some(language.to_string()),
                    is_continuation: chunk_id > start_id,
                    ..Default::default()
                },
            });
        }

        chunks
    }

    /// Create a document chunk
    fn create_chunk(
        &self,
        id: usize,
        text: &str,
        page_number: Option<usize>,
        section_path: &[String],
        chunk_type: ChunkType,
    ) -> DocumentChunk {
        let token_count = self.estimate_tokens(text);

        DocumentChunk {
            id: format!("chunk_{}", id),
            text: text.trim().to_string(),
            token_count,
            char_count: text.len(),
            start_char: 0,
            end_char: text.len(),
            page_number,
            section_path: section_path.to_vec(),
            chunk_type,
            metadata: ChunkMetadata::default(),
        }
    }

    /// Get overlap text from end of chunk
    fn get_overlap(&self, text: &str) -> String {
        let words: Vec<&str> = text.split_whitespace().collect();
        let overlap_words = (self.config.overlap_tokens * 4 / 3).min(words.len()); // Rough token to word conversion

        if overlap_words == 0 {
            String::new()
        } else {
            words[words.len() - overlap_words..].join(" ") + " "
        }
    }

    /// Estimate token count (rough approximation: 1 token ≈ 4 chars / 0.75 words)
    fn estimate_tokens(&self, text: &str) -> usize {
        (text.len() as f32 / 4.0).ceil() as usize
    }

    /// Compute document centroid from chunks
    /// This is a placeholder - actual implementation would use embeddings
    fn compute_centroid(&self, chunks: &[DocumentChunk]) -> Option<Vec<f32>> {
        if chunks.is_empty() {
            return None;
        }

        // Placeholder: return a dummy vector
        // In production, this would be the mean of all chunk embeddings
        Some(vec![0.0; 384]) // 384-dim placeholder
    }
}

impl Default for Chunker {
    fn default() -> Self {
        Self::new(ChunkConfig::default())
    }
}

/// Compute centroid from multiple documents (for clustering)
pub fn compute_document_centroid(chunk_results: &[ChunkingResult], dim: usize) -> Option<Vec<f32>> {
    let mut sum = vec![0.0f32; dim];
    let mut count = 0;

    for result in chunk_results {
        if let Some(centroid) = &result.centroid_vector {
            if centroid.len() == dim {
                for (i, v) in centroid.iter().enumerate() {
                    sum[i] += v;
                }
                count += 1;
            }
        }
    }

    if count == 0 {
        return None;
    }

    for v in &mut sum {
        *v /= count as f32;
    }

    Some(sum)
}

/// Simple text chunking for reindexing (no file path/ExtractedContent needed)
pub fn chunk_text_simple(text: &str) -> Result<ChunkingResult> {
    let config = ChunkConfig::default();
    let chunker = Chunker::new(config);

    // Create minimal ExtractedContent
    let content = ExtractedContent {
        text: text.to_string(),
        pages: vec![PageContent {
            page_number: 1,
            text: text.to_string(),
            char_count: text.len(),
        }],
        metadata: DocumentMetadata::default(),
        needs_ocr: false,
    };

    // Use the internal chunk_text method by calling chunk_document with a dummy path
    chunker.chunk_document(&content, Path::new("text.txt"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extractors::{DocumentMetadata, ExtractedContent, PageContent};

    #[test]
    fn test_chunk_config_default() {
        let config = ChunkConfig::default();
        assert_eq!(config.target_chunk_size, 512);
        assert_eq!(config.max_chunk_size, 1024);
    }

    #[test]
    fn test_chunker_text() {
        let chunker = Chunker::default();
        let content = ExtractedContent {
            text: "Paragraph 1\n\nParagraph 2\n\nParagraph 3".to_string(),
            pages: vec![PageContent {
                page_number: 1,
                text: "Paragraph 1\n\nParagraph 2\n\nParagraph 3".to_string(),
                char_count: 40,
            }],
            metadata: DocumentMetadata::default(),
            needs_ocr: false,
        };

        let result = chunker
            .chunk_document(&content, Path::new("test.txt"))
            .unwrap();
        assert!(!result.chunks.is_empty());
    }

    #[test]
    fn test_estimate_tokens() {
        let chunker = Chunker::default();
        assert_eq!(chunker.estimate_tokens(""), 0);
        assert_eq!(chunker.estimate_tokens("test"), 1);
        assert_eq!(
            chunker.estimate_tokens("This is a longer text with more words"),
            10
        );
    }

    #[test]
    fn test_get_overlap() {
        let chunker = Chunker::default();
        let text = "word1 word2 word3 word4 word5";
        let overlap = chunker.get_overlap(text);
        assert!(!overlap.is_empty());
    }

    /// The structure-aware chunker must split C source along function
    /// boundaries and never slice a function body away from its signature.
    #[test]
    fn test_chunk_code_keeps_function_bodies_intact() {
        let src = "int alpha(void) {\n  int a = 1;\n  return a + 1;\n}\n\n\
                   int beta(void) {\n  int c = 3;\n  return c + 1;\n}\n";
        let content = ExtractedContent {
            text: src.to_string(),
            pages: vec![PageContent {
                page_number: 1,
                text: src.to_string(),
                char_count: src.len(),
            }],
            metadata: DocumentMetadata::default(),
            needs_ocr: false,
        };

        let result = Chunker::default()
            .chunk_document(&content, Path::new("sample.c"))
            .unwrap();

        let fn_chunks: Vec<&DocumentChunk> = result
            .chunks
            .iter()
            .filter(|c| c.chunk_type == ChunkType::Function)
            .collect();
        assert_eq!(fn_chunks.len(), 2, "expected two function chunks");

        for (name, marker) in [("alpha", "return a + 1;"), ("beta", "return c + 1;")] {
            let hit = fn_chunks
                .iter()
                .find(|c| c.text.contains(name) && c.text.contains(marker));
            assert!(
                hit.is_some(),
                "function {name} body was sliced from signature"
            );
        }
    }
}
