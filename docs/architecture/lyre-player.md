# 原神弹琴（Lyre）功能设计与接口契约

> 内部实现契约，供本功能各模块协同使用。用户文档见 README「原神弹琴」章节。

## 目标

在 SuperFaye Launcher 内提供原神风物之诗琴（三行二十一键）自动演奏：

- 曲库：内置曲谱（随程序附带）+ 用户导入 `.mid` / `.midi` / `.txt` 简谱。
- 内容级去重：文件哈希、曲谱指纹（时间+音高）、归一化标题三层判重。
- 播放：真实键鼠驱动发送 `Q W E R T U / A S D F G H J / Z X C V B N M`，支持 BPM、整体升降八度、按键保持时长、开始倒计时、循环、前台窗口校验、F4 开始 / F9 停止 / ESC 紧急停止。
- UI：曲库检索、21 键可视化、时间轴进度、参数面板、状态与日志。

## 目录与文件

| 路径 | 职责 |
| --- | --- |
| `src/lyre/model.rs` | 数据模型、文本简谱解析、指纹、读写、标题归一化 |
| `src/lyre/midi.rs` | 标准 MIDI（SMF 0/1）解析：running status、tempo map、多轨合并、跳过通道 10 |
| `src/lyre/convert.rs` | 音符 → 21 键事件（白键吸附、八度折叠、和弦合并、自动移调） |
| `src/lyre/library.rs` | 曲库扫描、导入、去重、构建曲库 |
| `src/lyre/player.rs` | 播放线程、精确计时、前台窗口检测、按键释放 |
| `src/lyre/mod.rs` | `LyreService` 门面、设置持久化、F4/F9/ESC 热键 |
| `src/bridge/lyre_api.rs` | `window.pywebview.api.lyre_*` 命令分发 |
| `webui/modules/lyre.js` | 前端页签逻辑 |
| `songs/*.json` | 导入后的本地曲库（每首一个文件） |
| `webui_lyre.json` | 用户播放设置（运行时生成，不入库） |

## 数据模型（`model.rs`，已冻结）

```rust
pub struct LyreEvent { pub t_ms: u32, pub d_ms: u32, pub notes: Vec<(i8, u8)> } // JSON: {"t":0,"d":250,"n":[[1,1]]}
pub struct Song {
  schema: u32, id: String, title: String,
  source: String,        // builtin | midi | text | import
  source_file: String, origin: String, // builtin | import
  tempo: f32,            // 基准 BPM；事件时间是「tempo=60 时的毫秒」
  stagger_ms: u32, warnings: Vec<String>,
  events: Vec<LyreEvent>, fingerprint: String, created_ms: u64,
}
pub struct SongMeta { /* 列表投影，无 events */ }
```

关键函数：

- `keys_for_notes(&[(i8,u8)], transpose) -> (Vec<String>, u32)`：音符→琴键字母，`transpose` 为升降八度，越界夹到 0..2 并计数。
- `note_for_key(char) -> Option<(i8,u8)>`、`note_label`、`normalize_title`、`is_richer`。
- `Song::finalize()`：排序 + 指纹 + id；`Song::meta()`；`Song::duration_secs_at(bpm)`。
- `parse_text_song(text, fallback_title) -> Result<Song, String>`。
- `save_song(dir, &song)`、`load_song(path)`、`song_path(dir, id)`。

## MIDI / 转换契约

`midi.rs`：

```rust
pub struct MidiNote { pub start_s: f64, pub end_s: f64, pub pitch: u8 }
pub fn parse_midi_file(path: &Path) -> Result<(Vec<MidiNote>, String), String>;
pub fn parse_midi_bytes(data: &[u8]) -> Result<(Vec<MidiNote>, String), String>;
```

要求：MThd/MTrk、format 0/1、running status、meta 0x51 tempo、meta 0x2F、跳过 channel 9（0 基），velocity 0 视为 note off，支持多轨合并；SMPTE 时间格式返回明确错误。标题取首个非空 track name（UTF-8/GB18030/latin-1 依次尝试）。

`convert.rs`：

```rust
pub struct ConvertOptions {
  pub max_chord: usize,   // default 8
  pub merge_ms: f64,      // default 30.0
  pub transpose: i32,     // 半音，default 0
  pub range_octaves: Option<u8>, // 1 => C4-B4, 2 => C4-B5, 3 => C3-B5
  pub melody_only: bool,
  pub min_pitch: Option<u8>, pub max_pitch: Option<u8>,
}
pub fn notes_to_song(notes: &[MidiNote], title: &str, opts: &ConvertOptions) -> Result<Song, String>;
pub fn song_from_source_file(path: &Path) -> Result<Song, String>; // .mid/.midi → MIDI；.txt → 简谱；其余明确报错
```

映射规则（与参考实现一致）：白键表 `{0,2,4,5,7,9,11}`，黑键吸附最近白键；整体自动移调使中位音高靠近 66（F#4），范围 ±24 半音；折叠进 48..83（`range_octaves` 可收窄）；起始时间在 30ms 内的音符合并成一个事件；同一事件内去重、最多 8 键；事件时值 = 下一个事件起点 - 起点（最小 30ms），最后一个事件用完音符结束时间；开头留白转休止事件。输出 `tempo = 60`（事件时间即原 MIDI 秒数 ×1000），`source = "midi"`，`origin = "import"`（构建曲库时由 library 覆盖为 `builtin`）。

## 播放器契约（`player.rs`）

```rust
pub struct PlayOptions {
  pub song: Song, pub bpm: f32, pub transpose: i32,
  pub hold_ms: u32, pub stagger_ms: u32, pub delay_s: f32,
  pub looped: bool, pub require_focus: bool,
}
#[derive(Serialize, Clone, Default)]
pub struct PlayStatus {
  pub playing: bool, pub song_id: String, pub title: String,
  pub index: u32, pub total: u32,
  pub elapsed_ms: u32, pub duration_ms: u32,
  pub keys: Vec<String>, pub message: String,
  pub countdown_ms: u32, pub waiting: bool, pub bpm: f32,
}
pub struct PlayerHandle { /* stop() / status() / is_playing() / join() */ }
pub fn spawn_player(opts: PlayOptions, console: Arc<RingConsole>) -> PlayerHandle;
pub fn foreground_looks_like_game() -> bool; // 标题包含 genshin/原神/星穹铁道/鸣潮/云·原神 等
```

播放细节：`target_sec = t_ms/1000 * 60/bpm`；`hold = min(hold_ms, d_ms*0.9*60/bpm)`，至少 8ms；和弦按键间 `stagger_ms` 错开；用 `engine::precision::TimerPeriodGuard` + `sleep_interruptible_pausable` 精确等待；停止/结束时释放全部已按下键；状态每 5 个事件或每 50ms 更新一次；错误写入 console。

`require_focus` 的语义是**等待**而不是**取消**：开始演奏时若前台不是游戏窗口（从界面点按钮时必然如此），
线程进入等待阶段（`waiting = true`、`playing` 仍为 `true`、最多 30 秒、每 120ms 轮询一次前台标题），
用户切回游戏后立即进入倒计时并开始演奏；期间 `lyre_stop` / `F9` / `ESC` 都能中断，超时才以
`等待游戏窗口超时，已取消本次演奏` 结束。这样界面上的「停止」永远不会因为一次瞬时取消而变灰。

## 试听（前端 `webui/modules/lyre-audio.js`）

试听是**纯前端**能力，不经过 IPC、不发送任何按键，因此不受前台窗口限制：

- 合成：Web Audio，三角波基频 + 正弦二次谐波，经 6.2kHz lowpass 后送到 destination；主增益在停止时立刻斜坡到 0，不留残响。
- 音高：`octave 0..2 → C3/C4/C5`，音阶 `{0,2,4,5,7,9,11}`，`transpose` 按 ±12 半音/级平移，越界八度夹到 0..2（与 `keys_for_notes` 一致）。
- 时间轴：`music_ms → s = ms/1000 * 60/bpm`，和弦按 `stagger_ms` 依次错开，单音时长复用 `clamp(hold_ms, 8, d*0.9*60/bpm)`。
- 调度：25ms 定时器 + 250ms 前瞻把音符排进 `AudioContext` 绝对时间轴；`requestAnimationFrame` 只负责进度、键盘高亮与时间轴游标。
- 交互：`#lyreBtnPreview` 在「试听 / 停止试听」之间切换；与真实演奏互斥；「停止」按钮同时结束试听；切曲、切页签自动停止。
- 回归脚本：`scripts/lyre/verify_runtime.mjs` 用 CDP 连上运行中的应用（`--remote-debugging-port=9222`），依次验证试听、停止试听、等待游戏窗口、停止演奏，并输出各阶段的状态文案与按钮可用性。

## `LyreService` 契约（`mod.rs`）

```rust
pub struct LyreService { /* paths, songs_dir, settings_path, player, settings, last_song, console */ }
impl LyreService {
  pub fn new(paths: &AppPaths, console: Arc<RingConsole>) -> Self;
  pub fn start_hotkeys(self: &Arc<Self>);           // F4 重播 / F9 停止 / ESC 停止，30ms 轮询
  pub fn list_songs(&self) -> Value;                 // {ok, songs:[SongMeta], dir}
  pub fn get_song(&self, id: &str) -> Value;         // {ok, song, keys:[...]}  keys 为 transpose 0 的按键
  pub fn import_files(&self, paths: Option<Vec<PathBuf>>) -> Value; // 无路径时弹文件对话框
  pub fn import_text(&self, text: &str, title: &str) -> Value;
  pub fn delete_song(&self, id: &str) -> Value;
  pub fn scan_duplicates(&self) -> Value;            // 只读报告
  pub fn dedupe(&self) -> Value;                     // 删除重复，保留更完整版本
  pub fn play(&self, opts: Value) -> Value;
  pub fn stop(&self) -> Value;
  pub fn status(&self) -> Value;
  pub fn get_settings(&self) -> Value;
  pub fn save_settings(&self, value: Value) -> Value;
  pub fn open_songs_dir(&self) -> Value;
  pub fn reveal_song(&self, id: &str) -> Value;
}
```

## 前端桥接 API（`window.pywebview.api`）

统一返回 `{ok:true,...}` / `{ok:false,error,detail?}`。

| 方法 | 参数 | 成功返回 |
| --- | --- | --- |
| `lyre_list_songs` | – | `{songs:[{id,title,source,source_file,origin,tempo,note_count,duration_ms,warnings,fingerprint,created_ms}],dir}` |
| `lyre_get_song` | `id` | `{song:{id,title,tempo,stagger_ms,events:[{t,d,n}]},keys:[[String]]}` |
| `lyre_import_files` | `paths?` | `{imported:[SongMeta],skipped:[{file,reason}],count}` |
| `lyre_import_text` | `text,title?` | 同上 |
| `lyre_delete_song` | `id` | `{removed:true}` |
| `lyre_scan_duplicates` | – | `{groups:[{keep:SongMeta,duplicates:[SongMeta],reason}]}` |
| `lyre_dedupe` | – | `{removed:[SongMeta],kept:[SongMeta]}` |
| `lyre_play` | `{id,bpm?,transpose?,hold_ms?,delay_s?,loop?,require_focus?,stagger_ms?}` | `{playing:true}` |
| `lyre_stop` | – | `{stopped:true}` |
| `lyre_status` | – | `{status:PlayStatus}` |
| `lyre_get_settings` | – | `{settings:{bpm?,transpose,hold_ms,delay_s,loop,require_focus,hotkeys,stagger_ms}}` |
| `lyre_save_settings` | `settings` | `{settings}` |
| `lyre_open_songs_dir` | – | `{ok:true}` |
| `lyre_reveal_song` | `id` | `{ok:true}` |

## 约束

- 不新增第三方 crates（离线环境）：MIDI 自己解析；指纹用已有 `md5`。
- 不执行外部脚本；所有路径经 `AppPaths`/曲库目录边界检查，拒绝 `..` 与绝对路径逃逸。
- 播放线程不得阻塞 IPC；状态用 `parking_lot::Mutex` 共享。
- 只在 `songs/` 内读写；删除操作仅删 `songs/<id>.json`。
- 前端新页面为 `data-tab-page="lyre"`，新增模块 `webui/modules/lyre.js`，通过 `apiCall` 调桥接。
- 所有 Rust 代码保持 `cargo fmt` 风格，新增逻辑须有单元测试（纯函数优先，不依赖真实按键）。
