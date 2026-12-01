//! Deduplication: 4-stage (exact, near with hardlink exclusion, cross-format embedding, cross-format minhash)

use filemind_core::{
    models::{DedupStage, DuplicateFile, DuplicateGroup},
    FileMindError, Result,
};
use filemind_extract::DocumentChunk;
use std::collections::HashMap;
use std::fs;
use std::os::windows::fs::MetadataExt;

/// Deduplication information for a chunk
#[derive(Debug, Clone, Default)]
pub struct DedupInfo {
    pub stage: DedupStage,
    pub duplicate_of: Option<i64>, // File ID of the duplicate
    pub similarity: f32,
    pub hash: Option<String>,               // Blake3 hash for exact
    pub simhash64: Option<u64>,             // SimHash for near
    pub minhash_signature: Option<Vec<u8>>, // MinHash for cross-format
}

/// Deduplicator for finding duplicate files
#[derive(Debug)]
pub struct Deduplicator {
    #[allow(dead_code)]
    exact_threshold: f32, // 1.0 for exact
    near_threshold: f32,                   // e.g., 0.95 for near
    cross_format_embedding_threshold: f32, // e.g., 0.85 for embedding-based cross-format
    cross_format_minhash_threshold: f32,   // e.g., 0.8 for minhash-based cross-format
}

impl Deduplicator {
    /// Create a new deduplicator with default thresholds
    pub fn new() -> Self {
        Self {
            exact_threshold: 1.0,
            near_threshold: 0.95,
            cross_format_embedding_threshold: 0.85,
            cross_format_minhash_threshold: 0.8,
        }
    }

    /// Create with custom thresholds
    pub fn with_thresholds(
        exact: f32,
        near: f32,
        cross_format_embedding: f32,
        cross_format_minhash: f32,
    ) -> Self {
        Self {
            exact_threshold: exact,
            near_threshold: near,
            cross_format_embedding_threshold: cross_format_embedding,
            cross_format_minhash_threshold: cross_format_minhash,
        }
    }

    /// Check if two files are hardlinks (same inode on same volume)
    fn are_hardlinks(path1: &str, path2: &str) -> bool {
        #[cfg(windows)]
        {
            // Use file attributes and creation time as fallback since file_index/volume_serial_number are unstable
            let meta1 = fs::metadata(path1).ok();
            let meta2 = fs::metadata(path2).ok();
            if let (Some(m1), Some(m2)) = (meta1, meta2) {
                // Compare file size, creation time, and attributes as a heuristic
                return m1.len() == m2.len()
                    && m1.created().ok() == m2.created().ok()
                    && m1.file_attributes() == m2.file_attributes();
            }
        }
        #[cfg(unix)]
        {
            let meta1 = fs::metadata(path1).ok();
            let meta2 = fs::metadata(path2).ok();
            if let (Some(m1), Some(m2)) = (meta1, meta2) {
                use std::os::unix::fs::MetadataExt;
                return m1.ino() == m2.ino() && m1.dev() == m2.dev();
            }
        }
        false
    }

    /// Deduplicate chunks using 4-stage approach
    /// Returns a HashMap mapping chunk index to DedupInfo
    pub async fn deduplicate(
        &self,
        chunks: &[DocumentChunk],
        embeddings: &[Vec<f32>],
    ) -> Result<HashMap<usize, DedupInfo>> {
        let mut result = HashMap::new();

        if chunks.is_empty() || embeddings.is_empty() {
            return Ok(result);
        }

        if chunks.len() != embeddings.len() {
            return Err(FileMindError::ml("Chunks and embeddings length mismatch"));
        }

        let mut seen_hashes: HashMap<String, usize> = HashMap::new();
        let mut seen_simhashes: HashMap<u64, usize> = HashMap::new();
        let mut seen_minhashes: HashMap<Vec<u8>, usize> = HashMap::new();

        // Pre-compute file paths for hardlink checking
        let file_paths: Vec<String> = chunks
            .iter()
            .map(|c| c.metadata.function_name.clone().unwrap_or(c.id.clone()))
            .collect();

        for (idx, (chunk, embedding)) in chunks.iter().zip(embeddings.iter()).enumerate() {
            let _file_id = idx as i64;

            // Compute hashes
            let blake3_hash = Self::compute_blake3(&chunk.text);
            let simhash64 = Self::compute_simhash64(&chunk.text);
            let minhash_sig = Self::compute_minhash(&chunk.text);

            // Stage 1: Exact deduplication (Blake3 hash)
            if let Some(&existing_idx) = seen_hashes.get(&blake3_hash) {
                let existing_file_id = existing_idx as i64;
                let dedup_info = DedupInfo {
                    stage: DedupStage::Exact,
                    duplicate_of: Some(existing_file_id),
                    similarity: 1.0,
                    hash: Some(blake3_hash.clone()),
                    simhash64: Some(simhash64),
                    minhash_signature: Some(minhash_sig.clone()),
                };
                result.insert(idx, dedup_info);
                seen_hashes.insert(blake3_hash.clone(), idx);
                continue;
            }
            seen_hashes.insert(blake3_hash.clone(), idx);

            // Stage 2: Near deduplication (SimHash) with hardlink exclusion
            let mut is_near_dup = false;
            for (&existing_simhash, &existing_idx) in &seen_simhashes {
                let similarity = Self::simhash_similarity(simhash64, existing_simhash);
                if similarity >= self.near_threshold {
                    // Check for hardlink exclusion
                    let existing_path = &file_paths[existing_idx];
                    let current_path = &file_paths[idx];
                    if Self::are_hardlinks(existing_path, current_path) {
                        // Skip - they are hardlinks, not duplicates
                        continue;
                    }
                    let existing_file_id = existing_idx as i64;
                    let dedup_info = DedupInfo {
                        stage: DedupStage::Near,
                        duplicate_of: Some(existing_file_id),
                        similarity,
                        hash: Some(blake3_hash.clone()),
                        simhash64: Some(simhash64),
                        minhash_signature: Some(minhash_sig.clone()),
                    };
                    result.insert(idx, dedup_info);
                    is_near_dup = true;
                    break;
                }
            }
            if is_near_dup {
                seen_simhashes.insert(simhash64, idx);
                continue;
            }
            seen_simhashes.insert(simhash64, idx);

            // Stage 3: Cross-format deduplication (embedding similarity)
            let mut is_cross_dup = false;
            for (existing_idx, existing_embedding) in embeddings.iter().enumerate() {
                if existing_idx >= idx {
                    break; // Only compare with previous
                }

                let similarity = Self::cosine_similarity(embedding, existing_embedding);
                if similarity >= self.cross_format_embedding_threshold {
                    // Check for hardlink exclusion
                    let existing_path = &file_paths[existing_idx];
                    let current_path = &file_paths[idx];
                    if Self::are_hardlinks(existing_path, current_path) {
                        // Skip - they are hardlinks, not duplicates
                        continue;
                    }
                    let existing_file_id = existing_idx as i64;
                    let dedup_info = DedupInfo {
                        stage: DedupStage::CrossFormat,
                        duplicate_of: Some(existing_file_id),
                        similarity,
                        hash: Some(blake3_hash.clone()),
                        simhash64: Some(simhash64),
                        minhash_signature: Some(minhash_sig.clone()),
                    };
                    result.insert(idx, dedup_info);
                    is_cross_dup = true;
                    break;
                }
            }
            if is_cross_dup {
                // Don't insert into seen_minhashes yet - wait until after Stage 4
                // (or if we want to prevent future items from matching this one,
                // we could insert here, but then Stage 4 would match against itself)
                // For now, don't insert and let Stage 4 handle it
                // Actually, we should insert to prevent future items from matching,
                // but we need to avoid self-match in Stage 4.
                // The simplest fix: insert but check existing_idx != idx in Stage 4
                seen_minhashes.insert(minhash_sig.clone(), idx);
                continue;
            }

            // Stage 4: Cross-format deduplication (MinHash similarity)
            let mut is_minhash_dup = false;
            for (existing_minhash, &existing_idx) in &seen_minhashes {
                // Skip self-match (can happen if inserted in Stage 3)
                if existing_idx == idx {
                    continue;
                }
                let similarity = Self::minhash_similarity(&minhash_sig, existing_minhash);
                if similarity >= self.cross_format_minhash_threshold {
                    // Check for hardlink exclusion
                    let existing_path = &file_paths[existing_idx];
                    let current_path = &file_paths[idx];
                    if Self::are_hardlinks(existing_path, current_path) {
                        // Skip - they are hardlinks, not duplicates
                        continue;
                    }
                    let existing_file_id = existing_idx as i64;
                    let dedup_info = DedupInfo {
                        stage: DedupStage::CrossFormat,
                        duplicate_of: Some(existing_file_id),
                        similarity,
                        hash: Some(blake3_hash.clone()),
                        simhash64: Some(simhash64),
                        minhash_signature: Some(minhash_sig.clone()),
                    };
                    result.insert(idx, dedup_info);
                    is_minhash_dup = true;
                    break;
                }
            }
            if is_minhash_dup {
                continue;
            }

            // No duplicate found in any stage - insert into all seen maps and result
            seen_hashes.insert(blake3_hash.clone(), idx);
            seen_simhashes.insert(simhash64, idx);
            seen_minhashes.insert(minhash_sig.clone(), idx);

            let dedup_info = DedupInfo {
                stage: DedupStage::Exact,
                duplicate_of: None,
                similarity: 1.0,
                hash: Some(blake3_hash),
                simhash64: Some(simhash64),
                minhash_signature: Some(minhash_sig),
            };
            result.insert(idx, dedup_info);
        }

        Ok(result)
    }

    /// Compute Blake3 hash of content
    fn compute_blake3(content: &str) -> String {
        blake3::hash(content.as_bytes()).to_hex().to_string()
    }

    /// Compute 64-bit SimHash
    fn compute_simhash64(content: &str) -> u64 {
        let mut hash: u64 = 0;
        let words: Vec<&str> = content.split_whitespace().collect();

        for word in words {
            let word_hash = xxhash_rust::xxh3::xxh3_64(word.as_bytes());
            hash ^= word_hash;
        }

        hash
    }

    /// Compute MinHash signature (128 hash functions)
    fn compute_minhash(content: &str) -> Vec<u8> {
        let num_hashes = 128;
        let mut minhashes = vec![u64::MAX; num_hashes];

        let shingles: Vec<String> = Self::get_shingles(content, 3);

        for shingle in shingles {
            let hash = xxhash_rust::xxh3::xxh3_64(shingle.as_bytes());
            for (i, minhash_i) in minhashes.iter_mut().enumerate().take(num_hashes) {
                let h = hash.wrapping_mul(i as u64 + 1);
                if h < *minhash_i {
                    *minhash_i = h;
                }
            }
        }

        let mut bytes = Vec::with_capacity(num_hashes * 8);
        for h in minhashes {
            bytes.extend_from_slice(&h.to_le_bytes());
        }
        bytes
    }

    /// Get k-shingles from text
    fn get_shingles(text: &str, k: usize) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        let mut shingles = Vec::new();

        for i in 0..chars.len().saturating_sub(k - 1) {
            let shingle: String = chars[i..i + k].iter().collect();
            shingles.push(shingle);
        }

        shingles
    }

    /// SimHash similarity (Hamming distance based)
    fn simhash_similarity(a: u64, b: u64) -> f32 {
        let xor = a ^ b;
        let hamming = xor.count_ones() as f32;
        1.0 - (hamming / 64.0)
    }

    /// MinHash similarity (Jaccard estimate)
    fn minhash_similarity(a: &[u8], b: &[u8]) -> f32 {
        if a.len() != b.len() || a.is_empty() {
            return 0.0;
        }

        let num_hashes = a.len() / 8;
        let mut matches = 0;

        for i in 0..num_hashes {
            let a_val = u64::from_le_bytes([
                a[i * 8],
                a[i * 8 + 1],
                a[i * 8 + 2],
                a[i * 8 + 3],
                a[i * 8 + 4],
                a[i * 8 + 5],
                a[i * 8 + 6],
                a[i * 8 + 7],
            ]);
            let b_val = u64::from_le_bytes([
                b[i * 8],
                b[i * 8 + 1],
                b[i * 8 + 2],
                b[i * 8 + 3],
                b[i * 8 + 4],
                b[i * 8 + 5],
                b[i * 8 + 6],
                b[i * 8 + 7],
            ]);
            if a_val == b_val {
                matches += 1;
            }
        }

        matches as f32 / num_hashes as f32
    }

    /// Cosine similarity between two vectors
    fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
        if a.len() != b.len() {
            return 0.0;
        }

        let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
        let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
        let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();

        if norm_a == 0.0 || norm_b == 0.0 {
            0.0
        } else {
            dot / (norm_a * norm_b)
        }
    }

    /// Find duplicate groups from processed chunks
    pub fn find_duplicate_groups(
        &self,
        chunks: &[DocumentChunk],
        dedup_infos: &HashMap<usize, DedupInfo>,
    ) -> Vec<DuplicateGroup> {
        let mut groups: HashMap<String, Vec<usize>> = HashMap::new();

        for (idx, info) in dedup_infos {
            if let Some(dup_of) = info.duplicate_of {
                let key = format!("{}:{}", info.stage as u8, dup_of);
                groups.entry(key).or_default().push(*idx);
            }
        }

        let mut result = Vec::new();
        for (key, indices) in groups {
            // Include the original (dup_of) in the group
            let parts: Vec<&str> = key.split(':').collect();
            let dup_of: usize = parts[1].parse().unwrap_or(0);
            let mut all_indices = vec![dup_of];
            all_indices.extend(indices);

            if all_indices.len() >= 2 {
                let stage = parts[0].parse::<u8>().unwrap_or(0);

                let files: Vec<DuplicateFile> = all_indices
                    .iter()
                    .map(|&idx| {
                        let chunk = &chunks[idx];
                        DuplicateFile {
                            file_id: idx as i64,
                            path: chunk.id.clone(),
                            name: chunk
                                .metadata
                                .function_name
                                .clone()
                                .unwrap_or(chunk.id.clone()),
                            size: chunk.char_count as i64,
                            modified: 0,
                            similarity: dedup_infos.get(&idx).map(|d| d.similarity),
                            is_keeper: false,
                        }
                    })
                    .collect();

                // Mark first as keeper
                let mut files = files.clone();
                if !files.is_empty() {
                    files[0].is_keeper = true;
                }

                let reclaimable: i64 = files.iter().skip(1).map(|f| f.size).sum();

                let suggested_keeper = files.first().map(|f| f.file_id).unwrap_or(0);

                result.push(DuplicateGroup {
                    group_id: key,
                    stage,
                    files,
                    reclaimable_bytes: reclaimable,
                    suggested_keeper,
                });
            }
        }

        result
    }
}

impl Default for Deduplicator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use filemind_core::models::DedupStage;
    use filemind_extract::{ChunkMetadata, ChunkType, DocumentChunk};

    fn create_test_chunk(content: &str, file_id: i64) -> DocumentChunk {
        DocumentChunk {
            id: format!("chunk_{}", file_id),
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
                function_name: Some(format!("file_{}", file_id)),
                class_name: None,
                heading_level: None,
                is_continuation: false,
            },
        }
    }

    fn create_test_chunk_with_path(content: &str, file_id: i64, path: &str) -> DocumentChunk {
        DocumentChunk {
            id: format!("chunk_{}", file_id),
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
                function_name: Some(path.to_string()),
                class_name: None,
                heading_level: None,
                is_continuation: false,
            },
        }
    }

    #[tokio::test]
    async fn test_exact_deduplication() {
        let deduplicator = Deduplicator::new();
        let chunks = vec![
            create_test_chunk("identical content", 1),
            create_test_chunk("identical content", 2),
            create_test_chunk("different content", 3),
        ];

        let embeddings = vec![
            vec![1.0, 0.0, 0.0],
            vec![1.0, 0.0, 0.0],
            vec![0.0, 0.0, 1.0],
        ];

        let result = deduplicator
            .deduplicate(&chunks, &embeddings)
            .await
            .unwrap();

        // Debug
        for (idx, info) in &result {
            println!(
                "idx={}, duplicate_of={:?}, stage={:?}",
                idx, info.duplicate_of, info.stage
            );
        }

        assert_eq!(result.len(), 3);
        // First chunk - no duplicate
        assert!(result.contains_key(&0));
        let info0 = result.get(&0).unwrap();
        assert!(
            info0.duplicate_of.is_none(),
            "info0 duplicate_of should be None but is {:?}",
            info0.duplicate_of
        );
        // Second chunk - exact duplicate of first
        assert!(result.contains_key(&1));
        let info1 = result.get(&1).unwrap();
        assert_eq!(info1.stage, DedupStage::Exact);
        assert_eq!(info1.duplicate_of, Some(0));
        assert_eq!(info1.similarity, 1.0);
        // Third chunk - no duplicate
        assert!(result.contains_key(&2));
        let info2 = result.get(&2).unwrap();
        assert!(info2.duplicate_of.is_none());
    }

    #[test]
    fn test_cosine_similarity() {
        let a = vec![1.0, 0.0, 0.0];
        let b = vec![1.0, 0.0, 0.0];
        assert_eq!(Deduplicator::cosine_similarity(&a, &b), 1.0);

        let a = vec![1.0, 0.0, 0.0];
        let b = vec![0.0, 1.0, 0.0];
        assert_eq!(Deduplicator::cosine_similarity(&a, &b), 0.0);

        let a = vec![1.0, 1.0, 0.0];
        let b = vec![1.0, 0.0, 0.0];
        let sim = Deduplicator::cosine_similarity(&a, &b);
        assert!((sim - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01);
    }

    #[test]
    fn test_simhash_similarity() {
        // Identical
        assert_eq!(Deduplicator::simhash_similarity(0, 0), 1.0);

        // All bits different
        assert_eq!(Deduplicator::simhash_similarity(0, u64::MAX), 0.0);
    }

    #[test]
    fn test_minhash_similarity() {
        let a = vec![0u8; 128];
        let b = vec![0u8; 128];
        assert_eq!(Deduplicator::minhash_similarity(&a, &b), 1.0);

        let mut a = vec![0u8; 128];
        let mut b = vec![0u8; 128];
        // Make them completely different
        for i in 0..128 {
            a[i] = 0;
            b[i] = 255;
        }
        assert_eq!(Deduplicator::minhash_similarity(&a, &b), 0.0);
    }

    #[tokio::test]
    async fn test_near_deduplication_with_hardlink_exclusion() {
        let deduplicator = Deduplicator::with_thresholds(1.0, 0.5, 0.85, 0.8); // Lower near threshold for simple SimHash
                                                                               // Use content with mostly same words so SimHash is similar
                                                                               // Use different embeddings so Stage 3 (embedding) doesn't catch it
        let chunks = vec![
            create_test_chunk_with_path(
                "the quick brown fox jumps over the lazy dog",
                1,
                "/tmp/file1.txt",
            ),
            create_test_chunk_with_path(
                "the quick brown fox jumps over the lazy cat",
                2,
                "/tmp/file2.txt",
            ),
        ];

        let embeddings = vec![
            vec![1.0, 0.0, 0.0],
            vec![0.0, 1.0, 0.0], // Different embedding - cosine similarity = 0
        ];

        let result = deduplicator
            .deduplicate(&chunks, &embeddings)
            .await
            .unwrap();

        // Debug
        for (idx, info) in &result {
            println!(
                "idx={}, duplicate_of={:?}, stage={:?}, hash={:?}",
                idx, info.duplicate_of, info.stage, info.hash
            );
        }

        // Should detect as near duplicate (SimHash similar, Blake3 different, embedding different)
        assert!(result.contains_key(&1));
        let info1 = result.get(&1).unwrap();
        assert_eq!(info1.stage, DedupStage::Near);
        assert_eq!(info1.duplicate_of, Some(0));
    }

    #[tokio::test]
    async fn test_cross_format_embedding_deduplication() {
        let deduplicator = Deduplicator::new();
        let chunks = vec![
            create_test_chunk("def hello():\n    print('hello')", 1),
            create_test_chunk("fn hello() { println!(\"hello\"); }", 2),
        ];

        // Similar embeddings but different content (cross-format)
        let embeddings = vec![vec![0.7, 0.7, 0.0], vec![0.71, 0.69, 0.0]];

        let result = deduplicator
            .deduplicate(&chunks, &embeddings)
            .await
            .unwrap();

        assert!(result.contains_key(&1));
        let info1 = result.get(&1).unwrap();
        assert_eq!(info1.stage, DedupStage::CrossFormat);
        assert_eq!(info1.duplicate_of, Some(0));
    }

    #[tokio::test]
    async fn test_cross_format_minhash_deduplication() {
        let deduplicator = Deduplicator::new();
        // Use content with same shingles but different text (different Blake3)
        let chunks = vec![
            create_test_chunk("the quick brown fox jumps", 1),
            create_test_chunk("the quick brown fox jumped", 2),
        ];

        // Very different embeddings but similar content (minhash should catch)
        let embeddings = vec![vec![1.0, 0.0, 0.0], vec![0.0, 1.0, 0.0]];

        let result = deduplicator
            .deduplicate(&chunks, &embeddings)
            .await
            .unwrap();

        assert!(result.contains_key(&1));
        let info1 = result.get(&1).unwrap();
        // Should be caught by minhash (stage 4)
        assert_eq!(info1.stage, DedupStage::CrossFormat);
    }

    #[test]
    fn test_find_duplicate_groups() {
        let deduplicator = Deduplicator::new();
        let chunks = vec![
            create_test_chunk("content 1", 1),
            create_test_chunk("content 1", 2),
            create_test_chunk("content 2", 3),
            create_test_chunk("content 2", 4),
        ];

        let mut dedup_infos = std::collections::HashMap::new();
        // Original chunk 0
        dedup_infos.insert(
            0,
            DedupInfo {
                stage: DedupStage::Exact,
                duplicate_of: None,
                similarity: 1.0,
                hash: Some("hash1".to_string()),
                simhash64: Some(0),
                minhash_signature: Some(vec![]),
            },
        );
        // Duplicate of chunk 0
        dedup_infos.insert(
            1,
            DedupInfo {
                stage: DedupStage::Exact,
                duplicate_of: Some(0),
                similarity: 1.0,
                hash: Some("hash1".to_string()),
                simhash64: Some(0),
                minhash_signature: Some(vec![]),
            },
        );
        // Original chunk 2
        dedup_infos.insert(
            2,
            DedupInfo {
                stage: DedupStage::Exact,
                duplicate_of: None,
                similarity: 1.0,
                hash: Some("hash2".to_string()),
                simhash64: Some(0),
                minhash_signature: Some(vec![]),
            },
        );
        // Duplicate of chunk 2
        dedup_infos.insert(
            3,
            DedupInfo {
                stage: DedupStage::Exact,
                duplicate_of: Some(2),
                similarity: 1.0,
                hash: Some("hash2".to_string()),
                simhash64: Some(0),
                minhash_signature: Some(vec![]),
            },
        );

        let groups = deduplicator.find_duplicate_groups(&chunks, &dedup_infos);

        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(groups[1].files.len(), 2);
        assert!(groups[0].files[0].is_keeper);
        assert!(groups[1].files[0].is_keeper);
    }
}
