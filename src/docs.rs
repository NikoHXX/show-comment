//! Extract and summarize documentation comments above declarations.

/// Max characters shown after the line-end prefix.
pub const SUMMARY_MAX: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LangFamily {
    /// Java, Kotlin, JS/TS, Go, Rust, C/C++, C#, Scala, Groovy, PHP…
    CLike,
    /// Python `#` / `"""` / `'''`
    Python,
    /// Ruby / YAML / Shell / TOML — `#` line comments
    Hash,
    /// HTML / XML — `<!-- -->`
    Html,
    /// Vue SFC — template HTML comments + `<script>` JS/TS docs
    Vue,
    /// SQL — `--` / `/* */`
    Sql,
    /// Markdown / MDX — headings / front-matter
    Markdown,
    /// `.properties` / `.ini` / `.env` / `.cfg` — `#` / `;` / `!` header comments
    Config,
    /// Plain `.txt` — first short non-empty line
    PlainText,
    /// Windows batch — `REM` / `::` line comments
    Batch,
    Unknown,
}

pub fn lang_family(language: &str, path: &str) -> LangFamily {
    let lang = language.to_ascii_lowercase();
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");

    if matches!(lang.as_str(), "python" | "python3") || ext == "py" || ext == "pyi" {
        return LangFamily::Python;
    }
    if matches!(
        lang.as_str(),
        "bat" | "batch" | "cmd" | "dosbatch" | "windows-batch" | "batcmd"
    ) || matches!(ext, "bat" | "cmd")
    {
        return LangFamily::Batch;
    }
    if matches!(
        lang.as_str(),
        "markdown" | "mdx" | "md"
    ) || matches!(ext, "md" | "mdx" | "markdown" | "mdown")
    {
        return LangFamily::Markdown;
    }
    if matches!(lang.as_str(), "ruby" | "yaml" | "yml" | "shellscript" | "shell" | "bash" | "toml" | "dockerfile")
        || matches!(ext, "rb" | "yaml" | "yml" | "sh" | "bash" | "zsh" | "toml")
        || name == "dockerfile"
        || name.starts_with("dockerfile.")
    {
        return LangFamily::Hash;
    }
    if matches!(lang.as_str(), "vue") || ext == "vue" {
        return LangFamily::Vue;
    }
    if matches!(lang.as_str(), "html" | "xml" | "svelte")
        || matches!(ext, "html" | "htm" | "xml" | "svelte" | "xhtml")
    {
        return LangFamily::Html;
    }
    if matches!(lang.as_str(), "sql") || ext == "sql" {
        return LangFamily::Sql;
    }
    if matches!(ext, "properties" | "ini" | "cfg" | "conf" | "env" | "editorconfig")
        || name == ".env"
        || name == ".editorconfig"
        || name.starts_with(".env.")
        || name.contains(".env.")
        || name.ends_with(".env")
    {
        return LangFamily::Config;
    }
    if matches!(lang.as_str(), "plaintext" | "text") || ext == "txt" || ext == "text" {
        return LangFamily::PlainText;
    }
    if matches!(
        lang.as_str(),
        "java"
            | "kotlin"
            | "javascript"
            | "typescript"
            | "typescriptreact"
            | "javascriptreact"
            | "go"
            | "rust"
            | "c"
            | "cpp"
            | "csharp"
            | "scala"
            | "groovy"
            | "php"
            | "objective-c"
            | "objc"
    ) || matches!(
        ext,
        "java"
            | "kt"
            | "kts"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "ts"
            | "tsx"
            | "go"
            | "rs"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "cxx"
            | "hpp"
            | "hxx"
            | "cs"
            | "scala"
            | "groovy"
            | "php"
            | "m"
            | "mm"
    ) {
        return LangFamily::CLike;
    }
    LangFamily::Unknown
}

/// Which lines of a Vue SFC are inside `<script…>` … `</script>`.
pub fn vue_script_line_mask(lines: &[&str]) -> Vec<bool> {
    let mut mask = vec![false; lines.len()];
    let mut in_script = false;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim().to_ascii_lowercase();
        if !in_script && t.starts_with("<script") {
            in_script = true;
            // Opening tag line itself is markup, not code.
            continue;
        }
        if in_script {
            if t.starts_with("</script") {
                in_script = false;
                continue;
            }
            mask[i] = true;
        }
    }
    mask
}

/// Doc lookup family for a line (Vue script → CLike).
pub fn resolve_family_for_line(family: LangFamily, lines: &[&str], line_no: usize) -> LangFamily {
    match family {
        LangFamily::Vue => {
            let mask = vue_script_line_mask(lines);
            if mask.get(line_no).copied().unwrap_or(false) {
                LangFamily::CLike
            } else {
                LangFamily::Html
            }
        }
        other => other,
    }
}

/// Extensions we bulk-scan for Project-tree notes.
pub const TREE_SOURCE_GLOBS: &[&str] = &[
    "**/*.java",
    "**/*.kt",
    "**/*.kts",
    "**/*.go",
    "**/*.rs",
    "**/*.py",
    "**/*.ts",
    "**/*.tsx",
    "**/*.js",
    "**/*.jsx",
    "**/*.cs",
    "**/*.scala",
    "**/*.groovy",
    "**/*.php",
    "**/*.rb",
    "**/*.vue",
    "**/*.sql",
    "**/*.md",
    "**/*.mdx",
    "**/*.markdown",
    "**/*.txt",
    "**/*.properties",
    "**/*.ini",
    "**/*.toml",
    "**/*.yaml",
    "**/*.yml",
    "**/*.xml",
    "**/*.html",
    "**/*.env",
    "**/.env",
    "**/.env.*",
    "**/.editorconfig",
    "**/Dockerfile",
    "**/Dockerfile.*",
    "**/dockerfile",
    "**/*.bat",
    "**/*.cmd",
];

/// Common dotenv / deploy env basenames (often gitignored — probe via read, not find_files).
pub const DOTENV_BASENAMES: &[&str] = &[
    ".env",
    ".env.local",
    ".env.development",
    ".env.development.local",
    ".env.production",
    ".env.production.local",
    ".env.test",
    ".env.test.local",
    "deploy.env",
];

/// Turn raw doc comment text into a single-line summary, or `None` if empty/useless.
pub fn summarize_doc(raw: &str) -> Option<String> {
    let mut prose: Option<String> = None;
    let mut from_desc_tag: Option<String> = None;
    for line in raw.lines() {
        let t = clean_doc_prose(&strip_doc_markers(line));
        if t.is_empty() {
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if lower == "*/" || lower == "-->" {
            continue;
        }
        if lower.starts_with('@') {
            // Prefer plain prose; otherwise accept description-bearing tags
            // (`@Description:` / `@desc`, ASCII or fullwidth colon).
            if from_desc_tag.is_none() {
                from_desc_tag = description_tag_value(&t);
            }
            continue;
        }
        // First plain prose line wins.
        prose = Some(t);
        break;
    }
    let out = prose.or(from_desc_tag)?;
    let out = out.trim();
    if out.is_empty() {
        return None;
    }
    Some(truncate(out, SUMMARY_MAX))
}

/// Value of a description-bearing block tag (`@Description: …` / `@desc …`).
fn description_tag_value(line: &str) -> Option<String> {
    let t = line.trim();
    let rest = t.strip_prefix('@')?;
    let (tag, value) = split_doc_tag(rest)?;
    let tag_l = tag.to_ascii_lowercase();
    if !matches!(tag_l.as_str(), "description" | "desc") {
        return None;
    }
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn split_doc_tag(rest: &str) -> Option<(&str, &str)> {
    for sep in [':', '：'] {
        if let Some(i) = rest.find(sep) {
            let tag = rest[..i].trim();
            let value = rest[i + sep.len_utf8()..].trim();
            if !tag.is_empty() {
                return Some((tag, value));
            }
        }
    }
    let mut parts = rest.splitn(2, char::is_whitespace);
    let tag = parts.next()?.trim();
    let value = parts.next()?.trim();
    if tag.is_empty() || value.is_empty() {
        None
    } else {
        Some((tag, value))
    }
}

/// Strip HTML / Javadoc inline tags so `<p>` alone is not treated as the summary.
/// Patterns: `<…>` tags and `{@tag …}` inline tags (same intent as `/<[^>]+>/` / `/\{@\w+[^}]*\}/`).
fn clean_doc_prose(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'<' => {
                // /<[^>]*>/
                i += 1;
                while i < bytes.len() && bytes[i] != b'>' {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                out.push(' ');
            }
            b'{' if bytes.get(i + 1) == Some(&b'@') => {
                // /\{@[A-Za-z]+[^}]*\}/
                i += 2;
                while i < bytes.len() && bytes[i] != b'}' {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                out.push(' ');
            }
            _ => {
                out.push(s[i..].chars().next().unwrap());
                i += s[i..].chars().next().unwrap().len_utf8();
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_doc_markers(line: &str) -> String {
    let mut s = line.trim();
    if let Some(rest) = s.strip_prefix("///") {
        s = rest.trim_start();
    } else if let Some(rest) = s.strip_prefix("//!") {
        s = rest.trim_start();
    } else if let Some(rest) = s.strip_prefix("/**") {
        s = rest.trim_start();
    } else if let Some(rest) = s.strip_prefix("/*") {
        s = rest.trim_start();
    } else if let Some(rest) = s.strip_prefix("*") {
        s = rest.trim_start();
    } else if let Some(rest) = s.strip_prefix("--") {
        s = rest.trim_start();
    } else if let Some(rest) = s.strip_prefix("#") {
        s = rest.trim_start();
    } else if let Some(rest) = s.strip_prefix("<!--") {
        s = rest.trim_start();
    }
    if let Some(rest) = s.strip_suffix("*/") {
        s = rest.trim_end();
    }
    if let Some(rest) = s.strip_suffix("-->") {
        s = rest.trim_end();
    }
    s.trim().trim_start_matches('/').trim().to_string()
}

fn truncate(s: &str, max: usize) -> String {
    let mut n = 0;
    for (i, _) in s.char_indices() {
        if n == max {
            return format!("{}…", &s[..i]);
        }
        n += 1;
    }
    s.to_string()
}

/// Collect documentation immediately above `decl_line` (0-based).
pub fn doc_above(lines: &[&str], decl_line: usize, family: LangFamily) -> Option<String> {
    if decl_line == 0 {
        return None;
    }
    match family {
        LangFamily::CLike => doc_above_clike(lines, decl_line),
        LangFamily::Python => doc_above_python(lines, decl_line),
        LangFamily::Hash => doc_above_hash(lines, decl_line),
        LangFamily::Html => doc_above_html(lines, decl_line),
        LangFamily::Vue => {
            let f = resolve_family_for_line(LangFamily::Vue, lines, decl_line);
            if f == LangFamily::CLike {
                doc_above_clike(lines, decl_line)
            } else {
                doc_above_html(lines, decl_line)
            }
        }
        LangFamily::Sql => doc_above_sql(lines, decl_line),
        LangFamily::Batch => doc_above_batch(lines, decl_line),
        LangFamily::Markdown | LangFamily::Config | LangFamily::PlainText => None,
        LangFamily::Unknown => doc_above_clike(lines, decl_line)
            .or_else(|| doc_above_hash(lines, decl_line))
            .or_else(|| doc_above_python(lines, decl_line)),
    }
}

fn doc_above_clike(lines: &[&str], decl_line: usize) -> Option<String> {
    let mut i = decl_line;
    while i > 0 {
        let prev = lines[i - 1].trim();
        if prev.is_empty() || prev.starts_with('@') || (prev.starts_with('#') && prev.contains('[')) {
            i -= 1;
            continue;
        }
        break;
    }
    if i == 0 {
        return None;
    }
    let prev = lines[i - 1].trim();
    if prev.ends_with("*/") {
        let mut start = i - 1;
        while start > 0 && !lines[start].contains("/*") {
            start -= 1;
        }
        if !lines[start].contains("/*") {
            return None;
        }
        return summarize_doc(&lines[start..i].join("\n"));
    }
    // `//` stack (Go/JS) or `///` / `//!` (Rust)
    if prev.starts_with("//") {
        let mut start = i - 1;
        while start > 0 {
            let t = lines[start - 1].trim();
            if t.starts_with("//") {
                start -= 1;
            } else {
                break;
            }
        }
        return summarize_doc(&lines[start..i].join("\n"));
    }
    None
}

fn doc_above_batch(lines: &[&str], decl_line: usize) -> Option<String> {
    let mut i = decl_line;
    while i > 0 {
        let prev = lines[i - 1].trim();
        if prev.is_empty() {
            i -= 1;
            continue;
        }
        break;
    }
    if i == 0 || batch_comment_text(lines[i - 1]).is_none() {
        return None;
    }
    let mut start = i - 1;
    while start > 0 && batch_comment_text(lines[start - 1]).is_some() {
        start -= 1;
    }
    let cleaned = lines[start..i]
        .iter()
        .filter_map(|l| batch_comment_text(l))
        .collect::<Vec<_>>()
        .join("\n");
    summarize_doc(&cleaned)
}

fn doc_above_hash(lines: &[&str], decl_line: usize) -> Option<String> {
    let mut i = decl_line;
    while i > 0 {
        let prev = lines[i - 1].trim();
        if prev.is_empty() {
            i -= 1;
            continue;
        }
        break;
    }
    if i == 0 || !lines[i - 1].trim().starts_with('#') {
        return None;
    }
    let mut start = i - 1;
    while start > 0 && lines[start - 1].trim().starts_with('#') {
        start -= 1;
    }
    summarize_doc(&lines[start..i].join("\n"))
}

fn doc_above_html(lines: &[&str], decl_line: usize) -> Option<String> {
    let mut i = decl_line;
    while i > 0 && lines[i - 1].trim().is_empty() {
        i -= 1;
    }
    if i == 0 {
        return None;
    }
    let prev = lines[i - 1].trim();
    if !prev.contains("-->") && !prev.contains("<!--") {
        return None;
    }
    let mut start = i - 1;
    while start > 0 && !lines[start].contains("<!--") {
        start -= 1;
    }
    if !lines[start].contains("<!--") {
        return None;
    }
    summarize_doc(&lines[start..i].join("\n"))
}

fn doc_above_sql(lines: &[&str], decl_line: usize) -> Option<String> {
    let mut i = decl_line;
    while i > 0 && lines[i - 1].trim().is_empty() {
        i -= 1;
    }
    if i == 0 {
        return None;
    }
    let prev = lines[i - 1].trim();
    if prev.ends_with("*/") {
        return doc_above_clike(lines, decl_line);
    }
    if prev.starts_with("--") {
        let mut start = i - 1;
        while start > 0 && lines[start - 1].trim().starts_with("--") {
            start -= 1;
        }
        return summarize_doc(&lines[start..i].join("\n"));
    }
    None
}

fn doc_above_python(lines: &[&str], decl_line: usize) -> Option<String> {
    if let Some(s) = docstring_inside(lines, decl_line) {
        return summarize_doc(&s);
    }
    doc_above_hash(lines, decl_line)
}

fn docstring_inside(lines: &[&str], decl_line: usize) -> Option<String> {
    let mut j = decl_line + 1;
    while j < lines.len() {
        let t = lines[j].trim();
        if t.is_empty() {
            j += 1;
            continue;
        }
        if t.starts_with("\"\"\"") || t.starts_with("'''") {
            return python_docstring_at(lines, j);
        }
        break;
    }
    None
}

/// Docstring that begins on `start` (`"""` / `'''`, single- or multi-line).
fn python_docstring_at(lines: &[&str], start: usize) -> Option<String> {
    let t = lines.get(start)?.trim();
    if t.len() < 3 {
        return None;
    }
    let quote = &t[..3];
    if quote != "\"\"\"" && quote != "'''" {
        return None;
    }
    // One-line: """text"""
    if t.len() > 3 && t.ends_with(quote) && t.matches(quote).count() >= 2 {
        return Some(t[3..t.len() - 3].trim().to_string());
    }
    let mut end = start + 1;
    while end < lines.len() && !lines[end].contains(quote) {
        end += 1;
    }
    if end >= lines.len() {
        return None;
    }
    let mut body = Vec::new();
    let first = t[3..].trim();
    if !first.is_empty() {
        body.push(first.to_string());
    }
    for line in &lines[start + 1..end] {
        body.push((*line).to_string());
    }
    let last = lines[end].trim();
    let last = last.strip_suffix(quote).unwrap_or(last).trim();
    if !last.is_empty() {
        body.push(last.to_string());
    }
    let joined = body.join("\n");
    (!joined.trim().is_empty()).then_some(joined)
}

/// Skip dependency / build trees when listing sources for Project-tree notes.
pub fn skip_tree_scan_path(path: &str) -> bool {
    let n = path.replace('\\', "/").to_ascii_lowercase();
    const PARTS: &[&str] = &[
        "/.venv/",
        "/.venv-",
        "/venv/",
        "/node_modules/",
        "/target/",
        "/dist/",
        "/build/",
        "/__pycache__/",
        "/.git/",
        "/.idea/",
        "/.openidea/",
        "/site-packages/",
        "/.tox/",
        "/.mypy_cache/",
        "/.pytest_cache/",
        "/vendor/",
    ];
    // Match segment prefixes like `.venv-gpu` via "/.venv-"
    let padded = format!("/{n}/");
    PARTS.iter().any(|p| padded.contains(*p))
}

/// File / type-level doc for the Project tree note.
pub fn file_top_doc(text: &str, family: LangFamily) -> Option<String> {
    match family {
        LangFamily::Vue => return file_top_doc_vue(text),
        LangFamily::Markdown => return file_top_doc_markdown(text),
        LangFamily::Config => return file_top_doc_config(text),
        LangFamily::PlainText => return file_top_doc_plaintext(text),
        LangFamily::Batch => return file_top_doc_batch(text),
        LangFamily::CLike => {
            if let Some(doc) = file_top_doc_go_or_ts(text) {
                return Some(doc);
            }
        }
        _ => {}
    }

    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if is_type_decl(t, family) {
            if let Some(doc) = doc_above(&lines, i, family) {
                return Some(doc);
            }
        }
    }
    for i in 0..lines.len().min(100) {
        let t = lines[i].trim();
        if t.starts_with("/**") || t.starts_with("///") || t.starts_with("//!") {
            let mut end = i + 1;
            if t.starts_with("/**") {
                while end < lines.len() && !lines[end].contains("*/") {
                    end += 1;
                }
                if end < lines.len() {
                    end += 1;
                }
                return summarize_doc(&lines[i..end].join("\n"));
            }
            while end < lines.len() {
                let u = lines[end].trim();
                if u.starts_with("///") || u.starts_with("//!") || u.starts_with("//") {
                    end += 1;
                } else {
                    break;
                }
            }
            return summarize_doc(&lines[i..end].join("\n"));
        }
        if family == LangFamily::CLike && t.starts_with("package ") {
            if let Some(doc) = doc_above(&lines, i, family) {
                return Some(doc);
            }
        }
        if matches!(family, LangFamily::Python | LangFamily::Hash) && t.starts_with('#') {
            let mut end = i + 1;
            while end < lines.len() && lines[end].trim().starts_with('#') {
                end += 1;
            }
            if i < 15 {
                if let Some(doc) = summarize_doc(&lines[i..end].join("\n")) {
                    return Some(doc);
                }
            }
        }
        // Module docstring at file top (starts on this line) — not "inside" a decl below.
        if family == LangFamily::Python && (t.starts_with("\"\"\"") || t.starts_with("'''")) {
            return python_docstring_at(&lines, i).and_then(|s| summarize_doc(&s));
        }
        if family == LangFamily::Html && t.contains("<!--") {
            let mut end = i;
            while end < lines.len() && !lines[end].contains("-->") {
                end += 1;
            }
            if end < lines.len() {
                return summarize_doc(&lines[i..=end].join("\n"));
            }
        }
        if family == LangFamily::Sql && t.starts_with("--") && i < 15 {
            let mut end = i + 1;
            while end < lines.len() && lines[end].trim().starts_with("--") {
                end += 1;
            }
            return summarize_doc(&lines[i..end].join("\n"));
        }
    }
    None
}

/// Go package comment / TS module or first exported type with JSDoc.
fn file_top_doc_go_or_ts(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    // Go: // Package foo …\npackage foo
    for (i, line) in lines.iter().enumerate().take(40) {
        let t = line.trim();
        if t.starts_with("package ") {
            if let Some(doc) = doc_above_clike(&lines, i) {
                return Some(doc);
            }
        }
    }
    // TS/JS: first export type/interface/class/function with JSDoc
    for (i, line) in lines.iter().enumerate().take(120) {
        let t = line.trim();
        if is_ts_export_decl(t) || is_type_decl(t, LangFamily::CLike) {
            if let Some(doc) = doc_above_clike(&lines, i) {
                return Some(doc);
            }
        }
    }
    None
}

fn file_top_doc_vue(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    // 1) Leading HTML comment in template
    for i in 0..lines.len().min(40) {
        let t = lines[i].trim();
        if t.contains("<!--") {
            let mut end = i;
            while end < lines.len() && !lines[end].contains("-->") {
                end += 1;
            }
            if end < lines.len() {
                if let Some(doc) = summarize_doc(&lines[i..=end].join("\n")) {
                    return Some(doc);
                }
            }
        }
        if t.to_ascii_lowercase().starts_with("<script") {
            break;
        }
    }
    // 2) First JSDoc / // above a decl inside <script>
    let mask = vue_script_line_mask(&lines);
    for (i, line) in lines.iter().enumerate() {
        if !mask.get(i).copied().unwrap_or(false) {
            continue;
        }
        let t = line.trim();
        if is_ts_export_decl(t) || is_type_decl(t, LangFamily::CLike) || t.starts_with("defineComponent") {
            if let Some(doc) = doc_above_clike(&lines, i) {
                return Some(doc);
            }
        }
    }
    // 3) Orphan JSDoc at start of script
    for (i, on) in mask.iter().enumerate() {
        if !*on {
            continue;
        }
        let t = lines[i].trim();
        if t.starts_with("/**") {
            let mut end = i + 1;
            while end < lines.len() && !lines[end].contains("*/") {
                end += 1;
            }
            if end < lines.len() {
                return summarize_doc(&lines[i..=end].join("\n"));
            }
        }
        if t.starts_with("//") && !t.starts_with("///") {
            // single-line file note in script
            if let Some(doc) = summarize_doc(t) {
                return Some(doc);
            }
        }
        break;
    }
    None
}

fn file_top_doc_markdown(text: &str) -> Option<String> {
    // YAML front matter: prefer description, then title.
    if text.trim_start().starts_with("---") {
        let body = text.trim_start().trim_start_matches("---");
        if let Some(end) = body.find("\n---") {
            let fm = &body[..end];
            let mut title = None;
            for line in fm.lines() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("description:") {
                    let rest = rest.trim().trim_matches(|c| c == '"' || c == '\'' || c == '|');
                    if !rest.is_empty() {
                        return Some(truncate(rest, SUMMARY_MAX));
                    }
                }
                if title.is_none() {
                    if let Some(rest) = t.strip_prefix("title:") {
                        let rest = rest.trim().trim_matches(|c| c == '"' || c == '\'');
                        if !rest.is_empty() {
                            title = Some(truncate(rest, SUMMARY_MAX));
                        }
                    }
                }
            }
            if let Some(t) = title {
                return Some(t);
            }
        }
    }
    for line in text.lines().take(80) {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix('#') {
            let rest = rest.trim_start_matches('#').trim();
            if !rest.is_empty() {
                return Some(truncate(rest, SUMMARY_MAX));
            }
        }
    }
    // First non-empty prose line (skip HTML comments / images)
    for line in text.lines().take(40) {
        let t = line.trim();
        if t.is_empty() || t.starts_with('<') || t.starts_with('[') && t.contains("](") {
            continue;
        }
        if t.starts_with('#') {
            continue;
        }
        return Some(truncate(t, SUMMARY_MAX));
    }
    None
}

fn file_top_doc_config(text: &str) -> Option<String> {
    for line in text.lines().take(30) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let note = if let Some(rest) = t.strip_prefix('#') {
            rest.trim()
        } else if let Some(rest) = t.strip_prefix(';') {
            rest.trim()
        } else if let Some(rest) = t.strip_prefix('!') {
            // Java .properties
            rest.trim()
        } else {
            break;
        };
        if !note.is_empty() {
            return Some(truncate(note, SUMMARY_MAX));
        }
    }
    None
}

/// File-top note for `.bat` / `.cmd`: skip `@echo off`, then take the first `REM` / `::` block.
fn file_top_doc_batch(text: &str) -> Option<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len().min(40) {
        let t = lines[i].trim();
        if t.is_empty() || is_batch_preamble(t) {
            i += 1;
            continue;
        }
        if batch_comment_text(t).is_some() {
            let mut end = i + 1;
            while end < lines.len() && batch_comment_text(lines[end]).is_some() {
                end += 1;
            }
            let cleaned = lines[i..end]
                .iter()
                .filter_map(|l| batch_comment_text(l))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            return summarize_doc(&cleaned);
        }
        break;
    }
    None
}

fn is_batch_preamble(line: &str) -> bool {
    let t = strip_batch_at(line);
    let lower = t.to_ascii_lowercase();
    lower == "echo off"
        || lower == "echo on"
        || lower.starts_with("echo off ")
        || lower.starts_with("echo on ")
}

fn strip_batch_at(line: &str) -> &str {
    let t = line.trim().trim_start_matches('\u{feff}').trim();
    t.strip_prefix('@').map(str::trim_start).unwrap_or(t)
}

/// Text after a batch comment marker (`REM` / `::`), or `None` if the line is not a comment.
fn batch_comment_text(line: &str) -> Option<String> {
    let t = strip_batch_at(line);
    if let Some(rest) = t.strip_prefix("::") {
        return Some(rest.trim_start_matches(':').trim().to_string());
    }
    let lower = t.to_ascii_lowercase();
    if lower == "rem" {
        return Some(String::new());
    }
    if lower.starts_with("rem") {
        let after = t.get(3..)?;
        if after.starts_with(|c: char| c.is_whitespace()) {
            return Some(after.trim().to_string());
        }
    }
    None
}

fn file_top_doc_plaintext(text: &str) -> Option<String> {
    for line in text.lines().take(20) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        // Avoid dumping huge first lines from logs/data
        if t.len() > 160 {
            return Some(truncate(t, SUMMARY_MAX));
        }
        return Some(truncate(t, SUMMARY_MAX));
    }
    None
}

fn is_ts_export_decl(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("export ")
        || t.starts_with("export default")
        || t.starts_with("export async function")
        || t.starts_with("async function ")
        || t.starts_with("function ")
}

fn is_type_decl(line: &str, family: LangFamily) -> bool {
    let t = line.trim_start();
    match family {
        LangFamily::Python => t.starts_with("class "),
        LangFamily::Hash => t.starts_with("class ") || t.starts_with("module "),
        LangFamily::Html
        | LangFamily::Sql
        | LangFamily::Markdown
        | LangFamily::Config
        | LangFamily::PlainText
        | LangFamily::Batch => false,
        LangFamily::Vue => is_type_decl(line, LangFamily::CLike) || is_ts_export_decl(line),
        LangFamily::CLike | LangFamily::Unknown => {
            let keys = [
                "class ",
                "interface ",
                "enum ",
                "record ",
                "object ",
                "struct ",
                "trait ",
                "type ",
                "export class ",
                "export interface ",
                "export type ",
                "export enum ",
                "export function ",
                "export async function ",
                "export const ",
                "export default ",
                "public class ",
                "public interface ",
                "public enum ",
                "public record ",
                "private class ",
                "internal class ",
                "abstract class ",
                "sealed class ",
                "data class ",
                "fun interface ",
                "func ",
                "pub struct ",
                "pub enum ",
                "pub trait ",
                "pub mod ",
            ];
            keys.iter().any(|k| {
                if let Some(idx) = t.find(k) {
                    idx == 0
                        || !t
                            .as_bytes()
                            .get(idx - 1)
                            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                } else {
                    false
                }
            })
        }
    }
}

/// True when the source line already ends with the same comment text.
pub fn line_already_has_comment(line: &str, summary: &str) -> bool {
    let trim = line.trim_end();
    let s = summary.trim();
    if s.is_empty() {
        return true;
    }
    trim.ends_with(s)
        || trim.ends_with(&format!("// {s}"))
        || trim.ends_with(&format!("# {s}"))
        || trim.ends_with(&format!("-- {s}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_javadoc() {
        let raw = "/**\n * Greets the user.\n * @author x\n */";
        assert_eq!(summarize_doc(raw).as_deref(), Some("Greets the user."));
    }

    #[test]
    fn summarizes_description_tag_when_no_prose() {
        // Generator-style block with only tagged lines (no free prose).
        let raw = "\
/**
 * @Description: Order detail transfer object
 * @Author: alice
 * @Since: 2024-01-01 00:00:00
 */";
        assert_eq!(
            summarize_doc(raw).as_deref(),
            Some("Order detail transfer object")
        );
        let fullwidth = "/**\n * @Description：订单详情 DTO\n * @Author：alice\n */";
        assert_eq!(
            summarize_doc(fullwidth).as_deref(),
            Some("订单详情 DTO")
        );
        // Plain prose still preferred over @Description.
        let both = "/**\n * Real summary\n * @Description: ignored tag summary\n */";
        assert_eq!(summarize_doc(both).as_deref(), Some("Real summary"));
    }

    #[test]
    fn summarizes_javadoc_skipping_html_p_tags() {
        let raw = "/**\n * <p>\n * Order service for status and related rows\n * </p>\n *\n * @author alice\n * @since 2024-01-01\n */";
        assert_eq!(
            summarize_doc(raw).as_deref(),
            Some("Order service for status and related rows")
        );
    }

    #[test]
    fn summarizes_javadoc_inline_html() {
        let raw = "/**\n * Load <code>Order</code> detail\n */";
        assert_eq!(summarize_doc(raw).as_deref(), Some("Load Order detail"));
    }

    #[test]
    fn doc_above_block() {
        let text = "/**\n * Hello world.\n */\nvoid hello() {}";
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(doc_above(&lines, 3, LangFamily::CLike).as_deref(), Some("Hello world."));
    }

    #[test]
    fn doc_above_go_line_comments() {
        let text = "// Add returns a+b.\nfunc Add(a, b int) int { return a + b }";
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(doc_above(&lines, 1, LangFamily::CLike).as_deref(), Some("Add returns a+b."));
    }

    #[test]
    fn doc_above_ruby_hash() {
        let text = "# User model\nclass User\nend";
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(doc_above(&lines, 1, LangFamily::Hash).as_deref(), Some("User model"));
    }

    #[test]
    fn skips_existing_line_comment() {
        assert!(line_already_has_comment("foo(); // Greets the user.", "Greets the user."));
        assert!(!line_already_has_comment("foo();", "Greets the user."));
    }

    #[test]
    fn file_top_doc_from_class() {
        let src = "package a;\n\n/**\n * Sample type documentation.\n */\npublic class Demo {}\n";
        assert_eq!(
            file_top_doc(src, LangFamily::CLike).as_deref(),
            Some("Sample type documentation.")
        );
    }

    #[test]
    fn file_top_doc_skips_annotations() {
        let src = "package a;\n\n/**\n * API docs settings\n *\n * @author alice\n */\n@Data\n@ConfigurationProperties(prefix = \"app.docs\")\npublic class DocsProperties {}\n";
        assert_eq!(
            file_top_doc(src, LangFamily::CLike).as_deref(),
            Some("API docs settings")
        );
    }

    #[test]
    fn file_top_doc_from_description_tag_above_annotations() {
        let src = "\
package a;

/**
 * @Description: Order detail transfer object
 * @Author: alice
 * @Since: 2024-01-01 00:00:00
 */
@Data
@EqualsAndHashCode(callSuper = true)
public class OrderDetailBo {}
";
        assert_eq!(
            file_top_doc(src, LangFamily::CLike).as_deref(),
            Some("Order detail transfer object")
        );
    }

    #[test]
    fn detects_families_by_ext() {
        assert_eq!(lang_family("", "a.go"), LangFamily::CLike);
        assert_eq!(lang_family("", "a.rb"), LangFamily::Hash);
        assert_eq!(lang_family("", "a.vue"), LangFamily::Vue);
        assert_eq!(lang_family("", "a.ts"), LangFamily::CLike);
        assert_eq!(lang_family("", "a.sql"), LangFamily::Sql);
        assert_eq!(lang_family("", "a.py"), LangFamily::Python);
        assert_eq!(lang_family("", "README.md"), LangFamily::Markdown);
        assert_eq!(lang_family("", "app.properties"), LangFamily::Config);
        assert_eq!(lang_family("", ".env.development"), LangFamily::Config);
        assert_eq!(lang_family("", "deploy.env"), LangFamily::Config);
        assert_eq!(lang_family("", "notes.txt"), LangFamily::PlainText);
        assert_eq!(lang_family("", "build.bat"), LangFamily::Batch);
        assert_eq!(lang_family("", r"D:\tools\BUILD.BAT"), LangFamily::Batch);
        assert_eq!(lang_family("", "run.cmd"), LangFamily::Batch);
        assert_eq!(lang_family("bat", "script"), LangFamily::Batch);
        assert_eq!(lang_family("", "a.sh"), LangFamily::Hash);
    }

    #[test]
    fn batch_file_top_skips_echo_off_and_reads_rem() {
        let src = "@echo off\nREM Build the Windows package\nREM Usage: build.bat\nsetlocal\n";
        assert_eq!(
            file_top_doc(src, LangFamily::Batch).as_deref(),
            Some("Build the Windows package")
        );
        let colon = ":: Deploy helper\n:: Keep this script idempotent\necho start\n";
        assert_eq!(
            file_top_doc(colon, LangFamily::Batch).as_deref(),
            Some("Deploy helper")
        );
        let after_echo = "echo off\n@REM Quiet install\ncd /d %~dp0\n";
        assert_eq!(
            file_top_doc(after_echo, LangFamily::Batch).as_deref(),
            Some("Quiet install")
        );
        // `REMARK` is a command name, not a REM comment.
        assert_eq!(file_top_doc("REMARK not a comment\n", LangFamily::Batch), None);
        // Single-colon labels are not comments.
        assert_eq!(file_top_doc(":start\necho hi\n", LangFamily::Batch), None);
    }

    #[test]
    fn doc_above_batch_rem_and_colon() {
        let rem = "REM Compile sources\ncall mvn package\n";
        let lines: Vec<&str> = rem.lines().collect();
        assert_eq!(
            doc_above(&lines, 1, LangFamily::Batch).as_deref(),
            Some("Compile sources")
        );
        let colon = ":: Restart service\nnet start demo\n";
        let lines: Vec<&str> = colon.lines().collect();
        assert_eq!(
            doc_above(&lines, 1, LangFamily::Batch).as_deref(),
            Some("Restart service")
        );
    }

    #[test]
    fn markdown_heading_and_frontmatter() {
        assert_eq!(
            file_top_doc("# 安装指南\n\nbody", LangFamily::Markdown).as_deref(),
            Some("安装指南")
        );
        let fm = "---\ntitle: Hello\ndescription: 项目说明\n---\n# Other\n";
        assert_eq!(
            file_top_doc(fm, LangFamily::Markdown).as_deref(),
            Some("项目说明")
        );
    }

    #[test]
    fn go_package_file_doc() {
        let src = "// Package auth handles login.\npackage auth\n";
        assert_eq!(
            file_top_doc(src, LangFamily::CLike).as_deref(),
            Some("Package auth handles login.")
        );
    }

    #[test]
    fn ts_export_interface_doc() {
        let src = "/** User profile DTO */\nexport interface Profile {\n  id: string\n}\n";
        assert_eq!(
            file_top_doc(src, LangFamily::CLike).as_deref(),
            Some("User profile DTO")
        );
    }

    #[test]
    fn vue_script_jsdoc_file_doc() {
        let src = r#"<template><div/></template>
<script setup lang="ts">
/** 用户卡片组件 */
export interface Props {
  name: string
}
</script>
"#;
        assert_eq!(
            file_top_doc(src, LangFamily::Vue).as_deref(),
            Some("用户卡片组件")
        );
    }

    #[test]
    fn python_module_docstring_at_file_top() {
        let src = "\"\"\"Module configuration.\n\nNotes for maintainers.\n\"\"\"\n\nfrom __future__ import annotations\n";
        assert_eq!(
            file_top_doc(src, LangFamily::Python).as_deref(),
            Some("Module configuration.")
        );
        let one = "\"\"\"Quiet access logs.\"\"\"\n\nimport logging\n";
        assert_eq!(
            file_top_doc(one, LangFamily::Python).as_deref(),
            Some("Quiet access logs.")
        );
    }

    #[test]
    fn skips_venv_and_site_packages_paths() {
        assert!(skip_tree_scan_path(r"D:\proj\.venv-gpu\Lib\site-packages\x.py"));
        assert!(skip_tree_scan_path("/app/node_modules/leftpad/index.js"));
        assert!(!skip_tree_scan_path(r"D:\proj\hub.py"));
        assert!(!skip_tree_scan_path(r"D:\proj\chat\server.py"));
    }
}
