# 系统整体架构

**SuperFaye Launcher** 是一个全离线优先的原生 Windows 桌面应用，底层使用 **Rust（edition 2024）** 负责系统调度、输入驱动、游戏启动注入与视觉检测，界面层通过 **tao + wry** 托管 **Microsoft Edge WebView2** 渲染静态模块化前端。

## 1. 进程与线程模型

```mermaid
flowchart TD
    Main["主进程 superfaye-launcher.exe<br/>tao 事件循环 + 主窗口 WebView2"] --> Bridge["AppState / Bridge 分发<br/>Tokio 异步阻塞池"]
    Bridge --> Launcher["LauncherService<br/>游戏启动 / 插件 / 切服 / 性能托管"]
    Bridge --> Executor["ExecutorManager<br/>GlobalHookHub + 多线程宏调度"]
    Bridge --> Recorder["RecorderService<br/>3D/2D 双轨采集与轨迹化简"]
    Bridge --> Auto["AutomationManager<br/>节点图编译与视觉执行引擎"]
    Bridge --> Assistant["AssistantManager<br/>SQLite 历史 + 沙箱工具 + 模型会话"]
    Main -. "按需创建" .-> Overlay["OverlayShell<br/>独立透明置顶点击穿透 WebView2"]
    Launcher -. "需要管理员时 runas" .-> Helper["提权短生命周期子进程<br/>--launcher-pause-outbound / --stop-elevated-game"]
```

### 关键设计特征

- **单主窗口 + 懒加载浮层**：主界面运行在 `http://superfaye.localhost/index.html`（内部自定义协议 `superfaye`，无本地 TCP 开放端口）。**键鼠浮层** 仅在开启总开关时才创建第二个透明无边框 `OverlayShell` WebView2，关闭时直接销毁实例，零闲置开销。
- **主窗口最小化释放策略**：当主窗口最小化时，事件循环会隐藏 WebView2 渲染表面并调用游戏性能管理器执行一次工作集回收（`SetProcessWorkingSetSize(-1, -1)`）。
- **无控制台窗口发布**：发布版（`not(debug_assertions)`）声明 `#![windows_subsystem = "windows"]`；在传入 `--smoke-health` 时主动 `AttachConsole` 输出健康检查 JSON。

## 2. Rust 后端模块结构（`src/`）

| 模块路径 | 核心职责 |
| --- | --- |
| `src/webview_host.rs` | `tao` 窗口生命周期、`wry` WebView2 宿主、自定义协议 `serve_webui_or_attachment_asset`、导航白名单 `navigation_allowed` 与 JS RPC 桥接脚本注入。 |
| `src/core/` | `AppPaths` 目录结构与安全路径校验、`RingConsole` 内存环形日志、`icon_assets` 多分辨率图标生成、`response` 统一 JSON 响应构造。 |
| `src/bridge/` | `AppState` 全局状态汇聚与 IPC 方法分派（`mod.rs`），管理全局参数（`config_store`）、触发方案（`schemes`）、组库（`group_lib`）、宏读写（`macros_api`）、系统字体（`fonts`）、元数据（`metadata`）、浮层与启动器接口。 |
| `src/engine/` | `GlobalHookHub` 全局低层键鼠钩子（`WH_KEYBOARD_LL` / `WH_MOUSE_LL`）、坐标系统转换（`coordinate`）、QPC 纳秒高精度计时与核心绑定（`precision`）、`SendInput` 与可选内核级 `Interception` 注入。 |
| `src/executor/` | 宏编译与批处理优化（`compiler`）、多方案并发/打断调度（`manager`）、绝对/补偿时间线运行器（`runner`）、冰冻减速检测信号（`cryo`）。 |
| `src/macro_io/` | 带 `//` 注释 JSON 宏解析与 `import` 展开（`parser`）、宏目录树扫描（`tree`）、XMBC 反编译（`reverse`）、雷蛇/罗技外设宏解析（`brands`）。 |
| `src/recorder/` | 3D 视角与键鼠双轨录制服务（`recorder_3d`）、RDP/意图/滑动窗口化简管线（`trajectory_lib`、`simplify_tool`）、格式化导出（`export`）。 |
| `src/automation/` | 节点图拓扑校验与编译器（`compiler`）、执行引擎与控制流/变量作用域（`engine`）、46 个节点处理器（`handlers`）、节流与截图（`capture`）、取色（`color`）、WinRT/RapidOCR（`ocr`）、模板匹配（`template`）、屏幕状态与冰冻检测（`cryo`）。 |
| `src/launcher/` | 游戏目录识别（`game`）、挂起创建（`inject`）、插件扫描与 INI/预设管理（`plugins`、`presets`、`ini`）、逻辑帧率（`logic_frame`）、宏内 `fps` 联动（`workflow_plugins`）、HoYoPlay/Sophon 切服与原子事务（`hoyoplay`、`sophon`、`server`、`transaction`）、WFP 出站阻断（`outbound_pause`）、游戏模式性能托管（`perf`）。 |
| `src/overlay/` | 透明浮层配置持久化（`settings`）、键帽激活/宏注入异色状态跟踪（`state`）、16ms 渲染泵（`runtime`）与 Win32 窗口置顶/穿透辅助（`window`）。 |
| `src/assistant/` | OpenAI 兼容模型连接与 SSRF 校验（`model`）、流式 Agent 循环（`agent`）、沙箱工具（`tools`、`file_tools`）、附件暂存与视频抽帧（`attachments`）、草稿校验与对比（`drafts`）、流程搭建工具（`workflow`）、SQLite 会话历史（`history`）。 |

## 3. 前端与静态资产结构（`webui/` & `assets/`）

- **`assets/`**：由编译期 `include_str!` 嵌入或随工程分发的真源配置清单：
  - `param_defaults.json`：6 大模块 110 项参数脱敏默认值
  - `metadata_catalog.json`：参数分组元信息、前端表单 Schema 与详尽中文文档
  - `node_catalog.json` & `node_frontend_payload.json`：46 个自动化节点定义与端口规格
  - `key_catalog.json`：标准 VK 映射、别名与扫描码覆盖表
- **`webui/`**：零外部依赖原生 ES Module 前端：
  - `index.html` + `app.js` + `theme.css` + `styles.css`：主控台（9 个功能页签、Black/Snow/Cream 三套主题）
  - `automation_editor.html` + `modules/auto/*`：以同源 `<iframe>` 嵌入的节点自动化可视化编辑器
  - `keyoverlay.html`：独立透明浮层页面
  - `modules/editor/*`：宏工作台（动作表单、列表渲染、撤回栈、块面板、组库弹窗）
  - `modules/assistant-panel.js` + `assistant-markdown.js` + `assistant-multimodal.js`：AI 助手对话、安全 Markdown/组件块渲染与多模态交互
  - `vendor/fontawesome/`：全本地打包的 Font Awesome 6.5.0 样式与字库

## 4. 本地运行时数据目录

以下运行数据已全部列入 `.gitignore`，不随代码仓库分发：

| 路径 | 用途 |
| --- | --- |
| `宏/` | 用户宏文件及录制输出（默认录制子目录 `宏/录制宏/`） |
| `自动化脚本/` | `*.auto.json` 节点流程图脚本 |
| `图片模板/`、`appdata/templates/` | 图像匹配模板图片 |
| `Plugins/` | 内置默认插件根目录（亦可指向外部插件目录） |
| `Interception/library/x64/interception.dll` | 可选硬件驱动动态库（需自行安装） |
| `webui_param_config.json` / `webui_schemes.json` / `webui_group_lib.json` / `webui_overlay.json` / `webui_launcher_config.json` / `webui_ai_config.json` | 各类用户配置 JSON |
| `appdata/webview/`、`appdata/assistant-history.sqlite3`、`appdata/launcher/` | WebView2 数据、助手对话数据库、插件预设与切服缓存 |
| `logs/` | 运行日志目录 |
