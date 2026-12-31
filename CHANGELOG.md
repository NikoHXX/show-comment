# Changelog

## 0.3.1

### Added
- Recognize Windows batch files (`.bat` / `.cmd`) as their own language family. Project-tree notes come from leading `REM` / `::` comments, skipping `@echo off`.

## 0.3.0

### Fixed
- Line-end notes only resolve call sites (`foo(`); skip Javadoc/comment lines so HTML tags like `<p>` are not mistaken for symbol `p` and mixed with unrelated docs.
- Drop remote-doc heuristics that walked ±5 lines or substring-scanned the whole file for `name(` / `name ` — both could attach the wrong comment.
- Recognize IDEA/generator Javadoc that only has `@Description:` / `@desc` (incl. fullwidth `：`) when there is no plain prose line.
- After IDE restart, re-snapshot restored expanded Project-tree folders (1.5s / 4s / 10s) so notes are applied once the tree model finishes loading.
- Large expand snapshots are queued and drained in batches (no longer drop folders beyond 48); per-folder child cap raised and source-extension globs used so busy packages are not under-annotated.
- Expand annotation: path-aware globs (Java packages → one `*.java` walk), skip pom/README probes under `src/…`, dedupe restore re-snapshots so already-noted dirs are not re-read.
- Expand notes renew host fuel via `begin_task`, write absolute paths (relative keys never showed in Project view), and re-queue folders interrupted mid-batch.
- Expand child discovery: detect `src/…` packages without a leading slash, match direct children by path prefix, fall back to `{rel}/**/*.{ext}` when single-segment globs miss.

## 0.2.9

### Fixed
- Strip HTML tags (`<p>`, `<code>`, …) and Javadoc/JSDoc inline tags (`{@link}`, …) from documentation summaries, so Project-tree notes show the real description instead of a bare tag such as `<p>`.

### Improved
- Richer `pom.xml` parsing: tags with attributes, `CDATA`, and fallbacks to `name` → XML comment → `artifactId` when `description` is missing.
- Write Maven/Gradle notes on both the build-file row and the module directory.
- Raise module-scan limits; when a folder expands, prefer reading sibling `pom.xml` / Gradle files before capping child annotation.

### Added
- `Dockerfile` / `Dockerfile.*` notes from `LABEL description` (including OCI image description) or leading `#` comments.
- `project-tree-expanded` subscription (OpenIDEA API 1.21): annotate direct children as Project-view folders open.

## 0.2.8

### Added
- `project-tree-expanded` support so expanding a folder can fill notes without waiting for a full-repo scan.

### Changed
- Default work is a fast layer only (`modules` / `package-info` / `README` / `tree.tsv`).
- Full-repo source annotation is opt-in via **Show Comment: Scan Sources**.

## 0.2.7

### Fixed
- Python module docstring at file top for Project-tree notes
- Tree rescan for `AGENTS.md`, `package-info.java`, `.env*`, `*.tree.tsv`
- Refresh open editors when `*.json.tsv` changes; Reload External also refreshes editors
- Status prefers the current project; clear-all no longer touches the wrong decoration set

### Improved
- Skip `.venv*` / `node_modules` / `site-packages` (and similar) when scanning
- Icons + official `description` / `change-notes` (zh + en)

## 0.2.6

First public release.

- Line-end virtual comments from file/type documentation
- Project-tree notes from `pom.xml`, `package-info.java`, README, config headers, and more
- External note tables: `*.tree.tsv` / `*.json.tsv`
- Commands: toggle all / tree / line-end, refresh, reload external, status, set prefix & max length
- Local-only capabilities: `project.read`, `editor.read`, `events`, `storage`
