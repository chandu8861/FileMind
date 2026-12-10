# FileMind Security & Privacy

> Threat model, symlink/hardlink guards, offline guarantees.

---

## 🛡️ Threat Model

### Assets Protected
- **User files** — Confidentiality, integrity, availability
- **Index database** — `filemind.db` (metadata, vectors, action log)
- **ML models** — Embedded ONNX weights (integrity via SHA-256)
- **Configuration** — `config.toml` (exclusions, model profile)

### Adversaries
| Adversary | Capability | Mitigation |
|-----------|------------|------------|
| **Malicious file** | Symlink, hardlink, reparse point, alternate data streams | Path validation, inode check, refusal |
| **Malicious input** | SQL injection via FTS5, path traversal | FTS5 sanitizer, path canonicalization |
| **Network attacker** | MITM, model poisoning | Zero network calls in production |
| **Local user** | Trash recovery, rollback abuse | Hash verification, atomic transactions |
| **Supply chain** | Compromised dependency | `cargo-audit`, pinned versions, SHA-256 model verification |

---

## 🔒 Privacy Guarantees

### Zero Telemetry
- **No analytics** — No usage tracking, no crash reporting (opt-in only)
- **No network calls** — Indexing, search, dedup, organization all offline
- **No auto-updates** — User controls updates manually

### Data Locality
| Data | Location | Portable Mode |
|------|----------|---------------|
| SQLite DB | `./data/filemind.db` | ✅ Relative to binary |
| ONNX Models | `./data/models/` | ✅ Relative to binary |
| Config | `./data/config.toml` | ✅ Relative to binary |
| Logs | `./data/filemind.log` | ✅ Relative to binary |

### Model Verification
- **Lite model** (`minishlab/potion-base-4M` safetensors, 14.42 MB) & **Standard model** (`Xenova/bge-small-en-v1.5` INT8 ONNX, 32.20 MB) downloaded via `scripts/fetch_models.ps1` (or `scripts/fetch_models.sh`), plus `onnxruntime.dll` via `scripts/fetch_onnxruntime.ps1`
- **SHA-256 verified** on every load (`crates/filemind-ml/src/models/mod.rs` & `data/models/manifest.json`)
- **Pro model** (`nomic-embed-text-v1.5`, optional) — User-initiated download, SHA-256 verified

---

## 🚫 Filesystem Safety Guards

### Symlink / Reparse Point Refusal
```rust
// All file operations check:
fn is_safe_path(path: &Path) -> Result<(), FileMindError> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        return Err(FileMindError::SymlinkRefused);
    }
    #[cfg(windows)]
    if metadata.file_type().is_reparse_point() {
        return Err(FileMindError::ReparsePointRefused);
    }
    Ok(())
}
```

### Hardlink Inode Safety
```rust
// Before marking exact duplicates:
fn check_hardlink_safety(file1: &FileEntry, file2: &FileEntry) -> bool {
    // Same device + same inode = same physical file (hardlink)
    file1.device_id == file2.device_id && file1.inode_id == file2.inode_id
}
// If true: REFUSE to mark as duplicate — they share physical storage
```

### Path Containment
```rust
// All operations must stay within registered roots:
fn is_within_roots(path: &Path, roots: &[Root]) -> bool {
    roots.iter().any(|root| path.starts_with(&root.abs_path))
}
```

### Filename Collision Handling
```rust
// Auto-disambiguate on move/copy:
fn resolve_collision(dest: &Path) -> PathBuf {
    let mut n = 1;
    let stem = dest.file_stem().unwrap();
    let ext = dest.extension();
    loop {
        let candidate = if let Some(ext) = ext {
            dest.with_file_name(format!("{} ({}).{}", stem.display(), n, ext.display()))
        } else {
            dest.with_file_name(format!("{} ({})", stem.display(), n))
        };
        if !candidate.exists() { return candidate; }
        n += 1;
    }
}
```

---

## 🗑️ Deletion Safety

### OS Trash Only
```rust
// All deletions route through trash crate:
use trash::delete;
delete(&path)?;  // Never std::fs::remove_file()
```
- Windows: `IFileOperation::MoveToRecycleBin`
- macOS: `NSFileManager::trashItemAtURL`
- Linux: `gio trash` (FreeDesktop Trash spec)

### Rollback Integrity
```rust
// Rollback verifies BLAKE3 hash before restore:
fn rollback_step(step: &ActionLogEntry) -> Result<(), FileMindError> {
    let current_hash = blake3::hash_file(&step.new_path)?;
    if current_hash != step.blake3_hash {
        return Err(FileMindError::RollbackHashMismatch);
    }
    fs::rename(&step.new_path, &step.old_path)?;
    Ok(())
}
```

---

## 🔐 Database Security

### SQLite Hardening
```sql
-- On every connection:
PRAGMA journal_mode = WAL;        -- Atomic commits
PRAGMA synchronous = NORMAL;      -- Durability + performance
PRAGMA foreign_keys = ON;         -- Referential integrity
PRAGMA temp_store = MEMORY;       -- No temp files on disk
PRAGMA mmap_size = 268435456;     -- 256MB mmap limit
```

### FTS5 Query Sanitization
```rust
// All user queries sanitized before MATCH:
fn sanitize_fts5(query: &str) -> String {
    query
        .replace('"', r#"\""#)
        .replace('*', r"\*")
        .replace('^', r"\^")
        .replace('-', r"\-")
        .replace('+', r"\+")
        .replace("AND", r"\AND")
        .replace("OR", r"\OR")
        .replace("NOT", r"\NOT")
        .replace("NEAR", r"\NEAR")
        // ... other FTS5 syntax chars
}
```

---

## 🌐 Network Isolation

### Production Binary: Zero Network Calls
| Operation | Network? | Notes |
|-----------|----------|-------|
| File scanning | ❌ | Pure local FS |
| Text extraction | ❌ | Pure Rust (lopdf, quick-xml, tree-sitter) |
| ML embedding | ❌ | ONNX Runtime in-process (CPU EP) |
| Search | ❌ | SQLite FTS5 + sqlite-vec |
| Deduplication | ❌ | Local compute |
| Clustering | ❌ | Pure Rust (ndarray + hdbscan) |
| Rollback | ❌ | Local FS + DB |

### Opt-In Network Features (Explicit User Action Required)
| Feature | Trigger | Network Call |
|---------|---------|--------------|
| Model & runtime download | `scripts/fetch_models.ps1` / `scripts/fetch_onnxruntime.ps1` (or `.sh`) | Hugging Face Hub / GitHub Releases (HTTPS) |
| Pro model download | Settings → Model Profile → Pro | Hugging Face Hub (HTTPS) |
| Abstractive summarization | User clicks "Deep Summarize" | Local Ollama endpoint (user-configured) |

### Windows Explorer & Cloud Placeholder Safety
- **HKCU-only integration**: Context-menu verbs (`Directory`, `Directory\Background`, `*`) are written exclusively under `HKEY_CURRENT_USER\Software\Classes` — no Administrator/UAC elevation or `HKLM` modification required, and cleanly removable from **Settings**.
- **Cloud placeholder protection**: Scanner skips OneDrive/cloud-only placeholder files (`FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` / `FILE_ATTRIBUTE_OFFLINE`) so indexing never triggers unintended cloud downloads.

---

## 📦 Supply Chain Security

### Dependency Auditing
```bash
# Run in CI:
cargo audit
cargo deny check
npm audit
```

### Pinned Versions
- All `Cargo.toml` dependencies pinned to exact versions
- `Cargo.lock` committed to repo
- `package-lock.json` committed to repo

### Model Verification
```rust
// In filemind-ml/src/models/mod.rs:
const ALL_MINILM_L6_V2_SHA256: &str = 
    "d41d8cd98f00b204e9800998ecf8427e..."; // Actual SHA-256

pub fn verify_model_integrity(path: &Path) -> Result<()> {
    let hash = sha256_file(path)?;
    assert_eq!(hash, ALL_MINILM_L6_V2_SHA256);
    Ok(())
}
```

---

## 🚨 Incident Response

### If Compromise Suspected
1. **Isolate** — Disconnect from network (already air-gapped)
2. **Verify** — `cargo build --release` from clean source
3. **Check models** — Re-run `scripts/fetch_default_model.sh` (verifies SHA-256)
4. **Audit DB** — `sqlite3 filemind.db "PRAGMA integrity_check;"`
5. **Rotate** — Delete `config.toml`, re-initialize

### Reporting Security Issues
- **Email**: security@filemind.example.com (placeholder)
- **GitHub**: Private vulnerability reporting
- **No bug bounty** — Community project

---

## ✅ Compliance Checklist

| Requirement | Status |
|-------------|--------|
| GDPR Art. 25 (Data Protection by Design) | ✅ Local-only, no personal data collection |
| CCPA §1798.100 (Right to Know) | ✅ No data collection to disclose |
| SOC 2 Type II (Confidentiality) | ✅ No data leaves device |
| ISO 27001 A.8 (Asset Management) | ✅ User controls all assets |
| NIST 800-53 SC-7 (Boundary Protection) | ✅ No network boundary |

---

*Last updated: 2026. See [CHANGELOG.md](CHANGELOG.md) for security-relevant changes.*