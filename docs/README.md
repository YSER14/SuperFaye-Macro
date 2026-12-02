# SuperFaye Launcher 文档中心

欢迎查阅 **SuperFaye Launcher** 的完整离线/在线文档系统。无论你是第一次上手配置游戏启动与键鼠宏的普通用户，还是希望了解高精度执行引擎、安全边界与 IPC 协议的开发者，都可以在这里找到对应的说明。

> [!TIP]
> 在仓库目录中直接打开 [docs/index.html](index.html)，即可在离线环境中获得带全文搜索与主题切换的独立文档站体验。

## 文档导航

### 使用指南（`guide/`）

- [快速开始](guide/quick-start.md)：预编译安装、源码环境配置、常用批处理脚本与三分钟试跑第一条宏。
- [启动器、插件与切服](guide/launcher-plugins.md)：启动联动、插件 INI 配置与预设、国服/B服/国际服切换、逻辑帧率与出站阻断、游戏模式性能托管。
- [宏录制、编排与触发方案](guide/macro-workbench.md)：绑定方案、7 种触发模式、按键嗅探、3D/2D 双轨录制、轨迹化简预设与动作组库。
- [节点自动化工作流](guide/automation-editor.md)：可视化连线画布、取色/OCR/模板匹配检测、监视器、状态机、宏块复用与启动器插件联动节点。
- [原神弹琴（MIDI 与简谱）](guide/lyre.md)：三行二十一键曲库、MIDI/简谱导入、内容级去重、BPM/八度/保持参数与 F8/F9/ESC 演奏。
- [键鼠浮层（直播与录屏）](guide/key-overlay.md)：透明置顶点击穿透窗口、5 种布局、按下白名单、宏注入异色与全屏排障。
- [AI 多模态草稿助手](guide/ai-assistant.md)：接入 OpenAI 兼容服务、斜杠命令、三级工具权限、多模态附件/ZIP/本地 OCR 与草稿预览审批。
- [常见问题与故障排查](guide/troubleshooting.md)：工具链报错、WebView2 缺失、管理员 UIPI 隔离、Interception 驱动与切服事务恢复。

### 参考手册（`reference/`）

- [宏格式与多品牌导入参考](reference/macro-syntax.md)：原生 JSON 宏行指令、XMBC `{TAG}` 语法、雷蛇 Synapse XML 与罗技 Lua / LGS XML / G HUB JSON 导入规范。
- [自动化节点目录（自动同步）](reference/nodes.md)：由 `assets/node_catalog.json` 自动同步的全部 46 个节点、端口类型与参数字段表。
- [全局参数参考（自动同步）](reference/params.md)：由 `assets/param_defaults.json` 与 `assets/metadata_catalog.json` 自动同步的全部 6 大模块 110 项参数说明与推荐值。
- [键位名称与扫描码（自动同步）](reference/keys.md)：由 `assets/key_catalog.json` 自动同步的标准键名、别名映射与显式扫描码覆盖表。

### 架构与开发（`architecture/`）

- [系统整体架构](architecture/overview.md)：Rust + WebView2 进程模型、10 个后端子系统与前端 ESM 模块划分。
- [宏编译与高精度执行引擎](architecture/execution-engine.md)：编译器流水线、绝对/补偿时间线、前馈与 PI 控制器、SendInput/Interception 自回声过滤、冰冻检测与轨迹化简算法。
- [原神弹琴（Lyre）功能设计](architecture/lyre-player.md)：曲库数据模型、MIDI→21 键转换、内容去重指纹、播放线程与 `lyre_*` IPC 契约。
- [WebView2 IPC 通信接口](architecture/ipc-api.md)：`window.pywebview.api` 异步桥接、`superfaye.localhost` 受限资源协议与全量后端方法清单。
- [安全隔离与离线保证](architecture/security-model.md)：`AppPaths` 目录边界沙箱、严格 CSP 与全离线前端、AI SSRF 拦截、提权辅助子进程与发布安全回归测试。
- [构建、测试与文档同步](architecture/build-and-ci.md)：MinGW-w64 UCRT64 编译配置、`--smoke-health` 自检、`cargo test`、GitHub Actions 打包与 `scripts/sync-docs.mjs` 使用说明。

---

## 文档与元数据联动机制

本项目参考文档与底层配置清单共享同一数据源：

```mermaid
flowchart LR
    A["assets/*.json<br/>节点 / 参数 / 键位清单"] --> B["scripts/sync-docs.mjs"]
    C["docs/**/*.md<br/>指南与架构文档"] --> B
    B --> D["docs/reference/*.md<br/>自动生成参考手册"]
    B --> F["docs/docs-bundle.js<br/>独立静态文档站"]
```

修改 `assets/node_catalog.json`、`assets/param_defaults.json`、`assets/metadata_catalog.json`、`assets/key_catalog.json` 或 `docs/` 下任意章节后，运行：

```powershell
node scripts/sync-docs.mjs
```

如需在 CI 或提交前校验文档无死链且与元数据保持最新同步，可执行：

```powershell
node scripts/sync-docs.mjs --check
```
