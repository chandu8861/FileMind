//! Summarization: extractive summarization for documents

use filemind_core::Result;
use filemind_extract::DocumentChunk;
use std::collections::HashMap;

/// Summarizer for generating extractive summaries
#[derive(Debug)]
pub struct Summarizer {
    /// Maximum summary length in sentences
    max_sentences: usize,
    /// Maximum summary length in characters
    max_chars: usize,
    /// Minimum sentence length to consider
    min_sentence_len: usize,
}

impl Summarizer {
    /// Create a new summarizer
    pub fn new() -> Self {
        Self {
            max_sentences: 5,
            max_chars: 500,
            min_sentence_len: 20,
        }
    }

    /// Create with custom parameters
    pub fn with_params(max_sentences: usize, max_chars: usize, min_sentence_len: usize) -> Self {
        Self {
            max_sentences,
            max_chars,
            min_sentence_len,
        }
    }

    /// Summarize chunks
    /// Returns tuple of (summaries, keywords) for each chunk index
    pub async fn summarize_chunks(
        &self,
        chunks: &[DocumentChunk],
    ) -> Result<(HashMap<usize, String>, HashMap<usize, Vec<String>>)> {
        let mut summaries = HashMap::new();
        let mut keywords_map = HashMap::new();

        for (idx, chunk) in chunks.iter().enumerate() {
            let summary = self.extractive_summarize(&chunk.text);
            let keywords = self.extract_keywords(&chunk.text);

            summaries.insert(idx, summary);
            keywords_map.insert(idx, keywords);
        }

        Ok((summaries, keywords_map))
    }

    /// Extractive summarization using sentence scoring
    fn extractive_summarize(&self, text: &str) -> String {
        let sentences = self.split_sentences(text);

        if sentences.len() <= self.max_sentences {
            return text.to_string();
        }

        // Score sentences
        let word_freq = self.compute_word_frequencies(&sentences);
        let mut scored: Vec<(usize, f32, String)> = sentences
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let score = self.score_sentence(s, &word_freq);
                (i, score, s.to_string())
            })
            .collect();

        // Sort by score descending
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());

        // Take top sentences, but maintain original order
        let mut selected: Vec<(usize, String)> = scored
            .into_iter()
            .take(self.max_sentences)
            .map(|(i, _, s)| (i, s))
            .collect();
        selected.sort_by_key(|(i, _)| *i);

        // Build summary
        let mut summary = String::new();
        let mut char_count = 0;

        for (_, sentence) in selected {
            if char_count + sentence.len() > self.max_chars {
                break;
            }
            if !summary.is_empty() {
                summary.push(' ');
            }
            summary.push_str(&sentence);
            char_count += sentence.len();
        }

        if summary.is_empty() && !sentences.is_empty() {
            // Fallback: first sentence truncated
            summary = sentences[0].chars().take(self.max_chars).collect();
        }

        summary
    }

    /// Split text into sentences
    fn split_sentences(&self, text: &str) -> Vec<String> {
        // Simple sentence splitting on . ! ?
        // In production, use a proper sentence tokenizer
        let mut sentences = Vec::new();
        let mut current = String::new();
        let mut chars = text.chars().peekable();

        while let Some(c) = chars.next() {
            current.push(c);

            if matches!(c, '.' | '!' | '?') {
                // Check if next char is whitespace or end
                if let Some(&next) = chars.peek() {
                    if next.is_whitespace() || next.is_ascii_punctuation() {
                        let trimmed = current.trim();
                        if trimmed.len() >= self.min_sentence_len {
                            sentences.push(trimmed.to_string());
                        }
                        current.clear();
                    }
                } else {
                    // End of text
                    let trimmed = current.trim();
                    if trimmed.len() >= self.min_sentence_len {
                        sentences.push(trimmed.to_string());
                    }
                    current.clear();
                }
            }
        }

        // Handle remaining
        if !current.trim().is_empty() && current.trim().len() >= self.min_sentence_len {
            sentences.push(current.trim().to_string());
        }

        sentences
    }

    /// Compute word frequencies across sentences
    fn compute_word_frequencies(&self, sentences: &[String]) -> HashMap<String, usize> {
        let mut freq = HashMap::new();

        for sentence in sentences {
            for word in sentence.split_whitespace() {
                let clean = word
                    .trim_matches(|c: char| c.is_ascii_punctuation())
                    .to_lowercase();
                if clean.len() > 2 && !self.is_stopword(&clean) {
                    *freq.entry(clean).or_default() += 1;
                }
            }
        }

        freq
    }

    /// Score a sentence based on word frequencies
    fn score_sentence(&self, sentence: &str, word_freq: &HashMap<String, usize>) -> f32 {
        let words: Vec<&str> = sentence.split_whitespace().collect();
        if words.is_empty() {
            return 0.0;
        }

        let mut score = 0.0;
        let mut word_count = 0;

        for word in words {
            let clean = word
                .trim_matches(|c: char| c.is_ascii_punctuation())
                .to_lowercase();
            if clean.len() > 2 && !self.is_stopword(&clean) {
                if let Some(&freq) = word_freq.get(&clean) {
                    score += freq as f32;
                    word_count += 1;
                }
            }
        }

        if word_count > 0 {
            score / word_count as f32
        } else {
            0.0
        }
    }

    /// Check if word is a stopword
    fn is_stopword(&self, word: &str) -> bool {
        matches!(
            word,
            "the"
                | "a"
                | "an"
                | "and"
                | "or"
                | "but"
                | "in"
                | "on"
                | "at"
                | "to"
                | "for"
                | "of"
                | "with"
                | "by"
                | "from"
                | "as"
                | "is"
                | "was"
                | "are"
                | "were"
                | "been"
                | "be"
                | "have"
                | "has"
                | "had"
                | "do"
                | "does"
                | "did"
                | "will"
                | "would"
                | "could"
                | "should"
                | "may"
                | "might"
                | "must"
                | "can"
                | "this"
                | "that"
                | "these"
                | "those"
                | "it"
                | "its"
                | "they"
                | "them"
                | "their"
                | "we"
                | "us"
                | "our"
                | "you"
                | "your"
                | "he"
                | "him"
                | "his"
                | "she"
                | "her"
                | "hers"
                | "i"
                | "me"
                | "my"
                | "mine"
                | "am"
        )
    }

    /// Extract keywords using TF-IDF-like scoring
    fn extract_keywords(&self, text: &str) -> Vec<String> {
        let sentences = self.split_sentences(text);
        let word_freq = self.compute_word_frequencies(&sentences);

        // Score words by frequency * inverse document frequency (simplified)
        let mut word_scores: Vec<(String, f32)> = word_freq
            .into_iter()
            .map(|(word, freq)| {
                let tf = freq as f32;
                let idf = (sentences.len() as f32 / (freq as f32 + 1.0)).ln();
                (word, tf * idf)
            })
            .collect();

        // Sort by score descending
        word_scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());

        // Take top 10 keywords
        word_scores
            .into_iter()
            .take(10)
            .map(|(word, _)| word)
            .collect()
    }

    /// Summarize a single text
    pub fn summarize_text(&self, text: &str) -> String {
        self.extractive_summarize(text)
    }

    /// Extract keywords from text
    pub fn keywords(&self, text: &str) -> Vec<String> {
        self.extract_keywords(text)
    }
}

impl Default for Summarizer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use filemind_extract::{ChunkMetadata, ChunkType, DocumentChunk};

    fn create_test_chunk(content: &str) -> DocumentChunk {
        DocumentChunk {
            id: "test_chunk".to_string(),
            text: content.to_string(),
            token_count: content.split_whitespace().count(),
            char_count: content.len(),
            start_char: 0,
            end_char: content.len(),
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Paragraph,
            metadata: ChunkMetadata {
                language: None,
                function_name: Some("test.txt".to_string()),
                class_name: None,
                heading_level: None,
                is_continuation: false,
            },
        }
    }

    #[tokio::test]
    async fn test_short_text_no_summary() {
        let summarizer = Summarizer::new();
        let chunk = create_test_chunk("Short text.");
        let (summaries, _) = summarizer.summarize_chunks(&[chunk]).await.unwrap();

        assert_eq!(summaries.get(&0), Some(&"Short text.".to_string()));
    }

    #[tokio::test]
    async fn test_long_text_summary() {
        let summarizer = Summarizer::with_params(2, 200, 10);
        let text = "This is the first sentence. This is the second sentence with important information. This is the third sentence. This is the fourth sentence. This is the fifth sentence.";
        let chunk = create_test_chunk(text);
        let (summaries, _) = summarizer.summarize_chunks(&[chunk]).await.unwrap();

        let summary = summaries.get(&0).unwrap();
        assert!(!summary.is_empty());
        assert!(summary.len() <= 200);
        // Should contain at most 2 sentences
        let sentence_count = summary.matches('.').count();
        assert!(sentence_count <= 2);
    }

    #[test]
    fn test_keyword_extraction() {
        let summarizer = Summarizer::new();
        let text = "The machine learning model uses neural networks for classification. Neural networks are powerful tools for pattern recognition.";
        let keywords = summarizer.keywords(text);

        assert!(!keywords.is_empty());
        // Should contain important words
        assert!(keywords.iter().any(|k| k.contains("neural")
            || k.contains("network")
            || k.contains("classification")));
    }

    #[test]
    fn test_stopword_filtering() {
        let summarizer = Summarizer::new();
        assert!(summarizer.is_stopword("the"));
        assert!(summarizer.is_stopword("and"));
        assert!(!summarizer.is_stopword("machine"));
        assert!(!summarizer.is_stopword("learning"));
    }

    #[test]
    fn test_sentence_splitting() {
        let summarizer = Summarizer::with_params(5, 500, 5);
        let text = "First sentence. Second sentence! Third sentence? Fourth sentence.";
        let sentences = summarizer.split_sentences(text);

        assert_eq!(sentences.len(), 4);
        assert_eq!(sentences[0], "First sentence.");
        assert_eq!(sentences[1], "Second sentence!");
        assert_eq!(sentences[2], "Third sentence?");
        assert_eq!(sentences[3], "Fourth sentence.");
    }
}
