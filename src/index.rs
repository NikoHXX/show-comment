//! Local declaration→doc index and per-line identifier extraction.

use crate::docs::{self, LangFamily};
use std::collections::HashMap;

/// Max identifiers considered per source line (rightmost first).
pub const IDS_PER_LINE: usize = 3;

const KEYWORDS: &[&str] = &[
    "abstract", "as", "assert", "async", "await", "break", "case", "catch", "class", "const", "continue",
    "crate", "def", "default", "defer", "del", "do", "elif", "else", "enum", "except", "export", "extends",
    "extern", "false", "False", "final", "finally", "fn", "for", "from", "fun", "function", "go", "goto",
    "if", "impl", "import", "in", "interface", "is", "lambda", "let", "match", "mod", "module", "mut",
    "new", "None", "null", "package", "private", "protected", "pub", "public", "pass", "raise", "return",
    "self", "Self", "static", "struct", "super", "switch", "this", "throw", "trait", "true", "True", "try",
    "type", "typeof", "unsafe", "use", "var", "void", "while", "with", "yield", "where", "override",
    "open", "internal", "typealias", "companion", "object", "data", "sealed", "suspend", "val", "when",
    "channel", "select", "range", "map", "chan", "func", "package", "string", "int", "int32", "int64",
    "bool", "byte", "float", "double", "long", "short", "char", "any", "Any", "undefined", "number",
    "boolean", "never", "unknown", "Record", "Partial", "Readonly", "Promise",
];

/// Build name → doc summary for declarations in `text`.
pub fn build_local_index(text: &str, family: LangFamily) -> HashMap<String, String> {
    let lines: Vec<&str> = text.lines().collect();
    let script_mask = if family == LangFamily::Vue {
        Some(docs::vue_script_line_mask(&lines))
    } else {
        None
    };
    let mut map = HashMap::new();
    for (i, line) in lines.iter().enumerate() {
        if let Some(ref mask) = script_mask {
            if !mask.get(i).copied().unwrap_or(false) {
                continue;
            }
        }
        let decl_family = match family {
            LangFamily::Vue => LangFamily::CLike,
            other => other,
        };
        for name in declaration_names(line, decl_family) {
            if let Some(doc) = docs::doc_above(&lines, i, decl_family) {
                map.entry(name).or_insert(doc);
            }
        }
    }
    map
}

fn declaration_names(line: &str, family: LangFamily) -> Vec<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with('*') {
        return vec![];
    }
    let mut names = Vec::new();
    match family {
        LangFamily::Python => {
            push_capture(&mut names, trimmed, &["def ", "class ", "async def "]);
        }
        LangFamily::Hash => {
            push_capture(&mut names, trimmed, &["def ", "class ", "module "]);
        }
        LangFamily::Html
        | LangFamily::Sql
        | LangFamily::Vue
        | LangFamily::Markdown
        | LangFamily::Config
        | LangFamily::PlainText
        | LangFamily::Batch => {}
        LangFamily::CLike | LangFamily::Unknown => {
            push_after_kw(
                &mut names,
                trimmed,
                &[
                    "fn ",
                    "pub fn ",
                    "async fn ",
                    "pub async fn ",
                    "struct ",
                    "pub struct ",
                    "enum ",
                    "pub enum ",
                    "trait ",
                    "pub trait ",
                    "type ",
                    "pub type ",
                    "const ",
                    "pub const ",
                    "static ",
                    "pub static ",
                    "mod ",
                    "pub mod ",
                    "class ",
                    "interface ",
                    "enum ",
                    "record ",
                    "object ",
                    "fun ",
                    "suspend fun ",
                    "function ",
                    "async function ",
                    "export function ",
                    "export async function ",
                    "export class ",
                    "export interface ",
                    "export type ",
                    "export enum ",
                    "export const ",
                    "export let ",
                    "export var ",
                    "export default function ",
                    "const ",
                    "let ",
                    "var ",
                    "type ",
                    "interface ",
                    "func ",
                ],
            );
            // Go: func Name(  or  func (r *T) Name(
            if let Some(rest) = trimmed.strip_prefix("func ") {
                let rest = rest.trim_start();
                if rest.starts_with('(') {
                    if let Some(after_recv) = rest.find(')').map(|i| &rest[i + 1..]) {
                        if let Some(name) = first_ident(after_recv.trim_start()) {
                            names.push(name);
                        }
                    }
                } else if let Some(name) = first_ident(rest) {
                    names.push(name);
                }
            }
            // Go: type Name struct/interface
            if let Some(rest) = trimmed.strip_prefix("type ") {
                if let Some(name) = first_ident(rest.trim_start()) {
                    names.push(name);
                }
            }
            // TS: export type Name =
            if let Some(rest) = trimmed.strip_prefix("export type ") {
                if let Some(name) = first_ident(rest.trim_start()) {
                    names.push(name);
                }
            }
            if let Some(paren) = trimmed.find('(') {
                let before = &trimmed[..paren];
                if !before.contains('=') {
                    if let Some(name) = before.split_whitespace().last() {
                        let name = name.trim_matches(|c: char| !is_ident_char(c));
                        if is_ident(name) && !is_keyword(name) {
                            names.push(name.to_string());
                        }
                    }
                } else {
                    // const foo = ( or const foo = async (
                    if let Some(name) = arrow_or_const_fn_name(trimmed) {
                        names.push(name);
                    }
                }
            } else if let Some(name) = arrow_or_const_fn_name(trimmed) {
                names.push(name);
            }
            if let Some(name) = field_name(trimmed) {
                names.push(name);
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

/// `export const loadUser = async () =>` / `const loadUser = () =>`
fn arrow_or_const_fn_name(line: &str) -> Option<String> {
    let t = line.trim();
    let t = t
        .strip_prefix("export ")
        .map(|s| s.trim_start())
        .unwrap_or(t);
    for pref in ["const ", "let ", "var "] {
        if let Some(rest) = t.strip_prefix(pref) {
            let name = first_ident(rest.trim_start())?;
            let after = rest.trim_start()[name.len()..].trim_start();
            if after.starts_with('=') {
                let rhs = after.trim_start_matches('=').trim_start();
                if rhs.starts_with("async ") || rhs.starts_with('(') || rhs.starts_with("function") {
                    return Some(name);
                }
            }
        }
    }
    None
}

fn push_capture(out: &mut Vec<String>, line: &str, prefixes: &[&str]) {
    for p in prefixes {
        if let Some(rest) = line.strip_prefix(p) {
            if let Some(name) = first_ident(rest) {
                out.push(name);
            }
        }
    }
}

fn push_after_kw(out: &mut Vec<String>, line: &str, prefixes: &[&str]) {
    for p in prefixes {
        if let Some(idx) = line.find(p) {
            // avoid matching inside identifiers
            if idx > 0 {
                let prev = line.as_bytes()[idx - 1];
                if is_ident_byte(prev) {
                    continue;
                }
            }
            let rest = &line[idx + p.len()..];
            if let Some(name) = first_ident(rest.trim_start()) {
                out.push(name);
            }
        }
    }
}

fn field_name(line: &str) -> Option<String> {
    let t = line.trim().trim_end_matches(';').trim();
    if t.contains('(') || t.starts_with("import ") || t.starts_with("package ") || t.starts_with("using ") {
        return None;
    }
    // private String name
    // val name: String
    // name: String
    if let Some((left, _)) = t.split_once('=') {
        let left = left.trim();
        if let Some((n, _)) = left.split_once(':') {
            let n = n.split_whitespace().last()?;
            if is_ident(n) && !is_keyword(n) {
                return Some(n.to_string());
            }
        }
        let n = left.split_whitespace().last()?;
        if is_ident(n) && !is_keyword(n) {
            return Some(n.to_string());
        }
    } else if let Some((n, ty)) = t.split_once(':') {
        let n = n.split_whitespace().last()?;
        if !ty.trim().is_empty() && is_ident(n) && !is_keyword(n) {
            return Some(n.to_string());
        }
    } else {
        let parts: Vec<_> = t.split_whitespace().collect();
        if parts.len() >= 2 {
            let n = parts.last()?.trim_matches(|c: char| !is_ident_char(c));
            if is_ident(n) && !is_keyword(n) && parts.iter().any(|p| is_keyword(p) || p.chars().next().is_some_and(|c| c.is_uppercase()))
            {
                return Some(n.to_string());
            }
        }
    }
    None
}

fn first_ident(s: &str) -> Option<String> {
    let s = s.trim_start();
    let mut end = 0;
    for (i, c) in s.char_indices() {
        if i == 0 {
            if !(c == '_' || c.is_ascii_alphabetic()) {
                return None;
            }
        } else if !is_ident_char(c) {
            break;
        }
        end = i + c.len_utf8();
    }
    let name = &s[..end];
    if name.is_empty() || is_keyword(name) {
        None
    } else {
        Some(name.to_string())
    }
}

fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c == '_' || c.is_ascii_alphabetic() => chars.all(is_ident_char),
        _ => false,
    }
}

fn is_ident_char(c: char) -> bool {
    c == '_' || c.is_ascii_alphanumeric()
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_keyword(s: &str) -> bool {
    KEYWORDS.contains(&s)
}

/// True when the line is documentation / comment noise for line-end notes.
///
/// Javadoc body lines like ` * <p>` must not be treated as call sites: bare
/// tag names (`p`) used to resolve via project symbols and attach the wrong doc.
pub fn is_comment_noise_line(line: &str) -> bool {
    let t = line.trim_start();
    if t.is_empty() || t.starts_with("//") || t.starts_with("/*") || t.starts_with("*/") {
        return true;
    }
    // Block-comment / Javadoc continuation: "* …", but not C/Rust deref `*ptr` / `*(`.
    if t.as_bytes().first() == Some(&b'*') {
        match t.as_bytes().get(1) {
            None | Some(b'/') | Some(b' ') | Some(b'\t') | Some(b'<') | Some(b'@') => return true,
            _ => {}
        }
    }
    false
}

/// Call-site identifiers on a line for doc lookup (`foo(`), capped.
///
/// Only names followed by `(` are used. Bare identifiers (including HTML tag
/// names inside Javadoc such as `<p>`) are ignored — they caused wrong
/// project-wide symbol hits for short names like `p`.
pub fn line_identifiers(line: &str) -> Vec<String> {
    if is_comment_noise_line(line) {
        return vec![];
    }
    let code = strip_line_comment(line);
    let mut call_ids = Vec::new();
    let bytes = code.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_')
            && (i == 0 || !is_ident_byte(bytes[i - 1]))
        {
            let start = i;
            i += 1;
            while i < bytes.len() && is_ident_byte(bytes[i]) {
                i += 1;
            }
            let name = &code[start..i];
            let after = code[i..].trim_start();
            if after.starts_with('(') && !is_keyword(name) {
                call_ids.push(name.to_string());
            }
        } else {
            i += 1;
        }
    }
    call_ids.reverse();
    call_ids.truncate(IDS_PER_LINE);
    call_ids
}

fn strip_line_comment(line: &str) -> &str {
    if let Some(i) = line.find("//") {
        // rough: ignore // inside strings by requiring odd/even quotes — keep simple
        return &line[..i];
    }
    if let Some(i) = line.find('#') {
        // python / shell
        let before = &line[..i];
        if !before.contains('"') && !before.contains('\'') {
            return before;
        }
    }
    line
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::docs::LangFamily;

    #[test]
    fn indexes_java_method() {
        let src = "/**\n * Greets user.\n */\npublic void hello() {}\n";
        let idx = build_local_index(src, LangFamily::CLike);
        assert_eq!(idx.get("hello").map(|s| s.as_str()), Some("Greets user."));
    }

    #[test]
    fn indexes_rust_fn() {
        let src = "/// Adds one.\npub fn add_one(x: i32) -> i32 { x + 1 }\n";
        let idx = build_local_index(src, LangFamily::CLike);
        assert_eq!(idx.get("add_one").map(|s| s.as_str()), Some("Adds one."));
    }

    #[test]
    fn prefers_call_name_over_arg() {
        let ids = line_identifiers("  result = userService.findById(id);");
        assert_eq!(ids.first().map(|s| s.as_str()), Some("findById"));
    }

    #[test]
    fn ignores_javadoc_html_tags_as_identifiers() {
        assert!(line_identifiers(" * <p>").is_empty());
        assert!(line_identifiers(" * </p>").is_empty());
        assert!(line_identifiers(" * <a href=\"https://example.com\">site</a> note").is_empty());
        assert!(is_comment_noise_line(" * <p>"));
        assert!(is_comment_noise_line(" * </p>"));
        // Still see real calls; deref lines are not treated as Javadoc.
        assert_eq!(
            line_identifiers("  *ptr = foo();").first().map(|s| s.as_str()),
            Some("foo")
        );
    }

    #[test]
    fn ignores_bare_identifiers_without_call() {
        // Old fallback treated `p` / type names as lookup keys and mixed docs across symbols.
        assert!(line_identifiers("  int p = 1;").is_empty());
        assert!(line_identifiers("  User user;").is_empty());
    }

    #[test]
    fn indexes_go_func() {
        let src = "// Sum adds numbers.\nfunc Sum(a, b int) int { return a + b }\n";
        let idx = build_local_index(src, LangFamily::CLike);
        assert_eq!(idx.get("Sum").map(|s| s.as_str()), Some("Sum adds numbers."));
    }

    #[test]
    fn indexes_ts_export_and_vue_script() {
        let ts = "/** Load user */\nexport async function loadUser() {}\n";
        let idx = build_local_index(ts, LangFamily::CLike);
        assert_eq!(idx.get("loadUser").map(|s| s.as_str()), Some("Load user"));

        let vue = "<script setup>\n/** 保存 */\nexport function save() {}\n</script>\n";
        let idx = build_local_index(vue, LangFamily::Vue);
        assert_eq!(idx.get("save").map(|s| s.as_str()), Some("保存"));
    }
}