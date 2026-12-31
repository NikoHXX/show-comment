//! Project-tree notes from pom / README / sources / external `.tree.tsv`.

use crate::docs;
use crate::ext;
use openidea_plugin::host;
use openidea_plugin::Project;

pub const TREE_SET: &str = "show-comment-tree";

/// Source files per annotate step. `task.report` each file renews host fuel.
pub const SOURCE_BATCH: usize = 32;
/// How many extension globs to list per step (host walk; guest only hashes paths).
pub const GLOBS_PER_LIST_STEP: usize = 3;
/// Cap paths returned by a single `find_files`. Too low → large trees miss notes.
pub const FIND_LIMIT: u32 = 4_000;
/// Soft cap on total sources we annotate for tree notes.
pub const MAX_SOURCES: usize = 20_000;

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
    /// Full-repo source scan is opt-in (`scan-sources` command / deep drain).
    pub deep_sources: bool,
}

impl ScanProgress {
    pub fn is_complete(&self) -> bool {
        if !(self.modules_done && self.meta_done && self.tsv_done) {
            return false;
        }
        if !self.deep_sources {
            return true;
        }
        self.source_listed
            && self.source_cursor >= self.source_paths.len()
            && self.finish_done
            && !(self.source_paths.is_empty() && self.empty_list_retries < 8)
    }

    pub fn remaining_sources(&self) -> usize {
        if !self.deep_sources {
            return 0;
        }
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
        if !self.deep_sources {
            return (3, 3);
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
            return if self.deep_sources {
                "SC ✓".into()
            } else {
                "SC fast ✓".into()
            };
        }
        let (done, total) = self.counts();
        if self.deep_sources && !self.source_listed {
            format!("SC list {done}/{total}")
        } else if self.deep_sources {
            format!("SC {done}/{total}")
        } else {
            format!("SC fast {done}/{total}")
        }
    }

    pub fn status_tooltip(&self) -> String {
        if self.is_complete() {
            if self.deep_sources {
                format!(
                    "Show Comment: tree scan complete ({} files).",
                    self.source_paths.len()
                )
            } else {
                "Show Comment: fast tree notes done (modules / package-info / README). Expand folders or run Scan Sources for more.".into()
            }
        } else if self.deep_sources && !self.source_listed {
            "Show Comment: listing source files…".into()
        } else if self.deep_sources {
            format!(
                "Show Comment: annotating tree notes ({}/{}).",
                self.source_cursor,
                self.source_paths.len()
            )
        } else {
            "Show Comment: scanning modules / package-info / README…".into()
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

    // Default: stop after the fast layer. Deep source listing is explicit.
    if !progress.deep_sources {
        progress.finish_done = true;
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

/// Enable full-repo source listing/annotation and drain under a background task.
pub fn enable_deep_sources(project: &Project, progress: &mut ScanProgress, max_steps: u32) -> u32 {
    progress.deep_sources = true;
    progress.finish_done = false;
    drain_steps(project, progress, max_steps)
}

/// Folders to annotate per drain. Callers queue the rest so large restore
/// snapshots are not permanently dropped (old code capped at 48 and discarded).
pub const EXPAND_DIR_BATCH: usize = 64;
/// Max direct child *source* files to annotate per expanded folder.
const EXPAND_CHILD_CAP: usize = 128;
/// `find_files` budget per source glob (must be ≥ child cap so filtering still fills it).
const EXPAND_FIND_LIMIT: u32 = 256;

/// Annotate expanded Project-tree folders and their direct children.
///
/// Uses a short `begin_task` so host CPU fuel renews (silent expand used to stop
/// mid-folder once fuel ran out — only later-opened files got notes via paint).
/// Callers should pass a bounded batch from a queue.
///
/// Returns `(notes_written, dirs_finished)`. Unfinished dirs should be retried.
pub fn annotate_expanded_dirs(project: &Project, dirs: &[String]) -> (u32, Vec<String>) {
    if dirs.is_empty() {
        return (0, Vec::new());
    }
    let Ok(root) = project.root() else {
        return (0, Vec::new());
    };
    let task = host::begin_task("Show Comment: expand notes", true);
    let mut updated = 0u32;
    let mut finished = Vec::new();
    for (i, dir) in dirs.iter().enumerate() {
        if task.is_cancelled() {
            break;
        }
        task.report(
            i as u32,
            Some(dirs.len() as u32),
            Some("Show Comment: expand notes"),
        );
        if !is_under_root(dir, &root) {
            finished.push(dir.clone());
            continue;
        }
        match annotate_dir_children_quiet(project, dir, &root, &task) {
            Ok(n) => {
                updated += n;
                finished.push(dir.clone());
            }
            Err(()) => {
                // Fuel / host error — caller should re-queue this dir.
                break;
            }
        }
    }
    (updated, finished)
}

fn is_under_root(path: &str, root: &str) -> bool {
    let path_n = path.replace('\\', "/");
    let root_n = root.replace('\\', "/").trim_end_matches('/').to_string();
    let fold = looks_windows_abs(&path_n) || looks_windows_abs(&root_n);
    let (path_c, root_c) = if fold {
        (path_n.to_ascii_lowercase(), root_n.to_ascii_lowercase())
    } else {
        (path_n, root_n)
    };
    path_c.strip_prefix(&root_c).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn looks_windows_abs(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

fn project_relative(root: &str, abs: &str) -> Option<String> {
    let root_n = root.replace('\\', "/").trim_end_matches('/').to_string();
    let abs_n = abs.replace('\\', "/");
    let fold = looks_windows_abs(&root_n) || looks_windows_abs(&abs_n);
    let (root_c, abs_c) = if fold {
        (root_n.to_ascii_lowercase(), abs_n.to_ascii_lowercase())
    } else {
        (root_n.clone(), abs_n.clone())
    };
    let rest = abs_c.strip_prefix(&root_c)?;
    let rest = rest.trim_start_matches('/');
    if rest.is_empty() {
        return Some(String::new());
    }
    let abs_trim = abs_n.trim_end_matches('/');
    let start = abs_trim.len().saturating_sub(rest.len());
    Some(abs_trim[start..].to_string())
}

fn annotate_dir_children_quiet(
    project: &Project,
    abs_dir: &str,
    root: &str,
    task: &openidea_plugin::host::Task,
) -> Result<u32, ()> {
    let mut updated = 0u32;
    let dir = ipc_normalize(abs_dir).trim_end_matches('/').to_string();
    let rel = project_relative(root, &dir).unwrap_or_default();
    let source_pkg = looks_like_source_package(&rel);

    // Prefer project-relative reads — more reliable than joining host abs paths.
    let pkg_rel = if rel.is_empty() {
        "package-info.java".into()
    } else {
        format!("{rel}/package-info.java")
    };
    match project.read_file(&pkg_rel) {
        Ok(text) if text.len() <= 64 * 1024 => {
            if let Some(doc) = package_info_doc(&text) {
                if set_note(&dir, &doc) {
                    updated += 1;
                }
            }
        }
        Ok(_) => {}
        Err(e) if is_fuel_error(&e) => return Err(()),
        Err(_) => {}
    }

    // Module-root probes only — nested `src/.../controller` almost never has pom/README.
    if !source_pkg {
        if updated == 0 {
            updated += annotate_build_file_in_dir(project, &dir, &rel, "pom.xml", pom_description);
        }
        if updated == 0 {
            updated += annotate_build_file_in_dir(project, &dir, &rel, "build.gradle", gradle_description);
        }
        if updated == 0 {
            updated += annotate_build_file_in_dir(project, &dir, &rel, "build.gradle.kts", gradle_description);
        }

        let readme_rel = if rel.is_empty() {
            "README.md".into()
        } else {
            format!("{rel}/README.md")
        };
        match project.read_file(&readme_rel) {
            Ok(text) if text.len() <= 64 * 1024 => {
                if let Some(doc) = docs::file_top_doc(&text, docs::LangFamily::Markdown) {
                    let _ = set_note(&format!("{dir}/README.md"), &doc);
                    if updated == 0 && set_note(&dir, &doc) {
                        updated += 1;
                    }
                }
            }
            Ok(_) => {}
            Err(e) if is_fuel_error(&e) => return Err(()),
            Err(_) => {}
        }
    }

    let batch = collect_expand_children(project, &dir, &rel, source_pkg)?;
    if batch.is_empty() && source_pkg {
        host::log(
            openidea_plugin::LogLevel::Info,
            &format!("show-comment: expand {dir}: no direct source children (rel={rel:?})"),
        );
    }
    for (i, path) in batch.iter().enumerate() {
        if task.is_cancelled() {
            return Err(());
        }
        task.report(
            i as u32,
            Some(batch.len() as u32),
            Some("Show Comment: expand notes"),
        );
        match annotate_one_source_result(project, path) {
            Ok(n) => updated += n,
            Err(()) => return Err(()),
        }
    }
    Ok(updated)
}

/// Direct children of an expanded folder that may carry tree notes.
///
/// `find_files` returns absolute IPC paths — keep them as-is for `set_file_note`
/// (Project view keys are those same strings). Prefer `{rel}/*.{ext}`, then a
/// recursive glob filtered to direct children (some indexes miss single-segment `*`).
fn collect_expand_children(
    project: &Project,
    abs_dir: &str,
    rel: &str,
    source_pkg: bool,
) -> Result<Vec<String>, ()> {
    let mut batch = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let push = |batch: &mut Vec<String>, seen: &mut std::collections::HashSet<String>, path: String| {
        if batch.len() >= EXPAND_CHILD_CAP {
            return;
        }
        if !is_direct_child(&path, abs_dir) {
            return;
        }
        let name = path.rsplit(['/', '\\']).next().unwrap_or("");
        if name.eq_ignore_ascii_case("package-info.java")
            || name.eq_ignore_ascii_case("readme.md")
            || name.eq_ignore_ascii_case("agents.md")
            || name.eq_ignore_ascii_case("pom.xml")
            || name.eq_ignore_ascii_case("build.gradle")
            || name.eq_ignore_ascii_case("build.gradle.kts")
        {
            return;
        }
        // Host already returns absolute IPC paths; normalize drive/slashes only.
        let abs = ipc_normalize(&path);
        if !seen.insert(abs.to_ascii_lowercase()) {
            return;
        }
        batch.push(abs);
    };

    for glob in expand_child_globs(rel) {
        let before = batch.len();
        let paths = match project.find_files(&glob, EXPAND_FIND_LIMIT) {
            Ok(p) => p,
            Err(e) if is_fuel_error(&e) => return Err(()),
            Err(_) => Vec::new(),
        };
        for path in paths {
            push(&mut batch, &mut seen, path);
        }
        if batch.len() > before && source_pkg {
            return Ok(batch);
        }
        if batch.len() >= EXPAND_CHILD_CAP {
            return Ok(batch);
        }
    }

    // Recursive fallback: `{rel}/**/*.{ext}` then keep only direct children.
    if batch.is_empty() {
        for glob in expand_child_globs_recursive(rel) {
            let paths = match project.find_files(&glob, EXPAND_FIND_LIMIT) {
                Ok(p) => p,
                Err(e) if is_fuel_error(&e) => return Err(()),
                Err(_) => Vec::new(),
            };
            for path in paths {
                push(&mut batch, &mut seen, path);
            }
            if !batch.is_empty() {
                break;
            }
        }
    }
    Ok(batch)
}

fn abs_under_root(root: &str, path: &str) -> String {
    let path_n = ipc_normalize(path);
    if path_n.starts_with('/') || looks_windows_abs(&path_n) {
        return path_n;
    }
    let root_n = ipc_normalize(root);
    let root_n = root_n.trim_end_matches('/');
    if path_n.is_empty() {
        root_n.to_string()
    } else {
        format!("{root_n}/{}", path_n.trim_start_matches('/'))
    }
}

/// Match host `to_ipc`: `/` separators, uppercase Windows drive letter.
fn ipc_normalize(path: &str) -> String {
    let s = path.replace('\\', "/");
    if s.len() >= 2 && s.as_bytes()[1] == b':' && s.as_bytes()[0].is_ascii_alphabetic() {
        let mut out = s.into_bytes();
        out[0].make_ascii_uppercase();
        String::from_utf8(out).unwrap_or_default()
    } else {
        s
    }
}

/// True when `path` is a file directly inside `abs_dir` (not a nested grandchild).
fn is_direct_child(path: &str, abs_dir: &str) -> bool {
    let path = normalize(path);
    let dir = normalize(abs_dir);
    let Some(rest) = path.strip_prefix(&dir) else {
        return false;
    };
    let rest = rest.trim_start_matches('/');
    !rest.is_empty() && !rest.contains('/')
}

fn is_fuel_error(err: &openidea_plugin::Error) -> bool {
    let s = err.to_string().to_ascii_lowercase();
    s.contains("fuel") || s.contains("out of") || s.contains("budget")
}

fn looks_like_source_package(rel: &str) -> bool {
    let l = rel.replace('\\', "/").to_ascii_lowercase();
    // Root-relative paths often start with `src/…` (no leading slash).
    l.starts_with("src/main/")
        || l.starts_with("src/test/")
        || l.starts_with("src/generated")
        || l.starts_with("src/java/")
        || l.starts_with("src/kotlin/")
        || l.contains("/src/main/")
        || l.contains("/src/test/")
        || l.contains("/src/generated")
        || l.contains("/src/java/")
        || l.contains("/src/kotlin/")
}

fn expand_child_exts(rel: &str) -> &'static [&'static str] {
    let lower = rel.replace('\\', "/").to_ascii_lowercase();
    if lower.contains("/java/")
        || lower.contains("/src/main/java")
        || lower.contains("/src/test/java")
        || lower.starts_with("src/main/java")
        || lower.starts_with("src/test/java")
    {
        &["java"]
    } else if lower.contains("/kotlin/")
        || lower.contains("/src/main/kotlin")
        || lower.starts_with("src/main/kotlin")
    {
        &["kt", "kts"]
    } else if looks_like_source_package(&lower) {
        &["java", "kt", "kts"]
    } else if lower.contains("/src/") || lower.starts_with("src/") {
        &["java", "kt", "kts", "go", "rs", "py", "ts", "tsx", "js", "vue", "cs"]
    } else {
        // Module / resources roots — keep a short list, not 14 host walks.
        &["java", "kt", "kts", "xml", "md", "ts", "js", "py", "go", "rs", "bat", "cmd"]
    }
}

fn expand_child_globs(rel: &str) -> Vec<String> {
    expand_child_exts(rel)
        .iter()
        .map(|ext| {
            if rel.is_empty() {
                format!("*.{ext}")
            } else {
                format!("{rel}/*.{ext}")
            }
        })
        .collect()
}

fn expand_child_globs_recursive(rel: &str) -> Vec<String> {
    expand_child_exts(rel)
        .iter()
        .map(|ext| {
            if rel.is_empty() {
                format!("**/*.{ext}")
            } else {
                format!("{rel}/**/*.{ext}")
            }
        })
        .collect()
}

fn annotate_build_file_in_dir(
    project: &Project,
    abs_dir: &str,
    rel: &str,
    basename: &str,
    extract: impl Fn(&str) -> Option<String>,
) -> u32 {
    let file_rel = if rel.is_empty() {
        basename.to_string()
    } else {
        format!("{rel}/{basename}")
    };
    let Ok(text) = project.read_file(&file_rel) else {
        return 0;
    };
    if text.len() > 256 * 1024 {
        return 0;
    }
    let Some(doc) = extract(&text) else {
        return 0;
    };
    // Note both the build file row and its module folder — users look at either.
    let file_abs = if abs_dir.is_empty() {
        basename.to_string()
    } else {
        format!("{}/{basename}", abs_dir.trim_end_matches(['/', '\\']))
    };
    let mut n = 0u32;
    if set_note(&file_abs, &doc) {
        n += 1;
    }
    if set_note(abs_dir, &doc) {
        n += 1;
    }
    n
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
        400,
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
        200,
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
        200,
        |text| gradle_description(text),
    );
    if task.is_cancelled() {
        return updated;
    }
    updated += annotate_dockerfiles(project, progress, task);
    updated
}

fn annotate_dockerfiles(
    project: &Project,
    progress: &mut ScanProgress,
    task: &openidea_plugin::host::Task,
) -> u32 {
    let mut updated = 0u32;
    // Exact basename first, then common variants (Dockerfile.dev / Dockerfile.prod).
    let mut paths = project.find_files("**/Dockerfile", 120).unwrap_or_default();
    paths.extend(project.find_files("**/Dockerfile.*", 120).unwrap_or_default());
    paths.extend(project.find_files("**/dockerfile", 40).unwrap_or_default());
    paths.sort();
    paths.dedup();
    for (i, path) in paths.iter().enumerate() {
        if task.is_cancelled() {
            break;
        }
        if i % 8 == 0 {
            task.report(i as u32, Some(paths.len() as u32), Some("Show Comment: Dockerfile"));
        }
        let name = path.rsplit(['/', '\\']).next().unwrap_or("");
        if !is_dockerfile_name(name) {
            continue;
        }
        let Ok(text) = project.read_file(path) else { continue };
        let Some(doc) = dockerfile_description(&text) else { continue };
        if set_note(path, &doc) {
            updated += 1;
        }
        // Optionally decorate the containing folder when it still has no module note.
        if let Some(dir) = parent_dir(path) {
            let n = normalize(&dir);
            if !progress.noted_dirs.iter().any(|d| d == &n) && set_note(&dir, &doc) {
                progress.noted_dirs.push(n);
                updated += 1;
            }
        }
    }
    updated
}

fn is_dockerfile_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "dockerfile" || lower.starts_with("dockerfile.")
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
        let Some(doc) = extract(&text) else { continue };
        // Always decorate the pom/gradle file row (what users expand and look at).
        if set_note(path, &doc) {
            updated += 1;
        }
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
    // package-info belongs in the fast layer (package folder notes).
    for path in project.find_files("**/package-info.java", 400).unwrap_or_default() {
        if task.is_cancelled() {
            return updated;
        }
        if docs::skip_tree_scan_path(&path) {
            continue;
        }
        let Ok(text) = project.read_file(&path) else { continue };
        if let Some(doc) = package_info_doc(&text) {
            if let Some(dir) = parent_dir(&path) {
                if set_note(&dir, &doc) {
                    updated += 1;
                }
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
        updated += annotate_one_source(project, path);
    }
    updated
}

fn annotate_one_source(project: &Project, path: &str) -> u32 {
    annotate_one_source_result(project, path).unwrap_or(0)
}

fn annotate_one_source_result(project: &Project, path: &str) -> Result<u32, ()> {
    let text = match project.read_file(path) {
        Ok(t) => t,
        Err(e) if is_fuel_error(&e) => return Err(()),
        Err(_) => return Ok(0),
    };
    if text.len() > 256 * 1024 {
        return Ok(0);
    }
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    if name.eq_ignore_ascii_case("readme.md") || name.eq_ignore_ascii_case("agents.md") {
        return Ok(0);
    }
    // Tree notes must use absolute IPC paths (same keys as Project view rows).
    let note_path = match project.root() {
        Ok(root) => abs_under_root(&root, path),
        Err(_) => ipc_normalize(path),
    };
    if name.eq_ignore_ascii_case("package-info.java") {
        if let Some(doc) = package_info_doc(&text) {
            if let Some(dir) = parent_dir(&note_path) {
                if set_note(&dir, &doc) {
                    return Ok(1);
                }
            }
        }
        return Ok(0);
    }
    if name.eq_ignore_ascii_case("pom.xml") {
        let Some(doc) = pom_description(&text) else {
            return Ok(0);
        };
        let mut n = 0u32;
        if set_note(&note_path, &doc) {
            n += 1;
        }
        if parent_dir(&note_path).is_some_and(|dir| set_note(&dir, &doc)) {
            n += 1;
        }
        return Ok(n);
    }
    if name.eq_ignore_ascii_case("build.gradle") || name.eq_ignore_ascii_case("build.gradle.kts") {
        let Some(doc) = gradle_description(&text) else {
            return Ok(0);
        };
        let mut n = 0u32;
        if set_note(&note_path, &doc) {
            n += 1;
        }
        if parent_dir(&note_path).is_some_and(|dir| set_note(&dir, &doc)) {
            n += 1;
        }
        return Ok(n);
    }
    if is_dockerfile_name(name) {
        let Some(doc) = dockerfile_description(&text) else {
            return Ok(0);
        };
        return Ok(if set_note(&note_path, &doc) { 1 } else { 0 });
    }
    let family = docs::lang_family("", path);
    if family == docs::LangFamily::Unknown {
        return Ok(0);
    }
    if let Some(doc) = docs::file_top_doc(&text, family) {
        if set_note(&note_path, &doc) {
            return Ok(1);
        }
    }
    Ok(0)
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
    // Keep the project header: ignore dependency / build / profile noise and nested names.
    let head = split_before_ci(text.as_str(), "<dependencies");
    let head = split_before_ci(head, "<dependencyManagement");
    let head = split_before_ci(head, "<build");
    let head = split_before_ci(head, "<profiles");
    extract_xml_tag(head, "description")
        .or_else(|| extract_xml_tag(head, "name"))
        .or_else(|| pom_xml_comment_note(text.as_str()))
        .or_else(|| extract_xml_tag(head, "artifactId"))
}

/// First short `<!-- … -->` in the POM as a last-resort note (section comments).
fn pom_xml_comment_note(text: &str) -> Option<String> {
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        let after = &rest[start + 4..];
        let end = after.find("-->")?;
        let body = after[..end].trim();
        rest = &after[end + 3..];
        if body.is_empty() || body.starts_with('[') {
            continue; // skip empty / <![CDATA[-like noise
        }
        // Skip long license / legal banners.
        if body.len() > 120 || body.lines().count() > 3 {
            continue;
        }
        let flat: String = body
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let flat = flat.trim();
        if flat.is_empty() {
            continue;
        }
        return Some(flat.to_string());
    }
    None
}

fn split_before_ci<'a>(text: &'a str, marker: &str) -> &'a str {
    let lower = text.to_ascii_lowercase();
    let needle = marker.to_ascii_lowercase();
    match lower.find(&needle) {
        Some(i) => &text[..i],
        None => text,
    }
}

fn strip_xml_element(text: &str, tag: &str) -> String {
    let Some((start, content_start, self_closing)) = find_xml_open(text, tag) else {
        return text.to_string();
    };
    if self_closing {
        let mut out = String::with_capacity(text.len());
        out.push_str(&text[..start]);
        out.push_str(&text[content_start..]);
        return out;
    }
    let close = format!("</{tag}>");
    let Some(rel_end) = text[content_start..].find(&close) else {
        return text.to_string();
    };
    let end = content_start + rel_end + close.len();
    let mut out = String::with_capacity(text.len() - (end - start));
    out.push_str(&text[..start]);
    out.push_str(&text[end..]);
    out
}

/// Finds `<tag>` / `<tag attrs>` / `<tag/>`. Returns (open_start, after_open_or_end, self_closing).
fn find_xml_open(text: &str, tag: &str) -> Option<(usize, usize, bool)> {
    let open_pat = format!("<{tag}");
    let mut abs = 0usize;
    while let Some(rel) = text[abs..].find(&open_pat) {
        let start = abs + rel;
        let after = &text[start + open_pat.len()..];
        let first = after.chars().next()?;
        if first != '>' && !first.is_whitespace() && first != '/' {
            abs = start + open_pat.len();
            continue;
        }
        let gt = after.find('>')?;
        let self_closing = after[..gt].trim_end().ends_with('/');
        return Some((start, start + open_pat.len() + gt + 1, self_closing));
    }
    None
}

fn extract_xml_tag(text: &str, tag: &str) -> Option<String> {
    let (_, content_start, self_closing) = find_xml_open(text, tag)?;
    if self_closing {
        return None;
    }
    let close = format!("</{tag}>");
    let end = text[content_start..].find(&close)? + content_start;
    let raw = text[content_start..end].trim();
    let raw = raw
        .strip_prefix("<![CDATA[")
        .and_then(|r| r.strip_suffix("]]>"))
        .unwrap_or(raw)
        .trim();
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

/// Dockerfile note: LABEL description / OCI image description, else leading `#` comments.
pub fn dockerfile_description(text: &str) -> Option<String> {
    if let Some(label) = dockerfile_label_description(text) {
        return Some(label);
    }
    docs::file_top_doc(text, docs::LangFamily::Hash)
}

fn dockerfile_label_description(text: &str) -> Option<String> {
    for line in text.lines().take(120) {
        let t = line.trim();
        let lower = t.to_ascii_lowercase();
        if !lower.starts_with("label ") {
            continue;
        }
        let rest = t[5..].trim_start();
        for key in [
            "org.opencontainers.image.description",
            "description",
            "org.opencontainers.image.title",
            "title",
            "maintainer",
        ] {
            if let Some(val) = docker_label_value(rest, key) {
                if !val.is_empty() {
                    return Some(val);
                }
            }
        }
    }
    None
}

fn docker_label_value(rest: &str, key: &str) -> Option<String> {
    let lower = rest.to_ascii_lowercase();
    let key_l = key.to_ascii_lowercase();
    let idx = lower.find(&key_l)?;
    let after_key = rest[idx + key.len()..].trim_start();
    let after_eq = after_key.strip_prefix('=')?.trim_start();
    let quote = after_eq.chars().next()?;
    if quote == '"' || quote == '\'' {
        let body = &after_eq[1..];
        let end = body.find(quote)?;
        let s = body[..end].trim();
        return (!s.is_empty()).then(|| s.to_string());
    }
    // Unquoted: take until whitespace / next label key.
    let end = after_eq.find(char::is_whitespace).unwrap_or(after_eq.len());
    let s = after_eq[..end].trim();
    (!s.is_empty()).then(|| s.to_string())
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
    fn source_package_detects_root_relative_src() {
        assert!(looks_like_source_package(
            "src/main/java/com/ahxlo/flow/listen/ai"
        ));
        assert!(looks_like_source_package(
            "modules/flow/src/main/java/com/ahxlo/flow/listen/ai"
        ));
        assert!(!looks_like_source_package("doc"));
        assert!(!looks_like_source_package("scripts"));
    }

    #[test]
    fn direct_child_matches_same_folder_only() {
        let dir = "D:/proj/src/main/java/com/ahxlo/flow/listen/ai";
        assert!(is_direct_child(
            "D:/proj/src/main/java/com/ahxlo/flow/listen/ai/FlowAiAsyncJob.java",
            dir
        ));
        assert!(is_direct_child(
            r"d:\proj\src\main\java\com\ahxlo\flow\listen\ai\FlowAiAsyncJob.java",
            dir
        ));
        assert!(!is_direct_child(
            "D:/proj/src/main/java/com/ahxlo/flow/listen/ai/sub/Other.java",
            dir
        ));
        assert!(!is_direct_child(
            "D:/proj/src/main/java/com/ahxlo/flow/listen/Other.java",
            dir
        ));
    }

    #[test]
    fn ipc_normalize_uppercases_drive() {
        assert_eq!(ipc_normalize(r"d:\a\b"), "D:/a/b");
        assert_eq!(ipc_normalize("D:/a/b"), "D:/a/b");
    }

    #[test]
    fn expand_globs_prefer_java_under_src_main_java() {
        let g = expand_child_globs("src/main/java/com/ahxlo/flow/listen/ai");
        assert_eq!(g, vec!["src/main/java/com/ahxlo/flow/listen/ai/*.java"]);
        let r = expand_child_globs_recursive("src/main/java/com/ahxlo/flow/listen/ai");
        assert_eq!(r, vec!["src/main/java/com/ahxlo/flow/listen/ai/**/*.java"]);
    }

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
    fn pom_falls_back_to_name_and_allows_tag_attrs() {
        let pom = r#"
<project>
  <parent combine.children="append">
    <artifactId>demo-parent</artifactId>
    <name>parent-name-should-be-ignored</name>
  </parent>
  <artifactId>demo-api</artifactId>
  <name>Demo API service</name>
  <dependencies></dependencies>
</project>
"#;
        assert_eq!(pom_description(pom).as_deref(), Some("Demo API service"));
    }

    #[test]
    fn pom_description_beats_xml_comment() {
        let pom = r#"
<project>
  <description>real module note</description>
  <!-- 项目基础配置 -->
</project>
"#;
        assert_eq!(pom_description(pom).as_deref(), Some("real module note"));
    }

    #[test]
    fn pom_comment_fallback_when_no_description() {
        let pom = r#"
<project>
  <artifactId>only-id</artifactId>
  <properties>
    <!-- 项目基础配置 -->
    <revision>1.0</revision>
  </properties>
</project>
"#;
        assert_eq!(pom_description(pom).as_deref(), Some("项目基础配置"));
    }

    #[test]
    fn pom_reads_cdata_description() {
        let pom = r#"
<project>
  <description><![CDATA[ payment gateway ]]></description>
</project>
"#;
        assert_eq!(pom_description(pom).as_deref(), Some("payment gateway"));
    }

    #[test]
    fn dockerfile_prefers_label_description() {
        let df = r#"
# ignored when LABEL exists
FROM alpine
LABEL description="api runtime image" maintainer="ops"
"#;
        assert_eq!(dockerfile_description(df).as_deref(), Some("api runtime image"));
    }

    #[test]
    fn dockerfile_uses_leading_hash_comments() {
        let df = r#"
# Web frontend production image
# built by CI
FROM node:20-alpine
"#;
        let doc = dockerfile_description(df).expect("comment note");
        assert!(doc.to_ascii_lowercase().contains("frontend"));
    }

    #[test]
    fn fast_layer_complete_without_deep_sources() {
        let mut p = ScanProgress::default();
        assert!(!p.is_complete());
        p.modules_done = true;
        p.meta_done = true;
        p.tsv_done = true;
        assert!(p.is_complete());
        assert_eq!(p.remaining_sources(), 0);
    }

    #[test]
    fn progress_incomplete_until_sources_done() {
        let mut p = ScanProgress::default();
        assert!(!p.is_complete());
        p.modules_done = true;
        p.meta_done = true;
        p.tsv_done = true;
        p.deep_sources = true;
        p.source_listed = true;
        p.source_paths = vec!["a.java".into(), "b.go".into()];
        p.source_cursor = 1;
        p.finish_done = true;
        assert!(!p.is_complete());
        p.source_cursor = 2;
        assert!(p.is_complete());
    }

}
