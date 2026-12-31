# Show Comment

OpenIDEA 插件：行末文档注释与项目树注释。  
OpenIDEA plugin: line-end docs and Project-tree notes.

**Plugin id:** `nikohxx.show-comment` · **License:** Apache-2.0

## Features / 功能

| 节点 / Node | 来源 / Source |
|-------------|---------------|
| Maven 模块目录 | `pom.xml` `<description>` |
| 包目录 | `package-info.java` |
| 源码文件（Java / Go / TS / Vue / Markdown / `.bat` / `.cmd` 等） | 文件头或类型文档注释 |
| README / `.editorconfig` / `AGENTS.md` / `.env*` | 标题或首行注释 |
| 外部表 | `*.tree.tsv` / `*.json.tsv` |

打开项目后会自动扫描；也可运行命令：`Show Comment: Refresh Project Tree Notes`。

## Capabilities / 权限

| Capability | Why / 用途 |
|------------|------------|
| `project.read` | 扫描源码与配置，提取文档注释写入项目树 |
| `editor.read` | 读取当前文件，绘制行末虚拟注释 |
| `events` | 文件打开/保存/变更时刷新注释 |
| `storage` | 保存开关与显示选项 |

均为低风险权限，无网络、无进程能力。

## Develop / 开发

```powershell
cargo test
openidea-plugin build
openidea-plugin link
```

## Pack / 打包

```powershell
openidea-plugin build
openidea-plugin pack --key path\to\nikohxx.key --publisher nikohxx
```
