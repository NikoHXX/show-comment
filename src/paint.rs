//! Build and apply line-end decorations; tree notes live in `tree`.

use crate::config::Config;
use crate::docs::{self, LangFamily};
use crate::ext;
use crate::index::{build_local_index, line_identifiers};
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
            | LangFamily::Batch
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
        let summary = truncate_note(&summary, cfg.summary_max);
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
        let summary = truncate_note(&note, cfg.summary_max);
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

fn resolve_line_doc(
    line: &str,
    local: &HashMap<String, String>,
    project: Option<&Project>,
    remote_cache: &mut HashMap<String, Option<String>>,
) -> Option<String> {
    for name in line_identifiers(line) {
        if let Some(doc) = local.get(&name) {
            return Some(doc.clone());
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
        // Only the symbol's own line — no nearby-line walk / whole-file substring scan
        // (those heuristics mixed unrelated docs for short names like `p`).
        if line < lines.len() {
            if let Some(doc) = docs::doc_above(&lines, line, family) {
                return Some(doc);
            }
        }
    }
    None
}

pub fn clear_all() {
    let _ = host::clear_decorations(DECORATION_SET);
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
    fn does_not_paint_javadoc_html_as_call_site() {
        let host = MockHost::install().with_capabilities(&["project.read", "editor.read"]);
        // Regression: bare `<p>` used to resolve as symbol `p` and steal that method's doc.
        let src = "\
/**
 * Class summary.
 *
 * <p>
 * body
 * </p>
 */
class Demo {
  /** Preset voice. */
  void p() {}
  void main() { p(); }
}
";
        host.open_editor("/project/Demo.java", "java", src, &[]);
        let cfg = Config::default();
        refresh_file("/project/Demo.java", src, "java", None, &cfg).unwrap();
        let decos = host.decorations();
        let items = decos
            .get(&("show-comment".into(), "/project/Demo.java".into()))
            .expect("set");

        let lines: Vec<&str> = src.lines().collect();
        let html_lines: Vec<u32> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| {
                let t = line.trim();
                t == "* <p>" || t == "* </p>"
            })
            .map(|(i, _)| i as u32)
            .collect();
        assert_eq!(html_lines.len(), 2, "fixture must contain <p> and </p> lines");

        assert!(
            items
                .iter()
                .any(|d| d.after.as_deref() == Some(" // Preset voice.")),
            "call site p() should still paint: {items:?}"
        );
        for d in items {
            assert!(
                !html_lines.contains(&d.range.start.line),
                "Javadoc HTML line must not get a line-end note: line={} after={:?}",
                d.range.start.line,
                d.after
            );
        }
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
    fn batch_file_skips_line_end_notes() {
        let host = MockHost::install().with_capabilities(&["project.read", "editor.read"]);
        let src = "@echo off\nREM Build the Windows package\ncall mvn package\n";
        host.open_editor("/project/build.bat", "bat", src, &[]);
        let cfg = Config::default();
        refresh_file("/project/build.bat", src, "bat", None, &cfg).unwrap();
        let decos = host.decorations();
        let items = decos
            .get(&("show-comment".into(), "/project/build.bat".into()))
            .expect("set");
        assert!(items.is_empty(), "{items:?}");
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
