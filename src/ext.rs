//! External comment tables (`.json.tsv`, `.tree.tsv`, and similar).
//!
//! - `*.tree.tsv` — folder/file notes (`name_or_relpath <TAB> note`)
//!   - folder named `-1` → keys apply one level up
//!   - `%` / `_` → SQL LIKE–style match under the apply base
//!   - path segment `doc` → matches any single directory name
//! - `*.json.tsv` / companion `.tsv` — JSON field key notes

use openidea_plugin::Project;
use std::collections::HashMap;

/// Parse a TSV body into key → note (first column → rest joined).
pub fn parse_tsv_map(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, note) = match line.split_once('\t') {
            Some((k, n)) => (k.trim(), n.trim()),
            None => continue,
        };
        if key.is_empty() || note.is_empty() {
            continue;
        }
        map.entry(key.to_string()).or_insert_with(|| note.to_string());
    }
    map
}

/// Directory that tree.tsv keys are resolved against.
/// If the tsv lives in a folder named `-1`, apply notes one directory level up.
pub fn apply_base_dir(tsv_path: &str) -> Option<String> {
    let dir = parent_dir(tsv_path)?;
    let name = dir.rsplit(['/', '\\']).next().unwrap_or("");
    if name == "-1" {
        parent_dir(&dir).or(Some(dir))
    } else {
        Some(dir)
    }
}

/// Resolve a tree.tsv key to one or more absolute paths under the project.
pub fn expand_tree_targets(project: &Project, tsv_path: &str, key: &str) -> Vec<String> {
    let Some(base) = apply_base_dir(tsv_path) else {
        return vec![];
    };
    let key = key.trim();
    let key = key.strip_prefix("./").or_else(|| key.strip_prefix(".\\")).unwrap_or(key);
    let key = key.replace('\\', "/");
    if key.is_empty() {
        return vec![];
    }
    if looks_abs(&key) {
        return vec![key];
    }

    let needs_glob = key.contains('%') || key.contains('_') || key.split('/').any(|s| s == "doc");
    if !needs_glob {
        return vec![join_base(&base, &key)];
    }

    let glob_rel = key_to_glob(&key);
    let pattern = format!("{}/{}", base.trim_end_matches('/').replace('\\', "/"), glob_rel);
    // Prefer files; also try as directory-only by matching the path itself via find.
    let mut out = project.find_files(&pattern, 200).unwrap_or_default();
    if out.is_empty() {
        // Fallback: broader search then filter with LIKE (`doc` → `%`)
        let like_pat = key_to_like(&key);
        let broad = format!("{}/**", base.trim_end_matches('/').replace('\\', "/"));
        for path in project.find_files(&broad, 2000).unwrap_or_default() {
            if let Some(rel) = path_relative_to(&path, &base) {
                if like_match(&like_pat, &rel) {
                    out.push(path);
                }
            }
        }
    }
    out
}

fn key_to_like(key: &str) -> String {
    key.split('/')
        .map(|s| if s == "doc" { "%" } else { s })
        .collect::<Vec<_>>()
        .join("/")
}

/// Convert a LIKE / `doc`-segment key into a glob relative to base.
fn key_to_glob(key: &str) -> String {
    let mut parts = Vec::new();
    for seg in key.split('/') {
        if seg == "doc" {
            parts.push("*".to_string());
            continue;
        }
        let mut out = String::new();
        for c in seg.chars() {
            match c {
                '%' => out.push('*'),
                '_' => out.push('?'),
                '*' | '?' | '[' | ']' | '{' | '}' => {
                    out.push('[');
                    out.push(c);
                    out.push(']');
                }
                _ => out.push(c),
            }
        }
        parts.push(out);
    }
    parts.join("/")
}

fn like_match(pattern: &str, text: &str) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = text.chars().collect();
    like_rec(&pat, 0, &txt, 0)
}

fn like_rec(pat: &[char], pi: usize, txt: &[char], ti: usize) -> bool {
    if pi == pat.len() {
        return ti == txt.len();
    }
    match pat[pi] {
        '%' => {
            // Also allow `doc` semantics already expanded before like_match for path segs —
            // here `%` is greedy any.
            if like_rec(pat, pi + 1, txt, ti) {
                return true;
            }
            if ti < txt.len() {
                return like_rec(pat, pi, txt, ti + 1);
            }
            false
        }
        '_' => {
            if ti < txt.len() {
                like_rec(pat, pi + 1, txt, ti + 1)
            } else {
                false
            }
        }
        c => {
            if ti < txt.len() && txt[ti] == c {
                like_rec(pat, pi + 1, txt, ti + 1)
            } else {
                false
            }
        }
    }
}

fn path_relative_to(path: &str, base: &str) -> Option<String> {
    let path_n = path.replace('\\', "/");
    let base_n = base.replace('\\', "/").trim_end_matches('/').to_string();
    if !path_n.to_ascii_lowercase().starts_with(&base_n.to_ascii_lowercase()) {
        return None;
    }
    if path_n.len() <= base_n.len() {
        return None;
    }
    let rest = path_n[base_n.len()..].trim_start_matches('/');
    if rest.is_empty() {
        None
    } else {
        Some(rest.to_string())
    }
}

fn join_base(base: &str, key: &str) -> String {
    format!("{}/{}", base.trim_end_matches(['/', '\\']).replace('\\', "/"), key.trim_start_matches('/'))
}

/// Resolve a tree.tsv entry to an absolute path under `tsv_dir` (legacy exact helper).
#[allow(dead_code)]
pub fn resolve_tree_target(tsv_dir: &str, key: &str) -> String {
    let key = key.trim();
    let key = key.strip_prefix("./").or_else(|| key.strip_prefix(".\\")).unwrap_or(key);
    let key = key.replace('\\', "/");
    join_base(tsv_dir, &key)
}

fn looks_abs(path: &str) -> bool {
    path.starts_with('/')
        || (path.len() >= 3
            && path.as_bytes()[0].is_ascii_alphabetic()
            && path.as_bytes()[1] == b':'
            && (path.as_bytes()[2] == b'/' || path.as_bytes()[2] == b'\\'))
}

/// Parent directory of a file path.
pub fn parent_dir(path: &str) -> Option<String> {
    let p = path.trim_end_matches(['/', '\\']);
    let (dir, _) = p.rsplit_once(['/', '\\'])?;
    if dir.is_empty() {
        None
    } else {
        Some(dir.to_string())
    }
}

/// Find a companion TSV for a JSON file: `foo.json` → `foo.json.tsv` or `foo.tsv`.
pub fn companion_json_tsv_names(json_path: &str) -> Vec<String> {
    let name = json_path.rsplit(['/', '\\']).next().unwrap_or(json_path);
    let dir = parent_dir(json_path).unwrap_or_else(|| ".".into());
    let mut out = Vec::new();
    out.push(format!("{dir}/{name}.tsv"));
    if let Some(stem) = name.strip_suffix(".json") {
        out.push(format!("{dir}/{stem}.tsv"));
        out.push(format!("{dir}/{stem}.json.tsv"));
    }
    out
}

/// Apply JSON key notes: for each line with `"key"`, return (line_no, note).
pub fn json_line_notes(json_text: &str, keys: &HashMap<String, String>) -> Vec<(usize, String)> {
    if keys.is_empty() {
        return vec![];
    }
    let mut out = Vec::new();
    for (i, line) in json_text.lines().enumerate() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix('"') {
            if let Some(end) = rest.find('"') {
                let key = &rest[..end];
                if let Some(note) = keys.get(key) {
                    out.push((i, note.clone()));
                    continue;
                }
                if let Some(note) = keys.iter().find(|(k, _)| keys_equiv(k, key)).map(|(_, n)| n.clone()) {
                    out.push((i, note));
                }
            }
        }
    }
    out
}

fn keys_equiv(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    normalize_key(a) == normalize_key(b)
}

fn normalize_key(s: &str) -> String {
    s.chars()
        .filter(|c| *c != '_' && *c != '-')
        .flat_map(|c| c.to_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tree_tsv() {
        let m = parse_tsv_map("# c\nscript\t脚本与工具\nruoyi-example\t例子模块\n");
        assert_eq!(m.get("script").map(|s| s.as_str()), Some("脚本与工具"));
    }

    #[test]
    fn json_field_lines() {
        let keys = parse_tsv_map("userName\t用户名\nuser_id\t用户ID\n");
        let json = "{\n  \"userName\": \"a\",\n  \"user_id\": 1\n}\n";
        let notes = json_line_notes(json, &keys);
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].1, "用户名");
    }

    #[test]
    fn resolve_relative() {
        let p = resolve_tree_target("D:/proj/doc", "script");
        assert!(p.ends_with("/script"));
    }

    #[test]
    fn apply_base_minus_one() {
        assert_eq!(
            apply_base_dir("D:/proj/module/-1/notes.tree.tsv").as_deref(),
            Some("D:/proj/module")
        );
        assert_eq!(
            apply_base_dir("D:/proj/module/notes.tree.tsv").as_deref(),
            Some("D:/proj/module")
        );
    }

    #[test]
    fn like_and_doc_glob() {
        assert!(like_match("script%", "script-tools"));
        assert!(like_match("a_c", "abc"));
        assert!(!like_match("a_c", "ac"));
        assert_eq!(key_to_glob("doc/foo"), "*/foo");
        assert_eq!(key_to_glob("pre%"), "pre*");
    }
}
