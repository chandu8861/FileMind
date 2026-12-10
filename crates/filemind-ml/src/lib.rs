//! FileMind ML - Edge ML engine with ONNX Runtime, deduplication, clustering, classification, summarization

pub mod classification;
pub mod clustering;
pub mod deduplication;
pub mod embeddings;
pub mod models;
pub mod summarization;
pub mod tokenizer;

// Re-export for testing
#[cfg(test)]
pub use embeddings::MockEmbedder;

use filemind_core::{models::FileCategory, Result};
use filemind_extract::DocumentChunk;
use std::sync::Arc;

/// Main ML pipeline interface
pub struct MlPipeline<E: embeddings::EmbeddingModel + ?Sized> {
    pub embedder: Arc<E>,
    pub deduplicator: deduplication::Deduplicator,
    pub clusterer: clustering::Clusterer,
    pub classifier: classification::Classifier,
    pub summarizer: summarization::Summarizer,
}

impl<E: embeddings::EmbeddingModel + ?Sized> MlPipeline<E> {
    /// Create a new ML pipeline with the given embedder
    pub fn new(embedder: Arc<E>) -> Self {
        let deduplicator = deduplication::Deduplicator::new();
        let clusterer = clustering::Clusterer::new();
        let classifier = classification::Classifier::new();
        let summarizer = summarization::Summarizer::new();

        Self {
            embedder,
            deduplicator,
            clusterer,
            classifier,
            summarizer,
        }
    }

    /// Create a new ML pipeline with the given configuration (uses default Embedder)
    #[cfg(feature = "ort-runtime")]
    pub async fn new_with_config(
        config: &filemind_core::config::ModelConfig,
    ) -> Result<MlPipeline<embeddings::Embedder>> {
        let embedder = Arc::new(embeddings::Embedder::new(config).await?);
        Ok(MlPipeline::new(embedder))
    }

    /// Create a new ML pipeline for testing with a mock embedder
    #[cfg(not(feature = "ort-runtime"))]
    pub fn new_test(embedder: Arc<E>) -> Self {
        Self::new(embedder)
    }

    /// Process chunks: embed, deduplicate, cluster, classify, summarize
    pub async fn process_chunks(&self, chunks: &[DocumentChunk]) -> Result<Vec<ProcessedChunk>> {
        if chunks.is_empty() {
            return Ok(Vec::new());
        }

        // Step 1: Generate embeddings
        let embeddings = self.embedder.embed_chunks(chunks).await?;

        // Step 2: Deduplication
        let dedup_infos = self.deduplicator.deduplicate(chunks, &embeddings).await?;

        // Step 3: Clustering
        let cluster_labels = self.clusterer.get_labels(&embeddings).await?;

        // Step 3b: Generate cluster labels using c-TF-IDF + KeyBERT
        let cluster_label_map = self
            .clusterer
            .label_clusters(chunks, &cluster_labels)?
            .into_iter()
            .map(|cl| (cl.cluster_id, cl.label))
            .collect::<std::collections::HashMap<_, _>>();

        // Step 4: Classification
        let (categories, confidences) = self
            .classifier
            .classify_chunks(chunks, Some(&embeddings))
            .await?;

        // Step 5: Summarization
        let (summaries, keywords_list) = self.summarizer.summarize_chunks(chunks).await?;

        // Combine into ProcessedChunk
        let mut processed = Vec::with_capacity(chunks.len());
        for (idx, chunk) in chunks.iter().enumerate() {
            let cluster_id = cluster_labels[idx];
            processed.push(ProcessedChunk {
                chunk: chunk.clone(),
                embedding: embeddings[idx].clone(),
                dedup_info: dedup_infos.get(&idx).cloned().unwrap_or_default(),
                cluster_id: if cluster_id >= 0 {
                    Some(cluster_id as i64)
                } else {
                    None
                },
                cluster_label: if cluster_id >= 0 {
                    cluster_label_map.get(&cluster_id).cloned()
                } else {
                    None
                },
                category: categories.get(&idx).cloned(),
                category_confidence: confidences.get(&idx).copied(),
                summary: summaries.get(&idx).cloned(),
                keywords: keywords_list.get(&idx).cloned().unwrap_or_default(),
            });
        }

        Ok(processed)
    }

    /// Process new chunks incrementally using existing cluster centroids
    /// Returns (processed chunks, updated centroids, re_cluster_needed)
    pub async fn incremental_process_chunks(
        &self,
        new_chunks: &[DocumentChunk],
        existing_centroids: &[Vec<f32>],
        existing_labels: &[i32],
    ) -> Result<(Vec<ProcessedChunk>, Vec<Vec<f32>>, bool)> {
        if new_chunks.is_empty() {
            return Ok((Vec::new(), existing_centroids.to_vec(), false));
        }

        // Step 1: Generate embeddings for new chunks
        let new_embeddings = self.embedder.embed_chunks(new_chunks).await?;

        // Step 2: Deduplication
        let dedup_infos = self
            .deduplicator
            .deduplicate(new_chunks, &new_embeddings)
            .await?;

        // Step 3: Incremental clustering
        let (cluster_labels, updated_centroids, re_cluster_needed) = self
            .clusterer
            .incremental_assign(&new_embeddings, existing_centroids, existing_labels)?;

        // Step 3b: Generate cluster labels using c-TF-IDF + KeyBERT for new chunks
        let cluster_label_map = self
            .clusterer
            .label_clusters(new_chunks, &cluster_labels)?
            .into_iter()
            .map(|cl| (cl.cluster_id, cl.label))
            .collect::<std::collections::HashMap<_, _>>();

        // Step 4: Classification
        let (categories, confidences) = self
            .classifier
            .classify_chunks(new_chunks, Some(&new_embeddings))
            .await?;

        // Step 5: Summarization
        let (summaries, keywords_list) = self.summarizer.summarize_chunks(new_chunks).await?;

        // Combine into ProcessedChunk
        let mut processed = Vec::with_capacity(new_chunks.len());
        for (idx, chunk) in new_chunks.iter().enumerate() {
            let cluster_id = cluster_labels[idx];
            processed.push(ProcessedChunk {
                chunk: chunk.clone(),
                embedding: new_embeddings[idx].clone(),
                dedup_info: dedup_infos.get(&idx).cloned().unwrap_or_default(),
                cluster_id: if cluster_id >= 0 {
                    Some(cluster_id as i64)
                } else {
                    None
                },
                cluster_label: if cluster_id >= 0 {
                    cluster_label_map.get(&cluster_id).cloned()
                } else {
                    None
                },
                category: categories.get(&idx).cloned(),
                category_confidence: confidences.get(&idx).copied(),
                summary: summaries.get(&idx).cloned(),
                keywords: keywords_list.get(&idx).cloned().unwrap_or_default(),
            });
        }

        Ok((processed, updated_centroids, re_cluster_needed))
    }

    /// Compute centroids from embeddings and labels (for initial clustering)
    pub fn compute_centroids(
        &self,
        embeddings: &[Vec<f32>],
        labels: &[i32],
    ) -> Result<Vec<Vec<f32>>> {
        self.clusterer.compute_centroids(embeddings, labels)
    }

    /// Check if incremental clustering should trigger a full re-cluster
    pub fn should_recluster(&self, total_items: usize, unclustered_items: usize) -> bool {
        self.clusterer
            .should_recluster(total_items, unclustered_items)
    }

    /// Embed a single text
    pub async fn embed_text(&self, text: &str) -> Result<Vec<f32>> {
        self.embedder.embed_text(text).await
    }

    /// Embed multiple texts in batch
    pub async fn embed_batch(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        self.embedder.embed_batch(texts).await
    }
}

impl MlPipeline<embeddings::Embedder> {
    /// Runtime health of the concrete production embedder.
    pub fn engine_status(&self) -> embeddings::EngineStatus {
        self.embedder.status()
    }
}

/// Processed chunk with all ML annotations
#[derive(Debug, Clone)]
pub struct ProcessedChunk {
    pub chunk: DocumentChunk,
    pub embedding: Vec<f32>,
    pub dedup_info: deduplication::DedupInfo,
    pub cluster_id: Option<i64>,
    pub cluster_label: Option<String>,
    pub category: Option<FileCategory>,
    pub category_confidence: Option<f32>,
    pub summary: Option<String>,
    pub keywords: Vec<String>,
}

/// Initialize ML subsystem (for testing)
pub fn init_ml() -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ml_init() {
        assert!(init_ml().is_ok());
    }
}
