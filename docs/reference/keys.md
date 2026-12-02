# 键位名称与扫描码（自动同步）

> [!NOTE]
> 本页由 `scripts/sync-docs.mjs` 从 `assets/key_catalog.json` 自动生成：共收录 **156 个键盘键名入口**、**36 条别名映射**、**14 条扫描码显式覆盖**。在宏 JSON 行（`kd` / `ku`）与绑定配置中请使用标准小写键名或别名。

## 鼠标按键与触发键命名

- **宏动作 `md` / `mu`**：支持 `left`（左键）、`right`（右键）、`middle`（中键）、`x1`（侧键 1）、`x2`（侧键 2）。
- **绑定方案触发键 / 浮层键位**：鼠标事件使用 `mouse_left`、`mouse_right`、`mouse_middle`、`mouse_x1`、`mouse_x2`、`wheel_up`、`wheel_down`。

## 标准虚拟键码表（`VK_MAP`）

### 修饰键与系统键

| 键名 | 十六进制 VK | 十进制 VK | 显式扫描码覆盖 |
| --- | --- | --- | --- |
| `shift` | `0x10` | 16 | 默认 `MapVirtualKeyW` |
| `ctrl` | `0x11` | 17 | 默认 `MapVirtualKeyW` |
| `alt` | `0x12` | 18 | 默认 `MapVirtualKeyW` |
| `win` | `0x5B` | 91 | 默认 `MapVirtualKeyW` |
| `menu` | `0x5D` | 93 | 默认 `MapVirtualKeyW` |
| `shift_l` | `0xA0` | 160 | 默认 `MapVirtualKeyW` |
| `shift_r` | `0xA1` | 161 | 默认 `MapVirtualKeyW` |
| `ctrl_l` | `0xA2` | 162 | 默认 `MapVirtualKeyW` |
| `ctrl_r` | `0xA3` | 163 | 默认 `MapVirtualKeyW` |
| `alt_l` | `0xA4` | 164 | 默认 `MapVirtualKeyW` |
| `alt_r` | `0xA5` | 165 | 默认 `MapVirtualKeyW` |
| `cmd` | `0x5B` | 91 | 默认 `MapVirtualKeyW` |

### 导航与编辑控制键

| 键名 | 十六进制 VK | 十进制 VK | 显式扫描码覆盖 |
| --- | --- | --- | --- |
| `back` | `0x08` | 8 | 默认 `MapVirtualKeyW` |
| `tab` | `0x09` | 9 | 默认 `MapVirtualKeyW` |
| `enter` | `0x0D` | 13 | 默认 `MapVirtualKeyW` |
| `pause` | `0x13` | 19 | 回退为虚拟键码 `VIRTUAL_KEY` (`0`) |
| `caps_lock` | `0x14` | 20 | 默认 `MapVirtualKeyW` |
| `esc` | `0x1B` | 27 | 默认 `MapVirtualKeyW` |
| `space` | `0x20` | 32 | 默认 `MapVirtualKeyW` |
| `page_up` | `0x21` | 33 | `0xE049`（扫描码 `0x49` + 扩展键 `E0`） |
| `page_down` | `0x22` | 34 | `0xE051`（扫描码 `0x51` + 扩展键 `E0`） |
| `end` | `0x23` | 35 | `0xE04F`（扫描码 `0x4F` + 扩展键 `E0`） |
| `home` | `0x24` | 36 | `0xE047`（扫描码 `0x47` + 扩展键 `E0`） |
| `left_arrow` | `0x25` | 37 | `0xE04B`（扫描码 `0x4B` + 扩展键 `E0`） |
| `up_arrow` | `0x26` | 38 | `0xE048`（扫描码 `0x48` + 扩展键 `E0`） |
| `right_arrow` | `0x27` | 39 | `0xE04D`（扫描码 `0x4D` + 扩展键 `E0`） |
| `down_arrow` | `0x28` | 40 | `0xE050`（扫描码 `0x50` + 扩展键 `E0`） |
| `print_screen` | `0x2C` | 44 | `0xE037`（扫描码 `0x37` + 扩展键 `E0`） |
| `insert` | `0x2D` | 45 | `0xE052`（扫描码 `0x52` + 扩展键 `E0`） |
| `delete` | `0x2E` | 46 | `0xE053`（扫描码 `0x53` + 扩展键 `E0`） |
| `scroll_lock` | `0x91` | 145 | 默认 `MapVirtualKeyW` |
| `backspace` | `0x08` | 8 | 默认 `MapVirtualKeyW` |
| `return` | `0x0D` | 13 | 默认 `MapVirtualKeyW` |
| `left` | `0x25` | 37 | `0xE04B`（扫描码 `0x4B` + 扩展键 `E0`） |
| `right` | `0x27` | 39 | `0xE04D`（扫描码 `0x4D` + 扩展键 `E0`） |
| `up` | `0x26` | 38 | `0xE048`（扫描码 `0x48` + 扩展键 `E0`） |
| `down` | `0x28` | 40 | `0xE050`（扫描码 `0x50` + 扩展键 `E0`） |

### 字母键（A–Z）

| 键名 | 十六进制 VK | 十进制 VK | 显式扫描码覆盖 |
| --- | --- | --- | --- |
| `a` | `0x41` | 65 | 默认 `MapVirtualKeyW` |
| `b` | `0x42` | 66 | 默认 `MapVirtualKeyW` |
| `c` | `0x43` | 67 | 默认 `MapVirtualKeyW` |
| `d` | `0x44` | 68 | 默认 `MapVirtualKeyW` |
| `e` | `0x45` | 69 | 默认 `MapVirtualKeyW` |
| `f` | `0x46` | 70 | 默认 `MapVirtualKeyW` |
| `g` | `0x47` | 71 | 默认 `MapVirtualKeyW` |
| `h` | `0x48` | 72 | 默认 `MapVirtualKeyW` |
| `i` | `0x49` | 73 | 默认 `MapVirtualKeyW` |
| `j` | `0x4A` | 74 | 默认 `MapVirtualKeyW` |
| `k` | `0x4B` | 75 | 默认 `MapVirtualKeyW` |
| `l` | `0x4C` | 76 | 默认 `MapVirtualKeyW` |
| `m` | `0x4D` | 77 | 默认 `MapVirtualKeyW` |
| `n` | `0x4E` | 78 | 默认 `MapVirtualKeyW` |
| `o` | `0x4F` | 79 | 默认 `MapVirtualKeyW` |
| `p` | `0x50` | 80 | 默认 `MapVirtualKeyW` |
| `q` | `0x51` | 81 | 默认 `MapVirtualKeyW` |
| `r` | `0x52` | 82 | 默认 `MapVirtualKeyW` |
| `s` | `0x53` | 83 | 默认 `MapVirtualKeyW` |
| `t` | `0x54` | 84 | 默认 `MapVirtualKeyW` |
| `u` | `0x55` | 85 | 默认 `MapVirtualKeyW` |
| `v` | `0x56` | 86 | 默认 `MapVirtualKeyW` |
| `w` | `0x57` | 87 | 默认 `MapVirtualKeyW` |
| `x` | `0x58` | 88 | 默认 `MapVirtualKeyW` |
| `y` | `0x59` | 89 | 默认 `MapVirtualKeyW` |
| `z` | `0x5A` | 90 | 默认 `MapVirtualKeyW` |

### 主键盘数字（0–9）

| 键名 | 十六进制 VK | 十进制 VK | 显式扫描码覆盖 |
| --- | --- | --- | --- |
| `0` | `0x30` | 48 | 默认 `MapVirtualKeyW` |
| `1` | `0x31` | 49 | 默认 `MapVirtualKeyW` |
| `2` | `0x32` | 50 | 默认 `MapVirtualKeyW` |
| `3` | `0x33` | 51 | 默认 `MapVirtualKeyW` |
| `4` | `0x34` | 52 | 默认 `MapVirtualKeyW` |
| `5` | `0x35` | 53 | 默认 `MapVirtualKeyW` |
| `6` | `0x36` | 54 | 默认 `MapVirtualKeyW` |
| `7` | `0x37` | 55 | 默认 `MapVirtualKeyW` |
| `8` | `0x38` | 56 | 默认 `MapVirtualKeyW` |
| `9` | `0x39` | 57 | 默认 `MapVirtualKeyW` |

### 功能键（F1–F24）

| 键名 | 十六进制 VK | 十进制 VK | 显式扫描码覆盖 |
| --- | --- | --- | --- |
| `f1` | `0x70` | 112 | 默认 `MapVirtualKeyW` |
| `f2` | `0x71` | 113 | 默认 `MapVirtualKeyW` |
| `f3` | `0x72` | 114 | 默认 `MapVirtualKeyW` |
| `f4` | `0x73` | 115 | 默认 `MapVirtualKeyW` |
| `f5` | `0x74` | 116 | 默认 `MapVirtualKeyW` |
| `f6` | `0x75` | 117 | 默认 `MapVirtualKeyW` |
| `f7` | `0x76` | 118 | 默认 `MapVirtualKeyW` |
| `f8` | `0x77` | 119 | 默认 `MapVirtualKeyW` |
| `f9` | `0x78` | 120 | 默认 `MapVirtualKeyW` |
| `f10` | `0x79` | 121 | 默认 `MapVirtualKeyW` |
| `f11` | `0x7A` | 122 | 默认 `MapVirtualKeyW` |
| `f12` | `0x7B` | 123 | 默认 `MapVirtualKeyW` |
| `f13` | `0x7C` | 124 | 默认 `MapVirtualKeyW` |
| `f14` | `0x7D` | 125 | 默认 `MapVirtualKeyW` |
| `f15` | `0x7E` | 126 | 默认 `MapVirtualKeyW` |
| `f16` | `0x7F` | 127 | 默认 `MapVirtualKeyW` |
| `f17` | `0x80` | 128 | 默认 `MapVirtualKeyW` |
| `f18` | `0x81` | 129 | 默认 `MapVirtualKeyW` |
| `f19` | `0x82` | 130 | 默认 `MapVirtualKeyW` |
| `f20` | `0x83` | 131 | 默认 `MapVirtualKeyW` |
| `f21` | `0x84` | 132 | 默认 `MapVirtualKeyW` |
| `f22` | `0x85` | 133 | 默认 `MapVirtualKeyW` |
| `f23` | `0x86` | 134 | 默认 `MapVirtualKeyW` |
| `f24` | `0x87` | 135 | 默认 `MapVirtualKeyW` |

### 小键盘（Numpad）

| 键名 | 十六进制 VK | 十进制 VK | 显式扫描码覆盖 |
| --- | --- | --- | --- |
| `num_lock` | `0x90` | 144 | 默认 `MapVirtualKeyW` |
| `num_multiply` | `0x6A` | 106 | 默认 `MapVirtualKeyW` |
| `num_add` | `0x6B` | 107 | 默认 `MapVirtualKeyW` |
| `num_subtract` | `0x6D` | 109 | 默认 `MapVirtualKeyW` |
| `num_decimal` | `0x6E` | 110 | 默认 `MapVirtualKeyW` |
| `num_divide` | `0x6F` | 111 | 默认 `MapVirtualKeyW` |
| `numpad_enter` | `0x10D` | 269 | `0xE01C`（扫描码 `0x1C` + 扩展键 `E0`） |
| `numpad0` | `0x60` | 96 | 默认 `MapVirtualKeyW` |
| `numpad1` | `0x61` | 97 | 默认 `MapVirtualKeyW` |
| `numpad2` | `0x62` | 98 | 默认 `MapVirtualKeyW` |
| `numpad3` | `0x63` | 99 | 默认 `MapVirtualKeyW` |
| `numpad4` | `0x64` | 100 | 默认 `MapVirtualKeyW` |
| `numpad5` | `0x65` | 101 | 默认 `MapVirtualKeyW` |
| `numpad6` | `0x66` | 102 | 默认 `MapVirtualKeyW` |
| `numpad7` | `0x67` | 103 | 默认 `MapVirtualKeyW` |
| `numpad8` | `0x68` | 104 | 默认 `MapVirtualKeyW` |
| `numpad9` | `0x69` | 105 | 默认 `MapVirtualKeyW` |

### 标点与 OEM 符号键

| 键名 | 十六进制 VK | 十进制 VK | 显式扫描码覆盖 |
| --- | --- | --- | --- |
| `;` | `0xBA` | 186 | 默认 `MapVirtualKeyW` |
| `=` | `0xBB` | 187 | 默认 `MapVirtualKeyW` |
| `,` | `0xBC` | 188 | 默认 `MapVirtualKeyW` |
| `-` | `0xBD` | 189 | 默认 `MapVirtualKeyW` |
| `.` | `0xBE` | 190 | 默认 `MapVirtualKeyW` |
| `/` | `0xBF` | 191 | 默认 `MapVirtualKeyW` |
| ``` | `0xC0` | 192 | 默认 `MapVirtualKeyW` |
| `[` | `0xDB` | 219 | 默认 `MapVirtualKeyW` |
| `\` | `0xDC` | 220 | 默认 `MapVirtualKeyW` |
| `]` | `0xDD` | 221 | 默认 `MapVirtualKeyW` |
| `'` | `0xDE` | 222 | 默认 `MapVirtualKeyW` |

### 其他特殊键

| 键名 | 十六进制 VK | 十进制 VK | 显式扫描码覆盖 |
| --- | --- | --- | --- |
| `cancel` | `0x03` | 3 | `0xE046`（扫描码 `0x46` + 扩展键 `E0`） |
| `win_r` | `0x5C` | 92 | 默认 `MapVirtualKeyW` |
| `num0` | `0x60` | 96 | 默认 `MapVirtualKeyW` |
| `num1` | `0x61` | 97 | 默认 `MapVirtualKeyW` |
| `num2` | `0x62` | 98 | 默认 `MapVirtualKeyW` |
| `num3` | `0x63` | 99 | 默认 `MapVirtualKeyW` |
| `num4` | `0x64` | 100 | 默认 `MapVirtualKeyW` |
| `num5` | `0x65` | 101 | 默认 `MapVirtualKeyW` |
| `num6` | `0x66` | 102 | 默认 `MapVirtualKeyW` |
| `num7` | `0x67` | 103 | 默认 `MapVirtualKeyW` |
| `num8` | `0x68` | 104 | 默认 `MapVirtualKeyW` |
| `num9` | `0x69` | 105 | 默认 `MapVirtualKeyW` |
| `escape` | `0x1B` | 27 | 默认 `MapVirtualKeyW` |
| `del` | `0x2E` | 46 | `0xE053`（扫描码 `0x53` + 扩展键 `E0`） |
| `ins` | `0x2D` | 45 | `0xE052`（扫描码 `0x52` + 扩展键 `E0`） |
| `pgup` | `0x21` | 33 | `0xE049`（扫描码 `0x49` + 扩展键 `E0`） |
| `pgdn` | `0x22` | 34 | `0xE051`（扫描码 `0x51` + 扩展键 `E0`） |
| `left_shift` | `0xA0` | 160 | 默认 `MapVirtualKeyW` |
| `right_shift` | `0xA1` | 161 | 默认 `MapVirtualKeyW` |
| `control` | `0x11` | 17 | 默认 `MapVirtualKeyW` |
| `left_ctrl` | `0xA2` | 162 | 默认 `MapVirtualKeyW` |
| `right_ctrl` | `0xA3` | 163 | 默认 `MapVirtualKeyW` |
| `left_alt` | `0xA4` | 164 | 默认 `MapVirtualKeyW` |
| `right_alt` | `0xA5` | 165 | 默认 `MapVirtualKeyW` |
| `alt_gr` | `0xA5` | 165 | 默认 `MapVirtualKeyW` |
| `cmd_l` | `0x5B` | 91 | 默认 `MapVirtualKeyW` |
| `cmd_r` | `0x5C` | 92 | 默认 `MapVirtualKeyW` |
| `meta` | `0x5B` | 91 | 默认 `MapVirtualKeyW` |
| `capslock` | `0x14` | 20 | 默认 `MapVirtualKeyW` |
| `numlock` | `0x90` | 144 | 默认 `MapVirtualKeyW` |
| `scrolllock` | `0x91` | 145 | 默认 `MapVirtualKeyW` |

## 常用键名别名（`KEY_ALIASES`）

输入别名会自动归一化为右侧标准键名：

| 输入别名 | 归一化标准键名 |
| --- | --- |
| `backspace` | `back` |
| `escape` | `esc` |
| `return` | `enter` |
| `del` | `delete` |
| `ins` | `insert` |
| `pgup` | `page_up` |
| `pgdn` | `page_down` |
| `left` | `left_arrow` |
| `right` | `right_arrow` |
| `up` | `up_arrow` |
| `down` | `down_arrow` |
| `left_shift` | `shift_l` |
| `right_shift` | `shift_r` |
| `control` | `ctrl` |
| `left_ctrl` | `ctrl_l` |
| `right_ctrl` | `ctrl_r` |
| `left_alt` | `alt_l` |
| `right_alt` | `alt_r` |
| `alt_gr` | `alt_r` |
| `cmd` | `win` |
| `cmd_l` | `win` |
| `cmd_r` | `win_r` |
| `meta` | `win` |
| `capslock` | `caps_lock` |
| `numlock` | `num_lock` |
| `scrolllock` | `scroll_lock` |
| `numpad0` | `num0` |
| `numpad1` | `num1` |
| `numpad2` | `num2` |
| `numpad3` | `num3` |
| `numpad4` | `num4` |
| `numpad5` | `num5` |
| `numpad6` | `num6` |
| `numpad7` | `num7` |
| `numpad8` | `num8` |
| `numpad9` | `num9` |

## 扫描码覆盖表（`KEY_SCAN_OVERRIDES`）

以下按键在 `SendInput` 与 `Interception` 驱动注入时通过虚拟键码（VK）命中显式扫描码覆盖规则（避免 `MapVirtualKeyW` 对扩展键返回不完整扫描码）：

| VK 码 | 对应键名 | 覆盖说明 |
| --- | --- | --- |
| `0x03` (3) | `cancel` | `0xE046`（扫描码 `0x46` + 扩展键 `E0`） |
| `0x13` (19) | `pause` | 回退为虚拟键码 `VIRTUAL_KEY` (`0`) |
| `0x21` (33) | `page_up` / `pgup` | `0xE049`（扫描码 `0x49` + 扩展键 `E0`） |
| `0x22` (34) | `page_down` / `pgdn` | `0xE051`（扫描码 `0x51` + 扩展键 `E0`） |
| `0x23` (35) | `end` | `0xE04F`（扫描码 `0x4F` + 扩展键 `E0`） |
| `0x24` (36) | `home` | `0xE047`（扫描码 `0x47` + 扩展键 `E0`） |
| `0x25` (37) | `left_arrow` / `left` | `0xE04B`（扫描码 `0x4B` + 扩展键 `E0`） |
| `0x26` (38) | `up_arrow` / `up` | `0xE048`（扫描码 `0x48` + 扩展键 `E0`） |
| `0x27` (39) | `right_arrow` / `right` | `0xE04D`（扫描码 `0x4D` + 扩展键 `E0`） |
| `0x28` (40) | `down_arrow` / `down` | `0xE050`（扫描码 `0x50` + 扩展键 `E0`） |
| `0x2C` (44) | `print_screen` | `0xE037`（扫描码 `0x37` + 扩展键 `E0`） |
| `0x2D` (45) | `insert` / `ins` | `0xE052`（扫描码 `0x52` + 扩展键 `E0`） |
| `0x2E` (46) | `delete` / `del` | `0xE053`（扫描码 `0x53` + 扩展键 `E0`） |
| `0x10D` (269) | `numpad_enter` | `0xE01C`（扫描码 `0x1C` + 扩展键 `E0`） |
