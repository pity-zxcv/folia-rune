//! Per-import-root scan snapshots and folder-ignore persistence, porting upstream's
//! `LocalLibrarySnapshot` storage (`src/services/db.ts`) plus `localLibraryFolderIgnore.ts`.
//!
//! Upstream scans build a full directory snapshot tree (every folder, even empty ones), persist
//! it per root, and the directory tree panel renders exclusively from snapshots — never from
//! track rows. Ignored folders persist as empty tree entries so a clear-ignore can recover them.
//! The port adapts file-level hashing away (the scanner already re-reads tags by mtime/size) and
//! keeps folder nodes only: the panel consumes nothing else.

use std::path::{Path, PathBuf};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::LibraryError;

/// One directory node in a persisted scan snapshot, upstream's `LocalLibrarySnapshotNode`
/// minus the per-file hash/file lists the port's mtime-based scanner does not need.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotNode {
    pub name: String,
    /// Root-folder-name-prefixed path, upstream's `relativePath` ("Music/rock").
    pub relative_path: String,
    #[serde(default)]
    pub ignored: bool,
    #[serde(default)]
    pub children: Vec<SnapshotNode>,
}

/// What persists per import root, upstream's `LocalLibrarySnapshot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootSnapshot {
    pub scanned_at: i64,
    /// Normalized ignored folder paths, root-name-prefixed, upstream's `ignoredFolderPaths`.
    pub ignored_paths: Vec<String>,
    pub tree: SnapshotNode,
}

/// Upstream's `normalizeLocalFolderPath`: forward slashes, no leading/trailing separators.
pub fn normalize_folder_path(path: &str) -> String {
    path.replace('\\', "/").trim_matches('/').to_string()
}

/// Upstream's `isLocalFolderIgnored`: exact or descendant-of any ignored path.
pub fn is_folder_ignored(path: &str, ignored_paths: &[String]) -> bool {
    ignored_paths
        .iter()
        .any(|ignored| path == *ignored || path.starts_with(&format!("{ignored}/")))
}

/// Filesystem walk result for one root: the folder tree plus the audio file paths found.
pub struct RootWalk {
    pub tree: SnapshotNode,
    pub audio_paths: Vec<PathBuf>,
    /// Root-prefixed paths of the `.foliaignore` files the walk saw.
    pub ignore_files: Vec<String>,
}

/// Walks one import root building the snapshot tree, upstream's scan-time traversal in
/// `localMusicService.ts`: ignored folders become empty marker nodes (exact-path match, no
/// descent); every other directory — including empty ones — enters the tree. Audio files are
/// collected only outside ignored subtrees, so the scan's vanished-track cleanup removes songs
/// of a newly ignored folder naturally. `.foliaignore` files at any depth are applied to the
/// directory subtree holding them, inherited downward like upstream's snapshot traversal.
pub fn walk_root(root: &Path, root_name: &str, ignored_paths: &[String]) -> RootWalk {
    walk_root_internal(root, root_name, ignored_paths, None)
}

fn walk_root_internal(
    root: &Path,
    root_name: &str,
    ignored_paths: &[String],
    ignore_override: Option<(&str, &str)>,
) -> RootWalk {
    use crate::ignore::{FoliaIgnoreMatcher, is_ignored_by_matchers, normalize_ignore_path, read_ignore_file};

    fn load_local_matcher(
        dir: &Path,
        relative_path: &str,
        root_name: &str,
        ignore_override: Option<(&str, &str)>,
    ) -> Option<FoliaIgnoreMatcher> {
        let file_rel = normalize_ignore_path(&format!("{relative_path}/.foliaignore"));
        let contents = if let Some((target, text)) = ignore_override
            && normalize_ignore_path(target) == file_rel
        {
            Some(text.to_owned())
        } else {
            let path = dir.join(crate::ignore::FOLIA_IGNORE_FILE_NAME);
            path.is_file().then(|| read_ignore_file(&path))
        }?;
        let base_directory = if relative_path == root_name {
            String::new()
        } else {
            relative_path.strip_prefix(&format!("{root_name}/")).unwrap_or(relative_path).to_owned()
        };
        let matcher = FoliaIgnoreMatcher::create(&contents, &base_directory);
        (matcher.rule_count() > 0).then_some(matcher)
    }

    fn visit(
        dir: &Path,
        name: &str,
        relative_path: &str,
        root_name: &str,
        ignored_paths: &[String],
        matchers: &mut Vec<FoliaIgnoreMatcher>,
        ignore_override: Option<(&str, &str)>,
        ignore_files: &mut Vec<String>,
    ) -> (SnapshotNode, Vec<PathBuf>) {
        let mut node = SnapshotNode {
            name: name.to_string(),
            relative_path: relative_path.to_string(),
            ignored: false,
            children: Vec::new(),
        };
        let mut audio = Vec::new();
        let Ok(entries) = std::fs::read_dir(dir) else {
            return (node, audio);
        };
        let ignore_path = dir.join(crate::ignore::FOLIA_IGNORE_FILE_NAME);
        if ignore_path.is_file() {
            ignore_files.push(format!("{relative_path}/{}", crate::ignore::FOLIA_IGNORE_FILE_NAME));
        }
        let pushed_matcher = if let Some(matcher) = load_local_matcher(dir, relative_path, root_name, ignore_override) {
            matchers.push(matcher);
            true
        } else {
            false
        };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name());
        let import_relative = |child_rel: &str| -> String {
            child_rel.strip_prefix(&format!("{root_name}/")).unwrap_or(child_rel).to_owned()
        };
        for entry in entries {
            let path = entry.path();
            let file_name = entry.file_name().to_string_lossy().to_string();
            if file_name == crate::ignore::FOLIA_IGNORE_FILE_NAME {
                continue;
            }
            let child_rel = format!("{relative_path}/{file_name}");
            if path.is_dir() {
                if ignored_paths.iter().any(|ignored| *ignored == child_rel) {
                    // Upstream line 615: the ignored node persists empty and is not descended.
                    node.children.push(SnapshotNode {
                        name: file_name,
                        relative_path: child_rel,
                        ignored: true,
                        children: Vec::new(),
                    });
                    continue;
                }
                let relative = import_relative(&child_rel);
                if is_ignored_by_matchers(matchers, &relative, true) {
                    continue;
                }
                let (child, mut child_audio) = visit(
                    &path,
                    &file_name,
                    &child_rel,
                    root_name,
                    ignored_paths,
                    matchers,
                    ignore_override,
                    ignore_files,
                );
                node.children.push(child);
                audio.append(&mut child_audio);
            } else if crate::is_audio(&path) {
                let relative = import_relative(&child_rel);
                if !is_ignored_by_matchers(matchers, &relative, false) {
                    audio.push(path);
                }
            }
        }
        if pushed_matcher {
            matchers.pop();
        }
        (node, audio)
    }

    let mut matchers = Vec::new();
    let mut ignore_files = Vec::new();
    let (tree, audio_paths) = visit(
        root,
        root_name,
        root_name,
        root_name,
        ignored_paths,
        &mut matchers,
        ignore_override,
        &mut ignore_files,
    );
    RootWalk { tree, audio_paths, ignore_files }
}

/// Audio paths that the current scan sees but a walk with `override_relative`'s
/// `.foliaignore` replaced by `new_contents` would skip. Sorted, without writing.
pub fn preview_removed_audio_paths(
    root: &Path,
    root_name: &str,
    ignored_paths: &[String],
    override_relative: &str,
    new_contents: &str,
) -> Vec<PathBuf> {
    let before: std::collections::HashSet<PathBuf> = walk_root(root, root_name, ignored_paths).audio_paths.into_iter().collect();
    let after: std::collections::HashSet<PathBuf> = walk_root_internal(
        root,
        root_name,
        ignored_paths,
        Some((override_relative, new_contents)),
    )
    .audio_paths
    .into_iter()
    .collect();
    let mut removed: Vec<PathBuf> = before.difference(&after).cloned().collect();
    removed.sort();
    removed
}

/// Root leaf folder name keying the snapshot, upstream's `rootFolderName`.
pub fn root_folder_name(root: &Path) -> String {
    root.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| root.to_string_lossy().to_string())
}

pub(crate) fn ensure_schema(conn: &rusqlite::Connection) -> Result<(), LibraryError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS scan_snapshots (
            root_path TEXT PRIMARY KEY,
            scanned_at INTEGER NOT NULL,
            ignored_paths TEXT NOT NULL DEFAULT '[]',
            tree_json TEXT NOT NULL DEFAULT '{}'
        );",
    )?;
    Ok(())
}

pub(crate) fn save_snapshot(
    conn: &rusqlite::Connection,
    root_path: &str,
    snapshot: &RootSnapshot,
) -> Result<(), LibraryError> {
    let ignored = serde_json::to_string(&snapshot.ignored_paths).unwrap_or_else(|_| "[]".into());
    let tree = serde_json::to_string(&snapshot.tree).unwrap_or_else(|_| "{}".into());
    conn.execute(
        "INSERT INTO scan_snapshots (root_path, scanned_at, ignored_paths, tree_json)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(root_path) DO UPDATE SET scanned_at = ?2, ignored_paths = ?3, tree_json = ?4",
        params![root_path, snapshot.scanned_at, ignored, tree],
    )?;
    Ok(())
}

fn parse_tree(root_path: &str, tree_json: &str) -> SnapshotNode {
    let fallback = root_folder_name(Path::new(root_path));
    serde_json::from_str(tree_json).unwrap_or(SnapshotNode {
        name: fallback.clone(),
        relative_path: fallback,
        ignored: false,
        children: Vec::new(),
    })
}

pub(crate) fn load_snapshot(conn: &rusqlite::Connection, root_path: &str) -> Result<Option<RootSnapshot>, LibraryError> {
    let row = conn
        .query_row(
            "SELECT scanned_at, ignored_paths, tree_json FROM scan_snapshots WHERE root_path = ?1",
            params![root_path],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)),
        )
        .ok();
    let Some((scanned_at, ignored_json, tree_json)) = row else { return Ok(None) };
    Ok(Some(RootSnapshot {
        scanned_at,
        ignored_paths: serde_json::from_str(&ignored_json).unwrap_or_default(),
        tree: parse_tree(root_path, &tree_json),
    }))
}

/// Lists every persisted snapshot, for the tree builder.
pub(crate) fn load_all_snapshots(conn: &rusqlite::Connection) -> Result<Vec<(String, RootSnapshot)>, LibraryError> {
    let mut stmt = conn.prepare("SELECT root_path, scanned_at, ignored_paths, tree_json FROM scan_snapshots")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .map(|(root_path, scanned_at, ignored_json, tree_json)| {
            (
                root_path.clone(),
                RootSnapshot {
                    scanned_at,
                    ignored_paths: serde_json::from_str(&ignored_json).unwrap_or_default(),
                    tree: parse_tree(&root_path, &tree_json),
                },
            )
        })
        .collect())
}

/// Upstream's `setLocalFolderIgnored`: persists the literal folder path on the root's snapshot
/// and marks the node in the stored tree, creating the chain of ancestor nodes when the scan has
/// not visited them yet. Ignoring empties the node; clearing restores it as an empty entry the
/// next scan re-fills. `folder_path` is root-name-prefixed; ignoring a root itself is a no-op,
/// upstream's `if (!path.includes('/')) return`.
pub(crate) fn set_folder_ignored(
    conn: &rusqlite::Connection,
    roots: &[String],
    folder_path: &str,
    ignored: bool,
) -> Result<bool, LibraryError> {
    let path = normalize_folder_path(folder_path);
    if !path.contains('/') {
        return Ok(false);
    }
    let root_name = path.split('/').next().unwrap_or_default();
    let Some(root_path) = roots.iter().find(|root| root_folder_name(Path::new(root)) == root_name).cloned() else {
        return Ok(false);
    };
    let snapshot = load_snapshot(conn, &root_path)?;
    let scanned_at = snapshot.as_ref().map(|snap| snap.scanned_at).unwrap_or(0);
    let mut ignored_set: std::collections::BTreeSet<String> =
        snapshot.as_ref().map(|snap| snap.ignored_paths.iter().cloned().collect()).unwrap_or_default();
    if ignored {
        ignored_set.insert(path.clone());
    } else {
        ignored_set.remove(&path);
    }

    let mut tree = snapshot.map(|snap| snap.tree).unwrap_or(SnapshotNode {
        name: root_name.to_string(),
        relative_path: root_name.to_string(),
        ignored: false,
        children: Vec::new(),
    });
    // Walk/create the ancestor chain then mark the target node, upstream's loop over `parts`.
    let parts: Vec<&str> = path.split('/').collect();
    let mut node = &mut tree;
    for index in 1..parts.len() {
        let relative_path = parts[..=index].join("/");
        let position = match node.children.iter().position(|child| child.relative_path == relative_path) {
            Some(position) => position,
            None => {
                node.children.push(SnapshotNode {
                    name: parts[index].to_string(),
                    relative_path,
                    ignored: false,
                    children: Vec::new(),
                });
                node.children.len() - 1
            }
        };
        node = &mut node.children[position];
    }
    node.ignored = ignored;
    if ignored {
        node.children.clear();
    }

    save_snapshot(conn, &root_path, &RootSnapshot { scanned_at, ignored_paths: ignored_set.into_iter().collect(), tree })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignore_prefix_matching() {
        let ignored = vec!["Music/rock".to_string()];
        assert!(is_folder_ignored("Music/rock", &ignored));
        assert!(is_folder_ignored("Music/rock/live", &ignored));
        assert!(!is_folder_ignored("Music/rocky", &ignored));
        assert!(!is_folder_ignored("Music/jazz", &ignored));
    }

    #[test]
    fn walk_marks_ignored_subtree_empty_and_collects_audio() {
        let temp = std::env::temp_dir().join(format!("folia-snap-test-{}", std::process::id()));
        let root = temp.join("Music");
        std::fs::create_dir_all(root.join("rock/live")).unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::write(root.join("a.mp3"), b"x").unwrap();
        std::fs::write(root.join("rock/b.mp3"), b"x").unwrap();
        let walk = walk_root(&root, "Music", &["Music/rock".to_string()]);
        assert_eq!(walk.audio_paths.len(), 1);
        let rock = walk.tree.children.iter().find(|n| n.name == "rock").unwrap();
        assert!(rock.ignored && rock.children.is_empty());
        assert!(walk.tree.children.iter().any(|n| n.name == "empty"));
        std::fs::remove_dir_all(&temp).ok();
    }

    #[test]
    fn set_folder_ignored_creates_missing_chain() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        ensure_schema(&conn).unwrap();
        let roots = vec!["C:/music/Music".to_string()];
        assert!(set_folder_ignored(&conn, &roots, "Music/deep/nested", true).unwrap());
        let snap = load_snapshot(&conn, "C:/music/Music").unwrap().unwrap();
        assert_eq!(snap.ignored_paths, vec!["Music/deep/nested".to_string()]);
        let deep = snap.tree.children.iter().find(|n| n.name == "deep").unwrap();
        assert_eq!(deep.children[0].name, "nested");
        assert!(deep.children[0].ignored);
        // Clearing keeps the entry but unmarks it.
        assert!(set_folder_ignored(&conn, &roots, "Music/deep/nested", false).unwrap());
        let snap = load_snapshot(&conn, "C:/music/Music").unwrap().unwrap();
        assert!(snap.ignored_paths.is_empty());
        let deep = snap.tree.children.iter().find(|n| n.name == "deep").unwrap();
        assert!(!deep.children[0].ignored);
        // Root-level paths are a no-op, upstream's early return.
        assert!(!set_folder_ignored(&conn, &roots, "Music", true).unwrap());
    }
}
