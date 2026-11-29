//! Build and apply line-end decorations; tree notes live in `tree`.

use crate::config::Config;
use crate::docs::{self, LangFamily};
use crate::ext;
use crate::index::{build_local_index, line_identifiers, lookup_local};
use crate::tree;
use openidea_plugin::host;
use openidea_plugin::{Decoration, Position, Project, Range};
use std::collections::HashMap;

/// Line-end decoration set (separate from tree notes so toggles don't clobber each other).
pub const DECORATION_SET: &str = "show-comment";

/// Refresh editor decorations for one open file.
pub fn refresh_file(
    path: &str,
    text: &str,
    language: &str,
    project: Option<&Project>,
    cfg: &Config,
) -> Result<(), openidea_plugin::Error> {
    if !cfg.line_end_enabled && !cfg.tree_enabled {
        host::set_decorations(path, DECORATION_SET, &[])?;
        return Ok(());
    }

    let family = docs::lang_family(language, path);
    let is_json = language.eq_ignore_ascii_case("json")
        || path.rsplit(['/', '\\']).next().unwrap_or("").ends_with(".json");

    // File-level tree note from source doc (same set as bulk tree scan).
    if cfg.tree_enabled {
        if let Some(doc) = docs::file_top_doc(text, family) {
            let _ = host::set_file_note(
                path,
                tree::TREE_SET,
                &truncate_note(&doc, 200),
                Some(&doc),
            );
        }
    }

    if !cfg.line_end_enabled {
        host::set_decorations(path, DECORATION_SET, &[])?;
        return Ok(());
    }

    if is_json {
        return refresh_json(path, text, project, cfg);
    }

    // Docs / markup / config: tree note only (call-site line-end is noise).
    if matches!(
        family,
        LangFamily::Markdown
            | LangFamily::Config
            | LangFamily::PlainText
            | LangFamily::Hash
            | LangFamily::Html
            | LangFamily::Sql
    ) {
        host::set_decorations(path, DECORATION_SET, &[])?;
        return Ok(());
    }

    if family == LangFamily::Unknown && language.is_empty() {
        host::set_decorations(path, DECORATION_SET, &[])?;
        return Ok(());
    }

    let local = build_local_index(text, family);
    let mut remote_cache: HashMap<String, Option<String>> = HashMap::new();
    let lines: Vec<&str> = text.lines().collect();
    let vue_mask = if family == LangFamily::Vue {
        Some(docs::vue_script_line_mask(&lines))
    } else {
        None
    };
    let mut items = Vec::new();

    for (line_no, line) in lines.iter().enumerate() {
        // Vue template lines: skip identifier resolution (noise); script lines only.
        if let Some(ref mask) = vue_mask {
            if !mask.get(line_no).copied().unwrap_or(false) {
                continue;
            }
        }
        let Some(summary) = resolve_line_doc(line, &local, project, &mut remote_cache) else {
            continue;
        };
        let summary = truncate_summary(&summary, cfg.summary_max);
        if docs::line_already_has_comment(line, &summary) {
            continue;
        }
        let col = line.encode_utf16().count() as u32;
        let at = Position::new(line_no as u32, col);
        items.push(Decoration {
            range: Range::new(at, at),
            style: "muted".into(),
            hover: Some(summary.clone()),
            after: Some(format!("{}{summary}", cfg.prefix)),
        });
        if items.len() >= 2000 {
            break;
        }
    }
    host::set_decorations(path, DECORATION_SET, &items)?;
    Ok(())
}

fn refresh_json(
    path: &str,
    text: &str,
    project: Option<&Project>,
    cfg: &Config,
) -> Result<(), openidea_plugin::Error> {
    let mut keys = HashMap::new();
    if let Some(p) = project {
        // Only companion / same-stem TSV — never merge every `*.json.tsv` in the repo.
        for cand in ext::companion_json_tsv_names(path) {
            if let Ok(body) = p.read_file(&cand) {
                for (k, v) in ext::parse_tsv_map(&body) {
                    keys.entry(k).or_insert(v);
                }
            }
        }
    }

    let mut items = Vec::new();
    for (line_no, note) in ext::json_line_notes(text, &keys) {
        let summary = truncate_summary(&note, cfg.summary_max);
        let line = text.lines().nth(line_no).unwrap_or("");
        if docs::line_already_has_comment(line, &summary) {
            continue;
        }
        let col = line.encode_utf16().count() as u32;
        let at = Position::new(line_no as u32, col);
        items.push(Decoration {
            range: Range::new(at, at),
            style: "muted".into(),
            hover: Some(summary.clone()),
            after: Some(format!("{}{summary}", cfg.prefix)),
        });
        if items.len() >= 2000 {
            break;
        }
    }
    host::set_decorations(path, DECORATION_SET, &items)?;
    Ok(())
}

fn truncate_note(s: &str, max: usize) -> String {
    let flat: String = s.chars().map(|c| if matches!(c, '\n' | '\r') { ' ' } else { c }).collect();
    let flat = flat.trim();
    let mut n = 0;
    for (i, _) in flat.char_indices() {
        if n == max {
            return flat[..i].to_string();
        }
        n += 1;
    }
    flat.to_string()
}

fn truncate_summary(s: &str, max: usize) -> String {
    truncate_note(s, max)
}

fn resolve_line_doc(
    line: &str,
    local: &HashMap<String, String>,
    project: Option<&Project>,
    remote_cache: &mut HashMap<String, Option<String>>,
) -> Option<String> {
    for name in line_identifiers(line) {
        if let Some(doc) = lookup_local(local, &name) {
            return Some(doc.to_string());
        }
        if let Some(p) = project {
            if let Some(cached) = remote_cache.get(&name) {
                if let Some(doc) = cached {
                    return Some(doc.clone());
                }
                continue;
            }
            let doc = resolve_via_symbols(p, &name);
            remote_cache.insert(name.clone(), doc.clone());
            if let Some(doc) = doc {
                return Some(doc);
            }
        }
    }
    None
}

fn resolve_via_symbols(project: &Project, name: &str) -> Option<String> {
    let symbols = project.symbols(name, 16).ok()?;
    for sym in symbols {
        if sym.name != name {
            continue;
        }
        let path = &sym.location.path;
        let text = project
            .document(path)
            .map(|d| d.text)
            .or_else(|_| project.read_file(path))
            .ok()?;
        let family = docs::lang_family("", path);
        let lines: Vec<&str> = text.lines().collect();
        let line = sym.location.range.start.line as usize;
        if line < lines.len() {
            if let Some(doc) = docs::doc_above(&lines, line, family) {
                return Some(doc);
            }
            for delta in 0..=5 {
                let l = line + delta;
                if l >= lines.len() {
                    break;
                }
                if let Some(doc) = docs::doc_above(&lines, l, family) {
                    return Some(doc);
                }
            }
        }
        // Fallback: scan file for a declaration of `name(` / `name ` with a doc above.
        if let Some(doc) = scan_file_for_named_doc(&lines, name, family) {
            return Some(doc);
        }
    }
    None
}

fn scan_file_for_named_doc(lines: &[&str], name: &str, family: LangFamily) -> Option<String> {
    let needle_paren = format!("{name}(");
    let needle_space = format!("{name} ");
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.contains(&needle_paren) || t.contains(&needle_space) {
            if let Some(doc) = docs::doc_above(lines, i, family) {
                return Some(doc);
            }
        }
    }
    None
}

pub fn clear_all() {
    let _ = host::clear_decorations(DECORATION_SET);
    let _ = host::clear_file_decorations(DECORATION_SET);
    let _ = host::clear_file_decorations(tree::TREE_SET);
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn paints_call_site_from_local_doc() {
        let host = MockHost::install().with_capabilities(&["project.read", "editor.read"]);
        let src = "/**\n * Greets user.\n */\nvoid hello() {}\n\nvoid main() {\n  hello();\n}\n";
        host.open_editor("/project/A.java", "java", src, &[]);
        let cfg = Config::default();
        refresh_file("/project/A.java", src, "java", None, &cfg).unwrap();
        let decos = host.decorations();
        let items = decos.get(&("show-comment".into(), "/project/A.java".into())).expect("set");
        assert!(
            items.iter().any(|d| d.after.as_deref() == Some(" // Greets user.")),
            "{items:?}"
        );
    }

    #[test]
    fn disabled_clears_line_end() {
        let host = MockHost::install().with_capabilities(&["project.read", "editor.read"]);
        let src = "/// hi\nfn foo() {}\nfn bar() { foo(); }\n";
        host.open_editor("/project/a.rs", "rust", src, &[]);
        let mut cfg = Config::default();
        refresh_file("/project/a.rs", src, "rust", None, &cfg).unwrap();
        cfg.line_end_enabled = false;
        refresh_file("/project/a.rs", src, "rust", None, &cfg).unwrap();
        let decos = host.decorations();
        let items = decos.get(&("show-comment".into(), "/project/a.rs".into())).expect("set");
        assert!(items.is_empty());
    }

    #[test]
    fn paints_json_from_tsv() {
        let host = MockHost::install().with_capabilities(&["project.read", "editor.read"]);
        host.add_file("/project/demo.json.tsv", "name\t姓名\n");
        let json = "{\n  \"name\": \"x\"\n}\n";
        host.open_editor("/project/demo.json", "json", json, &[]);
        let cfg = Config::default();
        let projects = openidea_plugin::host::projects().unwrap_or_default();
        refresh_file("/project/demo.json", json, "json", projects.first(), &cfg).unwrap();
        let decos = host.decorations();
        let items = decos.get(&("show-comment".into(), "/project/demo.json".into())).expect("set");
        assert!(
            items.iter().any(|d| d.after.as_deref() == Some(" // 姓名")),
            "{items:?}"
        );
    }
}
