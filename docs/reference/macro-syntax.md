# 宏格式与多品牌导入参考

SuperFaye Launcher 的宏文件采用直观的 **二维 JSON 数组** 格式，并内置多格式自动检测与反向编译器（`src/macro_io/brands.rs` 与 `src/macro_io/reverse.rs`），支持将老宏一键导入为可编辑动作行或节点自动化图。

## 1. 原生 JSON 宏行格式

所有本地宏文件均存放在 `宏/` 目录下（支持多级子文件夹），根节点为 JSON 数组，并且 **原生支持 `//` 单行/行尾注释与尾部逗号**（解析器 `parse_macro_text` 会将 `//` 注释自动保留为 `["note", "..."]` 行，不丢弃注释语义）。

### 完整示例

```json
[
  // 前置动作与切帧率示例
  ["fps", 131, "plugin"],
  ["kd", "w", 0],
  ["wait", 180],
  ["view", [120, -30], 250],
  ["ku", "w", 20],
  ["md", "left", 0],
  ["mu", "left", 40],
  ["scroll", -3, 20],
  ["loop", 3, [
    ["kd", "e", 0],
    ["ku", "e", 0],
    ["wait", 100]
  ]],
  ["group", "收尾段", [
    ["move_to", [960, 540], 120]
  ]],
  ["import", "宏/预设宏/前置动作.json"],
  ["fps", "restore", "plugin"],
  ["note", "备注文字会保留在编辑器中"]
]
```

### 指令完整参考表

| 指令 | 语法形式 | 参数含义与取值 |
| --- | --- | --- |
| `kd` | `["kd", key, delay_ms]` | **按下键盘键**：`key` 为标准键名或别名（见 [键位名称与扫描码](keys.md)），`delay_ms` 为执行完本动作后的延时（毫秒） |
| `ku` | `["ku", key, delay_ms]` | **松开键盘键**：参数同 `kd`；连续的 `["kd", k, 0]` + `["ku", k, 0]` 会由编译器自动处理点击时序 |
| `md` | `["md", button, delay_ms]` | **按下鼠标键**：`button` 支持 `left` / `right` / `middle` / `x1` / `x2` |
| `mu` | `["mu", button, delay_ms]` | **松开鼠标键**：参数同 `md` |
| `wait` | `["wait", ms]` | **等待**：精确等待指定毫秒数（受全局倍速与时间线补偿策略控制） |
| `view` | `["view", [dx, dy], dur_ms]` | **相对视角位移**：在 `dur_ms` 毫秒内平滑拆步注入总计 `(dx, dy)` 的相对鼠标移动量（用于 3D 游戏转视角） |
| `move_to` | `["move_to", [x, y], dur_ms]` | **绝对坐标移动**：移动指针到屏幕 `(x, y)` 坐标；`dur_ms > 0` 时做平滑插值移动 |
| `scroll` | `["scroll", delta, delay_ms]` | **鼠标滚轮**：正数向上滚、负数向下滚（通常 `±1` 代表 1 个标准滚轮刻度 `120`） |
| `fps` | `["fps", value, target]` | **动态帧率切换**：`value` 支持 `1–10000` 整数、`0`/`"off"`（关闭限制）或 `"restore"`（恢复宏启动前快照）；`target` 可选 `"plugin"`（插件帧率）、`"logic"`（逻辑帧率）或 `"both"`（两者） |
| `loop` | `["loop", count, rows]` | **局部循环**：将内嵌宏行数组 `rows` 重复执行 `count` 次（`0` 表示跳过） |
| `group` | `["group", name, rows]` | **折叠分组**：在宏工作台将 `rows` 收纳为名为 `name` 的可折叠分组（执行期透明展开，亦可在组库复用） |
| `import` | `["import", rel_path]` | **嵌套引用子宏**：仅允许引用 `宏/` 目录内的合法相对路径（编译器会检测循环引用与路径逃逸） |
| `note` | `["note", text]` | **注释说明**：仅用于编辑器展示与保留上下文语义，执行时跳过、不消耗时间 |

## 2. X-Mouse Button Control（XMBC）语法导入

在 **绑定与方案 → 粘文本** 或 **节点自动化** 导入宏文本时，粘贴 `{TAG}` 格式的 XMBC 宏串即可自动检测并拆解为标准动作行或节点流程图：

```text
{LMB}{WAITMS:300}{LMB}
{CTRL}c{WAITMS:80}{CTRL}v
{PRESS}w{WAITMS:500}{RELEASE}w
```

### 支持识别的 XMBC 标签分组

| 分组 | 支持标签 |
| --- | --- |
| **鼠标按键** | `LMB`、`RMB`、`MMB`、`MB4`、`MB5`、`XMB1`、`XMB2` |
| **滚轮** | `MWUP`、`MWDN` |
| **修饰键** | `CTRL`、`ALT`、`SHIFT`、`WIN` |
| **时序等待** | `WAIT`、`WAITMS`、`HOLD`、`HOLDMS` |
| **键码与字符** | `VKC`、`SC`、`SCE` 及常见可打印键盘字符 |
| **按住/释放控制** | `PRESS`、`RELEASE`、`CLEAR` |
| **窗口 / 剪贴板 / 光标** | `ACTIVATE`、`ACTIVATETOP`、`POSTWM`、`SENDWM`、`CURSORBUSY`、`CURSORDEFAULT`、`CB` |
| **图层与扩展控制** | `FLUSH`、`LAYER`、`LOCKX`、`LOCKY`、`LOCKXY`、`UNLOCKX`、`UNLOCKY`、`UNLOCKXY`、`LOCKC`、`INVERTX`、`INVERTY`、`INVERTXY`、`OD`、`OR`、`OU`、`EXT`、`TILTL`、`TILTR` |

> [!NOTE]
> 当反编译到节点画布没有直接等价行为的扩展标签（如窗口消息 `POSTWM`/`SENDWM`、光标样式或 XMBC 图层锁定标签）时，反编译器不会静默丢弃，而是生成 **黄色注释节点 + 转换警告** 完整保留原宏语义。

## 3. 多品牌外设宏导入（雷蛇 & 罗技）

`detect_macro_source_kind`（位于 `src/macro_io/brands.rs`）会自动识别以下第三方外设驱动导出的宏格式，直接粘贴文本即可完成解析与转换：

| 来源格式 | 识别特征与支持元素 |
| --- | --- |
| **雷蛇 Synapse XML（`razer_xml`）** | 识别 `<MacroEvent>`、`<MacroEvents>`、`<KeyEvent>`、`<MouseEvent>`、`<MouseMovement>` 等节点，自动映射虚拟键码、扫描码、扩展键与延迟。 |
| **罗技 Lua 脚本（`logitech_lua`）** | 内置轻量 Lua AST 解析器，支持 `OnEvent`、`PressKey`、`ReleaseKey`、`PressAndReleaseKey`、`PressMouseButton`、`ReleaseMouseButton`、`PressAndReleaseMouseButton`、`MoveMouseRelative`、`MoveMouseTo`、`MoveMouseToVirtual`、`MoveMouseWheel`、`Sleep` 以及基础条件与循环展开。 |
| **罗技 LGS XML（`logitech_xml`）** | 识别 `<multikey>`、`<mousebutton>`、`<key>`、`<delay>`、`Logitech/Cassandra` 等旧版游戏软件 XML 宏结构。 |
| **罗技 G HUB JSON（`logitech_ghub_json`）** | 自动检测 G HUB JSON 结构并解析动作组件序列，映射 HID Usage / 键名与延迟片段。 |

> [!TIP]
> 导入外设高频鼠标轨迹宏后，可在 **宏工作台** 配合 [轨迹化简预设](../guide/macro-workbench.md#轨迹化简预设与自定义管线) 压缩冗余采样点，获得更整洁、可维护的动作列表。
