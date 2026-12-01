//! Benchmarks for FileMind ML pipeline

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use filemind_extract::{ChunkMetadata, ChunkType, DocumentChunk};
use filemind_ml::{
    clustering::Clusterer,
    deduplication::Deduplicator,
    embeddings::{Embedder, EmbeddingModel},
    MlPipeline,
};
use std::sync::Arc;
use tokio::runtime::Runtime;

fn bench_embedding_generation(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();

    // Create a test embedder (deterministic test mode)
    let embedder = rt
        .block_on(async { Embedder::new_test(filemind_core::models::ModelProfile::Lite).unwrap() });

    let mut group = c.benchmark_group("embedding_generation");

    for size in [1, 10, 100, 1000].iter() {
        group.throughput(Throughput::Elements(*size as u64));
        group.bench_with_input(BenchmarkId::from_parameter(size), size, |b, &size| {
            let texts: Vec<String> = (0..size)
                .map(|i| format!("Test document number {}", i))
                .collect();
            let text_refs: Vec<&str> = texts.iter().map(|s| s.as_str()).collect();

            b.iter_batched(
                || text_refs.clone(),
                |texts| {
                    rt.block_on(async { black_box(embedder.embed_batch(&texts).await.unwrap()) })
                },
                criterion::BatchSize::SmallInput,
            );
        });
    }

    group.finish();
}

fn bench_deduplication(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let deduplicator = Deduplicator::new();

    let mut group = c.benchmark_group("deduplication");

    for size in [10, 100, 1000, 5000].iter() {
        group.throughput(Throughput::Elements(*size as u64));
        group.bench_with_input(BenchmarkId::from_parameter(size), size, |b, &size| {
            // Create test chunks with some duplicates
            let chunks: Vec<DocumentChunk> = (0..size)
                .map(|i| {
                    let content = if i % 10 == 0 {
                        "This is a duplicate document".to_string()
                    } else {
                        format!("Unique document number {}", i)
                    };
                    DocumentChunk {
                        id: format!("chunk-{}", i),
                        text: content,
                        token_count: 10,
                        char_count: 20,
                        start_char: 0,
                        end_char: 20,
                        page_number: None,
                        section_path: vec![],
                        chunk_type: ChunkType::Paragraph,
                        metadata: ChunkMetadata::default(),
                    }
                })
                .collect();

            // Generate fake embeddings
            let embeddings: Vec<Vec<f32>> = (0..size)
                .map(|i| {
                    let mut v = vec![0.0; 384];
                    v[i % 384] = 1.0;
                    v
                })
                .collect();

            b.iter_batched(
                || (chunks.clone(), embeddings.clone()),
                |(chunks, embeddings)| {
                    rt.block_on(async {
                        black_box(
                            deduplicator
                                .deduplicate(&chunks, &embeddings)
                                .await
                                .unwrap(),
                        )
                    })
                },
                criterion::BatchSize::SmallInput,
            );
        });
    }

    group.finish();
}

fn bench_clustering(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let clusterer = Clusterer::new();

    let mut group = c.benchmark_group("clustering");

    for size in [10, 100, 500, 1000].iter() {
        group.throughput(Throughput::Elements(*size as u64));
        group.bench_with_input(BenchmarkId::from_parameter(size), size, |b, &size| {
            // Generate fake embeddings
            let embeddings: Vec<Vec<f32>> = (0..size)
                .map(|i| {
                    let mut v = vec![0.0; 384];
                    // Create some cluster structure
                    v[(i / 10) % 384] = 1.0;
                    v
                })
                .collect();

            b.iter_batched(
                || embeddings.clone(),
                |embeddings| {
                    rt.block_on(async {
                        black_box(clusterer.get_labels(&embeddings).await.unwrap())
                    })
                },
                criterion::BatchSize::SmallInput,
            );
        });
    }

    group.finish();
}

fn bench_full_pipeline(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();

    let pipeline = rt.block_on(async {
        let embedder =
            Arc::new(Embedder::new_test(filemind_core::models::ModelProfile::Lite).unwrap());
        MlPipeline::new(embedder)
    });

    let mut group = c.benchmark_group("full_pipeline");

    for size in [10, 50, 100].iter() {
        group.throughput(Throughput::Elements(*size as u64));
        group.bench_with_input(BenchmarkId::from_parameter(size), size, |b, &size| {
            let chunks: Vec<DocumentChunk> = (0..size)
                .map(|i| DocumentChunk {
                    id: format!("chunk-{}", i),
                    text: format!("Document {} with some content for processing", i),
                    token_count: 10,
                    char_count: 50,
                    start_char: 0,
                    end_char: 50,
                    page_number: None,
                    section_path: vec![],
                    chunk_type: ChunkType::Paragraph,
                    metadata: ChunkMetadata {
                        language: Some("rust".to_string()),
                        ..Default::default()
                    },
                })
                .collect();

            b.iter_batched(
                || chunks.clone(),
                |chunks| {
                    rt.block_on(async {
                        black_box(pipeline.process_chunks(&chunks).await.unwrap())
                    })
                },
                criterion::BatchSize::SmallInput,
            );
        });
    }

    group.finish();
}

criterion_group!(
    benches,
    bench_embedding_generation,
    bench_deduplication,
    bench_clustering,
    bench_full_pipeline
);
criterion_main!(benches);
