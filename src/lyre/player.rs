//! 原神弹琴：播放线程、精确计时、前台窗口校验与按键释放。
//!
//! 设计要点：
//! - 播放线程只负责「按时间发键」，状态通过 `parking_lot::Mutex<PlayStatus>` 暴露给 IPC，
//!   因此 `lyre_status` 永远不会被演奏阻塞。
//! - 事件等待用 [`sleep_until_target_pausable`]（休眠分片 + 尾部 2ms 自旋，误差 ≤ 0.5ms），
//!   倒计时与循环间隔用 [`sleep_interruptible_pausable`]；线程启动时持有 [`TimerPeriodGuard`]
//!   把系统定时器精度提到 1ms，停止请求最迟一个分片内生效。
//! - [`KeyLatch`] 登记所有已按下的键，在显式释放、提前返回以及 panic 展开（Drop）时统一抬起，
//!   避免游戏里出现「卡键」。
//! - 任何失败都写 `console.warn` 并正常结束线程，不 panic、不向 IPC 抛异常。

use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use parking_lot::Mutex;
use serde::Serialize;

use crate::core::console::RingConsole;
use crate::engine::input_sendinput::{build_key_input, get_vk, send_inputs};
use crate::engine::precision::{
    TimerPeriodGuard, boost_thread_priority_ex, now_secs, sleep_interruptible_pausable,
    sleep_until_target_pausable,
};
use crate::lyre::model::{DEFAULT_TEMPO, Song, TEMPO_MAX, TEMPO_MIN, keys_for_notes};

/// 单次按键的最短保持时间（毫秒）。
const MIN_HOLD_MS: f64 = 8.0;
/// 和弦内相邻键的最大错开时间（毫秒），与曲谱 `stagger_ms` 上限一致。
const MAX_STAGGER_MS: u32 = 500;
/// 等待粒度：休眠分片上限与「提前量」，保证误差远小于 10ms。
const WAIT_CHUNK_S: f64 = 0.0025;
const WAIT_ALLOW_EARLY_S: f64 = 0.0005;
/// 状态刷新间隔（倒计时 / 循环等待）。
const TICK_S: f64 = 0.05;
/// 循环播放之间的间隔秒数。
const LOOP_GAP_S: f64 = 1.0;
/// 倒计时的上限，避免误传超长延迟。
const MAX_DELAY_S: f64 = 30.0;
/// 等待游戏窗口切到前台的时长上限与轮询间隔（秒）。
const GAME_WAIT_MAX_S: f64 = 30.0;
const GAME_WAIT_TICK_S: f64 = 0.12;

/// 前台窗口标题里出现这些片段就认为「游戏在前台」。
const GAME_TITLE_MARKERS: [&str; 12] = [
    "genshin",
    "原神",
    "云·原神",
    "星穹铁道",
    "starrail",
    "崩坏",
    "honkai",
    "鸣潮",
    "wuthering",
    "绝区零",
    "zenless",
    "yuanshen",
];

/// 一次演奏的参数，由 `LyreService::play` 依据用户设置与曲谱构造。
#[derive(Debug, Clone)]
pub struct PlayOptions {
    pub song: Song,
    /// 真实 BPM；非法值回退到曲谱 tempo。
    pub bpm: f32,
    /// 整体升降八度（-2..=2 有意义，越界由 `keys_for_notes` 夹取）。
    pub transpose: i32,
    /// 期望的按键保持时长（真实毫秒），会被事件时值上限夹住。
    pub hold_ms: u32,
    /// 和弦内相邻键的错开时长（真实毫秒）。
    pub stagger_ms: u32,
    /// 开始前的倒计时秒数。
    pub delay_s: f32,
    /// 演奏结束后是否循环。
    pub looped: bool,
    /// 是否在开始前校验前台是游戏窗口。
    pub require_focus: bool,
}

/// 演奏状态快照（JSON 字段名即前端契约）。
#[derive(Debug, Clone, Default, Serialize)]
pub struct PlayStatus {
    pub playing: bool,
    pub song_id: String,
    pub title: String,
    /// 当前事件序号（从 1 开始）。
    pub index: u32,
    /// 事件总数。
    pub total: u32,
    /// 本次演奏已经过的真实毫秒（不含倒计时）。
    pub elapsed_ms: u32,
    /// 按当前 BPM 折算后的总时长（真实毫秒）。
    pub duration_ms: u32,
    /// 当前事件的按键字母。
    pub keys: Vec<String>,
    pub message: String,
    /// 倒计时剩余毫秒，非倒计时阶段为 0。
    pub countdown_ms: u32,
    /// 是否正在等待游戏窗口切到前台（等待期间 `playing` 仍为 `true`，可随时停止）。
    pub waiting: bool,
    pub bpm: f32,
}

/// 播放线程与调用方共享的状态。
struct Shared {
    stop: AtomicBool,
    /// 播放器不支持暂停；该字段恒为 `false`，只是 `sleep_interruptible_pausable` 的入参。
    pause: AtomicBool,
    playing: AtomicBool,
    status: Mutex<PlayStatus>,
}

/// 演奏句柄。`stop()` 只需置位标志，播放线程会在数毫秒内抬起按键并退出。
pub struct PlayerHandle {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl PlayerHandle {
    /// 请求停止。重复调用无副作用。
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Acquire)
    }

    pub fn status(&self) -> PlayStatus {
        self.shared.status.lock().clone()
    }

    /// 阻塞等待播放线程退出（通常在退出程序时调用）。
    pub fn join(&mut self) {
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for PlayerHandle {
    fn drop(&mut self) {
        // 句柄被替换时不应阻塞调用方（IPC），所以只置位不 join：
        // 线程最多一个等待分片后自行退出，并在退出路径上抬起所有按键。
        self.shared.stop.store(true, Ordering::SeqCst);
        let _ = self.thread.take();
    }
}

/// 启动播放线程。真正的按键发送全部在名为 `lyre-player` 的线程里完成。
pub fn spawn_player(opts: PlayOptions, console: Arc<RingConsole>) -> PlayerHandle {
    let bpm = sanitize_bpm(opts.bpm, opts.song.tempo);
    let total = opts.song.events.len().min(u32::MAX as usize) as u32;
    let duration_ms = (opts.song.duration_secs_at(bpm) * 1000.0)
        .round()
        .clamp(0.0, f64::from(u32::MAX)) as u32;
    let countdown_ms = if opts.delay_s.is_finite() && opts.delay_s > 0.0 {
        (f64::from(opts.delay_s) * 1000.0)
            .round()
            .clamp(0.0, f64::from(u32::MAX)) as u32
    } else {
        0
    };
    let initial = PlayStatus {
        playing: true,
        song_id: opts.song.id.clone(),
        title: opts.song.title.clone(),
        index: 0,
        total,
        elapsed_ms: 0,
        duration_ms,
        keys: Vec::new(),
        message: "准备中".to_string(),
        countdown_ms,
        waiting: false,
        bpm,
    };
    let shared = Arc::new(Shared {
        stop: AtomicBool::new(false),
        pause: AtomicBool::new(false),
        playing: AtomicBool::new(true),
        status: Mutex::new(initial),
    });

    let thread_shared = Arc::clone(&shared);
    let thread_console = Arc::clone(&console);
    let spawned = thread::Builder::new()
        .name("lyre-player".to_string())
        .spawn(move || run(thread_shared, opts, thread_console));

    match spawned {
        Ok(handle) => PlayerHandle {
            shared,
            thread: Some(handle),
        },
        Err(err) => {
            let message = format!("启动播放线程失败：{err}");
            console.warn(format!("[弹琴] {message}"));
            shared.playing.store(false, Ordering::Release);
            {
                let mut status = shared.status.lock();
                status.playing = false;
                status.countdown_ms = 0;
                status.message = message;
            }
            PlayerHandle {
                shared,
                thread: None,
            }
        }
    }
}

/// 当前前台窗口标题是否像游戏窗口（原神 / 星穹铁道 / 崩坏 / 鸣潮 / 绝区零 …）。
pub fn foreground_looks_like_game() -> bool {
    game_title_matches(&foreground_window_title())
}

// ---------------------------------------------------------------------------
// 播放线程
// ---------------------------------------------------------------------------

fn run(shared: Arc<Shared>, opts: PlayOptions, console: Arc<RingConsole>) {
    // 目标线程内持有守卫：退出时还原定时器精度。
    let _timer_guard = TimerPeriodGuard::acquire(true);
    boost_thread_priority_ex(false);

    let outcome = panic::catch_unwind(AssertUnwindSafe(|| play(&shared, &opts, &console)));
    if outcome.is_err() {
        // 展开阶段 KeyLatch 的 Drop 已经抬起按键，这里只需收尾状态。
        let message = "播放线程异常中止（已释放按键）";
        console.warn(format!("[弹琴] {message}"));
        finish(&shared, message);
    }
}

fn play(shared: &Arc<Shared>, opts: &PlayOptions, console: &Arc<RingConsole>) {
    let stop = &shared.stop;
    let pause = &shared.pause;
    let bpm = sanitize_bpm(opts.bpm, opts.song.tempo);

    if opts.song.events.is_empty() {
        let message = "曲谱没有可播放的事件";
        console.warn(format!("[弹琴] {message}"));
        finish(shared, message);
        return;
    }

    // 前台校验：不直接取消，而是等用户切回游戏（最多 30 秒，随时可停止）。
    // 从界面点「开始演奏」时前台必然是启动器自己，直接取消会让用户以为功能坏了。
    if opts.require_focus && !wait_for_game_window(shared, console) {
        let message = if stop.load(Ordering::Relaxed) {
            "已取消（等待游戏窗口期间停止）"
        } else {
            "等待游戏窗口超时，已取消本次演奏"
        };
        console.warn(format!("[弹琴] {message}"));
        finish(shared, message);
        return;
    }

    if !run_countdown(shared, opts.delay_s) {
        finish(shared, "已取消（倒计时期间停止）");
        return;
    }

    let stagger_s = f64::from(resolve_stagger_ms(opts)) / 1000.0;
    let mut latch = KeyLatch::new(Arc::clone(console));

    'playback: loop {
        let started = now_secs();
        publish(shared, |status| {
            status.playing = true;
            status.index = 0;
            status.elapsed_ms = 0;
            status.countdown_ms = 0;
            status.waiting = false;
            status.keys.clear();
            status.bpm = bpm;
            status.message = "演奏中".to_string();
        });

        for (idx, event) in opts.song.events.iter().enumerate() {
            let base_s = started + event_target_sec(event.t_ms, bpm);
            if !wait_until(base_s, stop, pause) {
                break 'playback;
            }
            let (keys, _clamped) = keys_for_notes(&event.notes, opts.transpose);
            let hold_s = resolve_hold_ms(opts.hold_ms, event.d_ms, bpm) / 1000.0;
            match play_event(&mut latch, &keys, base_s, hold_s, stagger_s, stop, pause) {
                Ok(true) => {}
                Ok(false) => break 'playback,
                Err(err) => {
                    console.warn(format!("[弹琴] 演奏中断：{err}"));
                    latch.release_all();
                    finish(shared, &format!("演奏中断：{err}"));
                    return;
                }
            }

            let elapsed = elapsed_ms(started);
            let keys_now = keys;
            publish(shared, |status| {
                status.index = (idx + 1).min(u32::MAX as usize) as u32;
                status.elapsed_ms = elapsed;
                status.keys = keys_now;
            });
        }

        // 一轮正常结束：进度停在满格，避免舍入导致进度条差几毫秒。
        publish(shared, |status| {
            status.index = status.total;
            status.elapsed_ms = status.duration_ms;
        });

        if !opts.looped || stop.load(Ordering::Relaxed) {
            break;
        }
        publish(shared, |status| {
            status.message = "循环等待中（1 秒后重新开始）".to_string();
        });
        if !sleep_interruptible_pausable(LOOP_GAP_S, stop, pause, true) {
            break;
        }
    }

    latch.release_all();
    let stopped = stop.load(Ordering::Relaxed);
    finish(shared, if stopped { "已停止" } else { "演奏完成" });
}

/// 等待游戏窗口切到前台；返回 `false` 表示被停止请求打断或超时。
/// 等待期间 `playing` 保持 `true`、`waiting` 置位，因此界面上的「停止」始终有效。
fn wait_for_game_window(shared: &Shared, console: &Arc<RingConsole>) -> bool {
    if foreground_looks_like_game() {
        return true;
    }
    console.info(format!(
        "[弹琴] 未检测到游戏窗口，等待切换到游戏后自动开始（最多 {} 秒，可随时停止）",
        GAME_WAIT_MAX_S as u32
    ));
    let deadline = now_secs() + GAME_WAIT_MAX_S;
    publish(shared, |status| {
        status.waiting = true;
        status.message = format!("等待切换到游戏窗口（最多 {} 秒）", GAME_WAIT_MAX_S as u32);
    });

    let mut ready = false;
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            break;
        }
        if foreground_looks_like_game() {
            ready = true;
            break;
        }
        let remain = deadline - now_secs();
        if remain <= 0.0 {
            break;
        }
        publish(shared, |status| {
            status.message = format!("等待切换到游戏窗口（剩 {remain:.0} 秒）");
        });
        std::thread::sleep(Duration::from_secs_f64(GAME_WAIT_TICK_S));
    }

    publish(shared, |status| status.waiting = false);
    ready
}

/// 倒计时期间刷新 `countdown_ms`；返回 `true` 表示可以开始演奏。
fn run_countdown(shared: &Shared, delay_s: f32) -> bool {
    let total_s = if delay_s.is_finite() && delay_s > 0.0 {
        f64::from(delay_s).min(MAX_DELAY_S)
    } else {
        0.0
    };
    if total_s <= 0.0 {
        return !shared.stop.load(Ordering::Relaxed);
    }
    let started = now_secs();
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            return false;
        }
        let remain_s = total_s - (now_secs() - started);
        if remain_s <= 0.0 {
            break;
        }
        publish(shared, |status| {
            status.countdown_ms =
                (remain_s * 1000.0).round().clamp(0.0, f64::from(u32::MAX)) as u32;
            status.message = format!("倒计时 {remain_s:.1}s");
        });
        let chunk = remain_s.min(TICK_S);
        if !sleep_interruptible_pausable(chunk, &shared.stop, &shared.pause, false) {
            return false;
        }
    }
    publish(shared, |status| status.countdown_ms = 0);
    !shared.stop.load(Ordering::Relaxed)
}

/// 播一个事件：按 `stagger_s` 逐个按下，保持 `hold_s` 后统一抬起。
/// `Ok(false)` 表示收到停止请求（按键由调用方/守卫释放）。
fn play_event(
    latch: &mut KeyLatch,
    keys: &[String],
    base_s: f64,
    hold_s: f64,
    stagger_s: f64,
    stop: &AtomicBool,
    pause: &AtomicBool,
) -> Result<bool, String> {
    if keys.is_empty() {
        return Ok(true);
    }
    for (offset, key) in keys.iter().enumerate() {
        if !wait_until(base_s + stagger_s * offset as f64, stop, pause) {
            return Ok(false);
        }
        latch.press(key)?;
    }
    let last_offset_s = stagger_s * keys.len().saturating_sub(1) as f64;
    let release_at = base_s + hold_s.max(last_offset_s + MIN_HOLD_MS / 1000.0);
    if !wait_until(release_at, stop, pause) {
        return Ok(false);
    }
    latch.release_all();
    Ok(true)
}

/// 精确等待到绝对时间 `target_s`（QPC 秒）：先用 OS 休眠分片，最后 2ms 才自旋，
/// 误差 ≤ 0.5ms 且几乎不占 CPU。返回 `false` 表示被停止请求打断。
fn wait_until(target_s: f64, stop: &AtomicBool, pause: &AtomicBool) -> bool {
    if stop.load(Ordering::Relaxed) {
        return false;
    }
    sleep_until_target_pausable(
        target_s,
        WAIT_ALLOW_EARLY_S,
        WAIT_CHUNK_S,
        stop,
        pause,
        false,
    )
}

/// 已按下的键登记簿；Drop 时兜底抬起，保证任何退出路径都不留卡键。
struct KeyLatch {
    console: Arc<RingConsole>,
    pressed: Vec<u16>,
}

impl KeyLatch {
    fn new(console: Arc<RingConsole>) -> Self {
        Self {
            console,
            pressed: Vec::new(),
        }
    }

    fn press(&mut self, key: &str) -> Result<(), String> {
        let vk = get_vk(&key.to_ascii_lowercase());
        if vk == 0 {
            return Err(format!("未知琴键：{key}"));
        }
        let packet =
            build_key_input(vk, false).map_err(|err| format!("构建按键 {key} 失败：{err}"))?;
        // 先登记再发送：即使 SendInput 部分失败，回收阶段也会补一个抬起事件。
        self.pressed.push(vk);
        send_inputs(&[packet]).map_err(|err| format!("发送按键 {key} 失败：{err}"))
    }

    fn release_all(&mut self) {
        if self.pressed.is_empty() {
            return;
        }
        let pressed = std::mem::take(&mut self.pressed);
        let mut packets = Vec::with_capacity(pressed.len());
        for vk in pressed {
            match build_key_input(vk, true) {
                Ok(packet) => packets.push(packet),
                Err(err) => self.console.warn(format!("[弹琴] 构建抬键失败：{err}")),
            }
        }
        if let Err(err) = send_inputs(&packets) {
            self.console.warn(format!("[弹琴] 抬键失败：{err}"));
        }
    }
}

impl Drop for KeyLatch {
    fn drop(&mut self) {
        self.release_all();
    }
}

// ---------------------------------------------------------------------------
// 纯函数（可单测）
// ---------------------------------------------------------------------------

/// 修正 BPM：非法值回退到曲谱 tempo，再夹到模型允许的范围。
pub(crate) fn sanitize_bpm(bpm: f32, fallback: f32) -> f32 {
    let candidate = if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else if fallback.is_finite() && fallback > 0.0 {
        fallback
    } else {
        DEFAULT_TEMPO
    };
    candidate.clamp(TEMPO_MIN, TEMPO_MAX)
}

/// 音乐时间 → 真实时间：`t_ms/1000 * 60/bpm`。
pub(crate) fn event_target_sec(t_ms: u32, bpm: f32) -> f64 {
    f64::from(t_ms) / 1000.0 * 60.0 / f64::from(sanitize_bpm(bpm, DEFAULT_TEMPO))
}

/// 按键保持时长（真实毫秒）：`clamp(hold_ms, 8, d_ms*0.9*60/bpm)`。
pub(crate) fn resolve_hold_ms(hold_ms: u32, d_ms: u32, bpm: f32) -> f64 {
    let bpm = sanitize_bpm(bpm, DEFAULT_TEMPO);
    let upper = (f64::from(d_ms) * 0.9 * 60.0 / f64::from(bpm)).max(MIN_HOLD_MS);
    f64::from(hold_ms).clamp(MIN_HOLD_MS, upper)
}

/// 和弦错开时长：0 视为未设置，回退到曲谱自带的 `stagger_ms`。
pub(crate) fn resolve_stagger_ms(opts: &PlayOptions) -> u32 {
    let raw = if opts.stagger_ms == 0 {
        opts.song.stagger_ms
    } else {
        opts.stagger_ms
    };
    raw.min(MAX_STAGGER_MS)
}

/// 标题是否像游戏窗口（大小写不敏感）。
pub(crate) fn game_title_matches(title: &str) -> bool {
    if title.trim().is_empty() {
        return false;
    }
    let lower = title.to_lowercase();
    GAME_TITLE_MARKERS
        .iter()
        .any(|marker| lower.contains(marker))
}

fn elapsed_ms(started_s: f64) -> u32 {
    let secs = (now_secs() - started_s).max(0.0);
    (secs * 1000.0).clamp(0.0, f64::from(u32::MAX)) as u32
}

fn publish(shared: &Shared, apply: impl FnOnce(&mut PlayStatus)) {
    let mut status = shared.status.lock();
    apply(&mut status);
}

fn finish(shared: &Shared, message: &str) {
    shared.playing.store(false, Ordering::Release);
    let mut status = shared.status.lock();
    status.playing = false;
    status.countdown_ms = 0;
    status.waiting = false;
    status.message = message.to_string();
}

/// 读取前台窗口标题（失败时返回空串）。
fn foreground_window_title() -> String {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
    };

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return String::new();
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 2];
        let read = GetWindowTextW(hwnd, &mut buf);
        if read <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..read as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyre::model::parse_text_song;

    fn sample_song() -> Song {
        parse_text_song("1 2 3 4", "测试曲").expect("parse")
    }

    fn sample_options(song: Song) -> PlayOptions {
        PlayOptions {
            song,
            bpm: 120.0,
            transpose: 0,
            hold_ms: 60,
            stagger_ms: 4,
            delay_s: 0.0,
            looped: false,
            require_focus: false,
        }
    }

    #[test]
    fn recognizes_game_window_titles_case_insensitively() {
        for title in [
            "Genshin Impact",
            "原神",
            "云·原神",
            "崩坏：星穹铁道",
            "鸣潮",
            "Wuthering Waves",
            "绝区零",
        ] {
            assert!(game_title_matches(title), "应识别为游戏窗口：{title}");
        }
        for title in [
            "",
            "  ",
            "Visual Studio Code",
            "记事本",
            "SuperFaye Launcher",
        ] {
            assert!(!game_title_matches(title), "不应识别为游戏窗口：{title}");
        }
    }

    #[test]
    fn hold_is_clamped_between_minimum_and_event_budget() {
        // 960ms 的事件在 60 BPM 下是 960ms，上限 = 960*0.9 = 864ms
        assert_eq!(resolve_hold_ms(2000, 960, 60.0), 864.0);
        assert_eq!(resolve_hold_ms(1, 960, 60.0), MIN_HOLD_MS);
        assert_eq!(resolve_hold_ms(60, 960, 60.0), 60.0);
        // 事件极短时也保证 8ms 下限
        assert_eq!(resolve_hold_ms(60, 10, 300.0), MIN_HOLD_MS);
        assert_eq!(resolve_hold_ms(0, 0, 120.0), MIN_HOLD_MS);
    }

    #[test]
    fn bpm_and_schedule_follow_the_contract_formula() {
        assert_eq!(sanitize_bpm(0.0, 90.0), 90.0);
        assert_eq!(sanitize_bpm(f32::NAN, 0.0), DEFAULT_TEMPO);
        assert_eq!(sanitize_bpm(10_000.0, 120.0), TEMPO_MAX);
        assert_eq!(sanitize_bpm(1.0, 120.0), TEMPO_MIN);

        // tempo=60 时事件时间就是真实毫秒；120 BPM 时减半。
        assert!((event_target_sec(1000, 60.0) - 1.0).abs() < 1e-9);
        assert!((event_target_sec(1000, 120.0) - 0.5).abs() < 1e-9);
        assert!((event_target_sec(0, 90.0)).abs() < 1e-9);
    }

    #[test]
    fn stagger_falls_back_to_song_value_and_is_capped() {
        let mut opts = sample_options(sample_song());
        opts.stagger_ms = 0;
        assert_eq!(resolve_stagger_ms(&opts), opts.song.stagger_ms);
        opts.stagger_ms = 40;
        assert_eq!(resolve_stagger_ms(&opts), 40);
        opts.stagger_ms = 99_999;
        assert_eq!(resolve_stagger_ms(&opts), MAX_STAGGER_MS);
    }

    #[test]
    fn default_status_is_stopped_and_empty() {
        let status = PlayStatus::default();
        assert!(!status.playing);
        assert_eq!(status.index, 0);
        assert_eq!(status.total, 0);
        assert!(status.keys.is_empty());
        assert_eq!(status.bpm, 0.0);
        let json = serde_json::to_value(&status).expect("serialize");
        for field in [
            "playing",
            "song_id",
            "title",
            "index",
            "total",
            "elapsed_ms",
            "duration_ms",
            "keys",
            "message",
            "countdown_ms",
            "waiting",
            "bpm",
        ] {
            assert!(json.get(field).is_some(), "缺少状态字段 {field}");
        }
    }

    #[test]
    fn empty_song_finishes_without_sending_keys() {
        let mut song = sample_song();
        song.events.clear();
        let mut handle = spawn_player(sample_options(song), Arc::new(RingConsole::new(64)));
        handle.join();
        assert!(!handle.is_playing());
        let status = handle.status();
        assert!(!status.playing);
        assert_eq!(status.countdown_ms, 0);
        assert!(status.message.contains("曲谱没有"), "{}", status.message);
    }

    #[test]
    fn stop_is_idempotent_and_finishes_quickly() {
        let song = sample_song();
        let mut handle = spawn_player(
            PlayOptions {
                delay_s: 5.0,
                ..sample_options(song)
            },
            Arc::new(RingConsole::new(64)),
        );
        std::thread::sleep(std::time::Duration::from_millis(30));
        handle.stop();
        handle.stop();
        handle.join();
        assert!(!handle.is_playing());
        assert!(!handle.status().playing);
    }

    #[test]
    fn focus_wait_stays_playing_and_can_be_stopped() {
        // 前台若不是游戏（测试机常态），开启 require_focus 应停在「等待游戏窗口」，
        // 而不是像旧逻辑那样直接取消，否则界面上的停止按钮会紧接着变灰。
        if foreground_looks_like_game() {
            return;
        }
        let mut handle = spawn_player(
            PlayOptions {
                delay_s: 0.0,
                require_focus: true,
                ..sample_options(sample_song())
            },
            Arc::new(RingConsole::new(64)),
        );
        std::thread::sleep(Duration::from_millis(150));

        let status = handle.status();
        assert!(status.playing, "等待期间 playing 必须保持 true");
        assert!(status.waiting, "应处于等待状态：{}", status.message);
        assert!(status.message.contains("等待"), "{}", status.message);

        handle.stop();
        handle.join();
        let after = handle.status();
        assert!(!after.playing, "停止后必须立刻结束");
        assert!(!after.waiting, "停止后不应残留等待标记");
        assert!(!after.message.contains("超时"), "{}", after.message);
    }
}
