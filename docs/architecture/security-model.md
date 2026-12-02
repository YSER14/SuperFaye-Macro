# 安全隔离与离线保证

SuperFaye Launcher 在设计上对本地文件系统隔离、WebView2 执行沙箱、AI 助手网络访问以及开源发布脱敏实施了多层硬性防御，并由 `src/release_safety_tests.rs` 中的自动化安全测试持续守护。

## 1. `AppPaths` 目录边界沙箱（`src/core/paths.rs`）

所有涉及用户可控路径的文件读写（宏文件、自动化脚本、模板图片、WebUI 资源、AI 暂存附件）必须经过 `AppPaths::resolve_under(base, rel)` 校验，明确阻断以下攻击面：

- **路径穿越与绝对路径逃逸**：拒绝 `..`、`/` 开头、盘符前缀（如 `C:\`）与 UNC 网络路径（`\\server\share`）。
- **NTFS 备用数据流（ADS）与控制字符**：禁止包含 `:` 与 `< 0x20` ASCII 控制字符及 Windows 非法文件名字符（`< > " | ? *`）。
- **Windows 保留设备名与末尾点/空格**：拒绝 `CON`、`PRN`、`AUX`、`NUL`、`COM1–9`、`LPT1–9`（含带后缀名形式如 `nul.json`），以及以 `.` 或空格结尾的路径段。
- **符号链接与重解析点（Reparse Points）**：逐段检查路径上的每一级目录与目标文件，`is_symlink()` 或带有 `FILE_ATTRIBUTE_REPARSE_POINT` 标志时直接拒绝，防止通过目录联接逃出沙箱。
- **业务目录白名单收窄**：
  - `resolve_macro_json` 限定在 `宏/` 目录且扩展名为 `.json`；
  - `resolve_auto_script_file` 限定在 `自动化脚本/` 目录且后缀为 `.auto.json`；
  - `resolve_template_file` 限定在 `图片模板/` 或 `appdata/templates/`；
  - 参数文件导入导出额外采用内存路径白名单（仅允许用户通过原生文件对话框主动选择过的 `.json` 路径）。

## 2. 全离线前端与严格 CSP

- **零外部 CDN**：主控台（`webui/index.html`）、节点编辑器（`webui/automation_editor.html`）、键鼠浮层（`webui/keyoverlay.html`）以及独立静态文档站（`docs/index.html`）不引入任何外部字体、CSS、JS CDN。Font Awesome 6.5.0 样式与字库全量本地打包于 `webui/vendor/fontawesome/`。
- **严格 Content-Security-Policy**：
  - 主界面 `webui/index.html` 强制执行 `default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' data: blob:; font-src 'self'; frame-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'`。
  - 彻底禁用主界面的内联脚本（`script-src` 不含 `'unsafe-inline'`）与内联事件拼接；Markdown 渲染器（`webui/modules/assistant-markdown.js`）完全使用 `document.createElement` + `textContent`，杜绝 XSS 注入。
- **受控导航与附件响应头**：`navigation_allowed` 只放行 `http://superfaye.localhost/*`、`blob:http://superfaye.localhost/*` 与 `about:blank`；附件服务 `/__attachments/...` 强制附加 `X-Content-Type-Options: nosniff`，并将 `.html`/`.svg`/`.js` 降级为 `application/octet-stream`。

## 3. AI 助手网络与凭据安全

- **SSRF 与协议校验（`src/assistant/model.rs` & `tools.rs`）**：
  - 远程 AI 接口与网页抓取工具强制使用 `https://`；
  - 对 DNS 解析结果逐个校验 `is_global_ip`，拦截 `10.0.0.0/8`、`172.16.0.0/12`、`192.168.0.0/16`、`169.254.0.0/16`（云元数据地址）、`fe80::/10`、`fc00::/7` 等内网与保留网段；
  - 仅在配置 AI Base URL 时对本机回环地址（`127.0.0.1`、`localhost`、`::1`）允许 `http://`；
  - 拒绝 URL 内嵌账号密码（`user:pass@`）、查询参数、Fragment 锚点，以及自动跨站重定向。
- **凭据不落盘**：界面填写的 API Key 仅保留在进程内存中，`webui_ai_config.json` 中不写入明文密钥。
- **工作区工具保护列表**：`WorkspaceTools` 禁止读取或修改 `.env*`、`.git/`、`.cargo/`、`*.key`/`*.pem`、配置文件 `webui_*.json`、运行日志 `logs/` 与对话数据库 `appdata/assistant-history.sqlite3`。

## 4. 提权辅助进程最小化

当常规操作不需要管理员权限时，主程序始终以当前普通权限运行；仅在以下三种明确场景才按需拉起短生命周期提权子进程（`runas`）：

2. `--launcher-pause-outbound`：通过 Windows Filtering Platform（WFP）临时阻断出站连接（限定 100–60,000 ms）；
3. `--stop-elevated-game`：终止由管理员权限运行的游戏进程（校验 PID 与进程启动时间戳防误杀）。

## 5. 发布安全回归测试集

`src/release_safety_tests.rs` 在每次 `cargo test` 中自动校验：

- 默认参数全脱敏（`USE_INTERCEPTION* = false`、`MACRO_BINDINGS = {}`、AI 端点/密钥为空）；
- `AppPaths` 拦截遍历、ADS、保留文件名与目录逃逸；
- AI 端点 SSRF 拦截与敏感文件保护；
- 所有 HTML 页面 CSP 策略及零外部 CDN 链接；
- 仓库全部源码、脚本、资产与文档中不包含任何本机路径、内网开发端口或私有凭据片段。
