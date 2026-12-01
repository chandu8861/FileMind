use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;
use filemind_core::{Config, PortablePathResolver, FileCategory};
use filemind_store::{Store, StoreConfig};
use filemind_scanner::{Scanner, ScannerConfig, DiskAnalytics};
use filemind_extract::{ExtractorRegistry, ExtractedContent, ChunkConfig};
use filemind_ml::{MlPipeline, MockEmbedder, EmbeddingModel, MlPipelineConfig};
use filemind_actions::{ActionExecutor, ActionPlan, OperationType};

const TEST_MODEL_DIM: usize = 384;

fn create_test_workspace(root: &Path) -> Result<HashMap<String, PathBuf>, std::io::Error> {
    let mut file_map = HashMap::new();
    
    let dirs = [
        "Documents/Work",
        "Documents/Personal",
        "Projects/rust_project/src",
        "Projects/python_project/src",
        "Downloads",
        "Pictures",
        "Videos",
        "Music",
    ];
    
    for dir in &dirs {
        fs::create_dir_all(root.join(dir))?;
    }
    
    let test_files = vec![
        ("Documents/Work/report.pdf", b"Quarterly financial report with revenue and expenses"),
        ("Documents/Work/budget.xlsx", b"Budget spreadsheet with department allocations"),
        ("Documents/Work/presentation.pptx", b"Q4 presentation slides with charts and metrics"),
        ("Documents/Personal/notes.txt", b"Personal notes about daily tasks and reminders"),
        ("Documents/Personal/resume.docx", b"Professional resume with experience and skills"),
        ("Projects/rust_project/src/main.rs", b"fn main() { println!(\"Hello, world!\"); }"),
        ("Projects/rust_project/src/lib.rs", b"pub fn add(a: i32, b: i32) -> i32 { a + b }"),
        ("Projects/rust_project/Cargo.toml", b"[package]\nname = \"rust_project\"\nversion = \"0.1.0\""),
        ("Projects/python_project/src/main.py", b"def main():\n    print('Hello, world!')\n\nif __name__ == '__main__':\n    main()"),
        ("Projects/python_project/requirements.txt", b"requests==2.31.0\nnumpy==1.24.0"),
        ("Downloads/installer.exe", b"Binary installer content"),
        ("Downloads/archive.zip", b"Compressed archive data"),
        ("Pictures/photo1.jpg", b"JPEG image data"),
        ("Pictures/photo2.png", b"PNG image data"),
        ("Videos/movie.mp4", b"MP4 video content"),
        ("Music/song.mp3", b"MP3 audio content"),
    ];
    
    for (rel_path, content) in &test_files {
        let full_path = root.join(rel_path);
        fs::write(&full_path, content)?;
        file_map.insert(rel_path.to_string(), full_path);
    }
    
    let duplicate_content = b"Exact duplicate file content for testing deduplication";
    for i in 1..=5 {
        let path = root.join(format!("Downloads/duplicate_{}.txt", i));
        fs::write(&path, duplicate_content)?;
        file_map.insert(format!("Downloads/duplicate_{}.txt", i), path);
    }
    
    let near_duplicate_base = b"This is a document about machine learning and artificial intelligence";
    for i in 1..=3 {
        let content = format!("{} - version {}", String::from_utf8_lossy(near_duplicate_base), i);
        let path = root.join(format!("Documents/Work/near_dup_{}.txt", i));
        fs::write(&path, content.as_bytes())?;
        file_map.insert(format!("Documents/Work/near_dup_{}.txt", i), path);
    }
    
    let cross_format_content = b"Contract agreement between parties for software development services";
    fs::write(root.join("Documents/Work/contract.docx"), cross_format_content)?;
    fs::write(root.join("Documents/Work/contract_signed.pdf"), cross_format_content)?;
    file_map.insert("Documents/Work/contract.docx".to_string(), root.join("Documents/Work/contract.docx"));
    file_map.insert("Documents/Work/contract_signed.pdf".to_string(), root.join("Documents/Work/contract_signed.pdf"));
    
    let messy_downloads = [
        "random_file_1.tmp",
        "random_file_2.log",
        "random_file_3.cache",
        "temp_data.bin",
        "old_installer.msi",
    ];
    
    for name in &messy_downloads {
        let path = root.join("Downloads").join(name);
        fs::write(&path, format!("Temporary file: {}", name).as_bytes())?;
        file_map.insert(format!("Downloads/{}", name), path);
    }
    
    for i in 1..=100 {
        let path = root.join(format!("Projects/rust_project/src/module_{}.rs", i));
        fs::write(&path, format!("// Module {}\npub fn func_{}() {{}}\n", i, i).as_bytes())?;
        file_map.insert(format!("Projects/rust_project/src/module_{}.rs", i), path);
    }
    
    for i in 1..=100 {
        let path = root.join(format!("Projects/python_project/src/module_{}.py", i));
        fs::write(&path, format!("# Module {}\ndef func_{}():\n    pass\n", i, i).as_bytes())?;
        file_map.insert(format!("Projects/python_project/src/module_{}.py", i), path);
    }
    
    Ok(file_map)
}

fn setup_test_store() -> (Store, TempDir) {
    let temp_dir = TempDir::new().unwrap();
    let db_path = temp_dir.path().join("test.db");
    
    let config = StoreConfig {
        db_path: db_path.clone(),
        max_write_queue_size: 1000,
        max_read_connections: 4,
        enable_vec: true,
    };
    
    let store = Store::new(config).unwrap();
    (store, temp_dir)
}

fn setup_test_pipeline() -> MlPipeline<MockEmbedder> {
    let embedder = Arc::new(MockEmbedder::new(TEST_MODEL_DIM));
    let config = MlPipelineConfig {
        embedding_dim: TEST_MODEL_DIM,
        ..Default::default()
    };
    MlPipeline::new(embedder, config)
}

#[test]
fn test_full_lifecycle_scan_to_rollback() {
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path().join("workspace");
    fs::create_dir_all(&root).unwrap();
    
    let file_map = create_test_workspace(&root).unwrap();
    
    let (store, _store_temp) = setup_test_store();
    let pipeline = setup_test_pipeline();
    
    let scanner = Scanner::new(ScannerConfig::default());
    let scan_result = scanner.scan_root(&root).unwrap();
    
    assert!(scan_result.files_scanned > 0);
    assert!(scan_result.bytes_scanned > 0);
    
    for file_info in &scan_result.files {
        store.files().upsert(file_info).unwrap();
    }
    
    let analytics = DiskAnalytics::compute(&store).unwrap();
    assert!(analytics.total_size > 0);
    assert!(analytics.file_count > 0);
    assert!(analytics.folder_count > 0);
    
    let extractor_registry = ExtractorRegistry::new();
    let chunk_config = ChunkConfig::default();
    
    let all_files = store.files().get_all().unwrap();
    let mut chunks_created = 0;
    
    for file in &all_files {
        if let Ok(content) = fs::read(&file.abs_path) {
            if let Ok(extracted) = extractor_registry.extract(&file.abs_path, &content) {
                let chunks = filemind_extract::chunker::chunk_document(&extracted, &chunk_config);
                chunks_created += chunks.len();
                
                for chunk in chunks {
                    let embedding = pipeline.embed_chunk(&chunk).unwrap();
                    store.chunks().insert(&chunk, &embedding).unwrap();
                }
            }
        }
    }
    
    assert!(chunks_created > 0);
    
    let search_results = pipeline.hybrid_search(&store, "machine learning", 10).unwrap();
    assert!(!search_results.is_empty());
    
    let duplicate_groups = pipeline.find_duplicates(&store).unwrap();
    let exact_dups: Vec<_> = duplicate_groups.iter().filter(|g| g.stage == 1).collect();
    assert!(!exact_dups.is_empty());
    
    let clusters = pipeline.cluster_documents(&store).unwrap();
    assert!(!clusters.is_empty());
    
    let categories = pipeline.classify_all(&store).unwrap();
    assert!(!categories.is_empty());
    
    let summaries = pipeline.summarize_all(&store).unwrap();
    assert!(!summaries.is_empty());
    
    let recommendations = pipeline.recommend_folders(&store).unwrap();
    assert!(!recommendations.is_empty());
    
    let executor = ActionExecutor::new(store.clone());
    let plan = ActionPlan {
        operations: vec![
            filemind_actions::Operation {
                op_type: OperationType::Move,
                source: root.join("Downloads/duplicate_1.txt"),
                destination: root.join("Documents/Work/duplicate_1.txt"),
                size_bytes: duplicate_content.len() as u64,
                reason: "Organize duplicates".to_string(),
            }
        ],
        description: "Test organization".to_string(),
    };
    
    let dry_run = executor.dry_run(&plan).unwrap();
    assert!(!dry_run.changes.is_empty());
    
    let result = executor.execute(&plan).unwrap();
    assert!(result.success);
    
    let rollback_result = executor.rollback(&result.transaction_id).unwrap();
    assert!(rollback_result.success);
    
    let history = store.action_log().get_history(Some(10)).unwrap();
    assert!(!history.is_empty());
    assert!(history.iter().any(|h| h.status == "rolled_back"));
}

#[test]
fn test_portable_usb_relocation() {
    let temp_dir1 = TempDir::new().unwrap();
    let temp_dir2 = TempDir::new().unwrap();
    
    let root1 = temp_dir1.path().join("workspace");
    fs::create_dir_all(&root1).unwrap();
    let file_map = create_test_workspace(&root1).unwrap();
    
    let data_dir1 = temp_dir1.path().join("data");
    fs::create_dir_all(&data_dir1).unwrap();
    fs::write(data_dir1.join("portable.flag"), b"").unwrap();
    
    let db_path1 = data_dir1.join("filemind.db");
    let config1 = StoreConfig {
        db_path: db_path1.clone(),
        max_write_queue_size: 1000,
        max_read_connections: 4,
        enable_vec: true,
    };
    let store1 = Store::new(config1).unwrap();
    
    let scanner = Scanner::new(ScannerConfig::default());
    let scan_result = scanner.scan_root(&root1).unwrap();
    for file_info in &scan_result.files {
        store1.files().upsert(file_info).unwrap();
    }
    
    let pipeline = setup_test_pipeline();
    let extractor_registry = ExtractorRegistry::new();
    let chunk_config = ChunkConfig::default();
    
    let all_files = store1.files().get_all().unwrap();
    for file in &all_files {
        if let Ok(content) = fs::read(&file.abs_path) {
            if let Ok(extracted) = extractor_registry.extract(&file.abs_path, &content) {
                let chunks = filemind_extract::chunker::chunk_document(&extracted, &chunk_config);
                for chunk in chunks {
                    let embedding = pipeline.embed_chunk(&chunk).unwrap();
                    store1.chunks().insert(&chunk, &embedding).unwrap();
                }
            }
        }
    }
    
    let search_results1 = pipeline.hybrid_search(&store1, "financial", 10).unwrap();
    assert!(!search_results1.is_empty());
    
    let data_dir2 = temp_dir2.path().join("data");
    fs::create_dir_all(&data_dir2).unwrap();
    fs::copy(&db_path1, data_dir2.join("filemind.db")).unwrap();
    fs::write(data_dir2.join("portable.flag"), b"").unwrap();
    
    let root2 = temp_dir2.path().join("workspace");
    fs::create_dir_all(&root2).unwrap();
    for (rel_path, _) in &file_map {
        let src = root1.join(rel_path);
        let dst = root2.join(rel_path);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::copy(&src, &dst).unwrap();
    }
    
    let config2 = StoreConfig {
        db_path: data_dir2.join("filemind.db"),
        max_write_queue_size: 1000,
        max_read_connections: 4,
        enable_vec: true,
    };
    let store2 = Store::new(config2).unwrap();
    
    let resolver = PortablePathResolver::new(&data_dir2).unwrap();
    let remapped_files: Vec<_> = store2.files().get_all().unwrap()
        .into_iter()
        .map(|mut f| {
            f.abs_path = resolver.resolve_absolute(&f.abs_path).unwrap_or(f.abs_path);
            f
        })
        .collect();
    
    for file in &remapped_files {
        assert!(file.abs_path.starts_with(&root2) || file.abs_path.starts_with(&data_dir2));
    }
    
    let search_results2 = pipeline.hybrid_search(&store2, "financial", 10).unwrap();
    assert!(!search_results2.is_empty());
    assert_eq!(search_results1.len(), search_results2.len());
}

#[test]
fn test_hardlink_safety_in_deduplication() {
    let temp_dir = TempDir::new().unwrap();
    let root = temp_dir.path().join("workspace");
    fs::create_dir_all(&root).unwrap();
    
    let content = b"Hardlink test content";
    let file1 = root.join("file1.txt");
    let file2 = root.join("file2.txt");
    fs::write(&file1, content).unwrap();
    
    #[cfg(unix)]
    {
        use std::os::unix::fs::link;
        link(&file1, &file2).unwrap();
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::link;
        link(&file1, &file2).unwrap();
    }
    
    let (store, _store_temp) = setup_test_store();
    let scanner = Scanner::new(ScannerConfig::default());
    let scan_result = scanner.scan_root(&root).unwrap();
    for file_info in &scan_result.files {
        store.files().upsert(file_info).unwrap();
    }
    
    let pipeline = setup_test_pipeline();
    let duplicate_groups = pipeline.find_duplicates(&store).unwrap();
    
    let exact_groups: Vec<_> = duplicate_groups.iter().filter(|g| g.stage == 1).collect();
    for group in exact_groups {
        for file in &group.files {
            let file_info = store.files().get_by_path(&file.path).unwrap();
            assert!(file_info.is_some());
        }
    }
}

#[test]
fn test_malformed_pdf_recovery() {
    let temp_dir = TempDir::new().unwrap();
    let pdf_path = temp_dir.path().join("malformed.pdf");
    
    let malformed_pdf = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\nxref\n0 1\n0000000000 65535 f \ntrailer\n<< /Size 1 >>\nstartxref\n9\n%%EOF";
    fs::write(&pdf_path, malformed_pdf).unwrap();
    
    let extractor_registry = ExtractorRegistry::new();
    let result = extractor_registry.extract(&pdf_path, malformed_pdf);
    
    assert!(result.is_ok());
    let extracted = result.unwrap();
    assert!(!extracted.pages.is_empty() || !extracted.text.is_empty());
}

#[test]
fn test_fts5_query_sanitizer() {
    let (store, _store_temp) = setup_test_store();
    let pipeline = setup_test_pipeline();
    
    let malicious_queries = vec![
        "C++",
        "foo.bar",
        "\"unclosed",
        "a*b",
        "NOT OR",
        "test'",
        "test\"",
        "test*",
        "test^",
        "test-",
        "test+",
    ];
    
    for query in malicious_queries {
        let results = pipeline.hybrid_search(&store, query, 10);
        assert!(results.is_ok(), "Query '{}' should not cause SQL error", query);
    }
}

#[test]
fn test_concurrent_read_write_stability() {
    use std::thread;
    use std::sync::Arc;
    
    let temp_dir = TempDir::new().unwrap();
    let db_path = temp_dir.path().join("test.db");
    
    let config = StoreConfig {
        db_path: db_path.clone(),
        max_write_queue_size: 1000,
        max_read_connections: 4,
        enable_vec: true,
    };
    let store = Arc::new(Store::new(config).unwrap());
    
    let store_clone = store.clone();
    let writer = thread::spawn(move || {
        for i in 0..100 {
            let file = filemind_core::models::FileEntry {
                id: 0,
                root_id: 1,
                rel_path: format!("file_{}.txt", i),
                abs_path: format!("/test/file_{}.txt", i),
                parent_rel_path: "".to_string(),
                filename: format!("file_{}.txt", i),
                extension: Some("txt".to_string()),
                size_bytes: 1024,
                mtime_ns: 1000000,
                ctime_ns: None,
                inode_id: None,
                device_id: None,
                blake3_hash: None,
                simhash64: None,
                minhash_sig: None,
                text_preview: None,
                extractive_summary: None,
                keywords_json: None,
                doc_vector: None,
                cluster_id: None,
                primary_category: None,
                category_confidence: None,
                status: "discovered".to_string(),
                indexed_model: None,
                last_indexed_at: None,
                error_msg: None,
            };
            store_clone.files().upsert(&file).unwrap();
        }
    });
    
    let store_clone = store.clone();
    let reader = thread::spawn(move || {
        for _ in 0..50 {
            let _ = store_clone.files().get_all();
            thread::sleep(std::time::Duration::from_millis(1));
        }
    });
    
    writer.join().unwrap();
    reader.join().unwrap();
    
    let count = store.files().get_all().unwrap().len();
    assert_eq!(count, 100);
}