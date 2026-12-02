# 全局参数参考（自动同步）

> [!NOTE]
> 本页由 `scripts/sync-docs.mjs` 从 `assets/param_defaults.json` 与 `assets/metadata_catalog.json` 自动生成，共包含 **6 个分组**、**110 项参数**。所有默认值均为脱敏后的开箱安全值，运行时持久化在项目根目录 `webui_param_config.json`。

## 参数分组总览

| 分组键 (`section`) | 界面标题 | 后端模块 | 参数数量 |
| --- | --- | --- | --- |
| `executor` | 执行框架 3.2 | `executor` | 49 |
| `recorder` | 录制框架 V2.1 | `recorder` | 34 |
| `simplify_tool` | 轨迹化简参数 | `simplify_tool` | 13 |
| `interception` | Interception 注入 | `interception` | 7 |
| `webui` | WebUI 行为 | `bridge` | 2 |
| `automation_editor` | 自动化编辑器 | `bridge` | 5 |

## 执行框架 3.2（`executor`）

| 参数键 | 界面名称 | 层级 / 类型 | 默认值 | 说明与建议 |
| --- | --- | --- | --- | --- |
| `BATCH_INCLUDE_MOUSE_CLICK` | 鼠标点击纳入批量合并 | 高级 · `bool` | `true` | 是否将鼠标点击(md/mu)动作纳入批量合并。关闭后仅合并键盘动作。；**建议**：默认开启。若鼠标点击出现丢失或错位可关闭。；依赖：`executor.ENABLE_BATCH_SEND == true` |
| `USE_INTERCEPTION` | 启用 Interception 总开关 | 基础 · `bool` | `false` | 输入注入总开关，影响键盘与鼠标注入路径。；**建议**：普通场景建议开启；若遇到输入异常可先关闭排查。 |
| `MAX_MACRO_EXEC_TIME` | 宏最大执行时长（秒） | 高级 · `float` | `25000` | — |
| `LAG_USE_FEEDFORWARD` | 启用前馈控制 | 高级 · `bool` | `true` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` |
| `RANDOM_DELAY_ADJUST_RULES_BY_DELAY_MS` | 动作分档规则 | 高级 · `list` | `[{"min":200,"max":800,"fixed_ms":6},{"min":0,"max":199,"fixed...` | 分档规则按原始延迟命中，支持固定值与百分比混合修正。；**建议**：先用默认推荐档位，再按游戏容忍度微调 fixed_ms。；依赖：`executor.ENABLE_RANDOM_DELAY_ADJUST == true` |
| `ABSOLUTE_TIMELINE_ALLOW_EARLY_MS` | 绝对时间线提前窗口（ms） | 高级 · `float` | `0.08` | 绝对时间线允许提前执行的窗口，用于抵消python循环延迟。；**建议**：根据实际测试结果进行调整。；依赖：`executor.TIMELINE_EXECUTION_MODE == "absolute"` |
| `FF_WINDOW_SIZE` | 前馈窗口大小 | 高级 · `int` | `16` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` 且 `executor.LAG_USE_FEEDFORWARD == true` |
| `LAG_ERROR_TARGET_MS` | 误差目标（ms） | 高级 · `float` | `0.05` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` 且 `executor.LAG_USE_PI_CONTROLLER == true` |
| `ENABLE_REALTIME_PRIORITY` | 启用实时进程优先级 | 高级 · `bool` | `false` | — |
| `EXEC_SPEED_FACTOR` | 倍速执行 | 基础 · `float` | `1` | 2.0=两倍速 |
| `ENABLE_CRYO_DETECTION` | 冰附着识别 | 基础 · `bool` | `false` | 原神位于前台时检测血条旁的雪花，确认冰附着后按 0.85 倍节奏播放宏。 |
| `CORE_BINDING_MAX_THREADS_PER_CORE` | 单核心最大并发线程 | 高级 · `int` | `1` | 单个核心允许的线程上限。超出后将回落到占用最少核心共享。；**建议**：高精度场景建议 1；负载高时可调高。；依赖：`executor.ENABLE_THREAD_CORE_BINDING == true` |
| `LAG_MAX_STEP_COMP_PCT` | 单步最大补偿比例 | 高级 · `float` | `0.02` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` |
| `ABSOLUTE_TIMELINE_USE_DELAY_ADJUST` | 绝对模式启用延迟修正 | 高级 · `bool` | `true` | 绝对时间线是否继续应用动作分档随机修正。；**建议**：如果想减少脚本特征可开启；追求绝对稳定可关闭。；依赖：`executor.TIMELINE_EXECUTION_MODE == "absolute"` |
| `ALLOW_LOCK_STYLE_KEY_LONG_PRESS` | 未开放：锁定键长按模式 | 通用 · `bool` | `true` | — |
| `USE_INTERCEPTION_KEYBOARD` | 键盘使用 Interception | 高级 · `bool` | `false` | 依赖：`executor.USE_INTERCEPTION == true` |
| `ENABLE_PRO_AUDIO` | 启用 Pro Audio 调度 | 高级 · `bool` | `true` | — |
| `ENABLE_BATCH_SEND` | 启用批量动作提交 | 基础 · `bool` | `true` | 批量动作提交总开关。将连续低延迟动作合并为一次系统调用，减少开销。；**建议**：默认开启。低延迟密集宏（如连发键）受益最大；若出现时序异常可关闭。 |
| `LOW_CPU_FORCE_RELATIVE_MODE` | 低占用强制补偿模式 | 高级 · `bool` | `true` | 低占用模式下是否强制切换到 relative_compensated，避免绝对时间线高占用。；**建议**：建议开启，并配合补偿器减少长宏漂移。；依赖：`executor.ENABLE_LOW_CPU_EXECUTION == true` |
| `LAG_ERROR_TRIGGER_MS` | 误差触发阈值（ms） | 高级 · `float` | `0.1` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` 且 `executor.LAG_USE_PI_CONTROLLER == true` |
| `LAG_USE_PI_CONTROLLER` | 启用 PI 控制器 | 高级 · `bool` | `false` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` |
| `LOW_CPU_ENABLE_TIME_PERIOD` | 低占用时启用 timeBeginPeriod(1) | 基础 · `bool` | `true` | 低占用模式下是否启用 timeBeginPeriod(1) 以改善普通 sleep 的粒度。；**建议**：默认建议开启；若系统功耗敏感可关闭测试。；依赖：`executor.ENABLE_LOW_CPU_EXECUTION == true` |
| `BATCH_MAX_SIZE` | 单批最大动作数 | 高级 · `int` | `16` | 单批最大合并动作数。批量过大会增加单次提交延迟。；**建议**：建议 8~32。常规场景 16 即可；极高密度动作可适当提高。；依赖：`executor.ENABLE_BATCH_SEND == true` |
| `ENABLE_LOW_CPU_EXECUTION` | 启用低占用 CPU 执行 | 基础 · `bool` | `false` | 启用低占用执行模式。等待阶段改为普通 sleep 分片，显著降低 CPU 占用。；**建议**：长时间挂机或多开场景建议开启；极限精度场景建议关闭。 |
| `ENABLE_TEST_TRACE` | 未开放：步进测试追踪 | 通用 · `bool` | `true` | — |
| `MACRO_BINDINGS` | 未开放：触发键绑定配置 | 通用 · `json` | `{}` | — |
| `FF_SCALE` | 前馈缩放 FF_SCALE | 高级 · `float` | `0.98` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` 且 `executor.LAG_USE_FEEDFORWARD == true` |
| `RUNTIME_RANDOM_OFFSET_MIN_MS` | 随机延迟最小值（ms） | 基础 · `float` | `0` | 依赖：`executor.ENABLE_RUNTIME_RANDOM_OFFSET == true` |
| `ENABLE_RANDOM_DELAY_ADJUST` | 启用动作分档随机延迟 | 高级 · `bool` | `false` | 根据动作原始延迟分档修正，可让宏节奏更接近真人波动。；**建议**：需要拟人化时开启；压测或精确复现时关闭。 |
| `LAG_KP` | PI 比例增益 LAG_KP | 高级 · `float` | `0.25` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` 且 `executor.LAG_USE_PI_CONTROLLER == true` |
| `TIMELINE_EXECUTION_MODE` | 时间线模式 | 基础 · `str` | `"absolute"` | 宏执行策略，absolute 绝对时间线，低延迟宏如wait=0时可能出现后发先至；relative_compensated 相对补偿时间线。；**建议**：使用高精度引擎可启用absolute，常规低精度不推荐；relative_compensated在非高精度场景下有优势。；可选值：`absolute` / `relative_compensated` |
| `TEST_TRACE_OUTPUT_MODE` | 未开放：测试输出模式 | 通用 · `str` | `"final"` | 可选值：`final` / `realtime`；依赖：`executor.ENABLE_TEST_TRACE == true` |
| `MACRO_RELOAD_KEY` | 宏重载键 | 高级 · `str` | `null` | 为空时仅在宏触发时重新加载宏文件，非空时则启动时直接加载或由按键触发加载。 |
| `LAG_KI` | PI 积分增益 LAG_KI | 高级 · `float` | `0.15` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` 且 `executor.LAG_USE_PI_CONTROLLER == true` |
| `MAX_COMPILED_ACTIONS` | 宏编译动作上限 | 高级 · `int` | `200000` | — |
| `ENABLE_RUNTIME_RANDOM_OFFSET` | 启用运行时随机延迟 | 基础 · `bool` | `false` | 在最终动作延迟上附加随机扰动。；**建议**：建议与最小/最大值成对配置，且范围尽量小（例如 0~6ms）。 |
| `MACRO_RUNTIME_SETTINGS` | 未开放：触发键运行时配置 | 通用 · `json` | `{}` | — |
| `FF_MAX_COMP_PCT` | 前馈单步最大补偿 | 高级 · `float` | `0.15` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` 且 `executor.LAG_USE_FEEDFORWARD == true` |
| `GLOBAL_PAUSE_TOGGLE_KEY` | 全局暂停切换键 | 基础 · `str` | `"f8"` | — |
| `ABSOLUTE_TIMELINE_WAIT_CHUNK_MS` | 绝对时间线等待切片（ms） | 高级 · `float` | `1` | 绝对时间线等待切片长度，过长会增加延迟波动，过短可能增加 CPU 占用。；**建议**：5~15ms，根据实际测试结果微调。；依赖：`executor.TIMELINE_EXECUTION_MODE == "absolute"` |
| `FF_KP` | 前馈比例 FF_KP | 高级 · `float` | `0.85` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` 且 `executor.LAG_USE_FEEDFORWARD == true` |
| `STOP_MACRO_KEY` | 全局终止键 | 基础 · `str` | `""` | — |
| `RUNTIME_RANDOM_OFFSET_MAX_MS` | 随机延迟最大值（ms） | 基础 · `float` | `0` | 依赖：`executor.ENABLE_RUNTIME_RANDOM_OFFSET == true` |
| `LAG_MIN_STEP_DELAY_MS` | 最小步延迟（ms） | 高级 · `float` | `0.3` | 依赖：`executor.LAG_COMPENSATION_ENABLED == true` |
| `ENABLE_THREAD_CORE_BINDING` | 启用执行线程绑核 | 高级 · `bool` | `false` | 是否启用宏执行线程绑核。启用后会按倒序核心分配，优先使用倒数第一个核心。；**建议**：追求多宏并发精度时开启，普通场景可关闭。 |
| `USE_INTERCEPTION_MOUSE` | 鼠标使用 Interception | 高级 · `bool` | `false` | 依赖：`executor.USE_INTERCEPTION == true` |
| `LAG_COMPENSATION_ENABLED` | 启用误差补偿 | 基础 · `bool` | `true` | 累计误差补偿总开关，仅在补偿执行流里生效。；**建议**：长序列动作建议开启，短宏可关闭以简化行为。 |
| `CORE_BINDING_MAX_CORES` | 绑核可用核心数 | 高级 · `int` | `2` | 绑核可使用的核心数量上限（从倒数第一个核心向前取）。；**建议**：建议 1~4，根据CPU核心数与并发量调整。；依赖：`executor.ENABLE_THREAD_CORE_BINDING == true` |
| `BATCH_DELAY_THRESHOLD_MS` | 批量合并延迟阈值（ms） | 高级 · `float` | `3` | 延迟 <= 此值的连续动作可合并提交。0.0 表示仅合并严格0延迟动作，最安全无时序偏移。；**建议**：建议 2.0~5.0ms。值越大合并越多但时序偏移风险增加；追求安全可设为 0.0。；依赖：`executor.ENABLE_BATCH_SEND == true` |

**补充说明与示例**：

- `executor.RANDOM_DELAY_ADJUST_RULES_BY_DELAY_MS` 提示：支持 JSON 数组
- `executor.RANDOM_DELAY_ADJUST_RULES_BY_DELAY_MS` 示例：`[{"min":0,"max":199,"fixed_ms":3},{"min":200,"max":800,"fixed_ms":6}]`
- `executor.MACRO_RELOAD_KEY` 提示：留空 / None / off / 关闭 都算关闭；宏文件改动后不需要它，触发时会自动重新编译

## 录制框架 V2.1（`recorder`）

| 参数键 | 界面名称 | 层级 / 类型 | 默认值 | 说明与建议 |
| --- | --- | --- | --- | --- |
| `ULTRA_LOW_JITTER_MOUSE_SAMPLE_INTERVAL_MS` | 未开放：超低抖动采样间隔 | 通用 · `float` | `0` | 依赖：`recorder.ENABLE_ULTRA_LOW_JITTER_RECORD == true` |
| `RECORD_ARM_HOTKEY` | 开始录制快捷键 | 基础 · `str` | `"f7"` | 布防开始录制的快捷键。；**建议**：建议与监听切换键错开，避免误触。 |
| `SIMPLIFY_ANGLE_THRESHOLD_DEG` | 意图角度阈值 | 高级 · `float` | `20` | 依赖：`recorder.ENABLE_TRACK_SIMPLIFY == true` |
| `OUTPUT_DIR` | 录制输出目录 | 基础 · `str` | `"宏/录制宏"` | — |
| `ULTRA_LOW_JITTER_DISABLE_LOW_SPEED_FILTER` | 未开放：关闭低速滤波 | 通用 · `bool` | `true` | 依赖：`recorder.ENABLE_ULTRA_LOW_JITTER_RECORD == true` |
| `SIMPLIFY_MERGE_GAP_MS` | 轨迹合并间隔（ms） | 高级 · `float` | `0.8` | 依赖：`recorder.ENABLE_TRACK_SIMPLIFY == true` |
| `ENABLE_RECORD_TRACK` | 录制鼠标轨迹 | 基础 · `bool` | `true` | — |
| `START_MODE` | 录制启动模式 | 基础 · `str` | `"delayed"` | delayed 为按键后延迟启动，first_event 为首个有效事件触发启动。；**建议**：战斗场景建议 first_event+延迟启动秒；流程脚本建议 delayed。；可选值：`delayed` / `first_event` |
| `MOUSE_SAMPLE_INTERVAL_MS` | 鼠标采样间隔（ms） | 基础 · `float` | `0` | — |
| `OUTPUT_BASE_NAME` | 录制输出基础名 | 基础 · `str` | `"3d宏"` | — |
| `START_DELAY_SECONDS` | 延迟启动秒数 | 基础 · `float` | `0.2` | — |
| `ENABLE_RECORD_HOTKEY_ACTIONS` | 启用录制快捷键动作 | 基础 · `bool` | `false` | — |
| `BIND_CPU_CORE` | 绑定 CPU 核心（-1 关闭） | 高级 · `int` | `-1` | — |
| `ALLOWED_KEYS` | 白名单按键集合 | 高级 · `set` | `["1","2","3","4","5","a","d","e","f","left","q","r","right","...` | 依赖：`recorder.ENABLE_KEY_WHITELIST == true` |
| `ACTION_EMBED_DELAY_MS` | 动作嵌入延迟（ms） | 高级 · `float` | `0.2` | 依赖：`recorder.ENABLE_TRACK_SIMPLIFY == true` 且 `recorder.ENABLE_ACTION_DELAY_EMBEDDING == true` |
| `SIMPLIFY_SLIDING_WINDOW_SIZE` | 滑动窗口大小 | 高级 · `int` | `5` | 依赖：`recorder.ENABLE_TRACK_SIMPLIFY == true` |
| `SIMPLIFY_RDP_EPSILON` | RDP 化简容差 | 高级 · `float` | `1.5` | 依赖：`recorder.ENABLE_TRACK_SIMPLIFY == true` |
| `SIMPLIFY_MIN_MANHATTAN` | 轨迹最小曼哈顿阈值 | 高级 · `float` | `0.001` | 依赖：`recorder.ENABLE_TRACK_SIMPLIFY == true` |
| `ENABLE_ULTRA_LOW_JITTER_RECORD` | 未开放：超低抖动录制 | 通用 · `bool` | `true` | — |
| `SIMPLIFY_ALLOW_CROSS_ACTION_MERGE` | 允许跨动作边界合并 | 高级 · `bool` | `false` | 依赖：`recorder.ENABLE_TRACK_SIMPLIFY == true` |
| `BOOST_PROCESS_PRIORITY` | 提升录制进程优先级 | 高级 · `bool` | `true` | — |
| `RECORD_STOP_HOTKEY` | 停止录制快捷键 | 基础 · `str` | `"f8"` | 停止录制的快捷键。；**建议**：建议使用就近按键，紧急停止更方便。 |
| `ACTION_EMBED_MAX_RATIO_TO_NEXT_PRESS` | 嵌入延迟最大比例 | 高级 · `float` | `0.9` | 依赖：`recorder.ENABLE_TRACK_SIMPLIFY == true` 且 `recorder.ENABLE_ACTION_DELAY_EMBEDDING == true` |
| `RECORD_SAVE_HOTKEY` | 保存录制快捷键 | 基础 · `str` | `"f9"` | 保存录制结果的快捷键。；**建议**：建议与停止键配对，例如 F8 停止、F9 保存。 |
| `MOUSE_MOVE_SCALE` | 鼠标位移缩放 | 高级 · `float` | `1` | — |
| `RECORD_CLEAR_HOTKEY` | 清空录制缓存快捷键 | 基础 · `str` | `"f10"` | 清空录制缓存的快捷键。；**建议**：建议设置为不常误触的键位。 |
| `MIN_SPEED_PX_PER_SEC` | 低速滤噪阈值（px/s） | 高级 · `float` | `10` | 低于阈值的轨迹将被视作抖动噪声。；**建议**：高 DPI 鼠标可适当提高；精细微调动作可降低。 |
| `TRACK_SIMPLIFY_PIPELINE` | 轨迹化简流水线 | 高级 · `list` | `["sliding_window","intent","rdp"]` | 依赖：`recorder.ENABLE_TRACK_SIMPLIFY == true` |
| `MAX_RECORD_SECONDS` | 缓存窗口时长（秒） | 基础 · `float` | `30` | 录制缓存的时间窗口长度，超过后旧事件将被丢弃!；**建议**：根据预期录制时长调整。 |
| `SIMPLIFY_SPEED_RATIO_THRESHOLD` | 速度变化阈值 | 高级 · `float` | `1.6` | 依赖：`recorder.ENABLE_TRACK_SIMPLIFY == true` |
| `ENABLE_ACTION_DELAY_EMBEDDING` | 启用动作延迟嵌入 | 高级 · `bool` | `true` | 依赖：`recorder.ENABLE_TRACK_SIMPLIFY == true` |
| `ENABLE_TRACK_SIMPLIFY` | 录制阶段轨迹化简 | 基础 · `bool` | `false` | 录制阶段是否直接执行轨迹化简。；**建议**：首次录制建议关闭，确认轨迹后再开启。 |
| `ENABLE_RECORD_ACTIONS` | 录制键鼠动作 | 基础 · `bool` | `true` | — |
| `ENABLE_KEY_WHITELIST` | 启用按键白名单 | 基础 · `bool` | `false` | 是否启用按键白名单，在高级参数中调整白名单。；**建议**：建议在部分游戏场景时开启。 |

**补充说明与示例**：

- `recorder.RECORD_ARM_HOTKEY` 提示：留空则关闭
- `recorder.RECORD_STOP_HOTKEY` 提示：留空则关闭
- `recorder.RECORD_SAVE_HOTKEY` 提示：留空则关闭
- `recorder.RECORD_CLEAR_HOTKEY` 提示：留空则关闭

## 轨迹化简参数（`simplify_tool`）

| 参数键 | 界面名称 | 层级 / 类型 | 默认值 | 说明与建议 |
| --- | --- | --- | --- | --- |
| `CUSTOM_CFG.enable_action_delay_embedding` | 自定义动作延迟嵌入 | 高级 · `bool` | `null` | — |
| `SCENE_PRESET` | 离线预设 | 基础 · `str` | `"rpg3d"` | 可选值：`fps` / `desktop` / `rpg3d` / `custom` |
| `CUSTOM_CFG.intent_min_dt_ms` | 自定义最小段时长（ms） | 高级 · `float` | `null` | — |
| `CUSTOM_CFG.action_embed_delay_ms` | 自定义动作嵌入延迟（ms） | 高级 · `float` | `null` | 依赖：`simplify_tool.CUSTOM_CFG.enable_action_delay_embedding == true` |
| `CUSTOM_CFG.intent_speed_ratio_threshold` | 自定义速度阈值 | 高级 · `float` | `null` | — |
| `CUSTOM_CFG.allow_cross_action_merge` | 自定义跨动作合并 | 高级 · `bool` | `null` | — |
| `CUSTOM_CFG.pipeline` | 自定义化简流水线 | 高级 · `list` | `null` | — |
| `CUSTOM_CFG.sliding_window_size` | 自定义滑动窗口 | 高级 · `int` | `null` | — |
| `CUSTOM_CFG.min_manhattan_after_simplify` | 自定义最小曼哈顿阈值 | 高级 · `float` | `null` | — |
| `CUSTOM_CFG.intent_angle_threshold_deg` | 自定义意图角度阈值 | 高级 · `float` | `null` | — |
| `CUSTOM_CFG.rdp_epsilon` | 自定义 RDP 化简容差 | 高级 · `float` | `null` | — |
| `CUSTOM_CFG.action_embed_max_ratio_to_next_press` | 自定义动作嵌入比例 | 高级 · `float` | `null` | 依赖：`simplify_tool.CUSTOM_CFG.enable_action_delay_embedding == true` |
| `CUSTOM_CFG.merge_gap_ms` | 自定义轨迹合并间隔（ms） | 高级 · `float` | `null` | — |

## Interception 注入（`interception`）

| 参数键 | 界面名称 | 层级 / 类型 | 默认值 | 说明与建议 |
| --- | --- | --- | --- | --- |
| `INTERCEPTION_MOUSE_LEFT_DOWN_LIMITED` | 左键按下限制模式 | 高级 · `bool` | `true` | 左键按下采用限制设备模式，可降低误触发。；**建议**：只有出现左键冲突时再开启。 |
| `INTERCEPTION_MOUSE_LEFT_REDUNDANT_DOWN_DEVICES` | 左键按下冗余设备数 | 高级 · `int` | `1` | 依赖：`interception.INTERCEPTION_MOUSE_LEFT_DOWN_LIMITED == true` |
| `INTERCEPTION_CAPTURE_PHYSICAL_INPUT` | 未开放：捕获物理输入 | 通用 · `bool` | `false` | — |
| `INTERCEPTION_KEYBOARD_SCAN_INTERVAL` | 键盘设备扫描间隔（s） | 高级 · `float` | `1` | — |
| `INTERCEPTION_KEYBOARD_REDUNDANT_DEVICES` | 键盘冗余设备数 | 高级 · `int` | `1` | — |
| `INTERCEPTION_MOUSE_LEFT_UP_LIMITED_RELEASE` | 左键抬起限制模式 | 高级 · `bool` | `true` | — |
| `INTERCEPTION_MOUSE_LEFT_REDUNDANT_UP_DEVICES` | 左键抬起冗余设备数 | 高级 · `int` | `2` | 依赖：`interception.INTERCEPTION_MOUSE_LEFT_UP_LIMITED_RELEASE == true` |

## WebUI 行为（`webui`）

| 参数键 | 界面名称 | 层级 / 类型 | 默认值 | 说明与建议 |
| --- | --- | --- | --- | --- |
| `AUTO_START_LISTENERS` | 打开软件自动启动全局监听 | 基础 · `bool` | `true` | 打开软件时是否自动启动全局键鼠监听。关掉后必须手动点「启动全局宏监听」，热键才会响应。；**建议**：保持开启。关掉后最常见的现象就是「按侧键没反应」。 |
| `ALLOW_MULTI_MACRO_BIND_PER_KEY` | 允许单按键绑定多宏并发 | 高级 · `bool` | `false` | 是否允许同一个触发键绑定多个宏并发运行。；**建议**：默认关闭。仅在明确需要同键并发时开启。 |

**补充说明与示例**：

- `webui.AUTO_START_LISTENERS` 提示：关掉后需要手动点「启动全局宏监听」，否则按热键不会有反应

## 自动化编辑器（`automation_editor`）

| 参数键 | 界面名称 | 层级 / 类型 | 默认值 | 说明与建议 |
| --- | --- | --- | --- | --- |
| `HOTKEY_ENABLED` | 启用编辑器快捷键 | 基础 · `bool` | `true` | 是否启用自动化编辑器的全局快捷键。；**建议**：默认开启。若与其他软件快捷键冲突可关闭。 |
| `HOTKEY_RUN` | 运行快捷键 | 基础 · `str` | `"F5"` | 自动化编辑器中运行当前脚本的快捷键。；**建议**：建议与暂停/停止键错开，避免误触。；可选值：`` / `F1` / `F2` / `F3` / `F4` / `F5` / `F6` / `F7` / `F8` / `F9` / `F10` / `F11` / `F12` |
| `HOTKEY_PAUSE` | 暂停/继续快捷键 | 基础 · `str` | `"F6"` | 自动化编辑器中暂停/继续执行当前脚本的快捷键。；**建议**：建议与运行/停止键错开。；可选值：`` / `F1` / `F2` / `F3` / `F4` / `F5` / `F6` / `F7` / `F8` / `F9` / `F10` / `F11` / `F12` |
| `HOTKEY_STOP` | 停止快捷键 | 基础 · `str` | `"F7"` | 自动化编辑器中停止执行当前脚本的快捷键。；**建议**：建议设置为容易触及的键位，紧急停止更方便。；可选值：`` / `F1` / `F2` / `F3` / `F4` / `F5` / `F6` / `F7` / `F8` / `F9` / `F10` / `F11` / `F12` |
| `HOTKEY_FULLSCREEN` | 全屏快捷键 | 基础 · `str` | `"F11"` | 自动化编辑器中切换全屏预览的快捷键。；**建议**：建议设置为不常误触的键位。；可选值：`` / `F1` / `F2` / `F3` / `F4` / `F5` / `F6` / `F7` / `F8` / `F9` / `F10` / `F11` / `F12` |

**补充说明与示例**：

- `automation_editor.HOTKEY_RUN` 提示：留空则关闭
- `automation_editor.HOTKEY_PAUSE` 提示：留空则关闭
- `automation_editor.HOTKEY_STOP` 提示：留空则关闭
- `automation_editor.HOTKEY_FULLSCREEN` 提示：留空则关闭
