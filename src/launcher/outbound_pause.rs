use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::{Value, json};
use windows::Win32::Foundation::{ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::NetworkManagement::WindowsFilteringPlatform::*;
use windows::Win32::System::Rpc::RPC_C_AUTHN_WINNT;
use windows::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, GetExitCodeProcess, OpenEventW, OpenProcess,
    PROCESS_SYNCHRONIZE, SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForMultipleObjects,
    WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{PCWSTR, PWSTR, w};

use super::win::{Handle, shell_open};

const COMMAND: &str = "--launcher-pause-outbound";
const MIN_MS: u32 = 100;
const MAX_MS: u32 = 60_000;
const BAD_ARGS: u32 = 2;
const CONTROL_ERROR: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MacroOutboundSetting {
    PauseMs(u32),
    Restore,
}

impl MacroOutboundSetting {
    pub(crate) fn to_json_value(self) -> Value {
        match self {
            Self::PauseMs(ms) => json!(ms),
            Self::Restore => json!("restore"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MacroOutboundError {
    Interrupted,
    Failed(String),
}

/// Parses and validates a macro `["outbound", duration_ms | "restore"]` row.
pub(crate) fn parse_macro_outbound_row(arr: &[Value]) -> Result<MacroOutboundSetting, String> {
    let val = arr
        .get(1)
        .ok_or("outbound 指令缺少阻断时长（100–60000 ms）或 restore 参数")?;
    let from_num = |n: i64| -> Result<MacroOutboundSetting, String> {
        u32::try_from(n)
            .ok()
            .filter(|ms| valid_duration(*ms))
            .map(MacroOutboundSetting::PauseMs)
            .ok_or_else(|| format!("出站阻断时长须在 {MIN_MS}–{MAX_MS} 毫秒（0.1–60 秒）之间"))
    };
    match val {
        Value::Bool(false) => Ok(MacroOutboundSetting::Restore),
        Value::Bool(true) => Err(format!(
            "outbound 指令需填写 {MIN_MS}–{MAX_MS} 毫秒时长或 restore"
        )),
        Value::Number(num) => {
            if let Some(i) = num.as_i64() {
                from_num(i)
            } else if let Some(u) = num.as_u64() {
                i64::try_from(u)
                    .map_err(|_| format!("出站阻断时长须在 {MIN_MS}–{MAX_MS} 毫秒之间"))
                    .and_then(from_num)
            } else if let Some(f) = num.as_f64() && f.is_finite() {
                from_num(f.round() as i64)
            } else {
                Err(format!(
                    "outbound 指令需填写 {MIN_MS}–{MAX_MS} 毫秒时长或 restore"
                ))
            }
        }
        Value::String(text) => {
            let trimmed = text.trim();
            let lower = trimmed.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "restore" | "off" | "stop" | "cancel" | "false"
            ) || matches!(trimmed, "恢复" | "取消" | "结束")
            {
                Ok(MacroOutboundSetting::Restore)
            } else if let Ok(i) = trimmed.parse::<i64>() {
                from_num(i)
            } else if let Ok(f) = trimmed.parse::<f64>() && f.is_finite() {
                from_num(f.round() as i64)
            } else {
                Err(format!(
                    "出站阻断参数 `{trimmed}` 无效，请填写 {MIN_MS}–{MAX_MS} 毫秒或 restore"
                ))
            }
        }
        _ => Err(format!(
            "outbound 指令缺少有效的阻断时长（{MIN_MS}–{MAX_MS} ms）或 restore 参数"
        )),
    }
}

#[cfg(test)]
type TestMonitor = Arc<dyn Fn(&Mutex<State>, &Path, u32) -> Result<(), String> + Send + Sync>;

#[derive(Default)]
pub(super) struct OutboundPause {
    state: Arc<Mutex<State>>,
    #[cfg(test)]
    test_monitor: Mutex<Option<TestMonitor>>,
}

#[derive(Default)]
struct State {
    next_id: u64,
    job: Option<Job>,
    error: Option<String>,
    error_job_id: u64,
}

struct Job {
    id: u64,
    exe: PathBuf,
    until: Option<Instant>,
    restore: bool,
}

impl OutboundPause {
    pub(super) fn status(&self, configured: Option<&Path>) -> Value {
        let state = self.state.lock();
        let job = state.job.as_ref();
        let until = job.and_then(|job| job.until);
        let phase = match job {
            Some(job) if job.restore => "restoring",
            Some(_) if until.is_some() => "active",
            Some(_) => "starting",
            None => "idle",
        };
        json!({
            "phase": phase,
            "target": job.map(|job| job.exe.as_path()).or(configured).map(Path::to_string_lossy),
            "available": configured.is_some(),
            "remaining_ms": until.map(|until| until.saturating_duration_since(Instant::now()).as_millis() as u64),
            "error": state.error,
        })
    }

    pub(super) fn start(&self, exe: PathBuf, millis: u64) -> Result<(), String> {
        let _ = self.spawn_job(exe, millis, false)?;
        Ok(())
    }

    fn spawn_job(&self, exe: PathBuf, millis: u64, skip_exe_file_check: bool) -> Result<u64, String> {
        let millis = u32::try_from(millis)
            .ok()
            .filter(|ms| valid_duration(*ms))
            .ok_or("阻断时长须为 0.1 到 60 秒")?;
        if !valid_exe_path(&exe, !skip_exe_file_check) {
            return Err("当前游戏可执行文件不可用".into());
        }
        let mut state = self.state.lock();
        if state.job.is_some() {
            return Err("已有临时阻断任务正在运行".into());
        }
        state.next_id = state.next_id.wrapping_add(1).max(1);
        let job_id = state.next_id;
        state.error = None;
        state.error_job_id = 0;
        state.job = Some(Job {
            id: job_id,
            exe: exe.clone(),
            until: None,
            restore: false,
        });
        let shared = Arc::clone(&self.state);
        #[cfg(test)]
        let mock = self.test_monitor.lock().clone();
        let spawned = std::thread::Builder::new()
            .name("LauncherOutboundPause".into())
            .spawn(move || {
                #[cfg(test)]
                let result = if let Some(mock) = mock {
                    mock(&shared, &exe, millis)
                } else {
                    monitor(&shared, &exe, millis)
                };
                #[cfg(not(test))]
                let result = monitor(&shared, &exe, millis);
                let mut state = shared.lock();
                if let Err(err) = result {
                    state.error_job_id = job_id;
                    state.error = Some(err);
                } else {
                    state.error_job_id = 0;
                    state.error = None;
                }
                state.job = None;
            });
        if let Err(err) = spawned {
            state.job = None;
            return Err(format!("启动阻断监视线程失败：{err}"));
        }
        Ok(job_id)
    }

    pub(super) fn restore(&self) {
        if let Some(job) = self.state.lock().job.as_mut() {
            job.restore = true;
        }
    }

    /// Restores an active job if any, waiting briefly for the monitor thread to tear down.
    pub(super) fn restore_for_macro(&self, stop: Option<&AtomicBool>) -> bool {
        let target_id = {
            let mut state = self.state.lock();
            let Some(job) = state.job.as_mut() else {
                return false;
            };
            job.restore = true;
            job.id
        };
        let deadline = Instant::now() + Duration::from_millis(if stop.is_some() { 1000 } else { 350 });
        while Instant::now() < deadline {
            if let Some(stop_flag) = stop
                && stop_flag.load(Ordering::Acquire)
            {
                break;
            }
            let still_running = self
                .state
                .lock()
                .job
                .as_ref()
                .is_some_and(|job| job.id == target_id);
            if !still_running {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }

    /// Starts outbound block for a macro, replacing any still-active prior block, and waits until
    /// WFP rules are committed (`active`) before advancing to subsequent macro steps.
    pub(super) fn start_for_macro(
        &self,
        exe: PathBuf,
        millis: u32,
        stop: &AtomicBool,
    ) -> Result<(), MacroOutboundError> {
        #[cfg(test)]
        let has_mock = self.test_monitor.lock().is_some();
        #[cfg(not(test))]
        let has_mock = false;
        let wait_idle_deadline = Instant::now() + Duration::from_secs(3);
        let job_id = loop {
            if stop.load(Ordering::Acquire) {
                return Err(MacroOutboundError::Interrupted);
            }
            {
                let mut state = self.state.lock();
                if let Some(job) = state.job.as_mut() {
                    job.restore = true;
                } else {
                    drop(state);
                    break self
                        .spawn_job(exe, u64::from(millis), has_mock)
                        .map_err(MacroOutboundError::Failed)?;
                }
            }
            if Instant::now() >= wait_idle_deadline {
                return Err(MacroOutboundError::Failed(
                    "等待上一段出站阻断结束超时".into(),
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        };

        loop {
            if stop.load(Ordering::Acquire) {
                if let Some(job) = self.state.lock().job.as_mut().filter(|j| j.id == job_id) {
                    job.restore = true;
                }
                return Err(MacroOutboundError::Interrupted);
            }
            {
                let state = self.state.lock();
                if let Some(job) = state.job.as_ref().filter(|j| j.id == job_id) {
                    if job.until.is_some() {
                        return Ok(());
                    }
                } else {
                    if state.error_job_id == job_id
                        && let Some(err) = state.error.clone()
                    {
                        return Err(MacroOutboundError::Failed(err));
                    }
                    return if stop.load(Ordering::Acquire) {
                        Err(MacroOutboundError::Interrupted)
                    } else {
                        Ok(())
                    };
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[cfg(test)]
    pub(super) fn set_test_monitor(
        &self,
        handler: impl Fn(u32, &dyn Fn(), &dyn Fn() -> bool) -> Result<(), String>
            + Send
            + Sync
            + 'static,
    ) {
        let adapter: TestMonitor = Arc::new(move |shared, _exe, millis| {
            let mark_active = || {
                let mut state = shared.lock();
                if let Some(job) = state.job.as_mut() {
                    job.until = Some(
                        Instant::now() + Duration::from_millis(u64::from(millis)),
                    );
                }
            };
            let is_restored = || {
                shared
                    .lock()
                    .job
                    .as_ref()
                    .is_none_or(|job| job.restore)
            };
            handler(millis, &mark_active, &is_restored)
        });
        *self.test_monitor.lock() = Some(adapter);
    }
}

fn valid_duration(ms: u32) -> bool {
    (MIN_MS..=MAX_MS).contains(&ms)
}

fn valid_exe(path: &Path) -> bool {
    valid_exe_path(path, true)
}

fn valid_exe_path(path: &Path, require_file: bool) -> bool {
    path.is_absolute()
        && path
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && (!require_file || path.is_file())
}

fn event_name(token: &str, suffix: &str) -> Vec<u16> {
    format!(r"Local\SuperFaye.OutboundPause.{token}.{suffix}")
        .encode_utf16()
        .chain(Some(0))
        .collect()
}

fn monitor(shared: &Mutex<State>, exe: &Path, millis: u32) -> Result<(), String> {
    let launcher = std::env::current_exe().map_err(|err| err.to_string())?;
    let directory = launcher.parent().ok_or("找不到启动器所在目录")?;
    let path = exe
        .to_str()
        .filter(|s| !s.contains('"'))
        .ok_or("游戏路径无法传给辅助进程")?;
    let token = format!("{:032x}", rand::random::<u128>());
    let start_name = event_name(&token, "start");
    let cancel_name = event_name(&token, "cancel");
    let started = Handle(
        unsafe { CreateEventW(None, true, false, PCWSTR(start_name.as_ptr())) }
            .map_err(|err| format!("创建启动信号失败：{err}"))?,
    );
    let cancel = Handle(
        unsafe { CreateEventW(None, true, false, PCWSTR(cancel_name.as_ptr())) }
            .map_err(|err| format!("创建恢复信号失败：{err}"))?,
    );
    if shared.lock().job.as_ref().is_some_and(|job| job.restore) {
        return Ok(());
    }
    let args = format!(
        "{COMMAND} {token} {millis} {} \"{path}\"",
        std::process::id()
    );
    let process = shell_open(&launcher, directory, &args, w!("runas"), SW_HIDE.0)
        .map_err(|err| {
            if err.code() == ERROR_CANCELLED.to_hresult() {
                "已取消管理员权限确认".to_string()
            } else {
                format!("启动管理员辅助进程失败：{err}")
            }
        })?
        .ok_or("未获取管理员辅助进程句柄")?;

    let mut sent_restore = false;
    let mut acknowledged = false;
    loop {
        {
            let mut state = shared.lock();
            let job = state.job.as_mut().ok_or("临时阻断任务已结束")?;
            if job.restore && !sent_restore {
                unsafe { SetEvent(cancel.0) }.map_err(|err| format!("发送恢复信号失败：{err}"))?;
                sent_restore = true;
            }
            if !acknowledged && unsafe { WaitForSingleObject(started.0, 0) } == WAIT_OBJECT_0 {
                job.until = Some(Instant::now() + Duration::from_millis(u64::from(millis)));
                acknowledged = true;
            }
        }
        match unsafe { WaitForSingleObject(process.0, 10) } {
            WAIT_TIMEOUT => continue,
            WAIT_OBJECT_0 => break,
            _ => return Err("无法读取临时阻断任务状态，系统将在会话结束后清理".into()),
        }
    }
    let mut code = 0;
    unsafe { GetExitCodeProcess(process.0, &mut code) }.map_err(|err| err.to_string())?;
    match code {
        0 => Ok(()),
        BAD_ARGS => Err("临时阻断参数无效或游戏文件已移除".into()),
        CONTROL_ERROR => Err("管理员辅助进程无法读取任务控制信号".into()),
        _ => Err(format!("Windows 筛选平台操作失败（0x{code:08X}）")),
    }
}

struct FilterSession(HANDLE);

impl Drop for FilterSession {
    fn drop(&mut self) {
        unsafe { FwpmEngineClose0(self.0) };
    }
}

struct AppId(*mut FWP_BYTE_BLOB);

impl Drop for AppId {
    fn drop(&mut self) {
        let mut data = self.0.cast();
        unsafe { FwpmFreeMemory0(&mut data) };
    }
}

fn check(code: u32) -> Result<(), u32> {
    if code == 0 { Ok(()) } else { Err(code) }
}

fn filter_session(exe: &Path) -> Result<FilterSession, u32> {
    let filename: Vec<_> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut appid = std::ptr::null_mut();
    unsafe {
        check(FwpmGetAppIdFromFileName0(
            PCWSTR(filename.as_ptr()),
            &mut appid,
        ))?
    };
    let appid = AppId(appid);
    let mut engine = HANDLE::default();
    let params = FWPM_SESSION0 {
        flags: FWPM_SESSION_FLAG_DYNAMIC,
        txnWaitTimeoutInMSec: 3000,
        ..Default::default()
    };
    unsafe {
        check(FwpmEngineOpen0(
            PCWSTR::null(),
            RPC_C_AUTHN_WINNT,
            None,
            Some(&params),
            &mut engine,
        ))?
    };
    let session = FilterSession(engine);
    let mut condition = FWPM_FILTER_CONDITION0 {
        fieldKey: FWPM_CONDITION_ALE_APP_ID,
        matchType: FWP_MATCH_EQUAL,
        conditionValue: FWP_CONDITION_VALUE0 {
            r#type: FWP_BYTE_BLOB_TYPE,
            Anonymous: FWP_CONDITION_VALUE0_0 { byteBlob: appid.0 },
        },
    };
    unsafe { check(FwpmTransactionBegin0(engine, 0))? };
    for layer in [
        FWPM_LAYER_ALE_AUTH_CONNECT_V4,
        FWPM_LAYER_ALE_AUTH_CONNECT_V6,
    ] {
        let filter = FWPM_FILTER0 {
            displayData: FWPM_DISPLAY_DATA0 {
                name: PWSTR(w!("SuperFaye Launcher 临时出站阻断").0.cast_mut()),
                ..Default::default()
            },
            layerKey: layer,
            subLayerKey: FWPM_SUBLAYER_UNIVERSAL,
            numFilterConditions: 1,
            filterCondition: &mut condition,
            action: FWPM_ACTION0 {
                r#type: FWP_ACTION_BLOCK,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe { check(FwpmFilterAdd0(engine, &filter, None, None))? };
    }
    unsafe { check(FwpmTransactionCommit0(engine))? };
    Ok(session)
}

fn run_helper(token: &str, millis: u32, parent: u32, exe: &Path) -> Result<(), u32> {
    if token.len() != 32
        || !token.bytes().all(|c| c.is_ascii_hexdigit())
        || !valid_duration(millis)
        || !valid_exe(exe)
    {
        return Err(BAD_ARGS);
    }
    let start_name = event_name(token, "start");
    let cancel_name = event_name(token, "cancel");
    let started = Handle(
        unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(start_name.as_ptr())) }
            .map_err(|_| CONTROL_ERROR)?,
    );
    let cancel = Handle(
        unsafe {
            OpenEventW(
                SYNCHRONIZATION_SYNCHRONIZE,
                false,
                PCWSTR(cancel_name.as_ptr()),
            )
        }
        .map_err(|_| CONTROL_ERROR)?,
    );
    let parent = Handle(
        unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, parent) }.map_err(|_| CONTROL_ERROR)?,
    );
    let signals = [cancel.0, parent.0];
    match unsafe { WaitForMultipleObjects(&signals, false, 0) } {
        WAIT_TIMEOUT => {}
        WAIT_OBJECT_0 => return Ok(()),
        status if status.0 == WAIT_OBJECT_0.0 + 1 => return Ok(()),
        _ => return Err(CONTROL_ERROR),
    }
    // The dynamic session owns all its filters, including after an abrupt helper exit.
    let _session = filter_session(exe)?;
    unsafe { SetEvent(started.0) }.map_err(|_| CONTROL_ERROR)?;
    match unsafe { WaitForMultipleObjects(&signals, false, millis) } {
        WAIT_TIMEOUT | WAIT_OBJECT_0 => Ok(()),
        status if status.0 == WAIT_OBJECT_0.0 + 1 => Ok(()),
        _ => Err(CONTROL_ERROR),
    }
}

pub(super) fn handle_command() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != COMMAND {
        return None;
    }
    let token = args.next().and_then(|v| v.into_string().ok());
    let millis = args.next().and_then(|v| v.to_str()?.parse().ok());
    let parent = args.next().and_then(|v| v.to_str()?.parse().ok());
    let exe = args.next().map(PathBuf::from);
    Some(match (token, millis, parent, exe, args.next()) {
        (Some(token), Some(millis), Some(parent), Some(exe), None) => {
            run_helper(&token, millis, parent, &exe).err().unwrap_or(0) as i32
        }
        _ => BAD_ARGS as i32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_macro_outbound_row_validates_duration_and_restore_aliases() {
        assert_eq!(
            parse_macro_outbound_row(&[json!("outbound"), json!(1100)]).unwrap(),
            MacroOutboundSetting::PauseMs(1100)
        );
        assert_eq!(
            parse_macro_outbound_row(&[json!("outbound"), json!("2500")]).unwrap(),
            MacroOutboundSetting::PauseMs(2500)
        );
        assert_eq!(
            parse_macro_outbound_row(&[json!("outbound"), json!("restore")]).unwrap(),
            MacroOutboundSetting::Restore
        );
        assert_eq!(
            parse_macro_outbound_row(&[json!("outbound"), json!("恢复")]).unwrap(),
            MacroOutboundSetting::Restore
        );
        assert_eq!(
            parse_macro_outbound_row(&[json!("outbound"), json!(false)]).unwrap(),
            MacroOutboundSetting::Restore
        );
        assert!(parse_macro_outbound_row(&[json!("outbound")]).is_err());
        assert!(parse_macro_outbound_row(&[json!("outbound"), json!(50)]).is_err());
        assert!(parse_macro_outbound_row(&[json!("outbound"), json!(60_001)]).is_err());
        assert!(parse_macro_outbound_row(&[json!("outbound"), json!("abc")]).is_err());
    }

    #[test]
    fn start_for_macro_waits_for_activation_and_handles_stop_and_replacement() {
        let pause = OutboundPause::default();
        let activated = Arc::new(AtomicBool::new(false));
        let activated_flag = Arc::clone(&activated);
        let completed_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let completed_clone = Arc::clone(&completed_count);
        pause.set_test_monitor(move |millis, mark_active, is_restored| {
            std::thread::sleep(Duration::from_millis(30));
            activated_flag.store(true, Ordering::Release);
            mark_active();
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(u64::from(millis)) {
                if is_restored() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            completed_clone.fetch_add(1, Ordering::AcqRel);
            Ok(())
        });

        let stop = AtomicBool::new(false);
        let exe = PathBuf::from(r"C:\Fake\Game.exe");
        pause.start_for_macro(exe.clone(), 5000, &stop).unwrap();
        assert!(activated.load(Ordering::Acquire));

        // Second start cleanly replaces still-active job.
        pause.start_for_macro(exe.clone(), 5000, &stop).unwrap();
        assert_eq!(completed_count.load(Ordering::Acquire), 1);

        // Restoring finishes the active job cleanly.
        assert!(pause.restore_for_macro(Some(&stop)));
        assert_eq!(completed_count.load(Ordering::Acquire), 2);
        assert!(!pause.restore_for_macro(Some(&stop)));
    }
}
