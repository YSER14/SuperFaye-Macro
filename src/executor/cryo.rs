use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::automation::detection::capture::capture_screen;
use crate::automation::detection::cryo::{CryoRegions, has_ice_icon};
use crate::engine::coordinate::get_client_origin;
use crate::launcher::is_game_process;

pub(crate) const SPEED_ON_ICE: f64 = 0.85;
const SAMPLE_INTERVAL: Duration = Duration::from_millis(40);
const CALIBRATION_INTERVAL: Duration = Duration::from_secs(2);
const OFF: u8 = 0;
const WAITING: u8 = 1;
const CLEAR: u8 = 2;
const ICED: u8 = 3;
const UNAVAILABLE: u8 = 4;
const ERROR: u8 = 5;

#[derive(Debug, Default)]
pub(crate) struct CryoSignal {
    enabled: AtomicBool,
    window: AtomicIsize,
    level: AtomicU8,
}

impl CryoSignal {
    pub(crate) fn tracking(&self) -> bool {
        self.enabled.load(Ordering::Relaxed) && self.window.load(Ordering::Relaxed) != 0
    }

    pub(crate) fn speed(&self) -> f64 {
        if self.enabled.load(Ordering::Acquire)
            && self.level.load(Ordering::Acquire) == ICED
            && self.is_foreground()
        {
            SPEED_ON_ICE
        } else {
            1.0
        }
    }

    fn is_foreground(&self) -> bool {
        let hwnd = self.window.load(Ordering::Acquire);
        hwnd != 0 && unsafe { GetForegroundWindow().0 as isize == hwnd }
    }

    fn publish(&self, hwnd: isize, level: u8) {
        self.window.store(hwnd, Ordering::Release);
        self.level.store(level, Ordering::Release);
    }

    fn status(&self) -> &'static str {
        if !self.enabled.load(Ordering::Acquire) {
            return "off";
        }
        match self.level.load(Ordering::Acquire) {
            OFF => "off",
            ERROR => "error",
            level if self.is_foreground() => match level {
                CLEAR => "clear",
                ICED => "iced",
                UNAVAILABLE => "unavailable",
                _ => "waiting",
            },
            _ => "waiting",
        }
    }
}

struct Worker {
    stop: Sender<()>,
    thread: JoinHandle<()>,
}

#[derive(Default)]
pub(super) struct CryoMonitor {
    signal: Arc<CryoSignal>,
    worker: Mutex<Option<Worker>>,
}

impl CryoMonitor {
    pub(super) fn refresh(&self, enabled: impl FnOnce() -> bool) -> std::io::Result<()> {
        let mut worker = self.worker.lock();
        if !enabled() {
            self.signal.enabled.store(false, Ordering::Release);
            if let Some(worker) = worker.take() {
                let _ = worker.stop.send(());
                let _ = worker.thread.join();
            }
            self.signal.publish(0, OFF);
            return Ok(());
        }
        if worker
            .as_ref()
            .is_some_and(|worker| !worker.thread.is_finished())
        {
            return Ok(());
        }
        self.signal.publish(0, WAITING);
        self.signal.enabled.store(true, Ordering::Release);
        let (stop, recv) = mpsc::channel();
        let signal = Arc::clone(&self.signal);
        match std::thread::Builder::new()
            .name("MacroCryoDetection".into())
            .spawn(move || detect_loop(signal, recv))
        {
            Ok(thread) => {
                *worker = Some(Worker { stop, thread });
                Ok(())
            }
            Err(err) => {
                self.signal.publish(0, ERROR);
                Err(err)
            }
        }
    }

    pub(super) fn status(&self) -> &'static str {
        self.signal.status()
    }

    pub(super) fn signal(&self) -> Arc<CryoSignal> {
        Arc::clone(&self.signal)
    }
}

impl Drop for CryoMonitor {
    fn drop(&mut self) {
        let _ = self.refresh(|| false);
    }
}

#[derive(Default)]
struct IceState {
    active: bool,
    consecutive: u8,
}

impl IceState {
    fn observe(&mut self, detected: bool) -> bool {
        if self.active == detected {
            self.consecutive = 0;
        } else {
            self.consecutive += 1;
            if self.consecutive >= if detected { 3 } else { 4 } {
                self.active = detected;
                self.consecutive = 0;
            }
        }
        self.active
    }
}

fn get_foreground() -> (isize, u32) {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        if !hwnd.0.is_null() {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        (hwnd.0 as isize, pid)
    }
}

#[derive(Default)]
struct GameCapture {
    client: Option<(i32, i32, i32, i32)>,
    calibrated: Option<[i32; 4]>,
    calibrate_at: Option<Instant>,
}

impl GameCapture {
    fn read(&mut self, hwnd: isize) -> Option<bool> {
        if unsafe { GetForegroundWindow().0 as isize } != hwnd {
            return None;
        }
        let client = get_client_origin(hwnd)?;
        let regions = CryoRegions::for_client(client)?;
        let now = Instant::now();
        if self.client != Some(client) || self.calibrate_at.is_none_or(|at| now >= at) {
            if self.client != Some(client) {
                self.calibrated = None;
            }
            self.client = Some(client);
            self.calibrate_at = Some(now + CALIBRATION_INTERVAL);
            if let Ok(frame) = capture_screen(regions.calibration_region()) {
                self.calibrated = regions.calibrated_region(&frame).or(self.calibrated);
            }
        }
        let fallback = regions.fallback_region();
        let primary = self.calibrated.unwrap_or(fallback);
        let read = |region| {
            if unsafe { GetForegroundWindow().0 as isize } != hwnd {
                return None;
            }
            let frame = capture_screen(region).ok()?;
            frame
                .bgra
                .chunks_exact(4)
                .any(|p| p[0].max(p[1]).max(p[2]) > 12)
                .then(|| has_ice_icon(&frame, client.3))
        };
        match read(primary) {
            Some(true) => Some(true),
            result if primary == fallback => result,
            result => match read(fallback) {
                Some(true) => Some(true),
                fallback => result.or(fallback),
            },
        }
    }
}

fn detect_loop(signal: Arc<CryoSignal>, stop: Receiver<()>) {
    let mut last = (0, 0);
    let mut game = false;
    let mut ice = IceState::default();
    let mut capture = GameCapture::default();
    loop {
        let started = Instant::now();
        let foreground = get_foreground();
        if foreground != last {
            signal.publish(0, WAITING);
            game = foreground.1 != 0 && is_game_process(foreground.1);
            last = foreground;
            ice = IceState::default();
            capture = GameCapture::default();
        }
        if game {
            let read = capture.read(foreground.0);
            if get_foreground() != foreground {
                signal.publish(0, WAITING);
                ice = IceState::default();
            } else {
                let level = match read {
                    Some(hit) if ice.observe(hit) => ICED,
                    Some(_) => CLEAR,
                    None => {
                        ice = IceState::default();
                        UNAVAILABLE
                    }
                };
                signal.publish(foreground.0, level);
            }
        }
        let interval = if game {
            SAMPLE_INTERVAL
        } else {
            Duration::from_millis(120)
        };
        if stop.recv_timeout(interval.saturating_sub(started.elapsed()))
            != Err(RecvTimeoutError::Timeout)
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detection_requires_consecutive_samples_in_both_directions() {
        let mut state = IceState::default();
        for sample in [true, true, false, true, true] {
            assert!(!state.observe(sample));
        }
        assert!(state.observe(true));
        for sample in [false, false, true, false, false, false] {
            assert!(state.observe(sample));
        }
        assert!(!state.observe(false));
    }
}
