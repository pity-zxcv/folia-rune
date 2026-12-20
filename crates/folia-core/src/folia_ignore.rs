//! `.foliaignore` root-rule parsing and import-relative path matching.

use regex::Regex;

#[derive(Debug)]
struct FoliaIgnoreRule {
    negated: bool,
    directory_only: bool,
    matcher: Regex,
}

pub struct FoliaIgnoreMatcher {
    rules: Vec<FoliaIgnoreRule>,
    base_directory: String,
}

impl FoliaIgnoreMatcher {
    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    pub fn decision(&self, relative_path: &str, is_directory: bool) -> Option<bool> {
        let normalized_path = normalize_path(relative_path);
        let local_path = if self.base_directory.is_empty() {
            normalized_path
        } else if normalized_path.starts_with(&format!("{}/", self.base_directory)) {
            normalized_path[self.base_directory.len() + 1..].to_owned()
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
        self.decision(relative_path, is_directory) == Some(true)
    }
}

fn normalize_path(value: &str) -> String {
    let value = value.replace('\\', "/");
    let value = value.strip_prefix("./").unwrap_or(&value);
    value.trim_matches('/').to_owned()
}

fn escape_regex_character(character: char) -> String {
    if "\\^$.*+?()[]{}|".contains(character) {
        format!("\\{character}")
    } else {
        character.to_string()
    }
}

fn compile_glob_body(glob: &str) -> String {
    let chars = glob.chars().collect::<Vec<_>>();
    let mut result = String::new();
    let mut index = 0usize;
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
            let mut closing = index + 1;
            while closing < chars.len() && chars[closing] != ']' {
                closing += 1;
            }
            if closing > index + 1 && closing < chars.len() {
                let raw = chars[index + 1..closing].iter().collect::<String>();
                let normalized = raw.strip_prefix('!').map(|rest| format!("^{rest}")).unwrap_or(raw);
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

fn parse_rule(source_line: &str) -> Option<FoliaIgnoreRule> {
    let mut line = source_line.strip_suffix('\r').unwrap_or(source_line).trim().to_owned();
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
    let normalized_pattern = normalize_path(&line);
    if normalized_pattern.is_empty() {
        return None;
    }
    let body = compile_glob_body(&normalized_pattern);
    let source = if anchored || normalized_pattern.contains('/') {
        format!("^{body}$")
    } else {
        format!("(?:^|/){body}$")
    };
    Some(FoliaIgnoreRule { negated, directory_only, matcher: Regex::new(&source).ok()? })
}

pub fn create_folia_ignore_matcher(contents: &str, base_directory: &str) -> FoliaIgnoreMatcher {
    let rules = contents
        .trim_start_matches('\u{feff}')
        .split('\n')
        .filter_map(parse_rule)
        .collect();
    FoliaIgnoreMatcher { rules, base_directory: normalize_path(base_directory) }
}

/// Later matchers override earlier ones exactly as upstream's ordered matcher list.
pub fn is_ignored_by_folia_matchers(matchers: &[&FoliaIgnoreMatcher], relative_path: &str, is_directory: bool) -> bool {
    let mut ignored = false;
    for matcher in matchers {
        if let Some(decision) = matcher.decision(relative_path, is_directory) {
            ignored = decision;
        }
    }
    ignored
}
