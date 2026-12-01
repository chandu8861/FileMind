//! Snapshot tests for ML pipeline outputs
//!
//! These tests verify that the ML pipeline produces consistent outputs
//! across runs. Snapshots are stored in the snapshots/ directory.

use filemind_extract::{ChunkMetadata, ChunkType, DocumentChunk};
use filemind_ml::{
    embeddings::{Embedder, EmbeddingModel},
    MlPipeline,
};
use insta::assert_json_snapshot;
use std::sync::Arc;
use tokio::runtime::Runtime;

fn create_test_chunks() -> Vec<DocumentChunk> {
    vec![
        DocumentChunk {
            id: "chunk-1".to_string(),
            text: "fn main() { println!(\"Hello, world!\"); }".to_string(),
            token_count: 10,
            char_count: 40,
            start_char: 0,
            end_char: 40,
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Function,
            metadata: ChunkMetadata {
                language: Some("rust".to_string()),
                function_name: Some("main".to_string()),
                ..Default::default()
            },
        },
        DocumentChunk {
            id: "chunk-2".to_string(),
            text: "struct Config { pub port: u16, pub host: String }".to_string(),
            token_count: 12,
            char_count: 45,
            start_char: 41,
            end_char: 85,
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Struct,
            metadata: ChunkMetadata {
                language: Some("rust".to_string()),
                ..Default::default()
            },
        },
        DocumentChunk {
            id: "chunk-3".to_string(),
            text: "def hello_world():\n    print('Hello, world!')".to_string(),
            token_count: 12,
            char_count: 45,
            start_char: 0,
            end_char: 45,
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Function,
            metadata: ChunkMetadata {
                language: Some("python".to_string()),
                function_name: Some("hello_world".to_string()),
                ..Default::default()
            },
        },
        DocumentChunk {
            id: "chunk-4".to_string(),
            text: "class Config:\n    def __init__(self, port: int, host: str):\n        self.port = port\n        self.host = host".to_string(),
            token_count: 25,
            char_count: 85,
            start_char: 46,
            end_char: 130,
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Class,
            metadata: ChunkMetadata {
                language: Some("python".to_string()),
                class_name: Some("Config".to_string()),
                ..Default::default()
            },
        },
        DocumentChunk {
            id: "chunk-5".to_string(),
            text: "This is a plain text document with some content.".to_string(),
            token_count: 10,
            char_count: 48,
            start_char: 0,
            end_char: 48,
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Paragraph,
            metadata: ChunkMetadata::default(),
        },
    ]
}

#[test]
fn snapshot_pipeline_output() {
    let rt = Runtime::new().unwrap();

    let pipeline = rt.block_on(async {
        let embedder =
            Arc::new(Embedder::new_test(filemind_core::models::ModelProfile::Lite).unwrap());
        MlPipeline::new(embedder)
    });

    let chunks = create_test_chunks();
    let processed = rt.block_on(pipeline.process_chunks(&chunks)).unwrap();

    // Convert to serializable format for snapshot
    let snapshot_data: Vec<serde_json::Value> = processed
        .iter()
        .map(|p| {
            let mut keywords = p.keywords.clone();
            keywords.sort();
            serde_json::json!({
                "id": p.chunk.id,
                "language": p.chunk.metadata.language,
                "function_name": p.chunk.metadata.function_name,
                "class_name": p.chunk.metadata.class_name,
                "category": p.category.map(|c| format!("{:?}", c)),
                "category_confidence": p.category_confidence,
                "cluster_id": p.cluster_id,
                "dedup_info": {
                    "stage": format!("{:?}", p.dedup_info.stage),
                    "duplicate_of": p.dedup_info.duplicate_of,
                    "similarity": p.dedup_info.similarity,
                },
                "summary": p.summary,
                "keywords": keywords,
            })
        })
        .collect();

    assert_json_snapshot!("pipeline_output", snapshot_data);
}

#[test]
fn snapshot_embedding_deterministic() {
    let rt = Runtime::new().unwrap();

    let embedder = rt
        .block_on(async { Embedder::new_test(filemind_core::models::ModelProfile::Lite).unwrap() });

    let texts = vec![
        "Hello, world!",
        "This is a test document.",
        "Another piece of text for embedding.",
    ];

    let embeddings = rt.block_on(embedder.embed_batch(&texts)).unwrap();

    // Verify embeddings are deterministic (same input -> same output)
    let embeddings2 = rt.block_on(embedder.embed_batch(&texts)).unwrap();
    assert_eq!(embeddings, embeddings2);

    // Snapshot the embedding values
    let snapshot_data: Vec<Vec<f32>> = embeddings
        .iter()
        .map(|e| e.iter().map(|&x| (x * 10000.0).round() / 10000.0).collect())
        .collect();
    assert_json_snapshot!("embeddings_deterministic", snapshot_data);
}

#[test]
fn snapshot_deduplication() {
    let rt = Runtime::new().unwrap();
    let deduplicator = filemind_ml::deduplication::Deduplicator::new();

    let chunks = vec![
        DocumentChunk {
            id: "chunk-1".to_string(),
            text: "Duplicate content".to_string(),
            token_count: 5,
            char_count: 17,
            start_char: 0,
            end_char: 17,
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Paragraph,
            metadata: ChunkMetadata::default(),
        },
        DocumentChunk {
            id: "chunk-2".to_string(),
            text: "Duplicate content".to_string(),
            token_count: 5,
            char_count: 17,
            start_char: 0,
            end_char: 17,
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Paragraph,
            metadata: ChunkMetadata::default(),
        },
        DocumentChunk {
            id: "chunk-3".to_string(),
            text: "Unique content".to_string(),
            token_count: 4,
            char_count: 14,
            start_char: 0,
            end_char: 14,
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Paragraph,
            metadata: ChunkMetadata::default(),
        },
    ];

    // Embeddings where first two are identical
    let embeddings = vec![
        vec![1.0, 0.0, 0.0],
        vec![1.0, 0.0, 0.0],
        vec![0.0, 1.0, 0.0],
    ];

    let dedup_infos = rt
        .block_on(deduplicator.deduplicate(&chunks, &embeddings))
        .unwrap();

    let snapshot_data: Vec<serde_json::Value> = chunks
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let info = dedup_infos.get(&i).cloned().unwrap_or_default();
            serde_json::json!({
                "id": c.id,
                "text": c.text,
                "stage": format!("{:?}", info.stage),
                "duplicate_of": info.duplicate_of,
                "similarity": info.similarity,
            })
        })
        .collect();

    assert_json_snapshot!("deduplication", snapshot_data);
}

#[test]
fn snapshot_clustering() {
    let rt = Runtime::new().unwrap();
    // Use with_params to set min_cluster_size=1 for this test
    let clusterer = filemind_ml::clustering::Clusterer::with_params(
        filemind_ml::clustering::ClusteringAlgorithm::KMeans,
        1,       // min_cluster_size
        1,       // min_samples
        Some(3), // max_clusters
    )
    .with_seed(42);

    // Create embeddings with clear cluster structure
    let embeddings = vec![
        // Cluster 0
        vec![1.0, 0.0, 0.0, 0.0],
        vec![0.9, 0.1, 0.0, 0.0],
        vec![0.8, 0.2, 0.0, 0.0],
        // Cluster 1
        vec![0.0, 1.0, 0.0, 0.0],
        vec![0.1, 0.9, 0.0, 0.0],
        // Cluster 2 (noise)
        vec![0.0, 0.0, 1.0, 0.0],
    ];

    let labels = rt.block_on(clusterer.get_labels(&embeddings)).unwrap();

    let snapshot_data: Vec<serde_json::Value> = embeddings
        .iter()
        .enumerate()
        .map(|(i, e)| {
            serde_json::json!({
                "index": i,
                "embedding": e,
                "cluster_id": labels[i],
            })
        })
        .collect();

    assert_json_snapshot!("clustering", snapshot_data);
}
