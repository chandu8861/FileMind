//! Deduplication: 4-stage pipeline.
//!
//! Stage 1 (Exact) hashes content with Blake3.
//! Stage 2 (Near) compares 64-bit SimHash similarity (>= near_threshold, ~Hamming<=1).
//! Stage 3 (Structural) requires 4-band 64-bit SimHash Hamming<=3 AND a 64-perm
//! MinHash Jaccard >= stage3_minhash_threshold; this is the cross-format path.
//! Stage 4 (Semantic) requires embedding cosine >= stage4_cosine_threshold AND a
//! keyword (token) overlap >= stage4_keyword_overlap_threshold.
//! Hardlink exclusion (same physical file) applies to every stage.

use filemind_core::{
    models::{DedupStage, DuplicateFile, DuplicateGroup},
    FileMindError, Result,
};
use filemind_extract::DocumentChunk;
use std::collections::HashMap;
use std::fs;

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
    /// Stage 2 (Near) SimHash similarity threshold. 0.98 ~= Hamming distance
    /// <= 1, so the wider Hamming<=3 band is left for Stage 3 to confirm with
    /// MinHash rather than being swallowed here.
    near_threshold: f32,
    /// Stage 3 structural gate: maximum 64-bit SimHash Hamming distance.
    stage3_simhash_max_hamming: u32,
    /// Stage 3 structural gate: minimum 64-perm MinHash Jaccard estimate.
    stage3_minhash_threshold: f32,
    /// Stage 4 semantic gate: minimum embedding cosine similarity.
    stage4_cosine_threshold: f32,
    /// Stage 4 semantic gate: minimum keyword (token) overlap coefficient.
    stage4_keyword_overlap_threshold: f32,
}

impl Deduplicator {
    /// Create a new deduplicator with default thresholds.
    pub fn new() -> Self {
        Self {
            near_threshold: 0.98,
            stage3_simhash_max_hamming: 3,
            stage3_minhash_threshold: 0.75,
            stage4_cosine_threshold: 0.93,
            stage4_keyword_overlap_threshold: 0.35,
        }
    }

    /// Create with custom thresholds.
    ///
    /// `near` is the Stage 2 SimHash similarity threshold, `stage3_minhash` the
    /// Stage 3 MinHash Jaccard threshold, and `stage4_cosine` the Stage 4
    /// embedding cosine threshold. The Stage 3 Hamming band (<=3) and Stage 4
    /// keyword-overlap floor (0.35) are fixed by design.
    pub fn with_thresholds(near: f32, stage3_minhash: f32, stage4_cosine: f32) -> Self {
        Self {
            near_threshold: near,
            stage3_simhash_max_hamming: 3,
            stage3_minhash_threshold: stage3_minhash,
            stage4_cosine_threshold: stage4_cosine,
            stage4_keyword_overlap_threshold: 0.35,
        }
    }

    /// Check if two files are hardlinks (same inode on same volume)
    fn are_hardlinks(path1: &str, path2: &str) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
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
                // Hardlink exclusion applies to every stage, including exact:
                // two directory entries for the same physical file (same inode on
                // the same volume) are NOT duplicates and must never be reported
                // as such. Record the current entry as a non-duplicate original.
                if Self::are_hardlinks(&file_paths[existing_idx], &file_paths[idx]) {
                    seen_hashes.insert(blake3_hash.clone(), idx);
                    result.insert(
                        idx,
                        DedupInfo {
                            stage: DedupStage::Exact,
                            duplicate_of: None,
                            similarity: 1.0,
                            hash: Some(blake3_hash.clone()),
                            simhash64: Some(simhash64),
                            minhash_signature: Some(minhash_sig.clone()),
                        },
                    );
                    continue;
                }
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

            // Stage 3: Structural cross-format deduplication.
            // 4-band 64-bit SimHash (Hamming <= 3) AND 64-perm MinHash
            // (Jaccard >= threshold). The SimHash band blocks candidates; the
            // MinHash estimate confirms true structural overlap so unrelated
            // files that merely share a few tokens are not merged. Candidates
            // are visited in ascending index order for deterministic output.
            let mut stage3_candidates: Vec<(u64, usize)> =
                seen_simhashes.iter().map(|(&h, &i)| (h, i)).collect();
            stage3_candidates.sort_unstable_by_key(|&(_, i)| i);
            let mut is_stage3_dup = false;
            for (existing_simhash_val, existing_idx) in stage3_candidates {
                if existing_idx >= idx {
                    continue;
                }
                if Self::simhash_hamming(simhash64, existing_simhash_val)
                    > self.stage3_simhash_max_hamming
                {
                    continue;
                }
                let existing_minhash = result
                    .get(&existing_idx)
                    .and_then(|d| d.minhash_signature.as_deref());
                let Some(existing_minhash) = existing_minhash else {
                    continue;
                };
                let jaccard = Self::minhash_similarity(&minhash_sig, existing_minhash);
                if jaccard < self.stage3_minhash_threshold {
                    continue;
                }
                if Self::are_hardlinks(&file_paths[existing_idx], &file_paths[idx]) {
                    continue;
                }
                let existing_file_id = existing_idx as i64;
                result.insert(
                    idx,
                    DedupInfo {
                        stage: DedupStage::CrossFormat,
                        duplicate_of: Some(existing_file_id),
                        similarity: jaccard,
                        hash: Some(blake3_hash.clone()),
                        simhash64: Some(simhash64),
                        minhash_signature: Some(minhash_sig.clone()),
                    },
                );
                is_stage3_dup = true;
                break;
            }
            if is_stage3_dup {
                seen_simhashes.insert(simhash64, idx);
                continue;
            }

            // Stage 4: Semantic cross-format deduplication.
            // Embedding cosine >= threshold AND keyword (token) overlap
            // >= threshold. The keyword gate prevents semantically-close but
            // topically-unrelated chunks (e.g. boilerplate) from merging.
            let mut is_stage4_dup = false;
            for existing_idx in 0..idx {
                let similarity = Self::cosine_similarity(embedding, &embeddings[existing_idx]);
                if similarity < self.stage4_cosine_threshold {
                    continue;
                }
                let overlap = Self::keyword_overlap(&chunk.text, &chunks[existing_idx].text);
                if overlap < self.stage4_keyword_overlap_threshold {
                    continue;
                }
                if Self::are_hardlinks(&file_paths[existing_idx], &file_paths[idx]) {
                    continue;
                }
                let existing_file_id = existing_idx as i64;
                result.insert(
                    idx,
                    DedupInfo {
                        stage: DedupStage::CrossFormat,
                        duplicate_of: Some(existing_file_id),
                        similarity,
                        hash: Some(blake3_hash.clone()),
                        simhash64: Some(simhash64),
                        minhash_signature: Some(minhash_sig.clone()),
                    },
                );
                is_stage4_dup = true;
                break;
            }
            if is_stage4_dup {
                seen_simhashes.insert(simhash64, idx);
                continue;
            }

            // No duplicate found in any stage.
            seen_simhashes.insert(simhash64, idx);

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

    /// Compute a proper 64-bit SimHash over alphanumeric tokens.
    ///
    /// Each token is hashed to 64 bits; per-bit weighted sums are accumulated
    /// (+1 for a set bit, -1 for a clear bit) and the sign of each column forms
    /// the fingerprint. Unlike a naive XOR, shared tokens reinforce the same
    /// bits, so near-identical texts land within a small Hamming distance
    /// (the basis for the Stage 3 Hamming<=3 band).
    fn compute_simhash64(content: &str) -> u64 {
        let mut bits = [0i64; 64];
        for token in content
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| !t.is_empty())
        {
            let h = xxhash_rust::xxh3::xxh3_64(token.as_bytes());
            for (i, slot) in bits.iter_mut().enumerate() {
                if (h >> i) & 1 == 1 {
                    *slot += 1;
                } else {
                    *slot -= 1;
                }
            }
        }
        let mut simhash = 0u64;
        for (i, &v) in bits.iter().enumerate() {
            if v > 0 {
                simhash |= 1 << i;
            }
        }
        simhash
    }

    /// Compute MinHash signature (64 hash permutations).
    fn compute_minhash(content: &str) -> Vec<u8> {
        let num_hashes = 64;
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

    /// 64-bit SimHash Hamming distance (number of differing bits).
    fn simhash_hamming(a: u64, b: u64) -> u32 {
        (a ^ b).count_ones()
    }

    /// Keyword (token) overlap coefficient between two texts.
    ///
    /// Tokens are lowercased maximal runs of ASCII-alphanumeric characters.
    /// The coefficient is `|A ∩ B| / min(|A|, |B|)` (containment), so a short
    /// chunk that is fully contained in a longer one scores 1.0. Returns 0.0
    /// when either side has no tokens.
    fn keyword_overlap(a: &str, b: &str) -> f32 {
        let set_a = Self::token_set(a);
        let set_b = Self::token_set(b);
        if set_a.is_empty() || set_b.is_empty() {
            return 0.0;
        }
        let intersection = set_a.intersection(&set_b).count();
        if intersection == 0 {
            return 0.0;
        }
        let min_len = set_a.len().min(set_b.len());
        intersection as f32 / min_len as f32
    }

    /// Lowercased set of ASCII-alphanumeric tokens.
    fn token_set(text: &str) -> std::collections::HashSet<String> {
        text.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| !t.is_empty())
            .map(|t| t.to_ascii_lowercase())
            .collect()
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
        // Deterministic ordering: `groups` and `dedup_infos` are HashMaps, so their
        // iteration order is unspecified. Sort the group keys and the duplicate
        // indices within each group so the emitted groups (and therefore the
        // suggested keeper / reclaimable totals) are stable across runs.
        let mut keys: Vec<String> = groups.keys().cloned().collect();
        keys.sort();
        for key in keys {
            let mut indices = groups.get(&key).cloned().unwrap_or_default();
            indices.sort_unstable();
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
        // Lower near threshold so the two near-identical sentences are caught at
        // Stage 2 (SimHash). Different embeddings keep Stage 4 from firing first.
        let deduplicator = Deduplicator::with_thresholds(0.5, 0.85, 0.8);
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
    async fn test_stage4_semantic_deduplication() {
        // Stage 4: high embedding cosine AND keyword overlap. Stages 2 and 3 are
        // disabled (near=1.0, stage3_minhash=1.0) so only Stage 4 can fire.
        let deduplicator = Deduplicator::with_thresholds(1.0, 1.0, 0.93);
        let chunks = vec![
            create_test_chunk("the cat sat on the warm windowsill in the morning sun", 1),
            create_test_chunk(
                "a cat rests upon the sunny windowsill during morning daylight",
                2,
            ),
        ];
        // Near-identical embeddings (cosine ~1.0) but lexically different text.
        let embeddings = vec![vec![1.0, 0.0, 0.0], vec![0.995, 0.1, 0.0]];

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
    async fn test_stage3_structural_deduplication() {
        // Stage 3: SimHash Hamming<=3 AND MinHash Jaccard>=0.75. Stages 2 and 4
        // are disabled (near=1.0, stage4_cosine=1.0) so only Stage 3 can fire.
        let deduplicator = Deduplicator::with_thresholds(1.0, 0.75, 1.0);
        // Same shingles, one token changed -> different Blake3, close SimHash.
        let chunks = vec![
            create_test_chunk("the quick brown fox jumps over the lazy dog", 1),
            create_test_chunk("the quick brown fox jumps over the lazy dogs", 2),
        ];
        // Orthogonal embeddings so Stage 4 cannot fire even if enabled.
        let embeddings = vec![vec![1.0, 0.0, 0.0], vec![0.0, 1.0, 0.0]];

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
    async fn test_semantic_gate_requires_keyword_overlap() {
        // High cosine but disjoint keywords must NOT be merged (Stage 4 guard).
        let deduplicator = Deduplicator::with_thresholds(1.0, 1.0, 0.93);
        let chunks = vec![
            create_test_chunk("alpha beta gamma delta epsilon", 1),
            create_test_chunk("zeta eta theta iota kappa", 2),
        ];
        let embeddings = vec![vec![1.0, 0.0, 0.0], vec![1.0, 0.0, 0.0]];

        let result = deduplicator
            .deduplicate(&chunks, &embeddings)
            .await
            .unwrap();

        let info1 = result.get(&1).unwrap();
        assert!(
            info1.duplicate_of.is_none(),
            "disjoint-keyword chunks must not merge, got {:?}",
            info1
        );
    }

    #[test]
    fn test_keyword_overlap_and_simhash_hamming() {
        // Containment: short chunk fully inside a longer one -> 1.0.
        assert_eq!(
            Deduplicator::keyword_overlap("the quick brown fox", "the quick brown fox jumps over"),
            1.0
        );
        // Disjoint -> 0.0.
        assert_eq!(
            Deduplicator::keyword_overlap("alpha beta", "gamma delta"),
            0.0
        );
        // Empty -> 0.0.
        assert_eq!(Deduplicator::keyword_overlap("", "anything"), 0.0);
        // Hamming distance counts differing bits.
        assert_eq!(Deduplicator::simhash_hamming(0b1010, 0b1010), 0);
        assert_eq!(Deduplicator::simhash_hamming(0b1111, 0b0000), 4);
        assert_eq!(Deduplicator::simhash_hamming(0, u64::MAX), 64);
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

    #[test]
    fn test_find_duplicate_groups_is_deterministic() {
        // Multiple groups whose keys would sort differently from their insertion
        // order. Repeated calls must yield byte-identical ordering (group order,
        // file order within a group, keeper, and reclaimable totals).
        let deduplicator = Deduplicator::new();
        let chunks = vec![
            create_test_chunk("z", 1),
            create_test_chunk("z", 2),
            create_test_chunk("a", 3),
            create_test_chunk("a", 4),
            create_test_chunk("m", 5),
            create_test_chunk("m", 6),
            create_test_chunk("m", 7),
        ];

        let mut dedup_infos = std::collections::HashMap::new();
        // Originals (duplicate_of = None).
        for (idx, h) in [(0usize, "h1"), (2, "h2"), (4, "h3")] {
            dedup_infos.insert(
                idx,
                DedupInfo {
                    stage: DedupStage::Exact,
                    duplicate_of: None,
                    similarity: 1.0,
                    hash: Some(h.to_string()),
                    simhash64: Some(0),
                    minhash_signature: Some(vec![]),
                },
            );
        }
        // Duplicates pointing at their originals (inserted out of key order).
        for (idx, dup_of, h) in [
            (5usize, 4i64, "h3"),
            (1, 0, "h1"),
            (6, 4, "h3"),
            (3, 2, "h2"),
        ] {
            dedup_infos.insert(
                idx,
                DedupInfo {
                    stage: DedupStage::Exact,
                    duplicate_of: Some(dup_of),
                    similarity: 1.0,
                    hash: Some(h.to_string()),
                    simhash64: Some(0),
                    minhash_signature: Some(vec![]),
                },
            );
        }

        let g1 = deduplicator.find_duplicate_groups(&chunks, &dedup_infos);
        let g2 = deduplicator.find_duplicate_groups(&chunks, &dedup_infos);

        assert_eq!(g1.len(), 3);
        // Group order is sorted by group_id ("<stage>:<dup_of>").
        let ids1: Vec<&str> = g1.iter().map(|g| g.group_id.as_str()).collect();
        let ids2: Vec<&str> = g2.iter().map(|g| g.group_id.as_str()).collect();
        assert_eq!(ids1, ids2);
        let mut sorted_ids = ids1.clone();
        sorted_ids.sort();
        assert_eq!(ids1, sorted_ids);

        // File order within each group is ascending by file_id, keeper is the
        // original (dup_of), and reclaimable totals match across runs.
        for g in g1.iter().chain(g2.iter()) {
            let dup_of: i64 = g.group_id.split(':').nth(1).unwrap().parse().unwrap();
            assert_eq!(g.suggested_keeper, dup_of);
            assert!(g.files[0].is_keeper);
            assert_eq!(g.files[0].file_id, dup_of);
            let fids: Vec<i64> = g.files.iter().map(|f| f.file_id).collect();
            let mut sorted_fids = fids.clone();
            sorted_fids.sort();
            assert_eq!(fids, sorted_fids);
        }
        assert_eq!(g1[0].reclaimable_bytes, g2[0].reclaimable_bytes);
    }
}
