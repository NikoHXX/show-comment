# Changelog

## 0.2.7

- Fix Python module docstring at file top for Project-tree notes
- Skip `.venv*` / `node_modules` / `site-packages` (and similar) when scanning
- Fix tree rescan for `AGENTS.md`, `package-info.java`, `.env*`, `*.tree.tsv`
- Refresh open editors when `*.json.tsv` changes; Reload External also refreshes editors
- Status prefers the current project; clear-all no longer touches the wrong decoration set
- Icons + official `description` / `change-notes` (zh + en)

## 0.2.6

First public release / 首个公开发布版本.

- Line-end virtual comments from file/type documentation
- Project-tree notes from `pom.xml`, `package-info.java`, README, config headers, and more
- External note tables: `*.tree.tsv` / `*.json.tsv`
- Commands: toggle all / tree / line-end, refresh, reload external, status, set prefix & max length
- Local-only capabilities: `project.read`, `editor.read`, `events`, `storage`
