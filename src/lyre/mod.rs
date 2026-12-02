//! 原神弹琴：曲库、播放与热键服务（`window.pywebview.api.lyre_*` 的后端）。

pub mod convert;
pub mod library;
pub mod midi;
pub mod model;
pub mod player;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::core::console::RingConsole;
use crate::core::paths::AppPaths;
use crate::core::response::{err_detail, err_msg, ok_fields};
use crate::lyre::library::{
    build_library, dedupe_apply, dedupe_report, find_song, import_path, import_song_value,
    library_stats, load_all, sanitize_id, scan_metas,
};
use crate::lyre::model::{DEFAULT_HOLD_MS, DEFAULT_STAGGER_MS, parse_text_song};
use crate::lyre::player::{
    PlayOptions, PlayStatus, PlayerHandle, foreground_looks_like_game, spawn_player,
};

const VK_F4: i32 = 0x73;
const VK_F9: i32 = 0x78;
const VK_ESCAPE: i32 = 0x1B;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyreSettings {
    /// 0 表示跟随曲目自带速度
    #[serde(default)]
    pub bpm: f32,
    #[serde(default)]
    pub transpose: i32,
    #[serde(default = "default_hold")]
    pub hold_ms: u32,
    #[serde(default = "default_delay")]
    pub delay_s: f32,
    #[serde(default, rename = "loop")]
    pub looped: bool,
    #[serde(default = "default_true")]
    pub require_focus: bool,
    #[serde(default = "default_true")]
    pub hotkeys: bool,
    #[serde(default = "default_stagger")]
    pub stagger_ms: u32,
}

fn default_hold() -> u32 {
    DEFAULT_HOLD_MS
}

fn default_stagger() -> u32 {
    DEFAULT_STAGGER_MS
}

fn default_delay() -> f32 {
    3.0
}

fn default_true() -> bool {
    true
}

impl Default for LyreSettings {
    fn default() -> Self {
        Self {
            bpm: 0.0,
            transpose: 0,
            hold_ms: DEFAULT_HOLD_MS,
            delay_s: 3.0,
            looped: false,
            require_focus: true,
            hotkeys: true,
            stagger_ms: DEFAULT_STAGGER_MS,
        }
    }
}

impl LyreSettings {
    fn sanitized(mut self) -> Self {
        if !self.bpm.is_finite() || self.bpm < 0.0 {
            self.bpm = 0.0;
        }
        if self.bpm > 0.0 {
            self.bpm = self.bpm.clamp(model::TEMPO_MIN, model::TEMPO_MAX);
        }
        self.transpose = self.transpose.clamp(-2, 2);
        self.hold_ms = self.hold_ms.clamp(10, 500);
        if !self.delay_s.is_finite() {
            self.delay_s = 3.0;
        }
        self.delay_s = self.delay_s.clamp(0.0, 10.0);
        self.stagger_ms = self.stagger_ms.clamp(0, 50);
        self
    }
}

pub struct LyreService {
    pub songs_dir: PathBuf,
    pub settings_path: PathBuf,
    console: Arc<RingConsole>,
    settings: Mutex<LyreSettings>,
    player: Mutex<Option<PlayerHandle>>,
    last_song: Mutex<Option<String>>,
    hotkeys_started: AtomicBool,
}

impl LyreService {
    pub fn new(paths: &AppPaths, console: Arc<RingConsole>) -> Self {
        let songs_dir = paths.project_root.join("songs");
        let settings_path = paths.project_root.join("webui_lyre.json");
        if let Err(err) = std::fs::create_dir_all(&songs_dir) {
            console.warn(format!("[弹琴] 创建曲库目录失败：{err}"));
        }
        let settings = load_settings(&settings_path);
        Self {
            songs_dir,
            settings_path,
            console,
            settings: Mutex::new(settings),
            player: Mutex::new(None),
            last_song: Mutex::new(None),
            hotkeys_started: AtomicBool::new(false),
        }
    }

    // -- 曲库 -------------------------------------------------------------

    pub fn list_songs(&self) -> Value {
        let metas = scan_metas(&self.songs_dir);
        let dir = self.songs_dir.to_string_lossy().to_string();
        let (count, notes) = library_stats(&self.songs_dir);
        ok_fields([
            ("songs", json!(metas)),
            ("dir", json!(dir)),
            ("count", json!(count)),
            ("notes", json!(notes)),
        ])
    }

    pub fn get_song(&self, id: &str) -> Value {
        let Some(song) = find_song(&self.songs_dir, id) else {
            return err_msg("曲目不存在，可能已被删除");
        };
        let (keys, clamped) = song.resolved_keys(0);
        ok_fields([
            ("song", json!(song)),
            ("keys", json!(keys)),
            ("clamped", json!(clamped)),
        ])
    }

    pub fn import_files(&self, paths: Option<Vec<PathBuf>>) -> Value {
        let picked = match paths {
            Some(list) if !list.is_empty() => list,
            _ => pick_song_files(),
        };
        if picked.is_empty() {
            return ok_fields([
                ("imported", json!([])),
                ("skipped", json!([])),
                ("canceled", json!(true)),
            ]);
        }
        let existing = load_all(&self.songs_dir);
        let mut imported = Vec::new();
        let mut skipped = Vec::new();
        let mut errors = Vec::new();
        for path in picked {
            match import_path(&self.songs_dir, &path, &existing) {
                Ok(outcome) => {
                    if let Some(song) = outcome.imported.first() {
                        self.console
                            .info(format!("[弹琴] 已导入《{}》（{} 音符）", song.title, song.note_count));
                    }
                    imported.extend(outcome.imported);
                    skipped.extend(outcome.skipped);
                }
                Err(err) => {
                    self.console.warn(format!("[弹琴] 导入失败：{err}"));
                    errors.push(json!({
                        "file": path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
                        "reason": err,
                    }));
                }
            }
        }
        let count = scan_metas(&self.songs_dir).len();
        ok_fields([
            ("imported", json!(imported)),
            ("skipped", json!(skipped)),
            ("errors", json!(errors)),
            ("count", json!(count)),
        ])
    }

    pub fn import_text(&self, text: &str, title: &str) -> Value {
        if text.trim().is_empty() {
            return err_msg("简谱内容为空");
        }
        let fallback = if title.trim().is_empty() {
            "粘贴的简谱"
        } else {
            title.trim()
        };
        let mut song = match parse_text_song(text, fallback) {
            Ok(song) => song,
            Err(err) => return err_detail("简谱解析失败", err),
        };
        song.source = "text".to_string();
        song.origin = "import".to_string();
        song.source_file = "粘贴的简谱".to_string();
        let existing = load_all(&self.songs_dir);
        match import_song_value(&self.songs_dir, song, &existing) {
            Ok(outcome) => {
                if let Some(meta) = outcome.imported.first() {
                    self.console
                        .info(format!("[弹琴] 已导入《{}》（{} 音符）", meta.title, meta.note_count));
                }
                let count = scan_metas(&self.songs_dir).len();
                ok_fields([
                    ("imported", json!(outcome.imported)),
                    ("skipped", json!(outcome.skipped)),
                    ("count", json!(count)),
                ])
            }
            Err(err) => err_detail("导入失败", err),
        }
    }

    pub fn delete_song(&self, id: &str) -> Value {
        let Some(id) = sanitize_id(id) else {
            return err_msg("曲目 ID 不合法");
        };
        let path = model::song_path(&self.songs_dir, &id);
        if !path.is_file() {
            return err_msg("曲目不存在，可能已被删除");
        }
        if let Some(handle) = self.player.lock().take() {
            handle.stop();
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                self.console.info(format!("[弹琴] 已删除曲目 {id}"));
                ok_fields([("removed", json!(true)), ("id", json!(id))])
            }
            Err(err) => err_detail("删除曲目失败", err.to_string()),
        }
    }

    pub fn scan_duplicates(&self) -> Value {
        match dedupe_report(&self.songs_dir) {
            Ok(report) => ok_fields([
                ("groups", json!(report.groups)),
                ("scanned", json!(report.scanned)),
                ("removable", json!(report.removable)),
            ]),
            Err(err) => err_detail("扫描重复失败", err),
        }
    }

    pub fn dedupe(&self) -> Value {
        match dedupe_apply(&self.songs_dir) {
            Ok((kept, removed)) => {
                if removed.is_empty() {
                    self.console.info("[弹琴] 去重完成：没有发现重复曲目");
                } else {
                    self.console.info(format!(
                        "[弹琴] 去重完成：删除 {} 首重复曲目",
                        removed.len()
                    ));
                }
                ok_fields([("kept", json!(kept)), ("removed", json!(removed))])
            }
            Err(err) => err_detail("去重失败", err),
        }
    }

    // -- 播放 -------------------------------------------------------------

    pub fn play(&self, opts: Value) -> Value {
        let id = opts
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if id.is_empty() {
            return err_msg("请选择要弹奏的曲目");
        }
        let Some(song) = find_song(&self.songs_dir, &id) else {
            return err_msg("曲目不存在，可能已被删除");
        };
        if song.events.is_empty() {
            return err_msg("曲目没有可播放的事件");
        }

        let settings = self.settings.lock().clone();
        let bpm = opts
            .get("bpm")
            .and_then(Value::as_f64)
            .map(|value| value as f32)
            .filter(|value| *value > 0.0)
            .unwrap_or(if settings.bpm > 0.0 {
                settings.bpm
            } else {
                song.tempo
            })
            .clamp(model::TEMPO_MIN, model::TEMPO_MAX);
        let transpose = opts
            .get("transpose")
            .and_then(Value::as_i64)
            .unwrap_or(i64::from(settings.transpose))
            .clamp(-2, 2) as i32;
        let hold_ms = opts
            .get("hold_ms")
            .and_then(Value::as_u64)
            .map(|value| value as u32)
            .unwrap_or(settings.hold_ms)
            .clamp(10, 500);
        let delay_s = opts
            .get("delay_s")
            .and_then(Value::as_f64)
            .unwrap_or(f64::from(settings.delay_s))
            .clamp(0.0, 10.0);
        let looped = opts
            .get("loop")
            .and_then(Value::as_bool)
            .unwrap_or(settings.looped);
        let require_focus = opts
            .get("require_focus")
            .and_then(Value::as_bool)
            .unwrap_or(settings.require_focus);
        let stagger_ms = opts
            .get("stagger_ms")
            .and_then(Value::as_u64)
            .map(|value| value as u32)
            .unwrap_or(if song.stagger_ms > 0 {
                song.stagger_ms
            } else {
                settings.stagger_ms
            })
            .clamp(0, 50);

        if let Some(handle) = self.player.lock().take() {
            handle.stop();
        }

        let title = song.title.clone();
        let note_count = song.note_count();
        let duration_ms = song.duration_ms();
        let options = PlayOptions {
            song,
            bpm,
            transpose,
            hold_ms,
            stagger_ms,
            delay_s: delay_s as f32,
            looped,
            require_focus,
        };
        let handle = spawn_player(options, Arc::clone(&self.console));
        *self.player.lock() = Some(handle);
        *self.last_song.lock() = Some(id.clone());

        let mut next = self.settings.lock();
        next.bpm = bpm;
        next.transpose = transpose;
        next.hold_ms = hold_ms;
        next.delay_s = delay_s as f32;
        next.looped = looped;
        next.require_focus = require_focus;
        next.stagger_ms = stagger_ms;
        let snapshot = next.clone();
        drop(next);
        save_settings(&self.settings_path, &snapshot);

        self.console.info(format!(
            "[弹琴] 开始播放《{title}》：{bpm:.0} BPM / {} 音符 / {:.1}s",
            note_count,
            duration_ms as f64 / 1000.0 * 60.0 / f64::from(bpm)
        ));
        ok_fields([
            ("playing", json!(true)),
            ("id", json!(id)),
            ("title", json!(title)),
            ("bpm", json!(bpm)),
            ("duration_ms", json!(duration_ms)),
        ])
    }

    pub fn stop(&self) -> Value {
        let stopped = if let Some(handle) = self.player.lock().as_ref() {
            let was_playing = handle.is_playing();
            handle.stop();
            was_playing
        } else {
            false
        };
        if stopped {
            self.console.info("[弹琴] 已停止播放");
        }
        ok_fields([("stopped", json!(stopped))])
    }

    pub fn status(&self) -> Value {
        let guard = self.player.lock();
        match guard.as_ref() {
            Some(handle) => ok_fields([("status", json!(handle.status()))]),
            None => ok_fields([("status", json!(PlayStatus::default()))]),
        }
    }

    // -- 设置与系统操作 ----------------------------------------------------

    pub fn get_settings(&self) -> Value {
        ok_fields([("settings", json!(self.settings.lock().clone()))])
    }

    pub fn save_settings(&self, value: Value) -> Value {
        let current = self.settings.lock().clone();
        let merged = merge_settings(current, &value).sanitized();
        save_settings(&self.settings_path, &merged);
        *self.settings.lock() = merged.clone();
        ok_fields([("settings", json!(merged))])
    }

    pub fn open_songs_dir(&self) -> Value {
        open_in_explorer(&self.songs_dir, None)
    }

    pub fn reveal_song(&self, id: &str) -> Value {
        let Some(id) = sanitize_id(id) else {
            return err_msg("曲目 ID 不合法");
        };
        let path = model::song_path(&self.songs_dir, &id);
        if !path.is_file() {
            return err_msg("曲目不存在");
        }
        open_in_explorer(&self.songs_dir, Some(&path))
    }

    // -- 全局热键 ---------------------------------------------------------

    pub fn start_hotkeys(self: &Arc<Self>) {
        if self.hotkeys_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let weak = Arc::downgrade(self);
        let result = std::thread::Builder::new()
            .name("lyre-hotkeys".to_string())
            .spawn(move || {
                let mut previous = [false; 3];
                loop {
                    std::thread::sleep(Duration::from_millis(30));
                    let Some(service) = weak.upgrade() else {
                        break;
                    };
                    let enabled = service.settings.lock().hotkeys;
                    let states = [
                        key_down(VK_F4),
                        key_down(VK_F9),
                        key_down(VK_ESCAPE),
                    ];
                    if enabled {
                        if states[0] && !previous[0] {
                            service.hotkey_start();
                        }
                        if states[1] && !previous[1] {
                            service.stop();
                        }
                        if states[2] && !previous[2] && service.is_playing() {
                            service.console.info("[弹琴] ESC 紧急停止");
                            service.stop();
                        }
                    }
                    previous = states;
                }
            });
        if let Err(err) = result {
            self.hotkeys_started.store(false, Ordering::SeqCst);
            self.console.warn(format!("[弹琴] 启动热键监听失败：{err}"));
        }
    }

    fn is_playing(&self) -> bool {
        self.player
            .lock()
            .as_ref()
            .is_some_and(|handle| handle.is_playing())
    }

    fn hotkey_start(&self) {
        if self.is_playing() {
            return;
        }
        // 全局热键只在游戏前台时生效，避免在聊天框/编辑器里误触发。
        if !foreground_looks_like_game() {
            return;
        }
        let Some(id) = self.last_song.lock().clone() else {
            return;
        };
        let result = self.play(json!({ "id": id }));
        if result.get("ok").and_then(Value::as_bool) != Some(true) {
            let message = result
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("无法开始播放");
            self.console.warn(format!("[弹琴] F4 重播失败：{message}"));
        }
    }
}

impl Drop for LyreService {
    fn drop(&mut self) {
        // 退出/测试回收时同步收尾，确保最后一批按键被抬起。
        if let Some(mut handle) = self.player.lock().take() {
            handle.stop();
            handle.join();
        }
    }
}

fn load_settings(path: &Path) -> LyreSettings {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<LyreSettings>(&raw).ok())
        .unwrap_or_default()
        .sanitized()
}

fn save_settings(path: &Path, settings: &LyreSettings) {
    let Ok(text) = serde_json::to_string_pretty(settings) else {
        return;
    };
    let _ = std::fs::write(path, text);
}

fn merge_settings(current: LyreSettings, value: &Value) -> LyreSettings {
    let Some(obj) = value.as_object() else {
        return current;
    };
    let mut next = current;
    if let Some(v) = obj.get("bpm").and_then(Value::as_f64) {
        next.bpm = v as f32;
    }
    if let Some(v) = obj.get("transpose").and_then(Value::as_i64) {
        next.transpose = v as i32;
    }
    if let Some(v) = obj.get("hold_ms").and_then(Value::as_u64) {
        next.hold_ms = v as u32;
    }
    if let Some(v) = obj.get("delay_s").and_then(Value::as_f64) {
        next.delay_s = v as f32;
    }
    if let Some(v) = obj.get("loop").and_then(Value::as_bool) {
        next.looped = v;
    }
    if let Some(v) = obj.get("require_focus").and_then(Value::as_bool) {
        next.require_focus = v;
    }
    if let Some(v) = obj.get("hotkeys").and_then(Value::as_bool) {
        next.hotkeys = v;
    }
    if let Some(v) = obj.get("stagger_ms").and_then(Value::as_u64) {
        next.stagger_ms = v as u32;
    }
    next
}

fn key_down(vk: i32) -> bool {
    unsafe {
        (windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk) as u16 & 0x8000) != 0
    }
}

fn pick_song_files() -> Vec<PathBuf> {
    let (sender, receiver) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("LyreFileDialog".to_string())
        .spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_title("导入曲谱（MIDI / 简谱文本）")
                .add_filter("曲谱文件", &["mid", "midi", "txt"])
                .add_filter("MIDI", &["mid", "midi"])
                .add_filter("简谱文本", &["txt"])
                .pick_files()
                .unwrap_or_default();
            let _ = sender.send(picked);
        });
    receiver.recv_timeout(Duration::from_secs(120)).unwrap_or_default()
}

fn open_in_explorer(dir: &Path, select: Option<&Path>) -> Value {
    if !dir.is_dir() {
        return err_msg("曲库目录不存在");
    }
    let mut command = std::process::Command::new("explorer.exe");
    match select {
        Some(path) => {
            command.arg(format!("/select,{}", path.to_string_lossy()));
        }
        None => {
            command.arg(dir);
        }
    }
    match command.spawn() {
        Ok(_) => ok_fields([("path", json!(dir.to_string_lossy()))]),
        Err(err) => err_detail("打开资源管理器失败", err.to_string()),
    }
}

/// 命令行工具：`--lyre-build-library <源目录> <目标目录>`。
pub fn handle_cli() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    let flag = args
        .iter()
        .position(|arg| arg == "--lyre-build-library")?;
    let src = args.get(flag + 1).map(PathBuf::from)?;
    let dst = args.get(flag + 2).map(PathBuf::from)?;
    match build_library(&src, &dst) {
        Ok(report) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string())
            );
            eprintln!(
                "[lyre] 构库完成：{} 个源文件，保留 {} 首，跳过 {}，失败 {}",
                report.total,
                report.kept.len(),
                report.skipped.len(),
                report.errors.len()
            );
            Some(0)
        }
        Err(err) => {
            eprintln!("[lyre] 构库失败：{err}");
            Some(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyre::model::{Song, LyreEvent};

    fn sample_song(id: &str, notes: Vec<(i8, u8)>) -> Song {
        Song {
            schema: model::SCHEMA_VERSION,
            id: id.to_string(),
            title: format!("曲目{id}"),
            source: "text".to_string(),
            source_file: format!("{id}.txt"),
            origin: "import".to_string(),
            tempo: 100.0,
            stagger_ms: 4,
            warnings: Vec::new(),
            events: notes
                .into_iter()
                .enumerate()
                .map(|(index, note)| LyreEvent {
                    t_ms: index as u32 * 500,
                    d_ms: 250,
                    notes: vec![note],
                })
                .collect(),
            fingerprint: String::new(),
            created_ms: 1,
        }
        .finalize()
    }

    #[test]
    fn service_exposes_local_library_status_and_settings() {
        let root = tempfile::tempdir().expect("tempdir");
        let paths = AppPaths::from_root(root.path().to_path_buf());
        let songs_dir = paths.project_root.join("songs");
        std::fs::create_dir(&songs_dir).expect("create songs dir");
        model::save_song(&songs_dir, &sample_song("example", vec![(1, 1)])).expect("save song");
        let console = Arc::new(RingConsole::default());
        let service = LyreService::new(&paths, console);

        let list = service.list_songs();
        assert_eq!(list["ok"], true);
        let songs = list["songs"].as_array().expect("songs");
        assert_eq!(songs.len(), 1);

        let id = songs[0]["id"].as_str().expect("id");
        let detail = service.get_song(id);
        assert_eq!(detail["ok"], true);
        let keys = detail["keys"].as_array().expect("keys");
        let events = detail["song"]["events"].as_array().expect("events");
        assert_eq!(keys.len(), events.len());

        let status = service.status();
        assert_eq!(status["ok"], true);
        assert_eq!(status["status"]["playing"], false);

        let settings = service.get_settings();
        assert_eq!(settings["ok"], true);
    }

    #[test]
    fn settings_merge_and_clamp() {
        let base = LyreSettings::default();
        let merged = merge_settings(
            base,
            &json!({ "bpm": 999.0, "transpose": 9, "hold_ms": 1, "delay_s": -3.0, "loop": true, "stagger_ms": 99 }),
        )
        .sanitized();
        assert_eq!(merged.bpm, model::TEMPO_MAX);
        assert_eq!(merged.transpose, 2);
        assert_eq!(merged.hold_ms, 10);
        assert_eq!(merged.delay_s, 0.0);
        assert!(merged.looped);
        assert_eq!(merged.stagger_ms, 50);
    }

    #[test]
    fn song_keys_resolution_matches_layout() {
        let song = sample_song("x", vec![(1, 1), (0, 7), (2, 7)]);
        let (keys, clamped) = song.resolved_keys(0);
        assert_eq!(keys[0], vec!["A".to_string()]);
        assert_eq!(keys[1], vec!["M".to_string()]);
        assert_eq!(keys[2], vec!["U".to_string()]);
        assert_eq!(clamped, 0);
    }

    #[test]
    fn dedupe_report_finds_identical_content() {
        // 纯内存逻辑，不落盘：直接验证 library::dedupe_plans 的入口行为。
        let a = sample_song("a", vec![(1, 1), (1, 2)]);
        let b = sample_song("b", vec![(1, 1), (1, 2)]);
        let plans = library::dedupe_plans(&[a, b]);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].1.len(), 1);
    }

    #[test]
    fn unused_import_guards_compile() {
        // 防止 ImportOutcome / DedupeReport 在重构中失去用途。
        let _ = std::mem::size_of::<crate::lyre::library::ImportOutcome>();
        let _ = std::mem::size_of::<crate::lyre::library::DedupeReport>();
    }
}
