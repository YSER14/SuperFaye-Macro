# 自动化节点目录（自动同步）

> [!NOTE]
> 本页由 `scripts/sync-docs.mjs` 从 `assets/node_catalog.json` 自动生成，当前共收录 **46 个独立节点**、**10 个分类**。修改节点定义后请执行 `node scripts/sync-docs.mjs` 同步更新。

## 分类总览

| 分类 | 数量 | 包含节点 |
| --- | --- | --- |
| 流程起止（flow） | 2 | `开始` · `结束` |
| 键鼠与基础动作（action） | 8 | `鼠标点击` · `按键动作` · `鼠标滚轮` · `文本输入` · `等待` · `鼠标移动` · `相对位移` · `鼠标按键（原地）` |
| 控制流与状态机（control） | 7 | `条件分支` · `计数循环` · `条件循环` · `等待条件` · `跳转` · `序列检测` · `状态机` |
| 宏脚本块（script_block） | 2 | `调用宏（同步）` · `调用宏（异步）` |
| 屏幕检测（detection） | 4 | `颜色检测` · `OCR识别` · `图像匹配` · `屏幕状态` |
| 持续监视（monitor） | 3 | `颜色监视` · `OCR监视` · `定时器` |
| 高频预设组合（preset） | 3 | `点击坐标` · `找图点击` · `读取数字文本` |
| 变量读写与处理（variable） | 5 | `设置变量` · `数学运算` · `比较` · `字符串操作` · `类型转换` |
| 常量与运算工具（utility） | 11 | `数字常量` · `字符串常量` · `布尔常量` · `数学运算` · `数学函数` · `逻辑运算` · `数值比较` · `字符串操作` · `条件选择` · `延迟` · `坐标书签` |
| 启动器插件联动（plugin） | 1 | `调用启动器插件` |

## 流程起止（flow）

| 节点名称 | 类型标识 (`type`) | 输入端口 | 输出端口 | 参数数量 |
| --- | --- | --- | --- | --- |
| **开始** | `flow/start` | 无 | `next:flow` | 0 |
| **结束** | `flow/end` | `in:flow` | 无 | 0 |

### 开始（`flow/start`）

- **输入端口**：无
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_flow_start`
- **节点参数**：该节点无额外配置参数。

### 结束（`flow/end`）

- **输入端口**：`in` (flow)
- **输出端口**：无
- **执行处理器**：`_handle_flow_end`
- **节点参数**：该节点无额外配置参数。

## 键鼠与基础动作（action）

| 节点名称 | 类型标识 (`type`) | 输入端口 | 输出端口 | 参数数量 |
| --- | --- | --- | --- | --- |
| **鼠标点击** | `action/mouse_click` | `in:flow` | `next:flow` | 10 |
| **按键动作** | `action/key_action` | `in:flow` | `next:flow` | 3 |
| **鼠标滚轮** | `action/mouse_scroll` | `in:flow` | `next:flow` | 2 |
| **文本输入** | `action/text_input` | `in:flow` | `next:flow` | 3 |
| **等待** | `action/wait` | `in:flow` | `next:flow` | 1 |
| **鼠标移动** | `action/mouse_move` | `in:flow` | `next:flow` | 6 |
| **相对位移** | `action/mouse_move_rel` | `in:flow` | `next:flow` | 3 |
| **鼠标按键（原地）** | `action/mouse_button` | `in:flow` | `next:flow` | 4 |

### 鼠标点击（`action/mouse_click`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_mouse_click`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `mode` | `string` | `"screen"` | 枚举: `screen` / `window` / `relative` | 坐标模式 |
| `x` | `number` | `0` | — | X坐标 |
| `y` | `number` | `0` | — | Y坐标 |
| `hwnd_var` | `string` | `""` | — | 窗口句柄变量名 |
| `button` | `string` | `"left"` | 枚举: `left` / `right` / `middle` | 鼠标按键 |
| `click_type` | `string` | `"click"` | 枚举: `click` / `dblclick` / `press` / `release` / `long_press` | 点击类型 |
| `hold_time` | `number` | `0` | — | 长按持续时间（ms） |
| `move_duration` | `number` | `0` | — | 移动到目标坐标的耗时（ms） |
| `before_delay` | `number` | `0` | — | 点击前额外等待（ms） |
| `after_delay` | `number` | `0` | — | 点击后额外等待（ms） |

### 按键动作（`action/key_action`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_key_action`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `action` | `string` | `"press"` | 枚举: `press` / `release` / `type` | 动作类型 |
| `key` | `string` | `""` | — | 按键名 |
| `delay` | `number` | `0` | — | 动作后延迟（ms） |

### 鼠标滚轮（`action/mouse_scroll`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_mouse_scroll`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `delta` | `number` | `120` | — | 滚动量（正值向上） |
| `delay` | `number` | `0` | — | 动作后延迟（ms） |

### 文本输入（`action/text_input`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_text_input`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `text` | `string` | `""` | — | 要输入的文本 |
| `interval` | `number` | `50` | — | 字符间间隔（ms） |
| `before_delay` | `number` | `0` | — | 输入前等待（ms） |

### 等待（`action/wait`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_wait`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `duration` | `number` | `1000` | — | 等待时长（ms） |

### 鼠标移动（`action/mouse_move`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_mouse_move`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `mode` | `string` | `"screen"` | 枚举: `screen` / `window` / `relative` | 坐标模式 |
| `x` | `number` | `0` | — | 目标X坐标 |
| `y` | `number` | `0` | — | 目标Y坐标 |
| `hwnd_var` | `string` | `""` | — | 窗口句柄变量名 |
| `duration` | `number` | `200` | — | 移动耗时（ms） |
| `easing` | `string` | `"ease_in_out"` | 枚举: `linear` / `ease_in_out` / `ease_in` / `ease_out` | 缓动函数 |

### 相对位移（`action/mouse_move_rel`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_mouse_move_rel`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `dx` | `number` | `100` | — | 水平偏移（像素） |
| `dy` | `number` | `0` | — | 垂直偏移（像素） |
| `duration` | `number` | `200` | — | 移动耗时（ms） |

### 鼠标按键（原地）（`action/mouse_button`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_mouse_button`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `button` | `string` | `"left"` | 枚举: `left` / `right` / `middle` | 鼠标按键 |
| `click_type` | `string` | `"click"` | 枚举: `click` / `dblclick` / `press` / `release` / `long_press` | 点击类型 |
| `hold_time` | `number` | `0` | — | 长按持续时间（ms） |
| `delay` | `number` | `0` | — | 动作后延迟（ms） |

## 控制流与状态机（control）

| 节点名称 | 类型标识 (`type`) | 输入端口 | 输出端口 | 参数数量 |
| --- | --- | --- | --- | --- |
| **条件分支** | `control/if_else` | `in:flow`, `cond:data_bool` | `true:flow`, `false:flow` | 2 |
| **计数循环** | `control/loop_count` | `in:flow` | `body:flow`, `next:flow` | 2 |
| **条件循环** | `control/loop_while` | `in:flow`, `cond:data_bool` | `body:flow`, `next:flow` | 2 |
| **等待条件** | `control/wait_cond` | `in:flow`, `cond:data_bool` | `met:flow`, `timeout:flow` | 2 |
| **跳转** | `control/goto` | `in:flow` | 无 | 1 |
| **序列检测** | `control/seq_check` | `in:flow` | `pass:flow`, `fail:flow` | 3 |
| **状态机** | `control/state_machine` | `in:flow` | `done:flow` | 2 |

### 条件分支（`control/if_else`）

- **输入端口**：`in` (flow)、`cond` (data_bool)
- **输出端口**：`true` (flow)、`false` (flow)
- **执行处理器**：`_handle_if_else`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `logic` | `string` | `"AND"` | 枚举: `AND` / `OR` / `NOT` | 逻辑组合 |
| `fallback` | `string` | `"false"` | 枚举: `true` / `false` | 无data连接时默认走向 |

### 计数循环（`control/loop_count`）

- **输入端口**：`in` (flow)
- **输出端口**：`body` (flow)、`next` (flow)
- **执行处理器**：`_handle_loop_count`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `count` | `number` | `1` | — | 循环次数 |
| `counter_var` | `string` | `""` | — | 循环计数器变量名 |

### 条件循环（`control/loop_while`）

- **输入端口**：`in` (flow)、`cond` (data_bool)
- **输出端口**：`body` (flow)、`next` (flow)
- **执行处理器**：`_handle_loop_while`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `max_iterations` | `number` | `10000` | — | 最大迭代次数 |
| `check_at` | `string` | `"start"` | 枚举: `start` / `end` | 检查时机 |

### 等待条件（`control/wait_cond`）

- **输入端口**：`in` (flow)、`cond` (data_bool)
- **输出端口**：`met` (flow)、`timeout` (flow)
- **执行处理器**：`_handle_wait_cond`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `timeout` | `number` | `10000` | — | 超时（ms） |
| `interval` | `number` | `100` | — | 检查间隔（ms） |

### 跳转（`control/goto`）

- **输入端口**：`in` (flow)
- **输出端口**：无
- **执行处理器**：`_handle_goto`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `target_node_id` | `string` | `""` | — | 目标节点ID |

### 序列检测（`control/seq_check`）

- **输入端口**：`in` (flow)
- **输出端口**：`pass` (flow)、`fail` (flow)
- **执行处理器**：`_handle_seq_check`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `steps` | `string` | `""` | — | 步骤描述 |
| `retry` | `boolean` | `true` | — | 失败后重试 |
| `max_retries` | `number` | `100` | — | 最大重试次数 |

### 状态机（`control/state_machine`）

- **输入端口**：`in` (flow)
- **输出端口**：`done` (flow)
- **执行处理器**：`_handle_state_machine`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `states` | `string` | `""` | — | 状态列表 |
| `fail_state` | `string` | `""` | — | 失败回退状态名 |

## 宏脚本块（script_block）

| 节点名称 | 类型标识 (`type`) | 输入端口 | 输出端口 | 参数数量 |
| --- | --- | --- | --- | --- |
| **调用宏（同步）** | `script_block/call_script_sync` | `in:flow` | `next:flow` | 4 |
| **调用宏（异步）** | `script_block/call_script_async` | `in:flow` | `next:flow`, `completed:flow`, `interrupted:flow` | 4 |

### 调用宏（同步）（`script_block/call_script_sync`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_call_script_sync`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `path` | `string` | `""` | 格式: `path` | 旧JSON宏文件路径 |
| `speed_factor` | `number` | `1` | — | 倍速 |
| `timeline_mode` | `string` | `"absolute"` | 枚举: `absolute` / `relative_compensated` | 时间线模式 |
| `random_delay` | `boolean` | `false` | — | 是否启用随机延迟修正 |

### 调用宏（异步）（`script_block/call_script_async`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)、`completed` (flow)、`interrupted` (flow)
- **执行处理器**：`_handle_call_script_async`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `path` | `string` | `""` | 格式: `path` | 旧JSON宏文件路径 |
| `speed_factor` | `number` | `1` | — | 倍速 |
| `timeline_mode` | `string` | `"absolute"` | 枚举: `absolute` / `relative_compensated` | 时间线模式 |
| `random_delay` | `boolean` | `false` | — | 是否启用随机延迟修正 |

## 屏幕检测（detection）

| 节点名称 | 类型标识 (`type`) | 输入端口 | 输出端口 | 参数数量 |
| --- | --- | --- | --- | --- |
| **颜色检测** | `detection/check_color` | `in:flow` | `match:flow`, `no:flow`, `result:data_bool`, `color:string` | 9 |
| **OCR识别** | `detection/check_ocr` | `in:flow` | `match:flow`, `no:flow`, `result:data_bool`, `text:string`, `number:number` | 11 |
| **图像匹配** | `detection/check_image` | `in:flow` | `match:flow`, `no:flow`, `result:data_bool`, `match_x:number`, `match_y:number` | 8 |
| **屏幕状态** | `detection/check_screen` | `in:flow` | `match:flow`, `no:flow`, `result:data_bool` | 3 |

### 颜色检测（`detection/check_color`）

- **输入端口**：`in` (flow)
- **输出端口**：`match` (flow)、`no` (flow)、`result` (data_bool)、`color` (string)
- **执行处理器**：`_handle_check_color`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `mode` | `string` | `"screen"` | 枚举: `screen` / `window` / `relative` | 坐标模式 |
| `rect` | `array` | `[0,0,10,10]` | 格式: `region` | 检测区域[x,y,w,h]。相对窗口时：四个值都在 0 到 1（含）则按客户区比例计算，因此 [0,0,1,1] 表示整个窗口；只要有一个值大于 1，则全部按像素。 |
| `hwnd_var` | `string` | `""` | — | 窗口句柄变量名 |
| `target_color` | `string` | `"#FF0000"` | 格式: `color` | 目标颜色 |
| `tolerance` | `number` | `10` | — | 容差(0-255) |
| `check_mode` | `string` | `"contain"` | 枚举: `exact` / `contain` / `change` | contain=区域内是否包含目标色；exact=区域内全部像素都匹配；change=区域画面变化 |
| `sample_mode` | `string` | `"center"` | 枚举: `center` / `mean` / `max_diff` / `closest` | contain 时扫描整个区域判断是否包含目标色（center 与 max_diff 相同，取最小色差的像素）；mean=用区域平均色比较。max_diff 是历史名称，也可用 closest。 |
| `change_threshold` | `number` | `10` | 显示条件: `check_mode=change` | 变化检测阈值 |
| `store_var` | `string` | `""` | — | 存储检测到的实际颜色值 |

### OCR识别（`detection/check_ocr`）

- **输入端口**：`in` (flow)
- **输出端口**：`match` (flow)、`no` (flow)、`result` (data_bool)、`text` (string)、`number` (number)
- **执行处理器**：`_handle_check_ocr`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `mode` | `string` | `"screen"` | 枚举: `screen` / `window` / `relative` | 坐标模式 |
| `rect` | `array` | `[0,0,100,30]` | 格式: `region` | 检测区域[x,y,w,h]。相对窗口时：四个值都在 0 到 1（含）则按客户区比例计算，因此 [0,0,1,1] 表示整个窗口；只要有一个值大于 1，则全部按像素。 |
| `hwnd_var` | `string` | `""` | — | 窗口句柄变量名 |
| `match_text` | `string` | `""` | — | 匹配文本 |
| `match_mode` | `string` | `"contain"` | 枚举: `contain` / `exact` / `regex` / `number_gt` / `number_lt` / `number_eq` | 匹配模式 |
| `match_number` | `number` | `0` | 显示条件: `match_mode=number_gt,number_lt,number_eq` | 比较数值 |
| `engine` | `string` | `"winrt"` | 枚举: `winrt` / `rapidocr` | 实际使用 Windows 系统 OCR（WinRT）。rapidocr 为旧值别名，同样走系统 OCR。 |
| `cache_strategy` | `string` | `"time_interval"` | 枚举: `frame_diff` / `time_interval` / `disabled` | 缓存策略 |
| `cache_interval_ms` | `number` | `100` | 显示条件: `cache_strategy=time_interval` | 缓存间隔（ms） |
| `store_var` | `string` | `""` | — | 存储识别到的原始文本 |
| `store_number` | `string` | `""` | — | 存储提取的数字值 |

### 图像匹配（`detection/check_image`）

- **输入端口**：`in` (flow)
- **输出端口**：`match` (flow)、`no` (flow)、`result` (data_bool)、`match_x` (number)、`match_y` (number)
- **执行处理器**：`_handle_check_image`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `mode` | `string` | `"screen"` | 枚举: `screen` / `window` / `relative` | 坐标模式 |
| `rect` | `array` | `[0,0,0,0]` | 格式: `region` | 搜索区域[x,y,w,h], 0=全屏。相对窗口时：四个值都在 0 到 1（含）则按客户区比例计算，因此 [0,0,1,1] 表示整个窗口；只要有一个值大于 1，则全部按像素。 |
| `hwnd_var` | `string` | `""` | — | 窗口句柄变量名 |
| `template_path` | `string` | `""` | 格式: `path` | 模板图片路径 |
| `threshold` | `number` | `0.8` | — | 匹配阈值(0-1) |
| `method` | `string` | `"tm_ccoeff_normed"` | 枚举: `tm_ccoeff_normed` / `tm_ccorr_normed` / `tm_sqdiff_normed` | 匹配方法 |
| `multi_match` | `boolean` | `false` | — | 是否匹配多个结果（最多 10 个） |
| `store_var` | `string` | `""` | — | 存储匹配位置变量名 |

### 屏幕状态（`detection/check_screen`）

- **输入端口**：`in` (flow)
- **输出端口**：`match` (flow)、`no` (flow)、`result` (data_bool)
- **执行处理器**：`_handle_check_screen`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `state` | `string` | `"black"` | 枚举: `black` / `bright` / `frozen` | 检测状态 |
| `threshold` | `number` | `30` | — | 亮度阈值(0-255) |
| `region` | `array` | `[0,0,0,0]` | 格式: `region` | 检测区域，0=全屏 |

## 持续监视（monitor）

| 节点名称 | 类型标识 (`type`) | 输入端口 | 输出端口 | 参数数量 |
| --- | --- | --- | --- | --- |
| **颜色监视** | `monitor/monitor_color` | 无 | `trigger:flow`, `timeout:flow` | 11 |
| **OCR监视** | `monitor/monitor_ocr` | 无 | `trigger:flow`, `timeout:flow` | 14 |
| **定时器** | `monitor/monitor_timer` | 无 | `trigger:flow` | 3 |

### 颜色监视（`monitor/monitor_color`）

- **输入端口**：无
- **输出端口**：`trigger` (flow)、`timeout` (flow)
- **执行处理器**：`_handle_monitor_node`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `mode` | `string` | `"screen"` | 枚举: `screen` / `window` / `relative` | 坐标模式 |
| `rect` | `array` | `[0,0,10,10]` | 格式: `region` | 检测区域[x,y,w,h]。相对窗口时：四个值都在 0 到 1（含）则按客户区比例计算，因此 [0,0,1,1] 表示整个窗口；只要有一个值大于 1，则全部按像素。 |
| `hwnd_var` | `string` | `""` | — | 窗口句柄变量名 |
| `target_color` | `string` | `"#FF0000"` | 格式: `color` | 目标颜色 |
| `tolerance` | `number` | `10` | — | 容差(0-255) |
| `interval` | `number` | `100` | — | 检测间隔（ms） |
| `timeout` | `number` | `0` | — | 超时（ms, 0=无限） |
| `trigger_mode` | `string` | `"appear"` | 枚举: `appear` / `disappear` / `change` | 触发模式 |
| `on_trigger` | `string` | `"branch"` | 枚举: `branch` / `stop_all` / `stop_task` / `pause_task` | 触发行为 |
| `target_task` | `string` | `""` | 显示条件: `on_trigger=stop_task,pause_task` | 目标任务ID |
| `auto_stop` | `boolean` | `true` | — | 触发后是否自动停止此监视器 |

### OCR监视（`monitor/monitor_ocr`）

- **输入端口**：无
- **输出端口**：`trigger` (flow)、`timeout` (flow)
- **执行处理器**：`_handle_monitor_node`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `mode` | `string` | `"screen"` | 枚举: `screen` / `window` / `relative` | 坐标模式 |
| `rect` | `array` | `[0,0,100,30]` | 格式: `region` | 检测区域[x,y,w,h]。相对窗口时：四个值都在 0 到 1（含）则按客户区比例计算，因此 [0,0,1,1] 表示整个窗口；只要有一个值大于 1，则全部按像素。 |
| `hwnd_var` | `string` | `""` | — | 窗口句柄变量名 |
| `match_text` | `string` | `""` | — | 匹配文本 |
| `match_mode` | `string` | `"contain"` | 枚举: `contain` / `exact` / `regex` / `number_gt` / `number_lt` / `number_eq` | 匹配模式 |
| `match_number` | `number` | `0` | 显示条件: `match_mode=number_gt,number_lt,number_eq` | 比较数值 |
| `engine` | `string` | `"winrt"` | 枚举: `winrt` / `rapidocr` | 实际使用 Windows 系统 OCR（WinRT）。rapidocr 为旧值别名，同样走系统 OCR。 |
| `interval` | `number` | `200` | — | 检测间隔（ms） |
| `timeout` | `number` | `0` | — | 超时（ms, 0=无限） |
| `on_trigger` | `string` | `"branch"` | 枚举: `branch` / `stop_all` / `stop_task` / `pause_task` | 触发行为 |
| `target_task` | `string` | `""` | 显示条件: `on_trigger=stop_task,pause_task` | 目标任务ID |
| `auto_stop` | `boolean` | `true` | — | 触发后是否自动停止此监视器 |
| `store_var` | `string` | `""` | — | 存储识别到的原始文本 |
| `store_number` | `string` | `""` | — | 存储提取的数字值 |

### 定时器（`monitor/monitor_timer`）

- **输入端口**：无
- **输出端口**：`trigger` (flow)
- **执行处理器**：`_handle_monitor_node`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `interval` | `number` | `1000` | — | 触发间隔（ms） |
| `repeat_count` | `number` | `0` | — | 重复次数（0=无限） |
| `on_trigger` | `string` | `"branch"` | 枚举: `branch` / `stop_all` / `stop_task` / `pause_task` | 触发行为 |

## 高频预设组合（preset）

| 节点名称 | 类型标识 (`type`) | 输入端口 | 输出端口 | 参数数量 |
| --- | --- | --- | --- | --- |
| **点击坐标** | `preset/preset_click` | `in:flow` | `next:flow` | 6 |
| **找图点击** | `preset/preset_find_click` | `in:flow` | `found:flow`, `not_found:flow` | 6 |
| **读取数字文本** | `preset/preset_read_text` | `in:flow` | `next:flow` | 6 |

### 点击坐标（`preset/preset_click`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_preset_click`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `mode` | `string` | `"screen"` | 枚举: `screen` / `window` / `relative` | 坐标模式 |
| `x` | `number` | `960` | — | X坐标 |
| `y` | `number` | `540` | — | Y坐标 |
| `hwnd_var` | `string` | `""` | — | 窗口句柄变量名 |
| `button` | `string` | `"left"` | 枚举: `left` / `right` | 鼠标按键 |
| `move_duration` | `number` | `150` | — | 移动耗时（ms） |

### 找图点击（`preset/preset_find_click`）

- **输入端口**：`in` (flow)
- **输出端口**：`found` (flow)、`not_found` (flow)
- **执行处理器**：`_handle_preset_find_click`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `mode` | `string` | `"screen"` | 枚举: `screen` / `window` / `relative` | 坐标模式 |
| `rect` | `array` | `[0,0,0,0]` | 格式: `region` | 搜索区域，0=全屏。相对窗口时：四个值都在 0 到 1（含）则按客户区比例计算，因此 [0,0,1,1] 表示整个窗口；只要有一个值大于 1，则全部按像素。 |
| `hwnd_var` | `string` | `""` | — | 窗口句柄变量名 |
| `template_path` | `string` | `""` | 格式: `path` | 模板图片路径 |
| `threshold` | `number` | `0.8` | — | 匹配阈值(0-1) |
| `button` | `string` | `"left"` | 枚举: `left` / `right` | 鼠标按键 |

### 读取数字文本（`preset/preset_read_text`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_preset_read_text`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `mode` | `string` | `"screen"` | 枚举: `screen` / `window` / `relative` | 坐标模式 |
| `rect` | `array` | `[0,0,100,30]` | 格式: `region` | 检测区域[x,y,w,h]。相对窗口时：四个值都在 0 到 1（含）则按客户区比例计算，因此 [0,0,1,1] 表示整个窗口；只要有一个值大于 1，则全部按像素。 |
| `hwnd_var` | `string` | `""` | — | 窗口句柄变量名 |
| `read_mode` | `string` | `"all"` | 枚举: `all` / `number` / `text` | 读取模式 |
| `engine` | `string` | `"winrt"` | 枚举: `winrt` / `rapidocr` | 实际使用 Windows 系统 OCR（WinRT）。rapidocr 为旧值别名，同样走系统 OCR。 |
| `store_var` | `string` | `""` | — | 存入变量名 |

## 变量读写与处理（variable）

| 节点名称 | 类型标识 (`type`) | 输入端口 | 输出端口 | 参数数量 |
| --- | --- | --- | --- | --- |
| **设置变量** | `variable/var_set` | `in:flow` | `next:flow` | 4 |
| **数学运算** | `variable/var_math` | `in:flow`, `A:number`, `B:number` | `next:flow`, `result:number` | 4 |
| **比较** | `variable/var_compare` | `in:flow`, `A:number`, `B:number` | `next:flow`, `result:data_bool` | 3 |
| **字符串操作** | `variable/var_string` | `in:flow`, `str:string` | `next:flow`, `result:string` | 4 |
| **类型转换** | `variable/var_convert` | `in:flow`, `val:any` | `next:flow`, `result:any` | 3 |

### 设置变量（`variable/var_set`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_var_set`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `vars_json` | `string` | `"[]"` | — | 变量列表JSON |
| `name` | `string` | `""` | — | 变量名（单变量模式） |
| `value` | `string` | `""` | — | 变量值(支持${var}引用) |
| `var_type` | `string` | `"string"` | 枚举: `number` / `string` / `boolean` | 变量类型（单变量模式） |

### 数学运算（`variable/var_math`）

- **输入端口**：`in` (flow)、`A` (number)、`B` (number)
- **输出端口**：`next` (flow)、`result` (number)
- **执行处理器**：`_handle_var_math`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `op` | `string` | `"add"` | 枚举: `add` / `sub` / `mul` / `div` / `mod` / `min` / `max` / `abs` / `round` | 运算类型 |
| `a` | `string` | `"0"` | — | 操作数A(支持${var}) |
| `b` | `string` | `"0"` | — | 操作数B(支持${var}) |
| `store_var` | `string` | `""` | — | 存储结果变量名 |

### 比较（`variable/var_compare`）

- **输入端口**：`in` (flow)、`A` (number)、`B` (number)
- **输出端口**：`next` (flow)、`result` (data_bool)
- **执行处理器**：`_handle_var_compare`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `op` | `string` | `"gt"` | 枚举: `eq` / `ne` / `gt` / `lt` / `ge` / `le` | 比较运算 |
| `a` | `string` | `"0"` | — | 操作数A(支持${var}) |
| `b` | `string` | `"0"` | — | 操作数B(支持${var}) |

### 字符串操作（`variable/var_string`）

- **输入端口**：`in` (flow)、`str` (string)
- **输出端口**：`next` (flow)、`result` (string)
- **执行处理器**：`_handle_var_string`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `op` | `string` | `"concat"` | 枚举: `concat` / `substr` / `replace` / `split` / `regex_extract` | 操作类型 |
| `a` | `string` | `""` | — | 字符串A(支持${var}) |
| `b` | `string` | `""` | — | 字符串B(支持${var}) |
| `store_var` | `string` | `""` | — | 存储结果变量名 |

### 类型转换（`variable/var_convert`）

- **输入端口**：`in` (flow)、`val` (any)
- **输出端口**：`next` (flow)、`result` (any)
- **执行处理器**：`_handle_var_convert`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `to_type` | `string` | `"number"` | 枚举: `number` / `string` / `boolean` | 目标类型 |
| `input_var` | `string` | `""` | — | 输入变量名 |
| `store_var` | `string` | `""` | — | 存储结果变量名 |

## 常量与运算工具（utility）

| 节点名称 | 类型标识 (`type`) | 输入端口 | 输出端口 | 参数数量 |
| --- | --- | --- | --- | --- |
| **数字常量** | `utility/const_number` | 无 | `value:number` | 1 |
| **字符串常量** | `utility/const_string` | 无 | `value:string` | 1 |
| **布尔常量** | `utility/const_bool` | 无 | `value:boolean` | 1 |
| **数学运算** | `utility/math_op` | `A:number`, `B:number` | `result:number` | 3 |
| **数学函数** | `utility/math_func` | `x:number` | `result:number` | 2 |
| **逻辑运算** | `utility/logic_op` | `A:boolean`, `B:boolean` | `result:boolean` | 3 |
| **数值比较** | `utility/compare` | `A:number`, `B:number` | `result:boolean` | 3 |
| **字符串操作** | `utility/string_op` | `str:string` | `result:string` | 5 |
| **条件选择** | `utility/condition` | `cond:boolean`, `if_true:any`, `if_false:any` | `result:any` | 3 |
| **延迟** | `utility/delay` | `in:flow` | `next:flow` | 1 |
| **坐标书签** | `utility/bookmark` | 无 | `x:number`, `y:number`, `w:number`, `h:number` | 8 |

### 数字常量（`utility/const_number`）

- **输入端口**：无
- **输出端口**：`value` (number)
- **执行处理器**：`_handle_const_number`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `value` | `number` | `0` | — | 常量值 |

### 字符串常量（`utility/const_string`）

- **输入端口**：无
- **输出端口**：`value` (string)
- **执行处理器**：`_handle_const_string`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `value` | `string` | `""` | — | 常量字符串 |

### 布尔常量（`utility/const_bool`）

- **输入端口**：无
- **输出端口**：`value` (boolean)
- **执行处理器**：`_handle_const_bool`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `value` | `bool` | `true` | — | 布尔值 |

### 数学运算（`utility/math_op`）

- **输入端口**：`A` (number)、`B` (number)
- **输出端口**：`result` (number)
- **执行处理器**：`_handle_math_op`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `op` | `string` | `"add"` | 枚举: `add` / `sub` / `mul` / `div` / `mod` / `pow` / `min` / `max` | 运算符 |
| `a` | `number` | `0` | — | 输入A |
| `b` | `number` | `0` | — | 输入B |

### 数学函数（`utility/math_func`）

- **输入端口**：`x` (number)
- **输出端口**：`result` (number)
- **执行处理器**：`_handle_math_func`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `func` | `string` | `"abs"` | 枚举: `abs` / `round` / `floor` / `ceil` / `sqrt` / `sin` / `cos` / `log` / `negate` | 函数 |
| `x` | `number` | `0` | — | 输入值 |

### 逻辑运算（`utility/logic_op`）

- **输入端口**：`A` (boolean)、`B` (boolean)
- **输出端口**：`result` (boolean)
- **执行处理器**：`_handle_logic_op`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `op` | `string` | `"and"` | 枚举: `and` / `or` / `xor` / `not` / `nand` / `nor` | 逻辑运算 |
| `a` | `bool` | `true` | — | 输入A |
| `b` | `bool` | `true` | — | 输入B |

### 数值比较（`utility/compare`）

- **输入端口**：`A` (number)、`B` (number)
- **输出端口**：`result` (boolean)
- **执行处理器**：`_handle_compare`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `op` | `string` | `"gt"` | 枚举: `eq` / `ne` / `gt` / `lt` / `ge` / `le` | 比较运算符 |
| `a` | `number` | `0` | — | 输入A |
| `b` | `number` | `0` | — | 输入B |

### 字符串操作（`utility/string_op`）

- **输入端口**：`str` (string)
- **输出端口**：`result` (string)
- **执行处理器**：`_handle_string_op`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `op` | `string` | `"concat"` | 枚举: `concat` / `replace` / `upper` / `lower` / `trim` / `substring` / `split_index` | 操作类型 |
| `input_str` | `string` | `""` | — | 输入字符串 |
| `param_a` | `string` | `""` | — | 参数A |
| `param_b` | `string` | `""` | — | 参数B |
| `param_c` | `string` | `""` | — | 参数C |

### 条件选择（`utility/condition`）

- **输入端口**：`cond` (boolean)、`if_true` (any)、`if_false` (any)
- **输出端口**：`result` (any)
- **执行处理器**：`_handle_condition`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `cond_var` | `string` | `""` | — | 条件变量名 |
| `true_val` | `string` | `""` | — | 为真时的值 |
| `false_val` | `string` | `""` | — | 为假时的值 |

### 延迟（`utility/delay`）

- **输入端口**：`in` (flow)
- **输出端口**：`next` (flow)
- **执行处理器**：`_handle_utility_delay`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `ms` | `number` | `1000` | — | 延迟时间（ms） |

### 坐标书签（`utility/bookmark`）

- **输入端口**：无
- **输出端口**：`x` (number)、`y` (number)、`w` (number)、`h` (number)
- **执行处理器**：`_handle_bookmark`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `name` | `string` | `""` | — | 书签名称 |
| `mode` | `enum` | `"screen"` | 枚举: `screen` / `window` / `relative` | 坐标模式 |
| `x` | `number` | `0` | — | X坐标 |
| `y` | `number` | `0` | — | Y坐标 |
| `w` | `number` | `0` | — | 宽度 |
| `h` | `number` | `0` | — | 高度 |
| `hwnd_var` | `string` | `""` | — | 窗口句柄变量 |
| `remark` | `string` | `""` | — | 备注 |

## 启动器插件联动（plugin）

| 节点名称 | 类型标识 (`type`) | 输入端口 | 输出端口 | 参数数量 |
| --- | --- | --- | --- | --- |
| **调用启动器插件** | `plugin/launcher_plugin` | `in:flow`, `value:any` | `next:flow`, `failed:flow`, `result:data_bool`, `enabled:data_bool`, `value:any`, `error:data_string` | 4 |

### 调用启动器插件（`plugin/launcher_plugin`）

- **输入端口**：`in` (flow)、`value` (any)
- **输出端口**：`next` (flow)、`failed` (flow)、`result` (data_bool)、`enabled` (data_bool)、`value` (any)、`error` (data_string)
- **执行处理器**：`_handle_launcher_plugin`

| 参数键 | 类型 | 默认值 | 可选值 / 条件 | 说明 |
| --- | --- | --- | --- | --- |
| `operation` | `string` | `"read"` | 枚举: `read` / `write` / `hotkey` | 插件操作 |
| `plugin_id` | `string` | `""` | 格式: `launcher_plugin` | **启动器插件**：启动器插件（填写目录查询返回的 ID） |
| `field` | `string` | `""` | 格式: `launcher_plugin_field` | **配置项**：插件配置项 ID（读取时留空返回状态） |
| `value` | `string` | `""` | 支持变量/数据线引用；显示条件: `operation=write` | 写入值（可接数据线） |
