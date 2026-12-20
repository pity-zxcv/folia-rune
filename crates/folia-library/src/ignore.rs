//! `.foliaignore` rule parsing and matching, ported from upstream
//! `src/utils/foliaIgnore.ts`. Rules follow gitignore syntax: one rule per
//! line, `#` comments, `!` negation, trailing `/` directory-only, leading `/`
//! anchored to the directory holding the file. Nested `.foliaignore` files
//! apply to their own directory subtree and override inherited decisions.

use std::path::{Path, PathBuf};

use regex::Regex;

use crate::{Library, LibraryError};

/// The `.foliaignore` file name used by every imported root.
pub const FOLIA_IGNORE_FILE_NAME: &str = ".foliaignore";

#[derive(Debug, Clone)]
struct Rule {
    negated: bool,
    directory_only: bool,
    matcher: Regex,
}

/// One compiled `.foliaignore` file (or an empty matcher when it had no rules).
#[derive(Debug, Clone, Default)]
pub struct FoliaIgnoreMatcher {
    rules: Vec<Rule>,
    base_directory: String,
}

/// Upstream `normalizePath`.
pub fn normalize_ignore_path(value: &str) -> String {
    let replaced = value.replace('\\', "/");
    let without_dot = replaced.strip_prefix("./").unwrap_or(&replaced);
    without_dot.trim_matches('/').to_owned()
}

fn escape_regex_character(character: char) -> String {
    if matches!(character, '\\' | '^' | '$' | '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|') {
        format!("\\{character}")
    } else {
        character.to_string()
    }
}

/// Compiles the glob subset used by gitignore for path and basename matching.
fn compile_glob_body(glob: &str) -> String {
    let chars: Vec<char> = glob.chars().collect();
    let mut result = String::new();
    let mut index = 0;
    while index < chars.len() {
        let character = chars[index];
        if character == '*' {
            if chars.get(index + 1) == Some(&'*') {
                index += 1;
                if chars.get(index + 1) == Some(&'/') {
                    index += 1;
                    result.push_str("(?:.*/)?");
                } else {
                    result.push_str(".*");
                }
            } else {
                result.push_str("[^/]*");
            }
        } else if character == '?' {
            result.push_str("[^/]");
        } else if character == '[' {
            let closing = chars.iter().enumerate().skip(index + 1).find(|(_, ch)| **ch == ']').map(|(i, _)| i);
            if let Some(closing) = closing
                && closing > index + 1
            {
                let raw_class: String = chars[index + 1..closing].iter().collect();
                let normalized =
                    if let Some(stripped) = raw_class.strip_prefix('!') { format!("^{stripped}") } else { raw_class };
                result.push('[');
                result.push_str(&normalized.replace('\\', "\\\\"));
                result.push(']');
                index = closing;
            } else {
                result.push_str(&escape_regex_character(character));
            }
        } else {
            result.push_str(&escape_regex_character(character));
        }
        index += 1;
    }
    result
}

fn parse_rule(source_line: &str) -> Option<Rule> {
    let mut line = source_line.trim_end_matches('\r').trim().to_owned();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let escaped_leading_marker = line.starts_with("\\#") || line.starts_with("\\!");
    if escaped_leading_marker {
        line.remove(0);
    }
    let negated = !escaped_leading_marker && line.starts_with('!');
    if negated {
        line.remove(0);
    }
    if line.is_empty() {
        return None;
    }
    let directory_only = line.ends_with('/');
    if directory_only {
        line.pop();
    }
    let anchored = line.starts_with('/');
    if anchored {
        line.remove(0);
    }
    let normalized_pattern = normalize_ignore_path(&line);
    if normalized_pattern.is_empty() {
        return None;
    }
    let pattern_has_slash = normalized_pattern.contains('/');
    let body = compile_glob_body(&normalized_pattern);
    let pattern = if anchored || pattern_has_slash {
        format!("^{body}$")
    } else {
        format!("(?:^|/){body}$")
    };
    let matcher = Regex::new(&pattern).ok()?;
    Some(Rule { negated, directory_only, matcher })
}

impl FoliaIgnoreMatcher {
    /// Upstream `createFoliaIgnoreMatcher`; `base_directory` is the
    /// root-relative folder holding the file ("" for the imported root).
    pub fn create(contents: &str, base_directory: &str) -> Self {
        let stripped = contents.strip_prefix('\u{feff}').unwrap_or(contents);
        let rules = stripped.split('\n').filter_map(parse_rule).collect();
        Self { rules, base_directory: normalize_ignore_path(base_directory) }
    }

    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    /// Upstream `getDecision`: the last matching rule wins; `None` when no
    /// rule decides or the path lies outside this file's base directory.
    pub fn get_decision(&self, relative_path: &str, is_directory: bool) -> Option<bool> {
        let normalized_path = normalize_ignore_path(relative_path);
        let local_path = if self.base_directory.is_empty() {
            normalized_path
        } else if let Some(rest) = normalized_path.strip_prefix(&format!("{}/", self.base_directory)) {
            rest.to_owned()
        } else if normalized_path == self.base_directory {
            String::new()
        } else {
            return None;
        };
        if local_path.is_empty() {
            return None;
        }
        let mut decision = None;
        for rule in &self.rules {
            if rule.directory_only && !is_directory {
                continue;
            }
            if rule.matcher.is_match(&local_path) {
                decision = Some(!rule.negated);
            }
        }
        decision
    }

    pub fn is_ignored(&self, relative_path: &str, is_directory: bool) -> bool {
        self.get_decision(relative_path, is_directory) == Some(true)
    }
}

/// Upstream `isIgnoredByFoliaMatchers`: later matchers (deeper files) override
/// earlier decisions.
pub fn is_ignored_by_matchers(matchers: &[FoliaIgnoreMatcher], relative_path: &str, is_directory: bool) -> bool {
    let mut ignored = false;
    for matcher in matchers {
        if let Some(decision) = matcher.get_decision(relative_path, is_directory) {
            ignored = decision;
        }
    }
    ignored
}

/// Read one `.foliaignore` file; unreadable files count as empty.
pub fn read_ignore_file(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// What saving a `.foliaignore` would remove from the library, computed without writing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IgnoreRemovalPreview {
    pub removed_track_ids: Vec<i64>,
    pub in_playlist_count: usize,
    pub removed_paths: Vec<PathBuf>,
}

impl Library {
    /// Preview a saved `.foliaignore` (`override_relative` is its root-name
    /// prefixed path, e.g. `Music/sub/.foliaignore`): compares the current
    /// scan walk with one where that file carries `new_contents`, maps removed
    /// audio paths to library tracks, and counts those sitting in playlists.
    pub fn preview_ignore_removal(
        &self,
        root: &Path,
        override_relative: &str,
        new_contents: &str,
    ) -> Result<IgnoreRemovalPreview, LibraryError> {
        let root_key = crate::utf8(root)?.to_string();
        let ignored = crate::snapshot::load_snapshot(&self.conn, &root_key)?
            .map(|snapshot| snapshot.ignored_paths)
            .unwrap_or_default();
        let root_name = crate::snapshot::root_folder_name(root);
        let removed_paths = crate::snapshot::preview_removed_audio_paths(
            root,
            &root_name,
            &ignored,
            override_relative,
            new_contents,
        );
        let removed_set: std::collections::HashSet<PathBuf> = removed_paths.iter().cloned().collect();
        let tracks = self.tracks()?;
        let removed_track_ids: Vec<i64> = tracks
            .iter()
            .filter(|track| removed_set.contains(&track.path))
            .map(|track| track.id)
            .collect();
        let in_playlist_count = if removed_track_ids.is_empty() {
            0
        } else {
            let marks = std::iter::repeat_n("?", removed_track_ids.len()).collect::<Vec<_>>().join(",");
            let mut ids: Vec<i64> = removed_track_ids.clone();
            let sql = format!("SELECT COUNT(DISTINCT track_id) FROM playlist_entries WHERE track_id IN ({marks})");
            let mut stmt = self.conn.prepare(&sql)?;
            let entry_count: i64 = stmt.query_row(rusqlite::params_from_iter(ids.drain(..)), |row| row.get(0))?;
            entry_count.max(0) as usize
        };
        Ok(IgnoreRemovalPreview { removed_track_ids, in_playlist_count, removed_paths })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matcher_matches_gitignore_subset_with_negation_and_directory_only() {
        let matcher = FoliaIgnoreMatcher::create(
            "# comment\nCache/\n*.tmp.mp3\n!keep.tmp.mp3\n/sub/only.mp3\n**/live/*.mp3\n\\#literal.txt\n",
            "",
        );
        assert_eq!(matcher.rule_count(), 6);
        assert!(matcher.is_ignored("Cache", true));
        assert!(!matcher.is_ignored("Cache", false), "directory-only rule skips files");
        assert!(matcher.is_ignored("deep/Cache", true), "basename directory rule matches nested dirs");
        assert!(matcher.is_ignored("a/b.tmp.mp3", false));
        assert!(!matcher.is_ignored("a/keep.tmp.mp3", false), "negation overrides earlier rule");
        assert!(matcher.is_ignored("sub/only.mp3", false));
        assert!(!matcher.is_ignored("other/sub/only.mp3", false), "anchored rule only matches root path");
        assert!(matcher.is_ignored("x/live/y.mp3", false));
        assert!(!matcher.is_ignored("x/live/y.flac", false));
        assert!(matcher.is_ignored("somewhere/#literal.txt", false));
    }

    #[test]
    fn nested_base_directory_scopes_rules_and_inherited_order_overrides() {
        let root = FoliaIgnoreMatcher::create("*.mp3\n", "");
        let nested = FoliaIgnoreMatcher::create("!keep.mp3\n*.flac\n", "Album");
        assert_eq!(root.get_decision("Album/song.mp3", false), Some(true));
        assert_eq!(nested.get_decision("Album/keep.mp3", false), Some(false));
        assert_eq!(nested.get_decision("Other/keep.mp3", false), None);
        let matchers = vec![root, nested];
        assert!(!is_ignored_by_matchers(&matchers, "Album/keep.mp3", false));
        assert!(is_ignored_by_matchers(&matchers, "Album/other.mp3", false));
        assert!(is_ignored_by_matchers(&matchers, "Album/take.flac", false));
    }

    #[test]
    fn character_classes_and_question_mark_match() {
        let matcher = FoliaIgnoreMatcher::create("track[0-9]?.mp3\n", "");
        assert!(matcher.is_ignored("track12.mp3", false));
        assert!(!matcher.is_ignored("trackAB.mp3", false));
    }

    #[test]
    fn scan_applies_foliaignore_and_preview_reports_songs_leaving() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Music");
        std::fs::create_dir_all(root.join("Skip")).unwrap();
        std::fs::write(root.join("keep.mp3"), b"not-audio").unwrap();
        std::fs::write(root.join("drop.tmp.mp3"), b"not-audio").unwrap();
        std::fs::write(root.join("Skip/inside.mp3"), b"not-audio").unwrap();
        std::fs::write(root.join(".foliaignore"), "*.tmp.mp3\nSkip/\n").unwrap();
        let db = temp.path().join("library.db");
        let mut library = Library::open(&db).unwrap();
        library.add_folder(&root).unwrap();
        library.scan().unwrap();
        let tracks = library.tracks().unwrap();
        let names: Vec<String> = tracks
            .iter()
            .filter_map(|track| track.path.file_name().map(|name| name.to_string_lossy().into_owned()))
            .collect();
        assert_eq!(names, vec!["keep.mp3".to_owned()]);

        let preview = library
            .preview_ignore_removal(&root, "Music/.foliaignore", "*.mp3\n")
            .unwrap();
        assert_eq!(preview.removed_track_ids.len(), 1, "keep.mp3 would leave under *.mp3");
        assert_eq!(preview.in_playlist_count, 0);

        let restored = library.preview_ignore_removal(&root, "Music/.foliaignore", "").unwrap();
        assert!(restored.removed_track_ids.is_empty(), "empty rules remove nothing");
        let walk = crate::snapshot::walk_root(&root, "Music", &[]);
        assert!(walk.ignore_files.contains(&"Music/.foliaignore".to_owned()));
    }
}
