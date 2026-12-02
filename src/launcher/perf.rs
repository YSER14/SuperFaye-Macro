//! FufuLauncher-style runtime performance guard.
//!
//! FufuLauncher keeps its own process out of the game's way instead of touching
//! the game: it lowers/raises its process priority, empties its working set when
//! minimized or every few minutes during gameplay, stops background timers and
//! media, and warns when its own CPU use stays high. This module implements the
//! same ideas for SuperFaye:
//!
//! * detect a running game every few seconds (the launcher never injects code
//!   into the game for this);
//! * switch to the configured process priority while gaming and restore Normal
//!   when the game exits;
//! * trim the working set right after the game starts and every
//!   `memory_trim_minutes`, plus whenever the window is minimized;
//! * sample the launcher's own CPU share and warn when it competes with the game.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::RwLock;
use serde_json::{Value, json};
use windows::Win32::Foundation::{FILETIME, HWND};
use windows::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetProcessTimes,
    HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_CREATION_FLAGS,
    SetPriorityClass, SetProcessWorkingSetSize,
};
use windows::Win32::UI::WindowsAndMessaging::IsIconic;

use super::config::LauncherConfigStore;
use super::{game, win};
use crate::core::console::RingConsole;

const TICK: Duration = Duration::from_secs(5);
const CPU_WARN_PERCENT: f64 = 30.0;
/// 5 minutes of samples at 5 s each.
const CPU_WARN_TICKS: u32 = 60;
const CPU_WARN_COOLDOWN_SECS: u64 = 600;

fn epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Maps a validated config value to the Win32 priority class.
fn priority_class(name: &str) -> PROCESS_CREATION_FLAGS {
    match name {
        "idle" => IDLE_PRIORITY_CLASS,
        "below_normal" => BELOW_NORMAL_PRIORITY_CLASS,
        "above_normal" => ABOVE_NORMAL_PRIORITY_CLASS,
        "high" => HIGH_PRIORITY_CLASS,
        _ => NORMAL_PRIORITY_CLASS,
    }
}

/// CPU share in percent from two `GetProcessTimes` samples.
fn cpu_percent(previous_100ns: u64, current_100ns: u64, elapsed: Duration, cores: usize) -> f64 {
    let seconds = elapsed.as_secs_f64();
    if seconds <= 0.0 || cores == 0 {
        return 0.0;
    }
    let delta = current_100ns.saturating_sub(previous_100ns) as f64;
    (delta / 10_000_000.0) / seconds / cores as f64 * 100.0
}

fn process_cpu_time() -> Option<u64> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
        .ok()?;
    }
    let total = |time: FILETIME| {
        (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
    };
    Some(total(kernel) + total(user))
}

/// Owns the monitor thread and the status the UI reads.
pub struct PerfMonitor {
    config: Arc<LauncherConfigStore>,
    console: Arc<RingConsole>,
    game_running: AtomicBool,
    priority: RwLock<String>,
    trims: AtomicU32,
    last_trim_epoch: AtomicU64,
    main_hwnd: AtomicIsize,
    cpu_percent_tenths: AtomicU32,
    cpu_high_ticks: AtomicU32,
    last_cpu_warning: AtomicU64,
    warned_at: AtomicU64,
}

impl PerfMonitor {
    pub fn start(config: Arc<LauncherConfigStore>, console: Arc<RingConsole>) -> Arc<Self> {
        let monitor = Arc::new(Self {
            config,
            console,
            game_running: AtomicBool::new(false),
            priority: RwLock::new("normal".to_string()),
            trims: AtomicU32::new(0),
            last_trim_epoch: AtomicU64::new(0),
            main_hwnd: AtomicIsize::new(0),
            cpu_percent_tenths: AtomicU32::new(0),
            cpu_high_ticks: AtomicU32::new(0),
            last_cpu_warning: AtomicU64::new(0),
            warned_at: AtomicU64::new(0),
        });
        let worker = Arc::clone(&monitor);
        if cfg!(test) {
            // Unit tests construct AppState many times; a monitor thread per
            // instance would spawn dozens of sleepers and touch process priority.
            return monitor;
        }
        if let Err(err) = std::thread::Builder::new()
            .name("LauncherPerf".into())
            .spawn(move || worker.run())
        {
            monitor
                .console
                .warn(format!("[性能] 无法启动性能监控线程：{err}"));
        }
        monitor
    }

    pub fn set_main_window(&self, hwnd: isize) {
        self.main_hwnd.store(hwnd, Ordering::Release);
    }

    pub fn game_running(&self) -> bool {
        self.game_running.load(Ordering::Acquire)
    }

    /// Called by the launcher right after a successful start so directory scans
    /// defer immediately instead of waiting for the next monitor tick.
    pub fn note_launch(&self) {
        self.game_running.store(true, Ordering::Release);
    }

    pub fn trim_now(&self, reason: &str) -> Result<(), String> {
        match unsafe {
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX)
        } {
            Ok(()) => {
                self.trims.fetch_add(1, Ordering::Relaxed);
                self.last_trim_epoch.store(epoch_secs(), Ordering::Relaxed);
                self.console
                    .info(format!("[性能] 已回收启动器工作集（{reason}）"));
                Ok(())
            }
            Err(err) => {
                let message = format!("[性能] 内存回收失败（{reason}）：{err}");
                self.console.warn(message.clone());
                Err(message)
            }
        }
    }

    /// Re-apply the configured priority after the user edits performance settings.
    pub fn on_config_changed(&self) {
        let config = self.config.snapshot();
        if !config.performance_mode {
            self.apply_priority("normal");
        } else if self.game_running() {
            self.apply_priority(&config.game_priority);
        }
    }

    pub fn status(&self) -> Value {
        let config = self.config.snapshot();
        json!({
            "game_running": self.game_running(),
            "performance_mode": config.performance_mode,
            "game_priority": config.game_priority,
            "priority": self.priority.read().clone(),
            "trim_minutes": config.memory_trim_minutes,
            "trims": self.trims.load(Ordering::Relaxed),
            "last_trim_epoch": self.last_trim_epoch.load(Ordering::Relaxed),
            "cpu_percent": self.cpu_percent_tenths.load(Ordering::Relaxed) as f64 / 10.0,
            "last_cpu_warning_epoch": self.warned_at.load(Ordering::Relaxed),
            "minimized": self.is_minimized(),
        })
    }

    fn is_minimized(&self) -> bool {
        let hwnd = self.main_hwnd.load(Ordering::Acquire);
        hwnd != 0 && unsafe { IsIconic(HWND(hwnd as *mut core::ffi::c_void)) }.as_bool()
    }

    fn apply_priority(&self, name: &str) {
        let class = priority_class(name);
        match unsafe { SetPriorityClass(GetCurrentProcess(), class) } {
            Ok(()) => {
                *self.priority.write() = name.to_string();
            }
            Err(err) => {
                self.console
                    .warn(format!("[性能] 无法设置进程优先级 {name}：{err}"));
            }
        }
    }

    fn detect_game(config: &super::config::LauncherConfig) -> bool {
        let client = game::inspect(Path::new(&config.game_dir), &config.custom_game_exe);
        let Some(exe) = client.executable else {
            return false;
        };
        win::game_processes(Some(&exe))
            .map(|processes| !processes.is_empty())
            .unwrap_or(false)
    }

    fn run(self: Arc<Self>) {
        let cores = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1);
        let mut active = false;
        let mut next_trim = Instant::now();
        let mut next_idle_trim = Instant::now();
        let mut cpu_baseline = process_cpu_time();
        let mut cpu_sampled_at = Instant::now();
        loop {
            std::thread::sleep(TICK);
            let config = self.config.snapshot();
            let running = Self::detect_game(&config);
            self.game_running.store(running, Ordering::Release);

            if let (Some(previous), Some(current)) = (cpu_baseline, process_cpu_time()) {
                let elapsed = cpu_sampled_at.elapsed();
                let percent = cpu_percent(previous, current, elapsed, cores);
                self.cpu_percent_tenths
                    .store((percent * 10.0).round() as u32, Ordering::Relaxed);
                cpu_baseline = Some(current);
                cpu_sampled_at = Instant::now();
                self.track_cpu_warning(percent, running);
            }

            if !config.performance_mode {
                if active {
                    active = false;
                    self.apply_priority("normal");
                }
                continue;
            }

            if running && !active {
                active = true;
                self.apply_priority(&config.game_priority);
                let interval = Duration::from_secs(u64::from(config.memory_trim_minutes) * 60);
                next_trim = Instant::now() + interval;
                let _ = self.trim_now("游戏启动");
                self.console.info(format!(
                    "[性能] 进入游戏模式：启动器优先级 {}，每 {} 分钟回收一次内存",
                    config.game_priority, config.memory_trim_minutes
                ));
            } else if !running && active {
                active = false;
                self.apply_priority("normal");
                self.console.info("[性能] 游戏已结束，恢复启动器优先级");
            } else if active && *self.priority.read() != config.game_priority {
                self.apply_priority(&config.game_priority);
            }

            let interval = Duration::from_secs(u64::from(config.memory_trim_minutes) * 60);
            if active && Instant::now() >= next_trim {
                let _ = self.trim_now("游戏运行中定时回收");
                next_trim = Instant::now() + interval;
            }
            if !running && self.is_minimized() && Instant::now() >= next_idle_trim {
                let _ = self.trim_now("窗口最小化");
                next_idle_trim = Instant::now() + interval;
            }
        }
    }

    fn track_cpu_warning(&self, percent: f64, running: bool) {
        if !running || percent <= CPU_WARN_PERCENT {
            self.cpu_high_ticks.store(0, Ordering::Relaxed);
            return;
        }
        let ticks = self.cpu_high_ticks.fetch_add(1, Ordering::Relaxed) + 1;
        if ticks < CPU_WARN_TICKS {
            return;
        }
        self.cpu_high_ticks.store(0, Ordering::Relaxed);
        let now = epoch_secs();
        if now.saturating_sub(self.last_cpu_warning.load(Ordering::Relaxed)) < CPU_WARN_COOLDOWN_SECS {
            return;
        }
        self.last_cpu_warning.store(now, Ordering::Relaxed);
        self.warned_at.store(now, Ordering::Relaxed);
        self.console.warn(format!(
            "[性能] 启动器自身占用约 {percent:.0}% CPU 已持续 5 分钟，可能影响游戏帧率；可最小化启动器或关闭键鼠浮层"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_names_map_to_win32_classes() {
        assert_eq!(priority_class("idle").0, IDLE_PRIORITY_CLASS.0);
        assert_eq!(
            priority_class("below_normal").0,
            BELOW_NORMAL_PRIORITY_CLASS.0
        );
        assert_eq!(priority_class("high").0, HIGH_PRIORITY_CLASS.0);
        assert_eq!(priority_class("unknown").0, NORMAL_PRIORITY_CLASS.0);
    }

    #[test]
    fn cpu_share_is_normalized_by_core_count() {
        // One second of CPU time over two seconds wall clock on 4 cores.
        let percent = cpu_percent(0, 10_000_000, Duration::from_secs(2), 4);
        assert!((percent - 12.5).abs() < 0.001, "{percent}");
        assert_eq!(cpu_percent(10, 10, Duration::from_secs(0), 4), 0.0);
    }

    #[test]
    fn trimming_updates_the_reported_counters() {
        let dir = tempfile::tempdir().unwrap();
        let config = Arc::new(LauncherConfigStore::load_or_default(
            &dir.path().join("launcher.json"),
        ));
        let console = Arc::new(RingConsole::default());
        let monitor = PerfMonitor::start(config, console);
        monitor.trim_now("test").unwrap();
        let status = monitor.status();
        assert_eq!(status["trims"], 1);
        assert!(status["last_trim_epoch"].as_u64().unwrap_or(0) > 0);
        assert_eq!(status["performance_mode"], true);
    }
}
