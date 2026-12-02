# 宏编译与高精度执行引擎

SuperFaye Launcher 的核心差异化能力之一是微秒级稳定的宏编译与调度流水线，覆盖从宏文本到底层硬件/系统输入注入的全过程。

## 1. 编译流水线（`src/executor/compiler.rs`）

当宏首次加载或在工作台编辑保存后触发执行时，编译器会经历以下阶段：

```mermaid
flowchart LR
    A["parse_macro_text<br/>解析 JSON 与 // 注释"] --> B["expand_macro_file_for_exec<br/>递归展开 import 与循环保护"]
    B --> C["compile_macro<br/>指令映射与循环保留 Loop"]
    C --> D["Tap Timing 优化<br/>合并零延迟按下/抬起"]
    D --> E["Batching 批处理<br/>合并相邻极短间隔输入"]
```

1. **安全展开（`expand_macro_file_for_exec`）**：递归解析 `["import", path]`，强制限制路径在 `宏/` 目录内并检测循环引用。
2. **指令编译（`compile_macro`）**：
   - 将按键名解析为标准 Windows 虚拟键码（`VK`）与扫描码；校验目标动作总数不超过 `MAX_COMPILED_ACTIONS`（默认 `200,000`）。
   - `["note", ...]` 编译期直接剔除；`["group", ...]` 透明展平；`["loop", count, body]` 保留为可复用 `ActionOp::Loop`，避免巨型循环在编译阶段撑爆内存，同时对含循环片段使用 `TapScope` 与 `PendingBatch` 保证跨边界时序语义一致。
   - `["view", [dx, dy], dur_ms]` 根据持续时间拆分为整数/浮点步进序列，并通过 `split_int_delta_preserve_sum` 严格保证总位移和无累积舍入误差。
3. **点击时序与批处理（Batching）**：当 `ENABLE_BATCH_SEND` 开启时，相邻动作间隔低于 `BATCH_DELAY_THRESHOLD_MS`（默认 `3.0ms`）且不超过 `BATCH_MAX_SIZE`（默认 `16`）的连续键鼠操作可合并打包发送，降低系统调用切换开销。

## 2. 双模式时间线与误差补偿（`src/executor/runner.rs`）

全部计时基于 Windows `QueryPerformanceCounter`（`now_ns` / `now_secs`）单调高精度时钟，结合 RAII 守卫 `TimerPeriodGuard` 在执行期间按需启用 `timeBeginPeriod(1)`。

### 两种时间线策略（`TIMELINE_EXECUTION_MODE`）

- **`absolute`（绝对时间线，默认）**：以宏起点 `T0` 为基准计算每一步的理想目标时刻 `target_ns`，等待剩余时间以消除动作自身耗时带来的长期累积漂移；配合 `ABSOLUTE_TIMELINE_ALLOW_EARLY_MS`（提前执行容差）与 `ABSOLUTE_TIMELINE_WAIT_CHUNK_MS`（等待切片粒度）。
- **`relative_compensated`（相对补偿时间线）**：逐步计算单步延迟，并可结合以下控制器动态纠偏：
  - **前馈补偿（Feedforward，`LAG_USE_FEEDFORWARD`）**：基于近期滑动窗口（`FF_WINDOW_SIZE=16`）观测到的真实调度抖动，按比例 `FF_SCALE` 与增益 `FF_KP` 预先扣减延迟，上限受 `FF_MAX_COMP_PCT` 约束。
  - **PI 闭环控制器（`LAG_USE_PI_CONTROLLER`）**：当累计或单步延迟偏差超出 `LAG_ERROR_TRIGGER_MS` 时，使用 `LAG_KP`、`LAG_KI` 逐步收敛至 `LAG_ERROR_TARGET_MS`，防止剧烈抖动冲击游戏节奏。

### 额外执行修饰机制

- **随机化拟人偏移**：支持按原始延迟分档修正（`ENABLE_RANDOM_DELAY_ADJUST` + `RANDOM_DELAY_ADJUST_RULES_BY_DELAY_MS`）以及最终延迟随机扰动（`ENABLE_RUNTIME_RANDOM_OFFSET`）。
- **执行线程绑核（`ENABLE_THREAD_CORE_BINDING`）**：开启后按逆序优先将执行线程绑定到最后若干逻辑核心，降低跨核上下文切换抖动。
- **冰冻减速检测（`ENABLE_CRYO_DETECTION` / `src/executor/cryo.rs`）**：开启后后台每 `40ms` 采样前台游戏窗口特定区域并每 `2s` 校准，检测到角色处于冰附着减速状态时动态将宏速度倍率调整为 `0.85x`（`SPEED_ON_ICE`），脱离状态后恢复 `1.0x`。
- **低 CPU 占用模式（`ENABLE_LOW_CPU_EXECUTION`）**：启用后跳过高频自旋等待，改用普通睡眠切片，适合长时间挂机或多开。

## 3. 输入注入双后端与自回声隔离

| 后端 | 实现模块 | 机制与防自触发原理 |
| --- | --- | --- |
| **SendInput（默认）** | `src/engine/input_sendinput.rs` | 调用 Win32 `SendInput` 注入键盘扫描码（含 `KEYEVENTF_EXTENDEDKEY`）与鼠标移动/点击。注入时在 `dwExtraInfo` 打上 `MACRO_KEYBOARD_EVENT_TAG` / `MACRO_MOUSE_EVENT_TAG` 魔数标签，`GlobalHookHub` 钩子识别后直接放行，不会误触发自身绑定的宏或录制器。 |
| **Interception（可选）** | `src/engine/input_interception.rs` | 动态加载 `Interception/library/x64/interception.dll` 从内核驱动层发包（绕过部分屏蔽软件注入的窗口）。由于内核驱动注入的事件到达 `WH_KEYBOARD_LL` / `WH_MOUSE_LL` 钩子时不带用户态 `dwExtraInfo`，引擎内置 **30ms 短窗口自回声跟踪器 `SelfEchoTracker`** 精确匹配并区分宏自发输入与真人物理按键，同时正确通知键鼠浮层区分“人手”与“宏注入”。 |

## 4. 录制与轨迹化简管线（`src/recorder/`）

- **双轨采样**：`RecorderService` 订阅 `GlobalHookHub` 物理输入事件流，将鼠标相对位移（`WM_INPUT` / LL Hook）与按键时间轴按纳秒时间戳对齐记录。
- **三段式化简管线（`src/recorder/trajectory_lib.rs`）**：
  1. `intent`：基于速度突变比例（`intent_speed_ratio_threshold`）与转向角度阈值（`intent_angle_threshold_deg`）提取操作意图拐点，保护急停、转向起始帧不被过度平滑。
  2. `sliding_window`：对密集抖动坐标做滑动窗口降噪。
  3. `rdp`：Ramer–Douglas–Peucker 几何抽稀（`rdp_epsilon`），在保持视角轨迹误差可控的前提下大幅缩减点数。
- **跨动作合并与延迟嵌入**：将极短间隔同向轨迹与紧邻动作微延迟（`action_embed_delay_ms`）合并压缩，输出整洁可读的 `["view", [dx, dy], dur_ms]` 序列。
