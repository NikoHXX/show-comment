//! Show Comment for OpenIDEA: muted virtual text at line end for referenced docs,
//! plus Project-tree file notes (Apache-2.0).

mod config;
mod docs;
mod ext;
mod index;
mod paint;
mod tree;

use config::Config;
use openidea_plugin::host;
use openidea_plugin::{
    Context, DocumentChanged, Error, Event, EventKind, Invocation, NotificationLevel, Plugin, Project,
    StatusItem, SubscriptionOptions, register_plugin,
};
use std::collections::HashMap;
use tree::ScanProgress;

/// Soft step budgets. Scans run under `begin_task` so each `report` renews
/// host CPU fuel. Open/focus no longer ticks the tree (avoids click spikes).
const BUDGET_SCHEDULE_MS: u64 = 3000;
const BUDGET_EVENT_MS: u64 = 800;
const BUDGET_COMMAND_MS: u64 = 5000;
const STATUS_ID: &str = "show-comment";

#[derive(Default)]
pub struct ShowComment {
    roots: HashMap<String, ScanProgress>,
}

impl ShowComment {
    fn cfg(&self) -> Config {
        Config::load()
    }

    fn root_key(project: &Project) -> Option<String> {
        project
            .root()
            .ok()
            .map(|r| r.replace('\\', "/").to_ascii_lowercase())
    }

    fn progress_mut(&mut self, project: &Project) -> Option<&mut ScanProgress> {
        let key = Self::root_key(project)?;
        Some(self.roots.entry(key).or_default())
    }

    fn tick_tree(&mut self, project: &Project, force: bool, budget_ms: u64) -> u32 {
        if !self.cfg().tree_enabled {
            self.clear_status();
            return 0;
        }
        let Some(key) = Self::root_key(project) else {
            return 0;
        };
        if force {
            self.roots.insert(key.clone(), ScanProgress::default());
        }
        let progress = self.roots.entry(key).or_default();
        if !force && progress.is_complete() {
            self.refresh_status();
            return 0;
        }
        let n = tree::drain_for_ms(project, progress, budget_ms);
        self.refresh_status();
        n
    }

    /// Longer drain under one `begin_task` (fuel renews on `report`). Host allows ~60s
    /// while a task is open — use that so we don't stall at e.g. SC 192/2022 for a minute.
    fn tick_tree_command(&mut self, project: &Project, force: bool) -> u32 {
        if !self.cfg().tree_enabled {
            self.clear_status();
            return 0;
        }
        let Some(key) = Self::root_key(project) else {
            return 0;
        };
        if force {
            self.roots.insert(key.clone(), ScanProgress::default());
        }
        let progress = self.roots.entry(key).or_default();
        let n = tree::drain_steps(project, progress, 500);
        self.refresh_status();
        n
    }

    fn scan_left_hint(&mut self, project: &Project) -> String {
        let Some(p) = self.progress_mut(project) else {
            return "no scan state".into();
        };
        if p.is_complete() {
            return "scan complete".into();
        }
        if !p.source_listed {
            return format!("listing sources… ({})", p.status_text());
        }
        let left = p.remaining_sources();
        format!("~{left} source files left; continues on schedule")
    }

    /// `project-tree-expanded` (API 1.21): JSON array of absolute directory paths
    /// whose Project-view children just became visible (or a snapshot of already
    /// expanded folders when the plugin first subscribes).
    fn on_project_tree_expanded(&mut self, data: &str, tree_enabled: bool, ctx: &Invocation) {
        if !tree_enabled {
            return;
        }
        let Ok(dirs) = serde_json::from_str::<Vec<String>>(data) else {
            host::log(
                openidea_plugin::LogLevel::Warn,
                &format!("show-comment: bad project-tree-expanded payload: {data}"),
            );
            return;
        };
        if dirs.is_empty() {
            return;
        }
        let project = dirs
            .first()
            .and_then(|d| project_of(d))
            .or_else(|| ctx.project());
        let Some(p) = project else {
            host::log(
                openidea_plugin::LogLevel::Warn,
                "show-comment: project-tree-expanded with no matching project",
            );
            return;
        };
        // Silent (no begin_task) so expand doesn't flash the bottom progress bar.
        let _ = tree::annotate_expanded_dirs(&p, &dirs);
    }

    fn tick_all_projects(&mut self, budget_ms: u64) -> u32 {
        let Ok(projects) = host::projects() else {
            return 0;
        };
        let mut total = 0u32;
        let n = projects.len().max(1) as u64;
        let each = (budget_ms / n).max(400);
        for p in projects {
            total += self.tick_tree(&p, false, each);
        }
        self.refresh_status();
        total
    }

    fn refresh_status(&self) {
        if !self.cfg().tree_enabled {
            self.clear_status();
            return;
        }
        // Prefer an incomplete root; else show the first / aggregate complete state.
        let mut best: Option<&ScanProgress> = None;
        for p in self.roots.values() {
            if !p.is_complete() {
                best = Some(p);
                break;
            }
            if best.is_none() {
                best = Some(p);
            }
        }
        let Some(p) = best else {
            host::set_status_item(
                STATUS_ID,
                &StatusItem {
                    text: "SC …".into(),
                    tooltip: Some("Show Comment: waiting to scan".into()),
                    command: Some("refresh-tree".into()),
                },
            );
            return;
        };
        host::set_status_item(
            STATUS_ID,
            &StatusItem {
                text: p.status_text(),
                tooltip: Some(p.status_tooltip()),
                command: Some("refresh-tree".into()),
            },
        );
    }

    fn clear_status(&self) {
        host::remove_status_item(STATUS_ID);
    }

    fn refresh_abs_path(&mut self, path: &str, language: &str, ctx: &Invocation) {
        let cfg = self.cfg();
        if !cfg.either_on() {
            return;
        }
        let project = project_of(path).or_else(|| ctx.project());
        // Do NOT tick the project-tree scan here. Open/focus/save used to call
        // `tick_tree` on every click; with `begin_task` fuel renewal that spikes
        // CPU for seconds. Tree scan belongs on schedule / explicit refresh.
        let text = if let Some(ref p) = project {
            p.document(path)
                .map(|d| d.text)
                .or_else(|_| p.read_file(path))
                .unwrap_or_default()
        } else if let Some(ed) = ctx.editor() {
            if ed.path() == path {
                ed.document().map(|d| d.text).unwrap_or_default()
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        if text.is_empty() {
            return;
        }
        let lang = if language.is_empty() {
            guess_language(path)
        } else {
            language.to_string()
        };
        let _ = paint::refresh_file(path, &text, &lang, project.as_ref(), &cfg);
    }

    fn refresh_editor(&mut self, ctx: &Invocation) -> Result<Option<String>, Error> {
        let editor = ctx.editor().ok_or("Open a text file first")?;
        let path = editor.path();
        let lang = editor.language();
        let text = editor.document()?.text;
        let project = ctx.project().or_else(|| project_of(&path));
        let cfg = self.cfg();
        paint::refresh_file(&path, &text, &lang, project.as_ref(), &cfg)?;
        Ok(None)
    }

    fn refresh_open_editors(&mut self, ctx: &Invocation) {
        let cfg = self.cfg();
        let Ok(editors) = host::open_editors() else {
            return;
        };
        for ed in editors {
            let project = project_of(&ed.path).or_else(|| ctx.project());
            let text = if let Some(ref p) = project {
                p.document(&ed.path)
                    .map(|d| d.text)
                    .or_else(|_| p.read_file(&ed.path))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if text.is_empty() {
                if !cfg.line_end_enabled {
                    let _ = host::set_decorations(&ed.path, paint::DECORATION_SET, &[]);
                }
                continue;
            }
            let _ = paint::refresh_file(&ed.path, &text, &ed.language, project.as_ref(), &cfg);
        }
    }
}

impl Plugin for ShowComment {
    fn activate(&mut self, _ctx: &Context) -> Result<(), Error> {
        let _ = host::subscribe(EventKind::FileOpened);
        let _ = host::subscribe(EventKind::FileSaved);
        let _ = host::subscribe(EventKind::EditorFocused);
        let _ = host::subscribe(EventKind::Scheduled);
        // API 1.21: payload is Event::Other { kind: "project-tree-expanded", data: JSON string[] }.
        // Host also delivers currently expanded folders once on subscribe.
        let _ = host::subscribe(EventKind::ProjectTreeExpanded);
        let _ = host::subscribe_paths_with_options(
            "document-changed",
            &SubscriptionOptions::new([
                "**/*.java",
                "**/*.kt",
                "**/*.kts",
                "**/*.js",
                "**/*.jsx",
                "**/*.ts",
                "**/*.tsx",
                "**/*.py",
                "**/*.go",
                "**/*.rs",
                "**/*.c",
                "**/*.h",
                "**/*.cpp",
                "**/*.hpp",
                "**/*.cs",
                "**/*.scala",
                "**/*.groovy",
                "**/*.php",
                "**/*.rb",
                "**/*.vue",
                "**/*.html",
                "**/*.xml",
                "**/*.sql",
                "**/*.yaml",
                "**/*.yml",
                "**/*.json",
                "**/*.md",
                "**/*.mdx",
                "**/*.txt",
                "**/*.properties",
                "**/*.ini",
                "**/*.toml",
                "**/*.env",
                "**/.env",
                "**/.env.*",
                "**/deploy.env",
                "**/pom.xml",
                "**/Dockerfile",
                "**/Dockerfile.*",
                "**/dockerfile",
                "**/README.md",
                "**/AGENTS.md",
                "**/.editorconfig",
                "**/*.tree.tsv",
                "**/*.tsv",
            ])
            .with_debounce_ms(200),
        );
        // Opening a project / waking the plugin used to rely on FileOpened→tick_tree.
        // That was removed to stop click CPU spikes; kick the scan here instead.
        if self.cfg().tree_enabled {
            if let Ok(projects) = host::projects() {
                for p in projects {
                    let _ = self.tick_tree_command(&p, false);
                }
            }
            self.refresh_status();
        }
        Ok(())
    }

    fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            "toggle" => {
                let mut cfg = self.cfg();
                let on = !(cfg.tree_enabled || cfg.line_end_enabled);
                cfg.tree_enabled = on;
                cfg.line_end_enabled = on;
                cfg.save()?;
                if on {
                    self.refresh_open_editors(ctx);
                    let n = if let Some(project) = ctx.project() {
                        self.tick_tree_command(&project, true)
                    } else {
                        self.tick_all_projects(BUDGET_COMMAND_MS)
                    };
                    host::notify(
                        NotificationLevel::Info,
                        "Show Comment",
                        &format!("On — annotated {n} paths this pass."),
                    );
                } else {
                    self.roots.clear();
                    paint::clear_all();
                    self.clear_status();
                    host::notify(NotificationLevel::Info, "Show Comment", "Show Comment off.");
                }
                Ok(None)
            }
            "toggle-tree" => {
                let mut cfg = self.cfg();
                cfg.tree_enabled = !cfg.tree_enabled;
                cfg.save()?;
                if cfg.tree_enabled {
                    let n = if let Some(project) = ctx.project() {
                        self.tick_tree_command(&project, true)
                    } else {
                        self.tick_all_projects(BUDGET_COMMAND_MS)
                    };
                    host::notify(
                        NotificationLevel::Info,
                        "Show Comment",
                        &format!("Tree notes on — {n} updated this pass."),
                    );
                } else {
                    self.roots.clear();
                    let _ = host::clear_file_decorations(tree::TREE_SET);
                    self.clear_status();
                    host::notify(NotificationLevel::Info, "Show Comment", "Tree notes off.");
                }
                Ok(None)
            }
            "toggle-line-end" => {
                let mut cfg = self.cfg();
                cfg.line_end_enabled = !cfg.line_end_enabled;
                cfg.save()?;
                if cfg.line_end_enabled {
                    self.refresh_open_editors(ctx);
                    host::notify(NotificationLevel::Info, "Show Comment", "Line-end notes on.");
                } else {
                    // Clear decorations on open editors by refreshing with line_end off.
                    self.refresh_open_editors(ctx);
                    host::notify(NotificationLevel::Info, "Show Comment", "Line-end notes off.");
                }
                Ok(None)
            }
            "set-prefix" => {
                let mut cfg = self.cfg();
                cfg.prefix = arg.unwrap_or(" // ").to_string();
                if cfg.prefix.is_empty() {
                    cfg.prefix = " // ".into();
                }
                cfg.save()?;
                self.refresh_open_editors(ctx);
                Ok(Some(format!("Prefix set to {:?}", cfg.prefix)))
            }
            "set-max" => {
                let mut cfg = self.cfg();
                let n = arg
                    .ok_or("Usage: set-max <20-200>")?
                    .parse::<usize>()
                    .map_err(|_| "max must be a number")?;
                cfg.summary_max = n.clamp(20, 200);
                cfg.save()?;
                self.refresh_open_editors(ctx);
                Ok(Some(format!("Summary max = {}", cfg.summary_max)))
            }
            "status" => {
                let cfg = self.cfg();
                let scan = ctx
                    .project()
                    .and_then(|p| Self::root_key(&p))
                    .and_then(|k| self.roots.get(&k))
                    .map(|p| p.status_tooltip())
                    .or_else(|| self.roots.values().next().map(|p| p.status_tooltip()))
                    .unwrap_or_else(|| "no scan yet".into());
                Ok(Some(format!(
                    "tree={} line-end={} prefix={:?} max={} | {}",
                    cfg.tree_enabled, cfg.line_end_enabled, cfg.prefix, cfg.summary_max, scan
                )))
            }
            "refresh" => {
                self.refresh_editor(ctx)?;
                Ok(Some("Show Comment refreshed.".into()))
            }
            "refresh-tree" => {
                let project = ctx.project().ok_or("Open a project first")?;
                if !self.cfg().tree_enabled {
                    return Ok(Some("Tree notes are off. Toggle Tree first.".into()));
                }
                let n = self.tick_tree_command(&project, true);
                let hint = self.scan_left_hint(&project);
                let msg = format!("Updated {n} notes; {hint}.");
                host::notify(NotificationLevel::Info, "Show Comment", &msg);
                Ok(Some(msg))
            }
            "scan-sources" => {
                let project = ctx.project().ok_or("Open a project first")?;
                if !self.cfg().tree_enabled {
                    return Ok(Some("Tree notes are off. Toggle Tree first.".into()));
                }
                let Some(key) = Self::root_key(&project) else {
                    return Ok(Some("No project root.".into()));
                };
                let progress = self.roots.entry(key).or_default();
                let n = tree::enable_deep_sources(&project, progress, 500);
                self.refresh_status();
                let hint = self.scan_left_hint(&project);
                let msg = format!("Deep source scan: {n} notes this pass; {hint}.");
                host::notify(NotificationLevel::Info, "Show Comment", &msg);
                Ok(Some(msg))
            }
            "reload-external" => {
                let project = ctx.project().ok_or("Open a project first")?;
                // Force rescan so *.tree.tsv is reapplied; also refresh editors for *.json.tsv.
                let n = if self.cfg().tree_enabled {
                    self.tick_tree_command(&project, true)
                } else {
                    0
                };
                self.refresh_open_editors(ctx);
                host::notify(
                    NotificationLevel::Info,
                    "Show Comment",
                    &format!("Reloaded external notes (tree {n} this pass; editors refreshed)."),
                );
                Ok(None)
            }
            _ => Err(Error::NotFound(format!("command {id}"))),
        }
    }

    fn handle_events(&mut self, events: &[Event], ctx: &Invocation) {
        let cfg = self.cfg();
        if !cfg.either_on() {
            return;
        }
        for e in events {
            match e {
                Event::Scheduled => {
                    // Prefer a deep continuation burst — short ms budgets left big trees
                    // sitting at SC n/total until the next 60s tick.
                    if cfg.tree_enabled {
                        if let Ok(projects) = host::projects() {
                            for p in projects {
                                let done = self
                                    .progress_mut(&p)
                                    .map(|s| s.is_complete())
                                    .unwrap_or(false);
                                if !done {
                                    let _ = self.tick_tree_command(&p, false);
                                }
                            }
                        }
                        self.refresh_status();
                    }
                }
                Event::FileOpened(path) | Event::FileSaved(path) => {
                    // First open after idle: if tree scan never started, nudge it once.
                    // Do not tick on every subsequent open/focus (CPU spike).
                    if cfg.tree_enabled {
                        if let Some(p) = project_of(path).or_else(|| ctx.project()) {
                            let idle = self
                                .progress_mut(&p)
                                .map(|s| !s.modules_done && s.source_paths.is_empty())
                                .unwrap_or(true);
                            if idle {
                                let _ = self.tick_tree(&p, false, BUDGET_SCHEDULE_MS);
                            }
                        }
                    }
                    self.refresh_abs_path(path, "", ctx);
                }
                Event::EditorFocused(Some(path)) => self.refresh_abs_path(path, "", ctx),
                Event::DocumentChanged(change) => {
                    let abs = absolute_path(change);
                    let name = abs.rsplit(['/', '\\']).next().unwrap_or("");
                    let lower = name.to_ascii_lowercase();
                    if cfg.tree_enabled && is_tree_rescan_name(&lower) {
                        if let Some(p) = project_of(&abs).or_else(|| ctx.project()) {
                            let _ = self.tick_tree(&p, true, BUDGET_EVENT_MS);
                        }
                    }
                    // Companion JSON notes live in editors, not the tree scan.
                    if cfg.line_end_enabled && lower.ends_with(".json.tsv") {
                        self.refresh_open_editors(ctx);
                    }
                    self.refresh_abs_path(&abs, "", ctx);
                }
                Event::Other { kind, data } if kind == "project-tree-expanded" => {
                    self.on_project_tree_expanded(data, cfg.tree_enabled, ctx);
                }
                _ => {}
            }
        }
    }
}

fn absolute_path(change: &DocumentChanged) -> String {
    if let Some(root) = change.project.as_deref() {
        let path = &change.path;
        if path.starts_with('/') || path_is_windows_abs(path) {
            return path.clone();
        }
        let sep = if root.ends_with(['/', '\\']) { "" } else { "/" };
        return format!("{root}{sep}{path}");
    }
    change.path.clone()
}

fn path_is_windows_abs(path: &str) -> bool {
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

fn project_of(path: &str) -> Option<Project> {
    host::projects()
        .ok()?
        .into_iter()
        .filter(|p| p.root().is_ok_and(|r| is_under(path, &r)))
        .max_by_key(|p| p.root().map(|r| r.len()).unwrap_or(0))
}

fn is_under(path: &str, root: &str) -> bool {
    let path_n = path.replace('\\', "/");
    let root_n = root.replace('\\', "/");
    // WASM target is not `windows`, but IDE paths on Windows still need case-folding.
    let fold = path_is_windows_abs(&path_n) || path_is_windows_abs(&root_n);
    let (path_c, root_c) = if fold {
        (path_n.to_ascii_lowercase(), root_n.to_ascii_lowercase())
    } else {
        (path_n, root_n)
    };
    path_c.strip_prefix(&root_c).is_some_and(|rest| {
        rest.is_empty() || root_c.ends_with('/') || rest.starts_with('/')
    })
}

fn is_tree_rescan_name(lower_name: &str) -> bool {
    matches!(
        lower_name,
        "pom.xml"
            | "readme.md"
            | "agents.md"
            | ".editorconfig"
            | "package-info.java"
            | "build.gradle"
            | "build.gradle.kts"
            | "deploy.env"
            | ".env"
            | "dockerfile"
    ) || lower_name.starts_with(".env.")
        || lower_name.starts_with("dockerfile.")
        || lower_name.ends_with(".tree.tsv")
}

fn guess_language(path: &str) -> String {
    let ext = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .rsplit_once('.')
        .map(|(_, e)| e)
        .unwrap_or("");
    match ext {
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "ts" | "tsx" => "typescript",
        "py" => "python",
        "go" => "go",
        "rs" => "rust",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" => "cpp",
        "cs" => "csharp",
        "scala" => "scala",
        "groovy" => "groovy",
        "php" => "php",
        "rb" => "ruby",
        "vue" => "vue",
        "html" | "htm" => "html",
        "xml" => "xml",
        "sql" => "sql",
        "yaml" | "yml" => "yaml",
        "json" => "json",
        "md" | "mdx" | "markdown" | "mdown" => "markdown",
        "txt" | "text" => "plaintext",
        "properties" | "ini" | "cfg" | "conf" | "env" => "ini",
        "toml" => "toml",
        _ => "",
    }
    .into()
}

register_plugin!(ShowComment);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn toggle_persists_and_clears() {
        let host = MockHost::install().with_capabilities(&["project.read", "editor.read", "events", "storage"]);
        let src = "/// Docs\nfn foo() {}\nfn bar() { foo(); }\n";
        host.open_editor("/project/a.rs", "rust", src, &[]);
        let mut p = ShowComment::default();
        p.activate(&host.context("nikohxx.show-comment")).unwrap();
        p.run_command("refresh", &host.invocation(), None).unwrap();
        assert!(!host.decorations().values().next().unwrap().is_empty());
        p.run_command("toggle", &host.invocation(), None).unwrap();
        let cfg = Config::load();
        assert!(!cfg.line_end_enabled && !cfg.tree_enabled);
    }

    #[test]
    fn activate_is_lightweight() {
        let host = MockHost::install().with_capabilities(&["project.read", "editor.read", "events", "storage"]);
        let mut p = ShowComment::default();
        p.activate(&host.context("nikohxx.show-comment")).unwrap();
        // No open project in the mock → nothing to scan yet.
        // (If MockHost later seeds a project, activate may start a fast-layer pass.)
        assert!(host.subscriptions().contains(&EventKind::ProjectTreeExpanded));
        assert!(host.subscriptions().contains(&EventKind::FileOpened));
    }

    #[test]
    fn toggle_tree_and_line_separately() {
        let host = MockHost::install().with_capabilities(&["project.read", "editor.read", "events", "storage"]);
        let mut p = ShowComment::default();
        p.activate(&host.context("nikohxx.show-comment")).unwrap();
        p.run_command("toggle-tree", &host.invocation(), None).unwrap();
        assert!(!Config::load().tree_enabled);
        p.run_command("toggle-line-end", &host.invocation(), None).unwrap();
        assert!(!Config::load().line_end_enabled);
    }

    #[test]
    fn windows_path_under_is_case_insensitive() {
        assert!(is_under(r"D:\Proj\a.java", r"d:\Proj"));
        assert!(is_under("D:/Proj/a.java", "d:/proj"));
        assert!(!is_under("D:/Other/a.java", "d:/proj"));
    }

    #[test]
    fn tree_rescan_names_cover_meta_and_tsv() {
        assert!(is_tree_rescan_name("pom.xml"));
        assert!(is_tree_rescan_name("dockerfile"));
        assert!(is_tree_rescan_name("dockerfile.prod"));
        assert!(is_tree_rescan_name("agents.md"));
        assert!(is_tree_rescan_name("package-info.java"));
        assert!(is_tree_rescan_name(".env.local"));
        assert!(is_tree_rescan_name("notes.tree.tsv"));
        assert!(!is_tree_rescan_name("demo.json.tsv"));
        assert!(!is_tree_rescan_name("Main.java"));
    }
}
