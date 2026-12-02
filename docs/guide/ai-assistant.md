# AI 多模态草稿助手

SuperFaye Launcher 在 **宏工作台** 与 **节点自动化** 中内置了按需连接的 AI 草稿助手（`src/assistant/`）。助手围绕 **沙箱工具调用 + 草稿预览 + 人工确认** 设计：在确认应用前不会悄悄覆盖原有文件，也支持一键撤销历史改动。

## 1. 接口配置与密钥安全

本仓库默认不内置任何远程 API 地址或密钥（开箱为空白配置）。你可以通过以下任意一种方式配置兼容 OpenAI Chat Completions / Responses 接口的服务：

1. **界面配置**：点击 AI 面板右上角设置图标，填写 **接口地址（Base URL）** 与 **API Key**，刷新并选择模型即可使用。
   - **安全约束**：远程模型接口强制要求 `https://`；仅当指向本机回环地址（`http://127.0.0.1:端口/v1`、`http://localhost:端口/v1`、`http://[::1]:端口/v1`，如本地 Ollama / vLLM）时允许使用 `http://`。不允许在 URL 中内嵌账号密码、查询参数或发生 HTTP 跨站重定向。
   - **密钥驻留**：在界面内输入的 API Key 仅驻留当前运行内存，不会明文写入 `webui_ai_config.json`。
2. **环境变量注入**（适合长期固定使用）：
   - `MACRO_AI_BASE_URL`：接口 Base URL
   - `MACRO_AI_API_KEY`：接口密钥

## 2. 三级工具权限控制

在助手输入框旁可以随时切换当前会话的工具执行权限（定义见 `src/assistant/tools.rs`）：

| 权限档位 | 行为说明 |
| --- | --- |
| `ask`（默认） | 联网抓取网页、外部工作区目录以外的文件读写以及覆盖/脚本类高风险写入均弹出审批卡片等待确认。 |
| `auto` | 自动批准常规工作区读取与安全写入；但 **外部文件、覆盖已有文件、脚本类后缀写入、向远程模型发送图片、风险网页访问** 仍需手动审批。 |
| `full` | 直接执行文件读写、网页抓取与模型识图工具（受底层安全黑名单与保护文件列表约束）。 |

> [!IMPORTANT]
> 即使在 `full` 模式下，系统敏感文件（如 `.env`、`.git/`、`.cargo/`、`*.key`、`*.pem`、`webui_ai_config.json`、`webui_schemes.json`、`webui_param_config.json`、`logs/`、`appdata/assistant-history.sqlite3` 等）始终受 `WorkspaceTools` 硬性保护，AI 无法读取或修改。

## 3. 斜杠命令（Slash Commands）

在助手输入框键入 `/` 即可弹出快捷命令菜单：

| 命令 | 作用 |
| --- | --- |
| `/new` | 新建一段空白对话 |
| `/history` | 打开历史对话列表（保存在 `appdata/assistant-history.sqlite3`） |
| `/capture` | 屏幕框选截图并附加到当前提问 |
| `/file` | 选择并附加本地文件、宏、脚本或图片 |
| `/voice` | 启动/停止语音录音输入 |
| `/model` | 快捷聚焦并切换当前模型 |
| `/status` | 查看当前对话的上下文 Token 占用估算 |
| `/compact` | 压缩早先对话轮次生成续聊摘要，释放上下文窗口并保留原对话 |
| `/stop` | 中止本轮正在进行中的模型生成或工具执行 |
| `/help` | 展开查看所有可用命令说明 |

## 4. 多模态附件与本地工作能力

助手支持处理多种本地输入与工作区工具：

- **图片与屏幕区域截图**：可直接拖入图片、截图或视频（前端可自动抽取关键帧）。发送图片给云端模型识图（识别界面按钮、箭头或流程逻辑）前，在 `ask` / `auto` 模式下会请求确认；若只需读取画面上的纯文字，可直接要求助手仅在本机运行 **Windows OCR**（不上传图片）。
- **ZIP 压缩包浏览与安全解压**：给出 ZIP 路径后，助手可先用 `list_archive` 列出压缩包目录结构，再通过 `extract_archive` 解压（省略目标目录时默认解压到同级 `文件名-解压` 目录）。
- **宏与节点图直连工具**：
  - `read_editor_context`：读取当前正在编辑的宏动作列表或节点图快照。
  - `read_macro_groups` / `save_macro_group`：检索或写入可复用的动作组库。
  - `save_macro_file`：生成并校验后保存新宏。
  - `lookup_nodes` / `inspect_workflow` / `build_workflow` / `update_workflow`：查询 `node_catalog` 节点定义并构造或修改自动化节点图。

## 5. 草稿对比与本地校验

每当 AI 提出修改宏或流程图时，后端都会先在本机运行结构与编译器校验（对应状态阶段 `validating` / `repairing`），随后在对话中呈现实质改动对比（Diff）预览。只有在你点击 **应用草稿** 后改动才会写入工作区或更新当前画布，且在编辑器中仍可随时按 `Ctrl+Z` 撤销。
