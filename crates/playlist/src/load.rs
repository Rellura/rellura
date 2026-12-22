// SPDX-License-Identifier: GPL-3.0-or-later
//! Nested M3U files.
//!
//! Local `.m3u` and `.m3u8` paths expand. A URL with a scheme stays a track.
//! Depth stops at 5, matching Strawberry's `M3UParser::kMaxNestingDepth`.
//! A missing child is skipped. A cycle is skipped. The same child reached
//! twice with budget left is expanded twice.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::m3u::{parse_extinf_line, resolve_location, Entry, Location, Meta};

pub const MAX_NESTING_DEPTH: i32 = 5;

pub fn load_path(path: &Path) -> Vec<Entry> {
    let mut ancestors = HashSet::new();
    let mut cache: HashMap<String, Vec<Entry>> = HashMap::new();
    let mut out = Vec::new();
    load_into(path, &mut ancestors, &mut cache, 0, &mut out);
    out
}

fn load_into(
    path: &Path,
    ancestors: &mut HashSet<PathBuf>,
    cache: &mut HashMap<String, Vec<Entry>>,
    depth: i32,
    out: &mut Vec<Entry>,
) {
    let key = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if ancestors.contains(&key) {
        return;
    }
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    ancestors.insert(key.clone());
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut pending: Option<Meta> = None;
    for raw in text.split('\n') {
        let line = raw.trim_end_matches('\r').trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('#') {
            if let Some(meta) = parse_extinf_line(line) {
                pending = Some(meta);
            }
            continue;
        }
        let location = resolve_location(dir, line);
        if let Some(child) = nested_path(&location) {
            pending = None;
            expand_nested(&child, ancestors, cache, depth, out);
        } else {
            out.push(Entry {
                location,
                meta: pending.take(),
            });
        }
    }
    ancestors.remove(&key);
}

fn expand_nested(
    path: &Path,
    ancestors: &mut HashSet<PathBuf>,
    cache: &mut HashMap<String, Vec<Entry>>,
    depth: i32,
    out: &mut Vec<Entry>,
) {
    if depth >= MAX_NESTING_DEPTH || fs::metadata(path).is_err() {
        return;
    }
    let key = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let cache_key = format!("{}:{}", key.display(), MAX_NESTING_DEPTH - depth);
    if let Some(cached) = cache.get(&cache_key) {
        out.extend(cached.iter().cloned());
        return;
    }
    let mut nested = Vec::new();
    load_into(path, ancestors, cache, depth + 1, &mut nested);
    cache.insert(cache_key, nested.clone());
    out.extend(nested);
}

fn nested_path(location: &Location) -> Option<PathBuf> {
    let Location::Path(path) = location else {
        return None;
    };
    let ext = path.extension()?.to_str()?;
    if ext.eq_ignore_ascii_case("m3u") || ext.eq_ignore_ascii_case("m3u8") {
        Some(path.clone())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::m3u::Location;
    use std::fs;
    use std::path::Path;

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, text).unwrap();
    }

    fn dir() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "strawberry-rs-m3u-{}-{}",
            std::process::id(),
            unique()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn unique() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        N.fetch_add(1, Ordering::Relaxed)
    }

    #[test]
    fn nested_children_load_in_order() {
        let root = dir();
        write(&root.join("leaf-a.txt"), "");
        write(&root.join("leaf-b.txt"), "");
        write(&root.join("child-a.m3u"), "leaf-a.txt\n");
        write(&root.join("child-b.m3u"), "leaf-b.txt\n");
        write(&root.join("parent.m3u"), "child-a.m3u\nchild-b.m3u\n");
        let entries = load_path(&root.join("parent.m3u"));
        let _ = fs::remove_dir_all(&root);
        assert_eq!(entries.len(), 2);
        assert!(
            matches!(&entries[0].location, Location::Path(path) if path.ends_with("leaf-a.txt"))
        );
        assert!(
            matches!(&entries[1].location, Location::Path(path) if path.ends_with("leaf-b.txt"))
        );
    }

    #[test]
    fn a_cycle_returns_the_leaf_and_stops() {
        let root = dir();
        write(&root.join("leaf.txt"), "");
        write(&root.join("a.m3u"), "leaf.txt\nb.m3u\n");
        write(&root.join("b.m3u"), "a.m3u\n");
        let entries = load_path(&root.join("a.m3u"));
        let _ = fs::remove_dir_all(&root);
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn a_missing_child_is_skipped() {
        let root = dir();
        write(&root.join("leaf.txt"), "");
        write(&root.join("parent.m3u"), "missing.m3u\nleaf.txt\n");
        let entries = load_path(&root.join("parent.m3u"));
        let _ = fs::remove_dir_all(&root);
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn a_remote_m3u8_stays_a_track() {
        let root = dir();
        write(&root.join("parent.m3u"), "http://example.com/stream.m3u8\n");
        let entries = load_path(&root.join("parent.m3u"));
        let _ = fs::remove_dir_all(&root);
        assert_eq!(
            entries[0].location,
            Location::Url("http://example.com/stream.m3u8".to_owned())
        );
    }

    #[test]
    fn a_repeated_child_expands_twice() {
        let root = dir();
        write(&root.join("leaf.txt"), "");
        write(&root.join("child.m3u"), "leaf.txt\n");
        write(&root.join("parent.m3u"), "child.m3u\nchild.m3u\n");
        let entries = load_path(&root.join("parent.m3u"));
        let _ = fs::remove_dir_all(&root);
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn depth_cap_keeps_the_leaf_at_the_last_allowed_level() {
        let root = dir();
        write(&root.join("reachable.txt"), "");
        write(&root.join("unreachable.txt"), "");
        let cap = MAX_NESTING_DEPTH;
        write(&root.join(format!("level{cap}.m3u")), "unreachable.txt\n");
        write(
            &root.join(format!("level{}.m3u", cap - 1)),
            &format!("level{cap}.m3u\nreachable.txt\n"),
        );
        for level in (0..cap - 1).rev() {
            let next = level + 1;
            write(
                &root.join(format!("level{level}.m3u")),
                &format!("level{next}.m3u\n"),
            );
        }
        write(&root.join("root.m3u"), "level0.m3u\n");
        let entries = load_path(&root.join("root.m3u"));
        let _ = fs::remove_dir_all(&root);
        assert_eq!(entries.len(), 1);
        assert!(
            matches!(&entries[0].location, Location::Path(path) if path.ends_with("reachable.txt"))
        );
    }
}
