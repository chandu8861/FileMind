//! Hardlink-aware duplicate accounting.
//!
//! Reclaimable space must never count OS hardlinks: deleting one hardlink of an
//! inode frees zero bytes until the last link is removed. Grouping duplicate
//! files by content hash and then counting *distinct inodes* yields the true
//! reclaimable amount.

use filemind_core::models::File;
use std::collections::{HashMap, HashSet};

/// Compute reclaimable bytes across a set of files, excluding hardlinks.
///
/// Files are grouped by `blake3_hash` (falling back to `size_bytes` when the
/// hash is absent). Within each group the on-disk cost is
/// `distinct_inodes * size`; keeping a single representative inode makes the
/// reclaimable amount `(distinct_inodes - 1) * size`.
///
/// When inode/device metadata is missing, every file is treated as an
/// independent copy (the conservative, pre-hardlink behaviour).
pub fn reclaimable_bytes(files: &[File]) -> i64 {
    // Group candidate duplicates by content identity.
    let mut groups: HashMap<String, Vec<&File>> = HashMap::new();
    for f in files {
        if f.size_bytes <= 0 {
            continue;
        }
        let key = f
            .blake3_hash
            .clone()
            .unwrap_or_else(|| format!("size:{}", f.size_bytes));
        groups.entry(key).or_default().push(f);
    }

    let mut reclaimable: i64 = 0;
    for group in groups.values() {
        if group.len() < 2 {
            continue;
        }
        let size = group[0].size_bytes;
        let distinct_inodes = count_distinct_inodes(group);
        if distinct_inodes > 1 {
            reclaimable += (distinct_inodes as i64 - 1) * size;
        }
    }
    reclaimable
}

/// Count distinct (device, inode) pairs in a group. Files without inode
/// metadata each count as distinct.
fn count_distinct_inodes(group: &[&File]) -> usize {
    let mut seen: HashSet<(Option<&str>, Option<&str>)> = HashSet::new();
    for f in group {
        match (&f.device_id, &f.inode_id) {
            (Some(dev), Some(ino)) => {
                seen.insert((Some(dev.as_str()), Some(ino.as_str())));
            }
            // Missing metadata: treat as a unique inode keyed by path.
            _ => {
                seen.insert((None, Some(f.abs_path.as_str())));
            }
        }
    }
    seen.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(
        id: i64,
        path: &str,
        size: i64,
        hash: &str,
        dev: Option<&str>,
        ino: Option<&str>,
    ) -> File {
        File {
            id,
            root_id: 1,
            rel_path: path.to_string(),
            abs_path: path.to_string(),
            parent_rel_path: String::new(),
            filename: path.rsplit('/').next().unwrap_or(path).to_string(),
            extension: None,
            size_bytes: size,
            mtime_ns: 0,
            ctime_ns: None,
            inode_id: ino.map(str::to_string),
            device_id: dev.map(str::to_string),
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

    #[test]
    fn independent_copies_all_reclaimable() {
        let files = vec![
            file(1, "a", 100, "h", Some("d"), Some("1")),
            file(2, "b", 100, "h", Some("d"), Some("2")),
            file(3, "c", 100, "h", Some("d"), Some("3")),
        ];
        assert_eq!(reclaimable_bytes(&files), 200);
    }

    #[test]
    fn hardlinks_not_reclaimable() {
        // 3 distinct inodes + 2 hardlinks to inode "1" => 5 files, 3 inodes.
        let files = vec![
            file(1, "copyA", 100, "h", Some("d"), Some("1")),
            file(2, "copyB", 100, "h", Some("d"), Some("2")),
            file(3, "copyC", 100, "h", Some("d"), Some("3")),
            file(4, "hard1", 100, "h", Some("d"), Some("1")),
            file(5, "hard2", 100, "h", Some("d"), Some("1")),
        ];
        // (3 distinct inodes - 1) * 100 = 200, NOT 4*100.
        assert_eq!(reclaimable_bytes(&files), 200);
    }
}
