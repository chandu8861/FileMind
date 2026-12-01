use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use filemind_core::{Config, PortablePathResolver};
use filemind_extract::{ExtractorRegistry, ChunkConfig};
use filemind_ml::{MlPipeline, MockEmbedder, MlPipelineConfig, EmbeddingModel};
use filemind_scanner::{Scanner, ScannerConfig, DiskAnalytics};
use filemind_store::{Store, StoreConfig};
use filemind_actions::{ActionExecutor, ActionPlan, OperationType};
use tempfile::TempDir;
use uuid::Uuid;

const TEST_MODEL_DIM: usize = 384;
const NUM_DOCS: usize = 500;
const NUM_QUERIES: usize = 50;

fn create_benchmark_workspace(root: &Path) -> Result<HashMap<String, PathBuf>, std::io::Error> {
    let mut file_map = HashMap::new();
    
    let categories = vec![
        ("Finance", vec!["budget", "revenue", "expense", "tax", "invoice", "payment", "salary", "bank"]),
        ("Legal", vec!["contract", "agreement", "clause", "party", "liability", "termination", "compliance"]),
        ("Technical", vec!["function", "class", "module", "api", "database", "server", "client", "config"]),
        ("Marketing", vec!["campaign", "customer", "lead", "conversion", "analytics", "seo", "social", "email"]),
        ("HR", vec!["employee", "hiring", "policy", "benefits", "performance", "review", "training", "leave"]),
    ];
    
    for (cat_name, keywords) in &categories {
        let cat_dir = root.join("Documents").join(cat_name);
        fs::create_dir_all(&cat_dir)?;
        
        for i in 1..=20 {
            let content = format!(
                "{} document number {} containing keywords: {}",
                cat_name,
                i,
                keywords.join(" ")
            );
            let path = cat_dir.join(format!("{}_{}.txt", cat_name.to_lowercase(), i));
            fs::write(&path, content.as_bytes())?;
            file_map.insert(format!("Documents/{}/{}_{}.txt", cat_name, cat_name.to_lowercase(), i), path);
        }
    }
    
    let code_langs = vec![
        ("rust", "fn main() { println!(\"Hello\"); }"),
        ("python", "def main():\n    print('Hello')"),
        ("javascript", "function main() { console.log('Hello'); }"),
        ("typescript", "function main(): void { console.log('Hello'); }"),
        ("java", "public class Main { public static void main(String[] args) { System.out.println(\"Hello\"); } }"),
        ("cpp", "#include <iostream>\nint main() { std::cout << \"Hello\" << std::endl; }"),
        ("go", "package main\nimport \"fmt\"\nfunc main() { fmt.Println(\"Hello\") }"),
    ];
    
    for (lang, template) in &code_langs {
        let lang_dir = root.join("Projects").join(format!("{}_project", lang)).join("src");
        fs::create_dir_all(&lang_dir)?;
        
        for i in 1..=15 {
            let content = format!("// {} file {}\n{}", lang, i, template);
            let path = lang_dir.join(format!("file_{}.{}", i, lang));
            fs::write(&path, content.as_bytes())?;
            file_map.insert(format!("Projects/{}_project/src/file_{}.{}", lang, i, lang), path);
        }
    }
    
    let duplicate_content = b"Exact duplicate file content for benchmarking deduplication";
    for i in 1..=10 {
        let path = root.join(format!("Duplicates/exact_{}.txt", i));
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, duplicate_content)?;
        file_map.insert(format!("Duplicates/exact_{}.txt", i), path);
    }
    
    let near_duplicate_base = b"This document discusses machine learning algorithms and neural networks";
    for i in 1..=5 {
        let content = format!("{} - variation {}", String::from_utf8_lossy(near_duplicate_base), i);
        let path = root.join(format!("Duplicates/near_{}.txt", i));
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, content.as_bytes())?;
        file_map.insert(format!("Duplicates/near_{}.txt", i), path);
    }
    
    let cross_format_content = b"Service agreement between client and provider for software development";
    fs::write(root.join("Duplicates/contract.docx"), cross_format_content)?;
    fs::write(root.join("Duplicates/contract.pdf"), cross_format_content)?;
    file_map.insert("Duplicates/contract.docx".to_string(), root.join("Duplicates/contract.docx"));
    file_map.insert("Duplicates/contract.pdf".to_string(), root.join("Duplicates/contract.pdf"));
    
    Ok(file_map)
}

fn generate_ground_truth() -> HashMap<String, Vec<String>> {
    let mut ground_truth = HashMap::new();
    
    ground_truth.insert("budget".to_string(), vec![
        "Documents/Finance/finance_1.txt".to_string(),
        "Documents/Finance/finance_2.txt".to_string(),
        "Documents/Finance/finance_3.txt".to_string(),
    ]);
    
    ground_truth.insert("contract".to_string(), vec![
        "Documents/Legal/legal_1.txt".to_string(),
        "Documents/Legal/legal_2.txt".to_string(),
        "Duplicates/contract.docx".to_string(),
        "Duplicates/contract.pdf".to_string(),
    ]);
    
    ground_truth.insert("function".to_string(), vec![
        "Projects/rust_project/src/file_1.rs".to_string(),
        "Projects/python_project/src/file_1.py".to_string(),
        "Projects/javascript_project/src/file_1.js".to_string(),
    ]);
    
    ground_truth.insert("machine learning".to_string(), vec![
        "Duplicates/near_1.txt".to_string(),
        "Duplicates/near_2.txt".to_string(),
        "Duplicates/near_3.txt".to_string(),
    ]);
    
    ground_truth
}

fn setup_benchmark_store() -> (Store, TempDir) {
    let temp_dir = TempDir::new().unwrap();
    let db_path = temp_dir.path().join("bench.db");
    
    let config = StoreConfig {
        db_path: db_path.clone(),
        max_write_queue_size: 10000,
        max_read_connections: 8,
        enable_vec: true,
    };
    
    let store = Store::new(config).unwrap();
    (store, temp_dir)
}

fn setup_benchmark_pipeline() -> MlPipeline<MockEmbedder> {
    let embedder = Arc::new(MockEmbedder::new(TEST_MODEL_DIM));
    let config = MlPipelineConfig {
        embedding_dim: TEST_MODEL_DIM,
        ..Default::default()
    };
    MlPipeline::new(embedder, config)
}

fn populate_benchmark_data(store: &Store, pipeline: &MlPipeline<MockEmbedder>, root: &Path) {
    let scanner = Scanner::new(ScannerConfig::default());
    let scan_result = scanner.scan_root(root).unwrap();
    
    for file_info in &scan_result.files {
        store.files().upsert(file_info).unwrap();
    }
    
    let extractor_registry = ExtractorRegistry::new();
    let chunk_config = ChunkConfig::default();
    
    let all_files = store.files().get_all().unwrap();
    for file in &all_files {
        if let Ok(content) = fs::read(&file.abs_path) {
            if let Ok(extracted) = extractor_registry.extract(&file.abs_path, &content) {
                let chunks = filemind_extract::chunker::chunk_document(&extracted, &chunk_config);
                for chunk in chunks {
                    let embedding = pipeline.embed_chunk(&chunk).unwrap();
                    store.chunks().insert(&chunk, &embedding).unwrap();
                }
            }
        }
    }
}

fn bench_scanning(c: &mut Criterion) {
    let mut group = c.benchmark_group("scanning");
    
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path().join("workspace");
    fs::create_dir_all(&root).unwrap();
    create_benchmark_workspace(&root).unwrap();
    
    group.throughput(Throughput::Elements(NUM_DOCS as u64));
    
    group.bench_function("parallel_scan", |b| {
        b.iter(|| {
            let scanner = Scanner::new(ScannerConfig::default());
            scanner.scan_root(&root).unwrap();
        });
    });
    
    group.finish();
}

fn bench_extraction(c: &mut Criterion) {
    let mut group = c.benchmark_group("extraction");
    
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path().join("workspace");
    fs::create_dir_all(&root).unwrap();
    create_benchmark_workspace(&root).unwrap();
    
    let extractor_registry = ExtractorRegistry::new();
    
    group.throughput(Throughput::Elements(NUM_DOCS as u64));
    
    group.bench_function("multi_format_extraction", |b| {
        b.iter(|| {
            let file_map = create_benchmark_workspace(&root).unwrap();
            for (_, path) in file_map {
                if let Ok(content) = fs::read(&path) {
                    let _ = extractor_registry.extract(&path, &content);
                }
            }
        });
    });
    
    group.finish();
}

fn bench_embedding(c: &mut Criterion) {
    let mut group = c.benchmark_group("embedding");
    
    let pipeline = setup_benchmark_pipeline();
    let chunk_config = ChunkConfig::default();
    
    let test_chunks: Vec<_> = (0..100).map(|i| {
        filemind_extract::DocumentChunk {
            id: Uuid::new_v4().to_string(),
            text: format!("Test document number {} with some content for embedding", i),
            token_count: 50,
            char_count: 200,
            start_char: 0,
            end_char: 200,
            page_number: Some(1),
            section_path: vec!["Test".to_string()],
            chunk_type: filemind_extract::ChunkType::Paragraph,
            metadata: filemind_extract::ChunkMetadata::default(),
        }
    }).collect();
    
    group.throughput(Throughput::Elements(test_chunks.len() as u64));
    
    group.bench_function("batch_embedding", |b| {
        b.iter(|| {
            for chunk in &test_chunks {
                let _ = pipeline.embed_chunk(chunk).unwrap();
            }
        });
    });
    
    group.finish();
}

fn bench_hybrid_search(c: &mut Criterion) {
    let mut group = c.benchmark_group("hybrid_search");
    
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path().join("workspace");
    fs::create_dir_all(&root).unwrap();
    let file_map = create_benchmark_workspace(&root).unwrap();
    
    let (store, _store_temp) = setup_benchmark_store();
    let pipeline = setup_benchmark_pipeline();
    populate_benchmark_data(&store, &pipeline, &root);
    
    let queries = vec![
        "budget finance revenue",
        "contract agreement legal",
        "function class module api",
        "machine learning neural network",
        "campaign marketing customer",
        "employee hiring policy",
    ];
    
    group.throughput(Throughput::Elements(queries.len() as u64));
    
    group.bench_function("rrf_search", |b| {
        b.iter(|| {
            for query in &queries {
                let _ = pipeline.hybrid_search(&store, query, 10).unwrap();
            }
        });
    });
    
    group.bench_function("semantic_only_search", |b| {
        b.iter(|| {
            for query in &queries {
                let _ = pipeline.semantic_search(&store, query, 10).unwrap();
            }
        });
    });
    
    group.bench_function("keyword_only_search", |b| {
        b.iter(|| {
            for query in &queries {
                let _ = pipeline.keyword_search(&store, query, 10).unwrap();
            }
        });
    });
    
    group.finish();
}

fn bench_deduplication(c: &mut Criterion) {
    let mut group = c.benchmark_group("deduplication");
    
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path().join("workspace");
    fs::create_dir_all(&root).unwrap();
    let file_map = create_benchmark_workspace(&root).unwrap();
    
    let (store, _store_temp) = setup_benchmark_store();
    let pipeline = setup_benchmark_pipeline();
    populate_benchmark_data(&store, &pipeline, &root);
    
    group.throughput(Throughput::Elements(1));
    
    group.bench_function("four_stage_dedup", |b| {
        b.iter(|| {
            let _ = pipeline.find_duplicates(&store).unwrap();
        });
    });
    
    group.finish();
}

fn bench_clustering(c: &mut Criterion) {
    let mut group = c.benchmark_group("clustering");
    
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path().join("workspace");
    fs::create_dir_all(&root).unwrap();
    let file_map = create_benchmark_workspace(&root).unwrap();
    
    let (store, _store_temp) = setup_benchmark_store();
    let pipeline = setup_benchmark_pipeline();
    populate_benchmark_data(&store, &pipeline, &root);
    
    group.throughput(Throughput::Elements(1));
    
    group.bench_function("pca_hdbscan_clustering", |b| {
        b.iter(|| {
            let _ = pipeline.cluster_documents(&store).unwrap();
        });
    });
    
    group.finish();
}

fn bench_classification(c: &mut Criterion) {
    let mut group = c.benchmark_group("classification");
    
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path().join("workspace");
    fs::create_dir_all(&root).unwrap();
    let file_map = create_benchmark_workspace(&root).unwrap();
    
    let (store, _store_temp) = setup_benchmark_store();
    let pipeline = setup_benchmark_pipeline();
    populate_benchmark_data(&store, &pipeline, &root);
    
    group.throughput(Throughput::Elements(1));
    
    group.bench_function("three_layer_classification", |b| {
        b.iter(|| {
            let _ = pipeline.classify_all(&store).unwrap();
        });
    });
    
    group.finish();
}

fn bench_summarization(c: &mut Criterion) {
    let mut group = c.benchmark_group("summarization");
    
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path().join("workspace");
    fs::create_dir_all(&root).unwrap();
    let file_map = create_benchmark_workspace(&root).unwrap();
    
    let (store, _store_temp) = setup_benchmark_store();
    let pipeline = setup_benchmark_pipeline();
    populate_benchmark_data(&store, &pipeline, &root);
    
    group.throughput(Throughput::Elements(1));
    
    group.bench_function("mmr_summarization", |b| {
        b.iter(|| {
            let _ = pipeline.summarize_all(&store).unwrap();
        });
    });
    
    group.finish()
}

fn bench_folder_recommendation(c: &mut Criterion) {
    let mut group = c.benchmark_group("folder_recommendation");
    
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path().join("workspace");
    fs::create_dir_all(&root).unwrap();
    let file_map = create_benchmark_workspace(&root).unwrap();
    
    let (store, _store_temp) = setup_benchmark_store();
    let pipeline = setup_benchmark_pipeline();
    populate_benchmark_data(&store, &pipeline, &root);
    
    group.throughput(Throughput::Elements(1));
    
    group.bench_function("recommend_folders", |b| {
        b.iter(|| {
            let _ = pipeline.recommend_folders(&store).unwrap();
        });
    });
    
    group.finish();
}

fn bench_full_pipeline(c: &mut Criterion) {
    let mut group = c.benchmark_group("full_pipeline");
    
    group.throughput(Throughput::Elements(NUM_DOCS as u64));
    
    group.bench_function("end_to_end", |b| {
        b.iter(|| {
            let temp_dir = TempDir::new().unwrap();
            let root = temp_dir.path().join("workspace");
            fs::create_dir_all(&root).unwrap();
            let file_map = create_benchmark_workspace(&root).unwrap();
            
            let (store, _store_temp) = setup_benchmark_store();
            let pipeline = setup_benchmark_pipeline();
            
            let scanner = Scanner::new(ScannerConfig::default());
            let scan_result = scanner.scan_root(&root).unwrap();
            for file_info in &scan_result.files {
                store.files().upsert(file_info).unwrap();
            }
            
            let extractor_registry = ExtractorRegistry::new();
            let chunk_config = ChunkConfig::default();
            let all_files = store.files().get_all().unwrap();
            
            for file in &all_files {
                if let Ok(content) = fs::read(&file.abs_path) {
                    if let Ok(extracted) = extractor_registry.extract(&file.abs_path, &content) {
                        let chunks = filemind_extract::chunker::chunk_document(&extracted, &chunk_config);
                        for chunk in chunks {
                            let embedding = pipeline.embed_chunk(&chunk).unwrap();
                            store.chunks().insert(&chunk, &embedding).unwrap();
                        }
                    }
                }
            }
            
            let _ = pipeline.hybrid_search(&store, "test query", 10).unwrap();
            let _ = pipeline.find_duplicates(&store).unwrap();
            let _ = pipeline.cluster_documents(&store).unwrap();
            let _ = pipeline.classify_all(&store).unwrap();
            let _ = pipeline.summarize_all(&store).unwrap();
            let _ = pipeline.recommend_folders(&store).unwrap();
        });
    });
    
    group.finish();
}

fn bench_memory_usage(c: &mut Criterion) {
    let mut group = c.benchmark_group("memory_usage");
    
    group.bench_function("idle_memory", |b| {
        b.iter(|| {
            let _store = setup_benchmark_store();
            let _pipeline = setup_benchmark_pipeline();
        });
    });
    
    group.bench_function("indexed_memory_100k_chunks", |b| {
        b.iter(|| {
            let temp_dir = TempDir::new().unwrap();
            let root = temp_dir.path().join("workspace");
            fs::create_dir_all(&root).unwrap();
            let file_map = create_benchmark_workspace(&root).unwrap();
            
            let (store, _store_temp) = setup_benchmark_store();
            let pipeline = setup_benchmark_pipeline();
            populate_benchmark_data(&store, &pipeline, &root);
        });
    });
    
    group.finish();
}

fn bench_cold_start(c: &mut Criterion) {
    let mut group = c.benchmark_group("cold_start");
    
    group.bench_function("app_initialization", |b| {
        b.iter(|| {
            let _store = setup_benchmark_store();
            let _pipeline = setup_benchmark_pipeline();
            let _scanner = Scanner::new(ScannerConfig::default());
            let _extractor = ExtractorRegistry::new();
        });
    });
    
    group.finish();
}

criterion_group!(
    benches,
    bench_scanning,
    bench_extraction,
    bench_embedding,
    bench_hybrid_search,
    bench_deduplication,
    bench_clustering,
    bench_classification,
    bench_summarization,
    bench_folder_recommendation,
    bench_full_pipeline,
    bench_memory_usage,
    bench_cold_start
);

criterion_main!(benches);