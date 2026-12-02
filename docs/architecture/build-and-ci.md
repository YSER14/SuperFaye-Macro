# 构建、测试与文档同步

本页说明项目的源码编译工具链、自动化测试体系、CI/CD 打包流程，以及文档系统的本地同步与校验命令。

## 1. 工具链与本地构建

工程在 `rust-toolchain.toml` 中锁定使用 **`stable-x86_64-pc-windows-gnu`** 工具链，并依赖 **MinGW-w64 UCRT64**（提供 `gcc` 与 `windres` 用于 `build.rs` 嵌入程序图标与资源）。

### 常用批处理脚本

| 脚本 | 常用参数 | 功能说明 |
| --- | --- | --- |
| `setup-env.bat` | `--check` / 无参数 | 检查并自动安装 WebView2 Runtime、Rust GNU 工具链及 WinLibs MinGW-w64 UCRT64 |
| `build.bat` | 无参数 | 自动探测 MinGW/Cargo 路径，执行 `cargo build --release`，并将 `superfaye-launcher.exe` 与 `WebView2Loader.dll` 复制到根目录 |
| `start.bat` | `--check` / `--build` | 智能启动器：检测源码/前端/资产是否比 exe 更新并按需重编译；`--check` 仅执行无窗口健康检查 |
| `create-shortcut.bat` | `--quiet` / `--bat` | 将图标同步至 `%LOCALAPPDATA%\SuperFaye-Launcher\icon.ico` 并在桌面生成 `SuperFaye Launcher.lnk` |

### 原生 Cargo 命令

```powershell
# 运行全部单元测试与发布安全回归测试
cargo test

# 编译 Release 二进制
cargo build --release

# 运行后端无窗口健康检查
.\target\release\superfaye-launcher.exe --smoke-health
```

## 2. 自动化测试覆盖

执行 `cargo test` 会运行全量单元测试与 `src/release_safety_tests.rs` 安全回归测试，涵盖：

- `AppPaths` 路径穿越 / ADS / 保留设备名 / 符号链接隔离
- 自动化脚本与找图模板目录边界限制
- 宏 `import` 递归防环、循环展开、批处理与轨迹化简（`fps`/`desktop`/`rpg3d`/`custom`）
- 全局参数编解码与 `param_defaults.json` 脱敏校验
- `SendInput` 与 `Interception` 扫描码对齐、7 种触发并发模式、30ms 自回声窗口
- XMBC、雷蛇 XML、罗技 Lua / LGS XML / G HUB JSON 反向编译
- AI SSRF 拦截、附件大小/路径检查与上下文压缩
- `webui/` 与 `docs/index.html` 的 CSP 策略、零外部 CDN 链接及敏感词脱敏扫描

## 3. 文档系统同步与校验（`scripts/sync-docs.mjs`）

文档系统采用 **Markdown 源码 + 元数据自动同步** 模式，同步脚本基于内置 Node.js 标准库编写（无需安装任何 `npm` 第三方包）：

```powershell
# 1. 从 assets/*.json 重新生成参考手册并构建双端文档包
node scripts/sync-docs.mjs

# 2. 仅检查参考手册、文档包是否最新，且校验全部内部链接与锚点无错误（适合 CI）
node scripts/sync-docs.mjs --check
```

同步脚本会读写以下文件：

| 角色 | 文件路径 | 说明 |
| --- | --- | --- |
| 元数据输入 | `assets/node_catalog.json`、`assets/param_defaults.json`、`assets/metadata_catalog.json`、`assets/key_catalog.json` | 节点、参数、键位唯一真源 |
| 目录清单 | `docs/manifest.json` | 决定文档分组、排序、摘要、关键词与软件页签联动映射 |
| 自动生成文档 | `docs/reference/nodes.md`、`docs/reference/params.md`、`docs/reference/keys.md` | 请勿手工修改，由脚本全量覆盖同步 |
| 静态站数据包 | `docs/docs-bundle.js` | 供独立文档站 `docs/index.html` 在 `file://` 或 HTTP 环境下直接读取 |

## 4. GitHub Actions CI/CD（`.github/workflows/ci-release.yml`）

仓库配置了 Windows Runner（`windows-latest` + MSYS2 UCRT64 + `stable-x86_64-pc-windows-gnu`）工作流，在推送 `main`、发起 PR 或打 `v*` 版本标签时自动运行：

1. 安装 MSYS2 UCRT64（gcc、binutils）与 Rust GNU 工具链，并缓存 Cargo 构建目录。
2. 运行 cargo test --locked，包括发布安全回归测试。
3. 运行 ./scripts/release/package.ps1 生成安装 EXE、便携 ZIP 和 SHA-256 校验文件。发行构建移除调试符号和本机构建路径。
4. 运行无窗口健康检查并上传构建产物。版本标签可创建 GitHub Release，已发布的附件保留原样。

在本机生成发行文件需要 Inno Setup 6 的 ISCC.exe。发行文件的使用者可直接运行安装 EXE。
