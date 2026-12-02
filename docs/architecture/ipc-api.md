# WebView2 IPC 通信接口

桌面端前端与 Rust 后端完全通过 **内存内进程消息通道（`wry::http::Request` + `evaluate_script`）** 通信，不监听任何本地 HTTP 端口或 WebSocket 端口。

## 1. 通信原理（`src/webview_host.rs`）

1. **协议加载**：WebView2 宿主注册自定义资源协议 `http://superfaye.localhost/`，所有请求经 `AppPaths::resolve_under` 校验后从 `webui/` 读取静态文件（同时通过 `/__attachments/...` 受控读取暂存的助手媒体附件）。
2. **JS API Proxy 注入**：窗口初始化脚本 `BRIDGE_INIT_SCRIPT` 在全局挂载 `window.pywebview.api`（基于 ES `Proxy`），并将每一次调用包装成 Promise：
   - 前端调用 `await window.pywebview.api.<method>(...args)`；
   - 发送 `{ id, method, args }` 到宿主 `ipc_handler`；
   - 宿主在 Tokio 阻塞线程池执行 `AppState::dispatch(&method, args)`（包裹 `catch_unwind` 防止单次接口异常崩溃主界面）；
   - 执行完成后通过 `UserEvent::EvalJs` 回调 `window.__rustBridgeResolve(id, ok, payload)`，超时上限 `30,000 ms`。
3. **跨 Frame 共享**：以同源 `<iframe>` 嵌入的 `automation_editor.html` 自动继承 `window.top.pywebview`，因此节点编辑器与主界面共享同一套 Rust IPC 通道。

## 2. IPC 方法全量索引（`src/bridge/mod.rs`）

### 系统健康、日志与外观

| 方法 | 说明 |
| --- | --- |
| `health` | 返回后端健康快照与版本状态（`--smoke-health` 亦调用此方法） |
| `get_dashboard_snapshot` | 返回顶部遥测栏实时数据（运行实例数、全局暂停、录制状态与点数） |
| `poll_console` / `clear_console` | 增量拉取或清空内存环形控制台日志 |
| `log_frontend_error` | 记录前端未捕获异常到控制台与日志 |
| `list_system_fonts` | 枚举本地可用系统字体供界面字体设置使用 |

### 全局参数与动作组库

| 方法 | 说明 |
| --- | --- |
| `get_global_params` / `update_global_params` | 读取或按节增量更新 `webui_param_config.json`（含类型校验） |
| `choose_param_import_file` / `choose_param_export_file` | 唤起系统文件对话框并记录白名单授权路径 |
| `export_global_params` / `import_global_params` | 导出/导入 `.json` 配置文件 |
| `reset_global_params_to_default` | 重置所有全局参数到 `assets/param_defaults.json` 脱敏默认值 |
| `get_macro_runtime_profile` / `update_macro_runtime_profile` | 读写宏工作台/绑定页快捷运行参数 |
| `load_group_lib` / `save_group_lib` | 读写动作组库 `webui_group_lib.json` |

### 宏文件、绑定方案与执行控制

| 方法 | 说明 |
| --- | --- |
| `list_macros` / `list_macro_tree` | 列出 `宏/` 目录下文件或目录树 |
| `read_macro` / `save_macro` / `create_macro` / `rename_macro` / `delete_macro` | 宏文件 CRUD（强制限制在 `宏/` 目录内） |
| `import_macros_from_folder` / `choose_import_folder` | 从外部文件夹批量导入宏文件 |
| `list_bindings` / `bind_macro` / `update_binding_runtime` / `unbind_macro` | 管理触发键绑定、触发模式与重复次数 |
| `capture_next_binding` / `sniff_inputs` | 8 秒热键采集 / 6 秒底层输入事件嗅探 |
| `list_schemes` / `create_scheme` / `duplicate_scheme` / `rename_scheme` / `delete_scheme` / `switch_scheme` / `reorder_schemes` | 多套触发方案完整管理 |
| `start_global_listeners` / `stop_global_listeners` / `get_listener_state` / `toggle_global_listeners` | 控制 `GlobalHookHub` 全局输入监听钩子 |
| `toggle_global_pause` / `trigger_macro` / `stop_all_macros` / `get_runtime_status` | 全局暂停、单次试跑、紧急停止与运行实例查询 |

### 3D 录制、化简与外部宏导入

| 方法 | 说明 |
| --- | --- |
| `get_recorder_service_state` / `get_record_hotkeys` / `start_recorder_service` / `stop_recorder_service` | 控制录制服务生命周期与热键 |
| `arm_recording` / `stop_recording` / `save_recording` / `clear_recording_buffer` | 武装录制、停止、保存与清空缓冲区 |
| `get_recording_macros` / `get_recording_output_targets` / `get_recording_state` / `get_recording_preview` | 查询录制状态、输出文件列表与实时预览 |
| `simplify_macro_with_preset` / `merge_action_track_with_preset` | 按预设（`fps` / `desktop` / `rpg3d` / `custom`）化简宏或合并新轨迹 |
| `import_macro_as_graph` / `import_macro_rows` | 自动识别 6 种来源格式并转为节点图或标准 JSON 宏行 |

### 节点自动化与屏幕视觉

| 方法 | 说明 |
| --- | --- |
| `get_node_definitions` | 返回 `assets/node_frontend_payload.json` 节点与引擎目录 |
| `run_automation` / `stop_automation` / `get_automation_status` / `pause_automation` / `resume_automation` | 控制自动化节点引擎运行状态 |
| `preview_color` / `preview_ocr` | 实时取色预览与 WinRT/RapidOCR 文字识别预览 |
| `get_screen_info` / `get_window_list` / `get_window_at_mouse` | 查询显示器几何信息与窗口句柄列表 |
| `capture_monitor_at_mouse` / `capture_window` / `screen_capture_pick` / `window_capture_pick` / `relative_capture_pick` | 屏幕与窗口截图拾取 |
| `pick_coordinate` / `get_pick_result` / `pick_region` / `get_region_result` | 交互式坐标拾取与区域框选 |
| `list_auto_scripts` / `load_auto_script` / `save_auto_script` / `list_templates` | 读写 `自动化脚本/*.auto.json` 与枚举 `图片模板/` |

### AI 助手、键鼠浮层与启动器

| 分组 | 包含方法 |
| --- | --- |
| **AI 助手** | `assistant_settings`、`assistant_configure`、`assistant_models`、`assistant_select_model`、`assistant_history`、`assistant_set_permission`、`assistant_pick_files`、`assistant_stage_attachment`、`assistant_read_attachment`、`assistant_start`、`assistant_poll`、`assistant_approve`、`assistant_cancel` |
| **键鼠浮层** | `overlay_get_settings`、`overlay_status`、`overlay_update_settings`、`overlay_set_enabled`、`overlay_set_visible`、`overlay_reset_settings`、`overlay_begin_move`、`overlay_cancel_move`、`overlay_jump_to_cursor`、`overlay_reset_position`、`overlay_page_size`、`overlay_release_keys` |
