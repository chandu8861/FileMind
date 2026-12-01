//! Document extractors for various file formats

use filemind_core::{FileMindError, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::fs;
use std::path::Path;
use zip::ZipArchive;

/// Extracted document content
#[derive(Debug, Clone)]
pub struct ExtractedContent {
    pub text: String,
    pub pages: Vec<PageContent>,
    pub metadata: DocumentMetadata,
    pub needs_ocr: bool,
}

/// Page content for multi-page documents
#[derive(Debug, Clone)]
pub struct PageContent {
    pub page_number: usize,
    pub text: String,
    pub char_count: usize,
}

/// Document metadata
#[derive(Debug, Clone, Default)]
pub struct DocumentMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub creator: Option<String>,
    pub producer: Option<String>,
    pub creation_date: Option<String>,
    pub modification_date: Option<String>,
    pub page_count: usize,
    pub word_count: usize,
}

/// Extractor trait
pub trait Extractor: Send + Sync {
    fn extract(&self, path: &Path) -> Result<ExtractedContent>;
    fn supports_extension(&self, ext: &str) -> bool;
    fn max_file_size(&self) -> u64 {
        500 * 1024 * 1024
    } // 500MB default
}

/// Plain text / markdown extractor
pub struct TextExtractor;

impl Extractor for TextExtractor {
    fn extract(&self, path: &Path) -> Result<ExtractedContent> {
        let text = fs::read_to_string(path)
            .map_err(|e| FileMindError::extractor(format!("Failed to read text file: {}", e)))?;

        let word_count = text.split_whitespace().count();

        Ok(ExtractedContent {
            text: text.clone(),
            pages: vec![PageContent {
                page_number: 1,
                text: text.clone(),
                char_count: text.len(),
            }],
            metadata: DocumentMetadata {
                word_count,
                page_count: 1,
                ..Default::default()
            },
            needs_ocr: false,
        })
    }

    fn supports_extension(&self, ext: &str) -> bool {
        matches!(
            ext.to_lowercase().as_str(),
            "txt"
                | "md"
                | "markdown"
                | "csv"
                | "json"
                | "yaml"
                | "yml"
                | "toml"
                | "log"
                | "ini"
                | "cfg"
                | "conf"
        )
    }
}

/// PDF extractor using lopdf + pdf-extract
pub struct PdfExtractor;

impl Extractor for PdfExtractor {
    fn extract(&self, path: &Path) -> Result<ExtractedContent> {
        use lopdf::Document;
        use pdf_extract::extract_text;

        // Load document
        let doc = Document::load(path)
            .map_err(|e| FileMindError::extractor(format!("Failed to load PDF: {}", e)))?;

        let page_count = doc.get_pages().len();

        // Extract all text using pdf-extract (it takes a file path)
        let all_text = extract_text(path)
            .map_err(|e| FileMindError::extractor(format!("Failed to extract text: {}", e)))?;

        // For now, treat as single page since pdf-extract doesn't easily support per-page extraction
        let pages = vec![PageContent {
            page_number: 1,
            text: all_text.clone(),
            char_count: all_text.len(),
        }];

        // Check if text is too sparse (might be scanned)
        let needs_ocr = all_text.trim().len() < 50;

        // Extract metadata
        let info = doc.trailer.get(b"Info").ok();
        let dict = info.as_ref().and_then(|i| i.as_dict().ok());
        let get_meta = |key: &[u8]| -> Option<String> {
            dict.as_ref().and_then(|d| d.get(key).ok()).and_then(|v| {
                // Try to convert to string - as_str returns Result<&[u8], _> in this version
                v.as_str()
                    .ok()
                    .and_then(|bytes| std::str::from_utf8(bytes).ok().map(|s| s.to_string()))
            })
        };
        let metadata = DocumentMetadata {
            title: get_meta(b"Title"),
            author: get_meta(b"Author"),
            subject: get_meta(b"Subject"),
            creator: get_meta(b"Creator"),
            producer: get_meta(b"Producer"),
            creation_date: get_meta(b"CreationDate"),
            modification_date: get_meta(b"ModDate"),
            page_count,
            word_count: all_text.split_whitespace().count(),
        };

        Ok(ExtractedContent {
            text: all_text,
            pages,
            metadata,
            needs_ocr,
        })
    }

    fn supports_extension(&self, ext: &str) -> bool {
        ext.to_lowercase() == "pdf"
    }

    fn max_file_size(&self) -> u64 {
        100 * 1024 * 1024
    } // 100MB for PDFs
}

/// Office document extractor (DOCX, PPTX, XLSX) using zip + quick-xml
pub struct OfficeExtractor;

impl Extractor for OfficeExtractor {
    fn extract(&self, path: &Path) -> Result<ExtractedContent> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        match ext.as_str() {
            "docx" => self.extract_docx(path),
            "pptx" => self.extract_pptx(path),
            "xlsx" => self.extract_xlsx(path),
            "odt" => self.extract_odt(path),
            _ => Err(FileMindError::extractor(format!(
                "Unsupported office format: {}",
                ext
            ))),
        }
    }

    fn supports_extension(&self, ext: &str) -> bool {
        matches!(
            ext.to_lowercase().as_str(),
            "docx" | "pptx" | "xlsx" | "odt"
        )
    }
}

impl OfficeExtractor {
    fn extract_docx(&self, path: &Path) -> Result<ExtractedContent> {
        let file = fs::File::open(path)
            .map_err(|e| FileMindError::extractor(format!("Failed to open DOCX: {}", e)))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| FileMindError::extractor(format!("Failed to read DOCX archive: {}", e)))?;

        // Read word/document.xml
        let mut doc_xml = String::new();
        if let Ok(mut entry) = archive.by_name("word/document.xml") {
            std::io::Read::read_to_string(&mut entry, &mut doc_xml).map_err(|e| {
                FileMindError::extractor(format!("Failed to read document.xml: {}", e))
            })?;
        }

        // Parse XML to extract text
        let text = self.parse_docx_xml(&doc_xml)?;
        let word_count = text.split_whitespace().count();
        let text_clone = text.clone();
        let text_len = text.len();

        // Read core properties for metadata
        let metadata = self.extract_docx_metadata(&mut archive)?;

        Ok(ExtractedContent {
            text,
            pages: vec![PageContent {
                page_number: 1,
                text: text_clone,
                char_count: text_len,
            }],
            metadata: DocumentMetadata {
                word_count,
                page_count: 1,
                ..metadata
            },
            needs_ocr: false,
        })
    }

    fn parse_docx_xml(&self, xml: &str) -> Result<String> {
        let mut reader = Reader::from_str(xml);
        let mut text = String::new();
        let mut in_text = false;

        loop {
            match reader.read_event() {
                Ok(Event::Start(ref e)) => {
                    if e.name().as_ref() == b"w:t" {
                        in_text = true;
                    }
                }
                Ok(Event::End(ref e)) => {
                    if e.name().as_ref() == b"w:t" {
                        in_text = false;
                    } else if e.name().as_ref() == b"w:p" {
                        text.push('\n');
                    }
                }
                Ok(Event::Text(e)) => {
                    if in_text {
                        text.push_str(&e.unescape().unwrap_or_default());
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(FileMindError::extractor(format!("XML parse error: {}", e))),
                _ => {}
            }
        }

        Ok(text)
    }

    fn extract_docx_metadata(
        &self,
        archive: &mut ZipArchive<fs::File>,
    ) -> Result<DocumentMetadata> {
        let mut metadata = DocumentMetadata::default();

        if let Ok(mut entry) = archive.by_name("docProps/core.xml") {
            let mut xml = String::new();
            std::io::Read::read_to_string(&mut entry, &mut xml)?;

            let mut reader = Reader::from_str(&xml);
            let mut current_tag = String::new();

            loop {
                match reader.read_event() {
                    Ok(Event::Start(ref e)) => {
                        current_tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                    }
                    Ok(Event::Text(e)) => {
                        let text = e.unescape().unwrap_or_default();
                        match current_tag.as_str() {
                            "dc:title" => metadata.title = Some(text.to_string()),
                            "dc:creator" => metadata.author = Some(text.to_string()),
                            "dc:subject" => metadata.subject = Some(text.to_string()),
                            "cp:keywords" => {}
                            "dcterms:created" => metadata.creation_date = Some(text.to_string()),
                            "dcterms:modified" => {
                                metadata.modification_date = Some(text.to_string())
                            }
                            _ => {}
                        }
                    }
                    Ok(Event::Eof) => break,
                    _ => {}
                }
            }
        }

        Ok(metadata)
    }

    fn extract_pptx(&self, path: &Path) -> Result<ExtractedContent> {
        let file = fs::File::open(path)
            .map_err(|e| FileMindError::extractor(format!("Failed to open PPTX: {}", e)))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| FileMindError::extractor(format!("Failed to read PPTX archive: {}", e)))?;

        let mut all_text = String::new();
        let mut slide_count = 0;

        // Find all slide XML files
        for i in 0..archive.len() {
            if let Ok(mut entry) = archive.by_index(i) {
                let name = entry.name().to_string();
                if name.starts_with("ppt/slides/slide") && name.ends_with(".xml") {
                    slide_count += 1;
                    let mut xml = String::new();
                    std::io::Read::read_to_string(&mut entry, &mut xml)?;

                    // Extract text from slide
                    let slide_text = self.parse_pptx_xml(&xml)?;
                    all_text.push_str(&slide_text);
                    all_text.push('\n');
                }
            }
        }

        let word_count = all_text.split_whitespace().count();
        let all_text_clone = all_text.clone();
        let all_text_len = all_text.len();

        Ok(ExtractedContent {
            text: all_text,
            pages: vec![PageContent {
                page_number: 1,
                text: all_text_clone,
                char_count: all_text_len,
            }],
            metadata: DocumentMetadata {
                word_count,
                page_count: slide_count,
                ..Default::default()
            },
            needs_ocr: false,
        })
    }

    fn parse_pptx_xml(&self, xml: &str) -> Result<String> {
        let mut reader = Reader::from_str(xml);
        let mut text = String::new();
        let mut in_text = false;

        loop {
            match reader.read_event() {
                Ok(Event::Start(ref e)) => {
                    let name = e.name();
                    if name.as_ref() == b"a:t" || name.as_ref() == b"a:r" {
                        in_text = true;
                    }
                }
                Ok(Event::End(ref e)) => {
                    let name = e.name();
                    if name.as_ref() == b"a:t" || name.as_ref() == b"a:r" {
                        in_text = false;
                    } else if name.as_ref() == b"a:p" {
                        text.push('\n');
                    }
                }
                Ok(Event::Text(e)) => {
                    if in_text {
                        text.push_str(&e.unescape().unwrap_or_default());
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(FileMindError::extractor(format!("XML parse error: {}", e))),
                _ => {}
            }
        }

        Ok(text)
    }

    fn extract_odt(&self, path: &Path) -> Result<ExtractedContent> {
        let file = fs::File::open(path)
            .map_err(|e| FileMindError::extractor(format!("Failed to open ODT: {}", e)))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| FileMindError::extractor(format!("Failed to read ODT archive: {}", e)))?;

        let mut all_text = String::new();
        let mut page_count = 0;

        // ODT files store content in content.xml
        for i in 0..archive.len() {
            if let Ok(mut entry) = archive.by_index(i) {
                let name = entry.name().to_string();
                if name == "content.xml" {
                    page_count += 1;
                    let mut xml = String::new();
                    std::io::Read::read_to_string(&mut entry, &mut xml)?;

                    // Extract text from content.xml
                    let content_text = self.parse_odt_xml(&xml)?;
                    all_text.push_str(&content_text);
                    all_text.push('\n');
                }
            }
        }

        let word_count = all_text.split_whitespace().count();
        let all_text_clone = all_text.clone();
        let all_text_len = all_text.len();

        Ok(ExtractedContent {
            text: all_text,
            pages: vec![PageContent {
                page_number: 1,
                text: all_text_clone,
                char_count: all_text_len,
            }],
            metadata: DocumentMetadata {
                word_count,
                page_count: page_count.max(1),
                ..Default::default()
            },
            needs_ocr: false,
        })
    }

    fn parse_odt_xml(&self, xml: &str) -> Result<String> {
        let mut reader = Reader::from_str(xml);
        let mut text = String::new();
        let mut in_text = false;

        loop {
            match reader.read_event() {
                Ok(Event::Start(ref e)) => {
                    let name = e.name();
                    // ODT uses text:p for paragraphs, text:h for headings, text:span for spans
                    if name.as_ref() == b"text:p"
                        || name.as_ref() == b"text:h"
                        || name.as_ref() == b"text:span"
                    {
                        in_text = true;
                    }
                }
                Ok(Event::End(ref e)) => {
                    let name = e.name();
                    if name.as_ref() == b"text:p"
                        || name.as_ref() == b"text:h"
                        || name.as_ref() == b"text:span"
                    {
                        in_text = false;
                    } else if name.as_ref() == b"text:p" {
                        text.push('\n');
                    }
                }
                Ok(Event::Text(e)) => {
                    if in_text {
                        text.push_str(&e.unescape().unwrap_or_default());
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(FileMindError::extractor(format!("XML parse error: {}", e))),
                _ => {}
            }
        }

        Ok(text)
    }

    fn extract_xlsx(&self, path: &Path) -> Result<ExtractedContent> {
        let file = fs::File::open(path)
            .map_err(|e| FileMindError::extractor(format!("Failed to open XLSX: {}", e)))?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| FileMindError::extractor(format!("Failed to read XLSX archive: {}", e)))?;

        let mut all_text = String::new();
        let mut sheet_count = 0;

        // Find all sheet XML files
        for i in 0..archive.len() {
            if let Ok(mut entry) = archive.by_index(i) {
                let name = entry.name().to_string();
                if name.starts_with("xl/worksheets/sheet") && name.ends_with(".xml") {
                    sheet_count += 1;
                    let mut xml = String::new();
                    std::io::Read::read_to_string(&mut entry, &mut xml)?;

                    // Extract cell values
                    let sheet_text = self.parse_xlsx_xml(&xml)?;
                    all_text.push_str(&sheet_text);
                    all_text.push('\n');
                }
            }
        }

        let word_count = all_text.split_whitespace().count();
        let all_text_clone = all_text.clone();
        let all_text_len = all_text.len();

        Ok(ExtractedContent {
            text: all_text,
            pages: vec![PageContent {
                page_number: 1,
                text: all_text_clone,
                char_count: all_text_len,
            }],
            metadata: DocumentMetadata {
                word_count,
                page_count: sheet_count,
                ..Default::default()
            },
            needs_ocr: false,
        })
    }

    fn parse_xlsx_xml(&self, xml: &str) -> Result<String> {
        let mut reader = Reader::from_str(xml);
        let mut text = String::new();
        let mut in_cell = false;
        let mut cell_value = String::new();

        loop {
            match reader.read_event() {
                Ok(Event::Start(ref e)) => {
                    if e.name().as_ref() == b"c" {
                        in_cell = true;
                        cell_value.clear();
                    } else if e.name().as_ref() == b"v" && in_cell {
                        cell_value.clear();
                    }
                }
                Ok(Event::End(ref e)) => {
                    if e.name().as_ref() == b"c" {
                        if !cell_value.trim().is_empty() {
                            text.push_str(&cell_value);
                            text.push('\t');
                        }
                        in_cell = false;
                    } else if e.name().as_ref() == b"row" {
                        text.push('\n');
                    } else if e.name().as_ref() == b"v" && in_cell {
                        // Value end
                    }
                }
                Ok(Event::Text(e)) => {
                    if in_cell {
                        cell_value.push_str(&e.unescape().unwrap_or_default());
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => return Err(FileMindError::extractor(format!("XML parse error: {}", e))),
                _ => {}
            }
        }

        Ok(text)
    }
}

/// Source code extractor using tree-sitter
pub struct CodeExtractor;

impl Extractor for CodeExtractor {
    fn extract(&self, path: &Path) -> Result<ExtractedContent> {
        use crate::language::get_language_for_extension;

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        let text = fs::read_to_string(path)
            .map_err(|e| FileMindError::extractor(format!("Failed to read source file: {}", e)))?;

        // Try to parse with tree-sitter
        if let Some(language) = get_language_for_extension(&ext) {
            let parsed = self.parse_with_tree_sitter(&text, language);
            if let Ok(chunks) = parsed {
                let all_text = chunks
                    .iter()
                    .map(|c| c.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let word_count = all_text.split_whitespace().count();
                let all_text_len = all_text.len();

                return Ok(ExtractedContent {
                    text: all_text.clone(),
                    pages: vec![PageContent {
                        page_number: 1,
                        text: all_text,
                        char_count: all_text_len,
                    }],
                    metadata: DocumentMetadata {
                        word_count,
                        page_count: 1,
                        ..Default::default()
                    },
                    needs_ocr: false,
                });
            }
        }

        // Fallback to plain text
        let word_count = text.split_whitespace().count();
        let text_len = text.len();
        Ok(ExtractedContent {
            text: text.clone(),
            pages: vec![PageContent {
                page_number: 1,
                text,
                char_count: text_len,
            }],
            metadata: DocumentMetadata {
                word_count,
                page_count: 1,
                ..Default::default()
            },
            needs_ocr: false,
        })
    }

    fn supports_extension(&self, ext: &str) -> bool {
        crate::language::is_supported_extension(ext)
    }
}

impl CodeExtractor {
    fn parse_with_tree_sitter(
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
                | "method_definition"
                | "struct_item"
                | "class_definition"
                | "impl_item"
                | "enum_item"
                | "trait_item"
                | "mod_item"
                | "module_definition"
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
        // Try to find the name child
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
}

#[derive(Debug, Clone)]
pub struct CodeChunk {
    pub kind: String,
    pub name: Option<String>,
    pub text: String,
    pub start_line: usize,
    pub end_line: usize,
}

/// Extractor registry
pub struct ExtractorRegistry {
    extractors: Vec<Box<dyn Extractor>>,
}

impl ExtractorRegistry {
    pub fn new() -> Self {
        Self {
            extractors: vec![
                Box::new(TextExtractor),
                Box::new(PdfExtractor),
                Box::new(OfficeExtractor),
                Box::new(CodeExtractor),
            ],
        }
    }

    pub fn get_extractor(&self, extension: &str) -> Option<&dyn Extractor> {
        self.extractors
            .iter()
            .find(|e| e.supports_extension(extension))
            .map(|e| e.as_ref())
    }

    pub fn extract(&self, path: &Path) -> Result<ExtractedContent> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

        if let Some(extractor) = self.get_extractor(ext) {
            if path.metadata().map(|m| m.len()).unwrap_or(0) > extractor.max_file_size() {
                return Err(FileMindError::extractor("File too large for extractor"));
            }
            extractor.extract(path)
        } else {
            Err(FileMindError::extractor(format!(
                "No extractor for extension: {}",
                ext
            )))
        }
    }
}

impl Default for ExtractorRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn test_text_extractor() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("test.txt");
        File::create(&file)
            .unwrap()
            .write_all(b"Hello world")
            .unwrap();

        let extractor = TextExtractor;
        let content = extractor.extract(&file).unwrap();

        assert_eq!(content.text, "Hello world");
        assert!(!content.needs_ocr);
    }

    #[test]
    fn test_extractor_registry() {
        let registry = ExtractorRegistry::new();

        assert!(registry.get_extractor("txt").is_some());
        assert!(registry.get_extractor("pdf").is_some());
        assert!(registry.get_extractor("docx").is_some());
        assert!(registry.get_extractor("rs").is_some());
        assert!(registry.get_extractor("xyz").is_none());
    }
}
