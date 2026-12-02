//! Adversarial safety & zero-data-loss integration tests for FileMind.
//!
//! These seven tests prove FileMind's safety guarantees end-to-end:
//!   1. mandatory dry-run never mutates on preview
//!   2. hardlinks excluded from dedup / reclaimable space
//!   3. filename collisions auto-disambiguated (never overwritten)
//!   4. OS-trash deletion is safe; symlinks & `../../` traversal rejected
//!   5. 25-file batch organize + full BLAKE3-verified rollback
//!   6. mid-batch failure halts and rolls back the partial batch
//!   7. virtual/shortcut mode performs zero physical moves

use filemind_actions::{
    disambiguate_destination, ensure_within_root, reclaimable_bytes, ActionExecutor, ActionPlan,
    ActionStep, ActionType, ExecutionMode, PlanStatus, TrashManager,
};
use filemind_core::config::Config;
use filemind_core::models::File;
use filemind_store::Store;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;

// ---- helpers ----------------------------------------------------------------

fn new_store(dir: &TempDir) -> Arc<Store> {
    Arc::new(Store::new(&dir.path().join("filemind.db"), Config::default()).unwrap())
}

fn executor(dir: &TempDir) -> ActionExecutor {
    ActionExecutor::new(new_store(dir))
}

fn approved_plan(mode: ExecutionMode, steps: Vec<ActionStep>) -> ActionPlan {
    let mut plan = ActionPlan::new("adversarial".into(), "safety test".into(), mode);
    plan.set_status(PlanStatus::Approved);
    for s in steps {
        plan.add_step(s);
    }
    plan
}

fn move_step(from: &Path, to: &Path) -> ActionStep {
    ActionStep::new(
        ActionType::Move {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
        },
        format!("move {:?} -> {:?}", from, to),
    )
}

fn blake3_of(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap();
    blake3::hash(&bytes).to_hex().to_string()
}

#[allow(clippy::too_many_arguments)]
fn make_file(id: i64, path: &Path, size: i64, hash: &str, dev: &str, ino: &str) -> File {
    File {
        id,
        root_id: 1,
        rel_path: path.to_string_lossy().to_string(),
        abs_path: path.to_string_lossy().to_string(),
        parent_rel_path: String::new(),
        filename: path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        extension: path.extension().map(|e| e.to_string_lossy().to_string()),
        size_bytes: size,
        mtime_ns: 0,
        ctime_ns: None,
        inode_id: Some(ino.to_string()),
        device_id: Some(dev.to_string()),
        blake3_hash: Some(hash.to_string()),
        simhash64: None,
        minhash_sig: None,
        text_preview: None,
        extractive_summary: None,
        keywords_json: None,
        doc_vector: None,
        cluster_id: None,
        primary_category: None,
        category_confidence: None,
        status: "indexed".to_string(),
        indexed_model: None,
        last_indexed_at: None,
        error_msg: None,
    }
}

// ---- 1. mandatory dry-run ---------------------------------------------------

#[tokio::test]
async fn test_dry_run_mandatory_no_mutation_on_preview() {
    let dir = tempfile::tempdir().unwrap();
    let store = new_store(&dir);
    let service = filemind_actions::ActionsService::new(store);

    let src_dir = dir.path().join("src");
    let out_dir = dir.path().join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let f1 = src_dir.join("one.txt");
    let f2 = src_dir.join("two.txt");
    std::fs::write(&f1, b"one").unwrap();
    std::fs::write(&f2, b"two").unwrap();

    let plan = service
        .create_plan(
            "dry".into(),
            "preview only".into(),
            ExecutionMode::Automatic,
        )
        .await
        .unwrap();
    service
        .add_step(&plan.id, move_step(&f1, &out_dir.join("one.txt")))
        .await
        .unwrap();
    service
        .add_step(&plan.id, move_step(&f2, &out_dir.join("two.txt")))
        .await
        .unwrap();
    let plan = service.get_plan(&plan.id).await.unwrap();

    // Preview must produce a diff and MUST NOT touch the filesystem.
    let diff = service.preview_plan(&plan).await.unwrap();
    assert_eq!(diff.summary.total_files, 2);
    assert!(
        f1.exists() && f2.exists(),
        "preview must not move originals"
    );
    assert!(!out_dir.join("one.txt").exists());
    assert!(!out_dir.join("two.txt").exists());

    // A plan with a blocking dry-run error (duplicate target) is refused and
    // still performs zero mutation.
    let bad = service
        .create_plan("bad".into(), "dup target".into(), ExecutionMode::Automatic)
        .await
        .unwrap();
    let dup = out_dir.join("same.txt");
    service
        .add_step(&bad.id, move_step(&f1, &dup))
        .await
        .unwrap();
    service
        .add_step(&bad.id, move_step(&f2, &dup))
        .await
        .unwrap();
    let mut bad = service.get_plan(&bad.id).await.unwrap();
    bad.set_status(PlanStatus::Approved);
    let err = service.execute_plan(bad).await;
    assert!(err.is_err(), "blocking dry-run errors must abort execution");
    assert!(
        f1.exists() && f2.exists(),
        "aborted plan must not mutate files"
    );
}

// ---- 2. hardlink-aware dedup ------------------------------------------------

#[tokio::test]
async fn test_hardlink_excluded_from_dedup_and_reclaimable_space() {
    let dir = tempfile::tempdir().unwrap();
    let content = b"identical payload across copies and hardlinks";
    let size = content.len() as i64;

    // 3 independent copies.
    let copy_a = dir.path().join("copyA.bin");
    let copy_b = dir.path().join("copyB.bin");
    let copy_c = dir.path().join("copyC.bin");
    for p in [&copy_a, &copy_b, &copy_c] {
        std::fs::write(p, content).unwrap();
    }
    // 2 OS hardlinks to copyA (same inode).
    let hard_1 = dir.path().join("hard1.bin");
    let hard_2 = dir.path().join("hard2.bin");
    std::fs::hard_link(&copy_a, &hard_1).unwrap();
    std::fs::hard_link(&copy_a, &hard_2).unwrap();

    let hash = blake3::hash(content).to_hex().to_string();
    let all = [&copy_a, &copy_b, &copy_c, &hard_1, &hard_2];
    // inode grouping mirrors the real on-disk hardlinks created above:
    // copyA + hard1 + hard2 share inode "1"; copyB -> "2"; copyC -> "3".
    let inodes = ["1", "2", "3", "1", "1"];
    let files: Vec<File> = all
        .iter()
        .enumerate()
        .map(|(i, p)| make_file(i as i64 + 1, p, size, &hash, "DEV", inodes[i]))
        .collect();

    // 5 files but only 3 distinct inodes => reclaimable = (3-1)*size, NOT 4*size.
    assert_eq!(reclaimable_bytes(&files), 2 * size);

    // Sanity: 5 fully independent copies (5 distinct inodes) => 4*size.
    let independent: Vec<File> = (0..5)
        .map(|i| {
            let p = dir.path().join(format!("indep{i}.bin"));
            std::fs::write(&p, content).unwrap();
            make_file(i + 1, &p, size, &hash, "DEV", &format!("{}", i + 10))
        })
        .collect();
    assert_eq!(reclaimable_bytes(&independent), 4 * size);
}

// ---- 3. filename collision disambiguation ----------------------------------

#[tokio::test]
async fn test_filename_collision_auto_disambiguation() {
    let dir = tempfile::tempdir().unwrap();
    let ex = executor(&dir);

    let src = dir.path().join("report.pdf");
    std::fs::write(&src, b"NEW").unwrap();
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let existing = out.join("report.pdf");
    std::fs::write(&existing, b"OLD").unwrap();

    // Before the move, the next free name is `report (1).pdf`.
    assert_eq!(
        disambiguate_destination(&existing).file_name().unwrap(),
        "report (1).pdf"
    );

    let plan = approved_plan(ExecutionMode::Automatic, vec![move_step(&src, &existing)]);
    let result = ex.execute(&plan).await.unwrap();
    assert!(result.success);

    // Existing file untouched, new file auto-named with (1).
    assert_eq!(std::fs::read(&existing).unwrap(), b"OLD");
    let disambiguated = out.join("report (1).pdf");
    assert!(
        disambiguated.exists(),
        "collision must disambiguate, not overwrite"
    );
    assert_eq!(std::fs::read(&disambiguated).unwrap(), b"NEW");
}

// ---- 4. safe OS-trash deletion + traversal/symlink rejection ---------------

#[tokio::test]
async fn test_os_trash_deletion_safe() {
    let dir = tempfile::tempdir().unwrap();
    let trash_dir = dir.path().join("trash");
    let mgr = TrashManager::with_config(trash_dir, 1_000_000_000, 30);

    let victim = dir.path().join("delete-me.txt");
    std::fs::write(&victim, b"payload").unwrap();

    let results = mgr.trash(vec![victim.clone()]).await.unwrap();
    assert_eq!(results.len(), 1);
    assert!(
        results[0].success,
        "trash must succeed: {:?}",
        results[0].error_message
    );
    assert!(
        !victim.exists(),
        "original path must be gone after trashing"
    );
    assert_eq!(
        mgr.get_count(),
        1,
        "a recoverable trash entry must be recorded"
    );

    // `../../` path traversal is rejected by the safety validator.
    let root = dir.path().to_path_buf();
    assert!(ensure_within_root(Path::new("../../etc/passwd"), &root).is_err());
    assert!(ensure_within_root(Path::new("nested/ok.txt"), &root).is_ok());

    // Symlinks are refused by the trash manager (when the OS can create one).
    let link = dir.path().join("link.txt");
    #[cfg(windows)]
    let created = std::os::windows::fs::symlink_file(&victim, &link).is_ok();
    #[cfg(unix)]
    let created = std::os::unix::fs::symlink(&victim, &link).is_ok();
    if created {
        let res = mgr.trash(vec![link]).await.unwrap();
        assert!(!res[0].success, "symlink must be rejected, not trashed");
    }
}

// ---- 5. 25-file batch + full rollback --------------------------------------

#[tokio::test]
async fn test_batch_25_files_organize_and_full_rollback() {
    let dir = tempfile::tempdir().unwrap();
    let ex = executor(&dir);

    let src = dir.path().join("src");
    let out = dir.path().join("organized");
    std::fs::create_dir_all(&src).unwrap();

    let mut steps = Vec::new();
    let mut originals: Vec<(PathBuf, String)> = Vec::new();
    for i in 1..=25 {
        let p = src.join(format!("file_{i:02}.dat"));
        std::fs::write(&p, format!("content-{i}").as_bytes()).unwrap();
        originals.push((p.clone(), blake3_of(&p)));
        steps.push(move_step(&p, &out.join(format!("file_{i:02}.dat"))));
    }

    let plan = approved_plan(ExecutionMode::Automatic, steps);
    let result = ex.execute(&plan).await.unwrap();
    assert!(
        result.success,
        "batch must succeed: {:?}",
        result.error_message
    );
    assert_eq!(result.total_files_affected, 25);
    for i in 1..=25 {
        assert!(out.join(format!("file_{i:02}.dat")).exists());
    }

    // Full rollback restores every original path with the exact BLAKE3 hash.
    ex.rollback(&result.step_results).await.unwrap();
    for (path, hash) in &originals {
        assert!(path.exists(), "original {:?} must be restored", path);
        assert_eq!(&blake3_of(path), hash, "BLAKE3 mismatch for {:?}", path);
    }
    for i in 1..=25 {
        assert!(!out.join(format!("file_{i:02}.dat")).exists());
    }
}

// ---- 6. mid-batch failure halts + partial rollback -------------------------

#[tokio::test]
async fn test_mid_batch_failure_halts_and_rolls_back_partial() {
    let dir = tempfile::tempdir().unwrap();
    let ex = executor(&dir);

    let src = dir.path().join("src");
    let out = dir.path().join("organized");
    std::fs::create_dir_all(&src).unwrap();

    // A regular file used to force step 12's destination to be invalid
    // (its parent is a file, so create_dir_all fails).
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, b"x").unwrap();

    let mut steps = Vec::new();
    let mut originals: Vec<(PathBuf, String)> = Vec::new();
    for i in 1..=25 {
        let p = src.join(format!("file_{i:02}.dat"));
        std::fs::write(&p, format!("content-{i}").as_bytes()).unwrap();
        originals.push((p.clone(), blake3_of(&p)));
        if i == 12 {
            // Invalid destination: parent path is a regular file.
            steps.push(move_step(&p, &blocker.join("child.dat")));
        } else {
            steps.push(move_step(&p, &out.join(format!("file_{i:02}.dat"))));
        }
    }

    let plan = approved_plan(ExecutionMode::Automatic, steps);
    let result = ex.execute(&plan).await.unwrap();

    // Execution halted at step 12 and reported failure.
    assert!(!result.success, "mid-batch failure must surface as failure");
    assert_eq!(
        result.step_results.iter().filter(|s| s.success).count(),
        11,
        "exactly steps 1-11 should have applied before the halt"
    );

    // Steps 1-11 rolled back cleanly: all 25 originals present, BLAKE3 intact,
    // and the destination directory empty.
    for (path, hash) in &originals {
        assert!(path.exists(), "original {:?} must be restored", path);
        assert_eq!(&blake3_of(path), hash, "BLAKE3 mismatch for {:?}", path);
    }
    for i in 1..=25 {
        if i != 12 {
            assert!(!out.join(format!("file_{i:02}.dat")).exists());
        }
    }
}

// ---- 7. virtual / shortcut mode -------------------------------------------

#[tokio::test]
async fn test_virtual_shortcut_mode_zero_physical_moves() {
    let dir = tempfile::tempdir().unwrap();
    let ex = executor(&dir);

    let src = dir.path().join("src");
    let vfolder = dir.path().join("SmartFolder");
    std::fs::create_dir_all(&src).unwrap();

    let mut steps = Vec::new();
    let mut originals: Vec<(PathBuf, String)> = Vec::new();
    for i in 1..=10 {
        let p = src.join(format!("doc_{i:02}.txt"));
        std::fs::write(&p, format!("body-{i}").as_bytes()).unwrap();
        originals.push((p.clone(), blake3_of(&p)));
        steps.push(move_step(&p, &vfolder.join(format!("doc_{i:02}.txt"))));
    }

    let plan = approved_plan(ExecutionMode::VirtualOnly, steps);
    let result = ex.execute(&plan).await.unwrap();
    assert!(
        result.success,
        "virtual plan must succeed: {:?}",
        result.error_message
    );

    // Zero physical moves: every original is byte-identical and still present.
    for (path, hash) in &originals {
        assert!(
            path.exists(),
            "original {:?} must remain in virtual mode",
            path
        );
        assert_eq!(&blake3_of(path), hash, "original {:?} was mutated", path);
    }
    // A shortcut/alias (symlink or stub) exists for each destination.
    for i in 1..=10 {
        let dest = vfolder.join(format!("doc_{i:02}.txt"));
        let stub = vfolder.join(format!("doc_{i:02}.txt.filemind-shortcut"));
        assert!(
            dest.exists() || stub.exists(),
            "virtual destination missing for doc_{i:02}"
        );
    }
}
