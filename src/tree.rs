//! Project-tree notes from pom / README / sources / external `.tree.tsv`.

use crate::docs;
use crate::ext;
use openidea_plugin::host;
use openidea_plugin::Project;

pub const TREE_SET: &str = "show-comment-tree";

/// Source files per annotate step. Keep small: host kills on ~5e9 WASM fuel
/// between `task.report` renewals, not just wall-clock time.
pub const SOURCE_BATCH: usize = 12;
/// List at most one glob per step so a fat `**/*.java` find cannot dominate a call.
pub const GLOBS_PER_LIST_STEP: usize = 1;
/// Cap paths returned by a single `find_files` (host walk + guest HashSet).
pub const FIND_LIMIT: u32 = 500;
/// Soft cap on total sources we annotate for tree notes.
pub const MAX_SOURCES: usize = 12_000;

#[derive(Default, Clone)]
pub struct ScanProgress {
    pub modules_done: bool,
    pub meta_done: bool,
    pub tsv_done: bool,
    /// Dirs already annotated from pom/gradle — README must not overwrite these.
    pub noted_dirs: Vec<String>,
    pub source_paths: Vec<String>,
    pub source_cursor: usize,
    pub source_listed: bool,
    /// Next index into `TREE_SOURCE_GLOBS` while listing (one glob per step).
    pub list_glob_idx: usize,
    pub empty_list_retries: u8,
    pub finish_done: bool,
}

impl ScanProgress {
    pub fn is_complete(&self) -> bool {
        self.modules_done
            && self.meta_done
            && self.tsv_done
            && self.source_listed
            && self.source_cursor >= self.source_paths.len()
            && self.finish_done
            && !(self.source_paths.is_empty() && self.empty_list_retries < 8)
    }

    pub fn remaining_sources(&self) -> usize {
        self.source_paths.len().saturating_sub(self.source_cursor)
    }

    /// `(done, total)` for status bar — total grows while listing.
    pub fn counts(&self) -> (u32, u32) {
        if !self.modules_done {
            return (0, 4);
        }
        if !self.meta_done {
            return (1, 4);
        }
        if !self.tsv_done {
            return (2, 4);
        }
        if !self.source_listed {
            let g = docs::TREE_SOURCE_GLOBS.len() as u32;
            let done = self.list_glob_idx.min(docs::TREE_SOURCE_GLOBS.len()) as u32;
            return (3 + done, 3 + g);
        }
        let total = self.source_paths.len() as u32;
        let done = self.source_cursor.min(self.source_paths.len()) as u32;
        if self.finish_done || (self.source_listed && done >= total && self.empty_list_retries >= 8) {
            return (done.max(1), total.max(1));
        }
        (done, total.max(1))
    }

    pub fn status_text(&self) -> String {
        if self.is_complete() {
            return "SC ✓".into();
        }
        let (done, total) = self.counts();
        if !self.source_listed {
            format!("SC list {done}/{total}")
        } else {
            format!("SC {done}/{total}")
        }
    }

    pub fn status_tooltip(&self) -> String {
        if self.is_complete() {
            format!(
                "Show Comment: tree scan complete ({} files).",
                self.source_paths.len()
            )
        } else if !self.source_listed {
            "Show Comment: listing source files…".into()
        } else {
            format!(
                "Show Comment: annotating tree notes ({}/{}).",
                self.source_cursor,
                self.source_paths.len()
            )
        }
    }
}

/// One step: modules → meta → tsv → list one glob → annotate batch → finish.
pub fn advance_scan(
    project: &Project,
    progress: &mut ScanProgress,
    task: &openidea_plugin::host::Task,
) -> Result<u32, openidea_plugin::Error> {
    let mut updated = 0u32;

    if !progress.modules_done {
        updated += scan_modules(project, progress, task);
        progress.modules_done = true;
        return Ok(updated);
    }

    if !progress.meta_done {
        updated += scan_meta_files(project, progress, task);
        progress.meta_done = true;
        return Ok(updated);
    }

    if !progress.tsv_done {
        updated += scan_tree_tsv(project, task);
        progress.tsv_done = true;
        return Ok(updated);
    }

    if !progress.source_listed {
        for _ in 0..GLOBS_PER_LIST_STEP {
            if progress.list_glob_idx >= docs::TREE_SOURCE_GLOBS.len() {
                break;
            }
            if task.is_cancelled() {
                return Ok(updated);
            }
            let _ = list_one_glob(project, progress);
            let (done, tot) = progress.counts();
            task.report(done, Some(tot.max(done.saturating_add(1))), Some(&progress.status_text()));
        }
        if progress.list_glob_idx >= docs::TREE_SOURCE_GLOBS.len() {
            if progress.source_paths.is_empty() {
                progress.empty_list_retries = progress.empty_list_retries.saturating_add(1);
                if progress.empty_list_retries < 8 {
                    progress.list_glob_idx = 0;
                    return Ok(updated);
                }
            }
            progress.source_listed = true;
            progress.source_cursor = 0;
        }
        return Ok(updated);
    }

    // Retry empty listing after warm-up.
    if progress.source_paths.is_empty() && progress.empty_list_retries < 8 {
        progress.source_listed = false;
        progress.list_glob_idx = 0;
        return Ok(updated);
    }

    if progress.source_cursor < progress.source_paths.len() {
        let end = (progress.source_cursor + SOURCE_BATCH).min(progress.source_paths.len());
        let batch = progress.source_paths[progress.source_cursor..end].to_vec();
        updated += annotate_source_paths(project, &batch, task);
        progress.source_cursor = end;
        return Ok(updated);
    }

    if !progress.finish_done {
        progress.finish_done = true;
    }

    Ok(updated)
}

fn list_one_glob(project: &Project, progress: &mut ScanProgress) -> usize {
    let Some(glob) = docs::TREE_SOURCE_GLOBS.get(progress.list_glob_idx) else {
        return 0;
    };
    progress.list_glob_idx += 1;
    let mut added = 0usize;
    let mut seen: std::collections::HashSet<String> = progress
        .source_paths
        .iter()
        .map(|p| p.replace('\\', "/").to_ascii_lowercase())
        .collect();
    for path in project.find_files(glob, FIND_LIMIT).unwrap_or_default() {
        if docs::skip_tree_scan_path(&path) {
            continue;
        }
        let key = path.replace('\\', "/").to_ascii_lowercase();
        if seen.insert(key) {
            progress.source_paths.push(path);
            added += 1;
        }
        if progress.source_paths.len() >= MAX_SOURCES {
            // Skip remaining globs — we're full.
            progress.list_glob_idx = docs::TREE_SOURCE_GLOBS.len();
            break;
        }
    }
    added
}

/// Run up to `max_steps` scan steps under a background task so the host renews
/// CPU fuel on each `report` / `is_cancelled` (see OpenIDEA sandbox limits).
pub fn drain_steps(project: &Project, progress: &mut ScanProgress, max_steps: u32) -> u32 {
    if progress.is_complete() || max_steps == 0 {
        return 0;
    }
    let task = host::begin_task("Show Comment: scanning tree notes", true);
    let mut total = 0u32;
    let mut steps = 0u32;
    while steps < max_steps {
        if task.is_cancelled() || progress.is_complete() {
            break;
        }
        let (done, tot) = progress.counts();
        task.report(done, Some(tot.max(done.saturating_add(1))), Some(&progress.status_text()));
        match advance_scan(project, progress, &task) {
            Ok(n) => total += n,
            Err(e) => {
                host::log(
                    openidea_plugin::LogLevel::Warn,
                    &format!("show-comment: tree scan step failed: {e}"),
                );
                break;
            }
        }
        steps += 1;
    }
    if !progress.is_complete() {
        let (done, tot) = progress.counts();
        task.report(done, Some(tot.max(1)), Some(&progress.status_text()));
    } else {
        task.report(
            progress.source_paths.len() as u32,
            Some(progress.source_paths.len() as u32),
            Some("Show Comment: tree scan complete"),
        );
    }
    total
}

/// Backward-compatible wrapper: map a wall-clock budget to a step cap, then
/// drain under a fuel-renewing background task.
pub fn drain_for_ms(project: &Project, progress: &mut ScanProgress, budget_ms: u64) -> u32 {
    // ~1 step per 150ms of intended budget, hard-capped.
    let max_steps = ((budget_ms / 150).clamp(1, 48)) as u32;
    drain_steps(project, progress, max_steps)
}

fn scan_modules(
    project: &Project,
    progress: &mut ScanProgress,
    task: &openidea_plugin::host::Task,
) -> u32 {
    let mut updated = 0u32;
    updated += annotate_module_builds(
        project,
        progress,
        task,
        "**/pom.xml",
        120,
        |text| pom_description(text),
    );
    if task.is_cancelled() {
        return updated;
    }
    updated += annotate_module_builds(
        project,
        progress,
        task,
        "**/build.gradle",
        60,
        |text| gradle_description(text),
    );
    if task.is_cancelled() {
        return updated;
    }
    updated += annotate_module_builds(
        project,
        progress,
        task,
        "**/build.gradle.kts",
        60,
        |text| gradle_description(text),
    );
    updated
}

fn annotate_module_builds(
    project: &Project,
    progress: &mut ScanProgress,
    task: &openidea_plugin::host::Task,
    glob: &str,
    limit: u32,
    extract: impl Fn(&str) -> Option<String>,
) -> u32 {
    let mut updated = 0u32;
    let paths = project.find_files(glob, limit).unwrap_or_default();
    for (i, path) in paths.iter().enumerate() {
        if task.is_cancelled() {
            break;
        }
        if i % 8 == 0 {
            task.report(i as u32, Some(paths.len() as u32), Some("Show Comment: modules"));
        }
        let Ok(text) = project.read_file(path) else { continue };
        if let Some(doc) = extract(&text) {
            if let Some(dir) = parent_dir(path) {
                let n = normalize(&dir);
                if progress.noted_dirs.iter().any(|d| d == &n) {
                    continue;
                }
                if set_note(&dir, &doc) {
                    updated += 1;
                    progress.noted_dirs.push(n);
                }
            }
        }
    }
    updated
}

fn scan_meta_files(
    project: &Project,
    progress: &mut ScanProgress,
    task: &openidea_plugin::host::Task,
) -> u32 {
    let mut updated = 0u32;

    let readmes = project.find_files("**/README.md", 80).unwrap_or_default();
    for (i, path) in readmes.iter().enumerate() {
        if task.is_cancelled() {
            return updated;
        }
        if i % 8 == 0 {
            task.report(i as u32, Some(readmes.len() as u32), Some("Show Comment: README"));
        }
        let Ok(text) = project.read_file(path) else { continue };
        if let Some(doc) = docs::file_top_doc(&text, docs::LangFamily::Markdown) {
            if set_note(path, &doc) {
                updated += 1;
            }
            if let Some(dir) = parent_dir(path) {
                let n = normalize(&dir);
                // Never overwrite pom/gradle module notes with README headings.
                if progress.noted_dirs.iter().any(|d| d == &n) {
                    continue;
                }
                if set_note(&dir, &doc) {
                    updated += 1;
                    progress.noted_dirs.push(n);
                }
            }
        }
    }
    for path in project.find_files("**/AGENTS.md", 40).unwrap_or_default() {
        if task.is_cancelled() {
            return updated;
        }
        let Ok(text) = project.read_file(&path) else { continue };
        if let Some(doc) = docs::file_top_doc(&text, docs::LangFamily::Markdown) {
            if set_note(&path, &doc) {
                updated += 1;
            }
        }
    }
    for path in project.find_files("**/.editorconfig", 30).unwrap_or_default() {
        if task.is_cancelled() {
            return updated;
        }
        let Ok(text) = project.read_file(&path) else { continue };
        if let Some(doc) = docs::file_top_doc(&text, docs::LangFamily::Config) {
            if set_note(&path, &doc) {
                updated += 1;
            }
        }
    }
    // `.env*` / `deploy.env` are frequently gitignored — find_files skips them.
    updated += scan_dotenv_by_path(project);
    updated
}

/// Probe known dotenv paths with exists/read (works for ignored files).
fn scan_dotenv_by_path(project: &Project) -> u32 {
    let Ok(root) = project.root() else {
        return 0;
    };
    let root = root.trim_end_matches(['/', '\\']);
    let mut updated = 0u32;
    for name in docs::DOTENV_BASENAMES {
        let path = format!("{root}/{name}");
        let exists = project.exists(&path).unwrap_or(false);
        if !exists {
            continue;
        }
        let Ok(text) = project.read_file(&path) else { continue };
        if text.len() > 256 * 1024 {
            continue;
        }
        if let Some(doc) = docs::file_top_doc(&text, docs::LangFamily::Config) {
            if set_note(&path, &doc) {
                updated += 1;
            }
        }
    }
    // Also try non-ignored `.env.*` via glob when the index allows.
    for path in project.find_files("**/.env.*", 80).unwrap_or_default() {
        let Ok(text) = project.read_file(&path) else { continue };
        if let Some(doc) = docs::file_top_doc(&text, docs::LangFamily::Config) {
            if set_note(&path, &doc) {
                updated += 1;
            }
        }
    }
    updated
}

fn scan_tree_tsv(project: &Project, task: &openidea_plugin::host::Task) -> u32 {
    let mut updated = 0u32;
    let paths = project.find_files("**/*.tree.tsv", 80).unwrap_or_default();
    for (i, path) in paths.iter().enumerate() {
        if task.is_cancelled() {
            break;
        }
        if i % 4 == 0 {
            task.report(i as u32, Some(paths.len() as u32), Some("Show Comment: tree.tsv"));
        }
        let Ok(text) = project.read_file(path) else { continue };
        let map = ext::parse_tsv_map(&text);
        for (key, note) in map {
            for target in ext::expand_tree_targets(project, path, &key) {
                if set_note(&target, &note) {
                    updated += 1;
                }
            }
        }
    }
    updated
}

fn annotate_source_paths(
    project: &Project,
    paths: &[String],
    task: &openidea_plugin::host::Task,
) -> u32 {
    let mut updated = 0u32;
    for (i, path) in paths.iter().enumerate() {
        if task.is_cancelled() {
            break;
        }
        // Renew fuel every file — read/parse of large Java sources is guest-CPU heavy.
        task.report(i as u32, Some(paths.len() as u32), Some("Show Comment: sources"));
        let Ok(text) = project.read_file(path) else { continue };
        if text.len() > 256 * 1024 {
            continue;
        }
        let name = path.rsplit(['/', '\\']).next().unwrap_or("");
        // Already handled in meta / avoid double noise for README.
        if name.eq_ignore_ascii_case("readme.md") || name.eq_ignore_ascii_case("agents.md") {
            continue;
        }
        if name.eq_ignore_ascii_case("package-info.java") {
            if let Some(doc) = package_info_doc(&text) {
                if let Some(dir) = parent_dir(path) {
                    if set_note(&dir, &doc) {
                        updated += 1;
                    }
                }
            }
            continue;
        }
        let family = docs::lang_family("", path);
        if family == docs::LangFamily::Unknown {
            continue;
        }
        if let Some(doc) = docs::file_top_doc(&text, family) {
            if set_note(path, &doc) {
                updated += 1;
            }
        }
    }
    updated
}

fn package_info_doc(text: &str) -> Option<String> {
    docs::file_top_doc(text, docs::LangFamily::CLike).or_else(|| {
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if line.trim_start().starts_with("package ") {
                return docs::doc_above(&lines, i, docs::LangFamily::CLike);
            }
        }
        None
    })
}

fn set_note(path: &str, note: &str) -> bool {
    let note = truncate_note(note);
    if note.is_empty() {
        return false;
    }
    match host::set_file_note(path, TREE_SET, &note, Some(&note)) {
        Ok(()) => true,
        Err(e) => {
            host::log(
                openidea_plugin::LogLevel::Warn,
                &format!("show-comment: set_file_note({path}) failed: {e}"),
            );
            false
        }
    }
}

fn truncate_note(s: &str) -> String {
    let flat: String = s.chars().map(|c| if matches!(c, '\n' | '\r') { ' ' } else { c }).collect();
    let flat = flat.trim();
    let mut n = 0;
    for (i, _) in flat.char_indices() {
        if n == 200 {
            return flat[..i].to_string();
        }
        n += 1;
    }
    flat.to_string()
}

fn parent_dir(path: &str) -> Option<String> {
    ext::parent_dir(path)
}

fn normalize(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_ascii_lowercase()
}

pub fn pom_description(text: &str) -> Option<String> {
    let text = strip_xml_element(text, "parent");
    let head = text.split("<dependencies>").next().unwrap_or(text.as_str());
    let head = head.split("<dependencyManagement>").next().unwrap_or(head);
    let head = head.split("<build>").next().unwrap_or(head);
    extract_xml_tag(head, "description")
}

fn strip_xml_element(text: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let Some(start) = text.find(&open) else {
        return text.to_string();
    };
    let Some(rel_end) = text[start..].find(&close) else {
        return text.to_string();
    };
    let end = start + rel_end + close.len();
    let mut out = String::with_capacity(text.len() - (end - start));
    out.push_str(&text[..start]);
    out.push_str(&text[end..]);
    out
}

fn extract_xml_tag(text: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    let raw = text[start..end].trim();
    if raw.is_empty() {
        return None;
    }
    let cleaned: String = raw
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

pub fn gradle_description(text: &str) -> Option<String> {
    for line in text.lines().take(80) {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("description") {
            let rest = rest.trim_start_matches(|c: char| c == ' ' || c == '=');
            let quote = rest.chars().next()?;
            if quote != '\'' && quote != '"' {
                continue;
            }
            let body = &rest[1..];
            if let Some(end) = body.find(quote) {
                let s = body[..end].trim();
                if !s.is_empty() {
                    return Some(s.to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_simple_pom_description() {
        let pom = r#"
<project>
  <artifactId>demo-api</artifactId>
  <description>
    demo-api system API
  </description>
  <dependencies></dependencies>
</project>
"#;
        assert_eq!(pom_description(pom).as_deref(), Some("demo-api system API"));
    }

    #[test]
    fn reads_description_after_modules_block() {
        let pom = r#"
<project>
  <parent>
    <artifactId>demo-parent</artifactId>
  </parent>
  <modules>
    <module>demo-app</module>
  </modules>
  <artifactId>demo-example</artifactId>
  <packaging>pom</packaging>
  <description>
    demo-example sample module
  </description>
  <dependencies></dependencies>
</project>
"#;
        assert_eq!(pom_description(pom).as_deref(), Some("demo-example sample module"));
    }

    #[test]
    fn progress_incomplete_until_sources_done() {
        let mut p = ScanProgress::default();
        assert!(!p.is_complete());
        p.modules_done = true;
        p.meta_done = true;
        p.tsv_done = true;
        p.source_listed = true;
        p.source_paths = vec!["a.java".into(), "b.go".into()];
        p.source_cursor = 1;
        p.finish_done = true;
        assert!(!p.is_complete());
        p.source_cursor = 2;
        assert!(p.is_complete());
    }

    #[test]
    fn noted_dirs_block_readme_override_logic() {
        let mut p = ScanProgress::default();
        p.noted_dirs.push(normalize("/proj/demo-example"));
        assert!(p.noted_dirs.iter().any(|d| d == &normalize("/proj/demo-example")));
    }
}
