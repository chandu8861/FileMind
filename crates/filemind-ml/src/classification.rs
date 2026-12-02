//! Classification: file type and category classification (3-layer: semantic prototypes + kNN + abstention)

use filemind_core::{models::FileCategory, Result};
use filemind_extract::DocumentChunk;
use ndarray::Array1;
use std::collections::HashMap;

/// Classification result with layer information
#[derive(Debug, Clone)]
pub struct ClassificationResult {
    pub category: FileCategory,
    pub confidence: f32,
    pub layer: ClassificationLayer,
}

/// Which layer made the classification decision
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassificationLayer {
    /// Semantic prototype matching (layer 1)
    SemanticPrototype,
    /// k-Nearest Neighbors (layer 2)
    KNearestNeighbors,
    /// Keyword/rule-based fallback (layer 3)
    KeywordRule,
    /// Abstained (confidence too low)
    Abstained,
}

/// Semantic prototype for a category
#[derive(Debug, Clone)]
struct CategoryPrototype {
    category: FileCategory,
    embedding: Vec<f32>,
}

/// Labeled example for kNN
#[derive(Debug, Clone)]
struct LabeledExample {
    category: FileCategory,
    embedding: Vec<f32>,
}

/// 3-layer classifier: semantic prototypes -> kNN -> keyword rules with abstention
#[derive(Debug)]
pub struct Classifier {
    /// Category keywords for rule-based classification (layer 3 fallback)
    category_keywords: HashMap<FileCategory, Vec<&'static str>>,
    /// Extension to category mapping
    extension_map: HashMap<String, FileCategory>,
    /// Semantic prototypes for each category (layer 1)
    prototypes: Vec<CategoryPrototype>,
    /// Labeled examples for kNN (layer 2)
    knn_examples: Vec<LabeledExample>,
    /// kNN k parameter
    knn_k: usize,
    /// Confidence threshold for abstention
    abstention_threshold: f32,
    /// Cosine similarity threshold for semantic prototypes
    prototype_threshold: f32,
}

impl Classifier {
    /// Create a new 3-layer classifier
    pub fn new() -> Self {
        let mut category_keywords = HashMap::new();

        // Documents
        category_keywords.insert(
            FileCategory::Documents,
            vec![
                "document",
                "report",
                "letter",
                "memo",
                "contract",
                "agreement",
                "policy",
                "procedure",
                "manual",
                "guide",
                "specification",
                "resume",
                "cv",
                "cover letter",
                "thesis",
                "dissertation",
            ],
        );

        // Spreadsheets
        category_keywords.insert(
            FileCategory::Spreadsheets,
            vec![
                "budget",
                "financial",
                "spreadsheet",
                "worksheet",
                "ledger",
                "invoice",
                "expense",
                "revenue",
                "profit",
                "loss",
                "balance",
                "account",
                "tax",
                "payroll",
                "inventory",
                "forecast",
            ],
        );

        // Presentations
        category_keywords.insert(
            FileCategory::Presentations,
            vec![
                "presentation",
                "slide",
                "deck",
                "pitch",
                "keynote",
                "conference",
                "meeting",
                "workshop",
                "training",
                "webinar",
                "overview",
                "summary",
                "proposal",
                "roadmap",
                "strategy",
            ],
        );

        // Code
        category_keywords.insert(
            FileCategory::Code,
            vec![
                "function",
                "class",
                "module",
                "import",
                "export",
                "const",
                "let",
                "var",
                "async",
                "await",
                "return",
                "if",
                "else",
                "for",
                "while",
                "struct",
                "enum",
                "trait",
                "impl",
                "pub",
                "fn",
                "def",
                "class",
                "import",
                "from",
                "public",
                "private",
                "protected",
                "static",
                "void",
                "int",
                "string",
                "bool",
            ],
        );

        // Images
        category_keywords.insert(
            FileCategory::Images,
            vec![
                "image",
                "photo",
                "picture",
                "graphic",
                "diagram",
                "chart",
                "screenshot",
                "icon",
                "logo",
                "banner",
                "thumbnail",
            ],
        );

        // Videos
        category_keywords.insert(
            FileCategory::Videos,
            vec![
                "video",
                "movie",
                "film",
                "clip",
                "recording",
                "stream",
                "tutorial",
                "lecture",
                "webinar",
                "demo",
                "walkthrough",
            ],
        );

        // Audio
        category_keywords.insert(
            FileCategory::Audio,
            vec![
                "audio",
                "sound",
                "music",
                "song",
                "podcast",
                "recording",
                "voice",
                "speech",
                "interview",
                "lecture",
                "meeting",
            ],
        );

        // Archives
        category_keywords.insert(
            FileCategory::Archives,
            vec![
                "archive",
                "backup",
                "compressed",
                "zip",
                "tar",
                "gz",
                "rar",
                "7z",
                "package",
                "distribution",
                "release",
            ],
        );

        // Notes
        category_keywords.insert(
            FileCategory::Notes,
            vec![
                "note", "todo", "task", "meeting", "agenda", "minutes", "action", "item",
                "followup", "reminder", "draft",
            ],
        );

        // Extension mapping
        let mut extension_map = HashMap::new();
        extension_map.insert("pdf".to_string(), FileCategory::Documents);
        extension_map.insert("doc".to_string(), FileCategory::Documents);
        extension_map.insert("docx".to_string(), FileCategory::Documents);
        extension_map.insert("txt".to_string(), FileCategory::Documents);
        extension_map.insert("rtf".to_string(), FileCategory::Documents);
        extension_map.insert("odt".to_string(), FileCategory::Documents);
        extension_map.insert("xls".to_string(), FileCategory::Spreadsheets);
        extension_map.insert("xlsx".to_string(), FileCategory::Spreadsheets);
        extension_map.insert("csv".to_string(), FileCategory::Spreadsheets);
        extension_map.insert("ods".to_string(), FileCategory::Spreadsheets);
        extension_map.insert("ppt".to_string(), FileCategory::Presentations);
        extension_map.insert("pptx".to_string(), FileCategory::Presentations);
        extension_map.insert("odp".to_string(), FileCategory::Presentations);
        extension_map.insert("rs".to_string(), FileCategory::Code);
        extension_map.insert("py".to_string(), FileCategory::Code);
        extension_map.insert("js".to_string(), FileCategory::Code);
        extension_map.insert("ts".to_string(), FileCategory::Code);
        extension_map.insert("java".to_string(), FileCategory::Code);
        extension_map.insert("cpp".to_string(), FileCategory::Code);
        extension_map.insert("c".to_string(), FileCategory::Code);
        extension_map.insert("h".to_string(), FileCategory::Code);
        extension_map.insert("go".to_string(), FileCategory::Code);
        extension_map.insert("rb".to_string(), FileCategory::Code);
        extension_map.insert("php".to_string(), FileCategory::Code);
        extension_map.insert("cs".to_string(), FileCategory::Code);
        extension_map.insert("swift".to_string(), FileCategory::Code);
        extension_map.insert("kt".to_string(), FileCategory::Code);
        extension_map.insert("scala".to_string(), FileCategory::Code);
        extension_map.insert("sh".to_string(), FileCategory::Code);
        extension_map.insert("ps1".to_string(), FileCategory::Code);
        extension_map.insert("sql".to_string(), FileCategory::Code);
        extension_map.insert("html".to_string(), FileCategory::Code);
        extension_map.insert("css".to_string(), FileCategory::Code);
        extension_map.insert("json".to_string(), FileCategory::Code);
        extension_map.insert("xml".to_string(), FileCategory::Code);
        extension_map.insert("yaml".to_string(), FileCategory::Code);
        extension_map.insert("yml".to_string(), FileCategory::Code);
        extension_map.insert("toml".to_string(), FileCategory::Code);
        extension_map.insert("md".to_string(), FileCategory::Notes);
        extension_map.insert("markdown".to_string(), FileCategory::Notes);
        extension_map.insert("jpg".to_string(), FileCategory::Images);
        extension_map.insert("jpeg".to_string(), FileCategory::Images);
        extension_map.insert("png".to_string(), FileCategory::Images);
        extension_map.insert("gif".to_string(), FileCategory::Images);
        extension_map.insert("bmp".to_string(), FileCategory::Images);
        extension_map.insert("webp".to_string(), FileCategory::Images);
        extension_map.insert("svg".to_string(), FileCategory::Images);
        extension_map.insert("ico".to_string(), FileCategory::Images);
        extension_map.insert("mp4".to_string(), FileCategory::Videos);
        extension_map.insert("mov".to_string(), FileCategory::Videos);
        extension_map.insert("avi".to_string(), FileCategory::Videos);
        extension_map.insert("mkv".to_string(), FileCategory::Videos);
        extension_map.insert("webm".to_string(), FileCategory::Videos);
        extension_map.insert("mp3".to_string(), FileCategory::Audio);
        extension_map.insert("wav".to_string(), FileCategory::Audio);
        extension_map.insert("flac".to_string(), FileCategory::Audio);
        extension_map.insert("ogg".to_string(), FileCategory::Audio);
        extension_map.insert("m4a".to_string(), FileCategory::Audio);
        extension_map.insert("zip".to_string(), FileCategory::Archives);
        extension_map.insert("tar".to_string(), FileCategory::Archives);
        extension_map.insert("gz".to_string(), FileCategory::Archives);
        extension_map.insert("rar".to_string(), FileCategory::Archives);
        extension_map.insert("7z".to_string(), FileCategory::Archives);

        Self {
            category_keywords,
            extension_map,
            prototypes: Vec::new(),
            knn_examples: Vec::new(),
            knn_k: 5,
            abstention_threshold: 0.45,
            prototype_threshold: 0.65,
        }
    }

    /// Create classifier with custom parameters
    pub fn with_params(knn_k: usize, abstention_threshold: f32, prototype_threshold: f32) -> Self {
        let mut classifier = Self::new();
        classifier.knn_k = knn_k.max(1);
        classifier.abstention_threshold = abstention_threshold.clamp(0.0, 1.0);
        classifier.prototype_threshold = prototype_threshold.clamp(0.0, 1.0);
        classifier
    }

    /// Add a semantic prototype for a category (layer 1)
    /// Call this with embeddings of representative documents for each category
    pub fn add_prototype(&mut self, category: FileCategory, embedding: Vec<f32>) {
        // Normalize embedding
        let norm: f32 = embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
        let normalized = if norm > 0.0 {
            embedding.iter().map(|x| x / norm).collect()
        } else {
            embedding
        };
        self.prototypes.push(CategoryPrototype {
            category,
            embedding: normalized,
        });
    }

    /// Add labeled examples for kNN (layer 2)
    pub fn add_knn_examples(&mut self, examples: Vec<(FileCategory, Vec<f32>)>) {
        for (category, embedding) in examples {
            let norm: f32 = embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
            let normalized = if norm > 0.0 {
                embedding.iter().map(|x| x / norm).collect()
            } else {
                embedding
            };
            self.knn_examples.push(LabeledExample {
                category,
                embedding: normalized,
            });
        }
    }

    /// Set kNN k parameter
    pub fn set_knn_k(&mut self, k: usize) {
        self.knn_k = k.max(1);
    }

    /// Set abstention threshold
    pub fn set_abstention_threshold(&mut self, threshold: f32) {
        self.abstention_threshold = threshold.clamp(0.0, 1.0);
    }

    /// Set prototype threshold
    pub fn set_prototype_threshold(&mut self, threshold: f32) {
        self.prototype_threshold = threshold.clamp(0.0, 1.0);
    }

    /// Classify a single chunk and return the full result (category, confidence, layer).
    pub fn classify_single(
        &self,
        chunk: &DocumentChunk,
        embedding: Option<&[f32]>,
    ) -> ClassificationResult {
        self.classify_chunk(chunk, embedding)
    }

    /// Classify chunks using 3-layer approach
    /// Returns tuple of (categories, confidences) for each chunk index
    pub async fn classify_chunks(
        &self,
        chunks: &[DocumentChunk],
        embeddings: Option<&[Vec<f32>]>,
    ) -> Result<(HashMap<usize, FileCategory>, HashMap<usize, f32>)> {
        let mut categories = HashMap::new();
        let mut confidences = HashMap::new();

        for (idx, chunk) in chunks.iter().enumerate() {
            let embedding = embeddings.and_then(|e| e.get(idx)).cloned();
            let result = self.classify_chunk(chunk, embedding.as_deref());
            categories.insert(idx, result.category);
            confidences.insert(idx, result.confidence);
        }

        Ok((categories, confidences))
    }

    /// Classify a single chunk using 3-layer approach
    fn classify_chunk(
        &self,
        chunk: &DocumentChunk,
        embedding: Option<&[f32]>,
    ) -> ClassificationResult {
        // Layer 1: Semantic prototype matching (if embedding available and prototypes exist)
        if let Some(emb) = embedding {
            if !self.prototypes.is_empty() {
                let result = self.classify_by_prototypes(emb);
                if result.confidence >= self.prototype_threshold {
                    return result;
                }
            }

            // Layer 2: kNN classification (if embedding available and examples exist)
            if !self.knn_examples.is_empty() {
                let result = self.classify_by_knn(emb);
                if result.confidence >= self.abstention_threshold {
                    return result;
                }
            }
        }

        // Layer 3: Keyword/rule-based fallback
        let result = self.classify_by_keywords(chunk);
        if result.confidence >= self.abstention_threshold {
            return result;
        }

        // Abstain: confidence too low
        ClassificationResult {
            category: FileCategory::Other,
            confidence: result.confidence,
            layer: ClassificationLayer::Abstained,
        }
    }

    /// Layer 1: Semantic prototype matching using cosine similarity
    fn classify_by_prototypes(&self, embedding: &[f32]) -> ClassificationResult {
        let query = Array1::from_vec(embedding.to_vec());
        let query_norm = query.dot(&query).sqrt();

        if query_norm == 0.0 {
            return ClassificationResult {
                category: FileCategory::Other,
                confidence: 0.0,
                layer: ClassificationLayer::SemanticPrototype,
            };
        }

        let mut best_similarity = -1.0f32;
        let mut best_category = FileCategory::Other;

        for prototype in &self.prototypes {
            let proto = Array1::from_vec(prototype.embedding.clone());
            let similarity = query.dot(&proto) / query_norm; // prototype is already normalized

            if similarity > best_similarity {
                best_similarity = similarity;
                best_category = prototype.category;
            }
        }

        ClassificationResult {
            category: best_category,
            confidence: best_similarity.max(0.0),
            layer: ClassificationLayer::SemanticPrototype,
        }
    }

    /// Layer 2: k-Nearest Neighbors classification
    fn classify_by_knn(&self, embedding: &[f32]) -> ClassificationResult {
        let query = Array1::from_vec(embedding.to_vec());
        let query_norm = query.dot(&query).sqrt();

        if query_norm == 0.0 {
            return ClassificationResult {
                category: FileCategory::Other,
                confidence: 0.0,
                layer: ClassificationLayer::KNearestNeighbors,
            };
        }

        // Compute similarities to all examples
        let mut similarities: Vec<(f32, FileCategory)> = self
            .knn_examples
            .iter()
            .map(|ex| {
                let ex_vec = Array1::from_vec(ex.embedding.clone());
                let sim = query.dot(&ex_vec) / query_norm; // examples are normalized
                (sim, ex.category)
            })
            .collect();

        // Sort by similarity descending
        similarities.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());

        // Take top k
        let k = self.knn_k.min(similarities.len());
        let top_k = &similarities[..k];

        // Weighted voting by similarity
        let mut category_scores: HashMap<FileCategory, f32> = HashMap::new();
        for (sim, category) in top_k {
            *category_scores.entry(*category).or_default() += sim.max(0.0);
        }

        // Find best category
        let (best_category, _best_score) = category_scores
            .into_iter()
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .unwrap_or((FileCategory::Other, 0.0));

        // Confidence is average similarity of top k for the winning category
        let winning_sims: Vec<f32> = top_k
            .iter()
            .filter(|(_, cat)| *cat == best_category)
            .map(|(sim, _)| *sim)
            .collect();
        let confidence = if winning_sims.is_empty() {
            0.0
        } else {
            winning_sims.iter().sum::<f32>() / winning_sims.len() as f32
        };

        ClassificationResult {
            category: best_category,
            confidence: confidence.max(0.0),
            layer: ClassificationLayer::KNearestNeighbors,
        }
    }

    /// Layer 3: Keyword/rule-based classification (original logic)
    fn classify_by_keywords(&self, chunk: &DocumentChunk) -> ClassificationResult {
        // 1. Check extension from function_name or id
        let name = chunk
            .metadata
            .function_name
            .as_ref()
            .or(Some(&chunk.id))
            .map(|s| s.to_lowercase());

        if let Some(name) = &name {
            if let Some(ext) = name.split('.').next_back() {
                if let Some(&category) = self.extension_map.get(ext) {
                    return ClassificationResult {
                        category,
                        confidence: 0.85, // High confidence for extension match
                        layer: ClassificationLayer::KeywordRule,
                    };
                }
            }
        }

        // 2. Check language (for code files)
        if let Some(lang) = &chunk.metadata.language {
            if self.is_code_language(lang) {
                return ClassificationResult {
                    category: FileCategory::Code,
                    confidence: 0.8,
                    layer: ClassificationLayer::KeywordRule,
                };
            }
        }

        // 3. Keyword-based classification
        let content_lower = chunk.text.to_lowercase();
        let mut scores: HashMap<FileCategory, usize> = HashMap::new();

        for (category, keywords) in &self.category_keywords {
            let mut score = 0;
            for keyword in keywords {
                if content_lower.contains(&keyword.to_lowercase()) {
                    score += 1;
                }
            }
            if score > 0 {
                scores.insert(*category, score);
            }
        }

        if let Some((&category, &max_score)) = scores.iter().max_by_key(|(_, &v)| v) {
            let confidence = (0.4 + max_score as f32 * 0.05).min(0.75);
            return ClassificationResult {
                category,
                confidence,
                layer: ClassificationLayer::KeywordRule,
            };
        }

        // 4. Fallback based on text size and structure
        let fallback_category = if chunk.text.len() < 100 {
            FileCategory::Notes
        } else if chunk.text.lines().count() > 50 && chunk.text.contains("import") {
            FileCategory::Code
        } else {
            FileCategory::Documents
        };

        ClassificationResult {
            category: fallback_category,
            confidence: 0.35,
            layer: ClassificationLayer::KeywordRule,
        }
    }

    /// Check if language is a programming language
    fn is_code_language(&self, lang: &str) -> bool {
        matches!(
            lang.to_lowercase().as_str(),
            "rust"
                | "python"
                | "javascript"
                | "typescript"
                | "java"
                | "cpp"
                | "c"
                | "c++"
                | "go"
                | "ruby"
                | "php"
                | "csharp"
                | "c#"
                | "swift"
                | "kotlin"
                | "scala"
                | "bash"
                | "shell"
                | "powershell"
                | "sql"
                | "html"
                | "css"
                | "json"
                | "xml"
                | "yaml"
                | "toml"
        )
    }

    /// Get category keywords (for UI display)
    pub fn get_keywords(&self, category: FileCategory) -> Option<&Vec<&'static str>> {
        self.category_keywords.get(&category)
    }

    /// Get all supported categories
    pub fn categories() -> Vec<FileCategory> {
        vec![
            FileCategory::Documents,
            FileCategory::Spreadsheets,
            FileCategory::Presentations,
            FileCategory::Code,
            FileCategory::Images,
            FileCategory::Videos,
            FileCategory::Audio,
            FileCategory::Archives,
            FileCategory::Executables,
            FileCategory::Fonts,
            FileCategory::Data,
            FileCategory::Notes,
            FileCategory::Email,
            FileCategory::Database,
            FileCategory::System,
            FileCategory::Other,
        ]
    }
}

impl Default for Classifier {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use filemind_extract::{ChunkMetadata, ChunkType, DocumentChunk};

    fn create_test_chunk(content: &str, ext: Option<&str>, lang: Option<&str>) -> DocumentChunk {
        let name = ext
            .map(|e| format!("test.{}", e))
            .unwrap_or_else(|| "test.txt".to_string());
        DocumentChunk {
            id: name.clone(),
            text: content.to_string(),
            token_count: content.split_whitespace().count(),
            char_count: content.len(),
            start_char: 0,
            end_char: content.len(),
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Paragraph,
            metadata: ChunkMetadata {
                language: lang.map(|s| s.to_string()),
                function_name: Some(name),
                class_name: None,
                heading_level: None,
                is_continuation: false,
            },
        }
    }

    fn create_test_chunk_with_name(content: &str, name: &str, lang: Option<&str>) -> DocumentChunk {
        DocumentChunk {
            id: name.to_string(),
            text: content.to_string(),
            token_count: content.split_whitespace().count(),
            char_count: content.len(),
            start_char: 0,
            end_char: content.len(),
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Paragraph,
            metadata: ChunkMetadata {
                language: lang.map(|s| s.to_string()),
                function_name: Some(name.to_string()),
                class_name: None,
                heading_level: None,
                is_continuation: false,
            },
        }
    }

    #[tokio::test]
    async fn test_extension_classification() {
        let classifier = Classifier::new();
        let chunk = create_test_chunk("content", Some("pdf"), None);
        let (categories, confidences) = classifier.classify_chunks(&[chunk], None).await.unwrap();

        assert_eq!(categories.get(&0), Some(&FileCategory::Documents));
        assert!(confidences.get(&0).unwrap() > &0.5);
    }

    #[tokio::test]
    async fn test_code_classification_by_language() {
        let classifier = Classifier::new();
        let chunk = create_test_chunk("fn main() {}", Some("rs"), Some("rust"));
        let (categories, _) = classifier.classify_chunks(&[chunk], None).await.unwrap();

        assert_eq!(categories.get(&0), Some(&FileCategory::Code));
    }

    #[tokio::test]
    async fn test_code_classification_by_keywords() {
        let classifier = Classifier::new();
        // Use a name with no known extension so keyword matching is tested
        let chunk =
            create_test_chunk_with_name("function main() { return 0; }", "test.unknown", None);
        let (categories, _) = classifier.classify_chunks(&[chunk], None).await.unwrap();

        // Should detect code keywords
        assert_eq!(categories.get(&0), Some(&FileCategory::Code));
    }

    #[tokio::test]
    async fn test_spreadsheet_classification() {
        let classifier = Classifier::new();
        let chunk = create_test_chunk("budget revenue expense profit loss", Some("csv"), None);
        let (categories, _) = classifier.classify_chunks(&[chunk], None).await.unwrap();

        assert_eq!(categories.get(&0), Some(&FileCategory::Spreadsheets));
    }

    #[tokio::test]
    async fn test_confidence_scoring() {
        let classifier = Classifier::new();

        // High confidence: extension match + language match (code file)
        let chunk1 = create_test_chunk("fn main() {}", Some("rs"), Some("rust"));
        let (_, confidences1) = classifier.classify_chunks(&[chunk1], None).await.unwrap();
        let conf1 = confidences1.get(&0).unwrap();

        // Lower confidence: keyword only, no extension match (use unknown extension)
        let chunk2 = create_test_chunk_with_name("document report letter", "test.unknown", None);
        let (_, confidences2) = classifier.classify_chunks(&[chunk2], None).await.unwrap();
        let conf2 = confidences2.get(&0).unwrap();

        assert!(conf1 > conf2);
    }

    #[tokio::test]
    async fn test_semantic_prototype_classification() {
        let mut classifier = Classifier::new();
        // Add a prototype for code category
        classifier.add_prototype(FileCategory::Code, vec![1.0, 0.0, 0.0, 0.0]);

        let chunk = create_test_chunk("fn main() {}", Some("unknown"), None);
        let embeddings = vec![vec![0.9, 0.1, 0.0, 0.0]];
        let (categories, confidences) = classifier
            .classify_chunks(&[chunk], Some(&embeddings))
            .await
            .unwrap();

        // Should use prototype matching
        assert_eq!(categories.get(&0), Some(&FileCategory::Code));
        assert!(confidences.get(&0).unwrap() >= &0.65);
    }

    #[tokio::test]
    async fn test_knn_classification() {
        let mut classifier = Classifier::new();
        // Add labeled examples for kNN
        classifier.add_knn_examples(vec![
            (FileCategory::Documents, vec![1.0, 0.0, 0.0]),
            (FileCategory::Documents, vec![0.9, 0.1, 0.0]),
            (FileCategory::Code, vec![0.0, 1.0, 0.0]),
            (FileCategory::Code, vec![0.0, 0.9, 0.1]),
        ]);

        let chunk = create_test_chunk("content", Some("unknown"), None);
        let embeddings = vec![vec![0.95, 0.05, 0.0]];
        let (categories, _) = classifier
            .classify_chunks(&[chunk], Some(&embeddings))
            .await
            .unwrap();

        // Should use kNN and classify as Documents
        assert_eq!(categories.get(&0), Some(&FileCategory::Documents));
    }

    #[tokio::test]
    async fn test_abstention() {
        let mut classifier = Classifier::new();
        // Set high thresholds so everything abstains
        classifier.set_abstention_threshold(0.9);
        classifier.set_prototype_threshold(0.9);

        let chunk = create_test_chunk("random text", Some("unknown"), None);
        let embeddings = vec![vec![0.1, 0.2, 0.3]];
        let (categories, confidences) = classifier
            .classify_chunks(&[chunk], Some(&embeddings))
            .await
            .unwrap();

        // Should abstain and return Other
        assert_eq!(categories.get(&0), Some(&FileCategory::Other));
        assert!(confidences.get(&0).unwrap() < &0.9);
    }
}
