use std::ffi::{OsStr, OsString};
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use serde::Serialize;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ELEVATION_REQUIRED, ERROR_FILE_NOT_FOUND,
    ERROR_NO_MORE_FILES, FILETIME, HANDLE, LPARAM, RECT, WAIT_OBJECT_0,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessId, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
    TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SW_HIDE, SW_SHOWNORMAL};
use windows::core::{BOOL, PCWSTR, PWSTR, w};

use super::game::{CN_EXE, GLOBAL_EXE};

fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain(Some(0)).collect()
}

fn utf16z(slice: &[u16]) -> OsString {
    OsString::from_wide(&slice[..slice.iter().position(|n| *n == 0).unwrap_or(slice.len())])
}

pub(super) struct Handle(pub(super) HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct Key(HKEY);

impl Key {
    fn open(
        root: HKEY,
        path: impl AsRef<OsStr>,
        access: REG_SAM_FLAGS,
    ) -> windows::core::Result<Self> {
        let path = wide(path);
        let mut handle = HKEY::default();
        unsafe {
            RegOpenKeyExW(root, PCWSTR(path.as_ptr()), None, access, &mut handle).ok()?;
        }
        Ok(Self(handle))
    }

    fn create(path: &str) -> windows::core::Result<Self> {
        let path = wide(path);
        let mut handle = HKEY::default();
        unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(path.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                None,
                &mut handle,
                None,
            )
            .ok()?;
        }
        Ok(Self(handle))
    }

    fn keys(&self) -> impl Iterator<Item = OsString> {
        (0..).map_while(|index| {
            let mut name = [0; 256];
            let mut len = name.len() as u32;
            unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
                .ok()
                .ok()?;
            }
            Some(OsString::from_wide(&name[..len as usize]))
        })
    }

    fn value(
        &self,
        name: PCWSTR,
        flags: REG_ROUTINE_FLAGS,
    ) -> windows::core::Result<Option<(REG_VALUE_TYPE, Vec<u8>)>> {
        let mut len = 0;
        let mut kind = REG_VALUE_TYPE::default();
        let result = unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                name,
                flags,
                Some(&mut kind),
                None,
                Some(&mut len),
            )
        };
        if result == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        result.ok()?;
        let mut data = vec![0; (len as usize).max(1)];
        unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                name,
                flags,
                Some(&mut kind),
                Some(data.as_mut_ptr().cast()),
                Some(&mut len),
            )
            .ok()?;
        }
        data.truncate(len as usize);
        Ok(Some((kind, data)))
    }

    fn path(&self, name: PCWSTR) -> Option<PathBuf> {
        let (_, data) = self
            .value(name, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ)
            .ok()??;
        let units: Vec<_> = data
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let value = utf16z(&units);
        (!value.is_empty()).then(|| PathBuf::from(value))
    }

    fn set(&self, name: PCWSTR, kind: REG_VALUE_TYPE, data: &[u8]) -> windows::core::Result<()> {
        unsafe { RegSetValueExW(self.0, name, None, kind, Some(data)).ok() }
    }

    fn restore(
        &self,
        name: PCWSTR,
        original: Option<&(REG_VALUE_TYPE, Vec<u8>)>,
    ) -> windows::core::Result<()> {
        if let Some((kind, data)) = original {
            self.set(name, *kind, data)
        } else {
            let result = unsafe { RegDeleteValueW(self.0, name) };
            if result == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                result.ok()
            }
        }
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

pub fn registered_game_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(hyp) = Key::open(HKEY_CURRENT_USER, r"Software\miHoYo\HYP", KEY_READ) {
        for channel in hyp.keys() {
            let Ok(channel) = Key::open(hyp.0, channel, KEY_READ) else {
                continue;
            };
            for game in channel
                .keys()
                .filter(|n| n.to_string_lossy().to_ascii_lowercase().starts_with("hk4e"))
            {
                if let Ok(key) = Key::open(channel.0, game, KEY_READ) {
                    paths.extend(key.path(w!("GameInstallPath")));
                }
            }
        }
    }
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let Ok(uninstall) = Key::open(
                root,
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
                KEY_READ | view,
            ) else {
                continue;
            };
            for name in uninstall.keys() {
                let Ok(key) = Key::open(uninstall.0, name, KEY_QUERY_VALUE | view) else {
                    continue;
                };
                let Some(display) = key.path(w!("DisplayName")) else {
                    continue;
                };
                let display = display.to_string_lossy().to_lowercase();
                if ["hoyoplay", "genshin impact", "原神", "米哈游启动器"]
                    .iter()
                    .any(|s| display.contains(s))
                {
                    paths.extend(key.path(w!("InstallLocation")));
                }
            }
        }
    }
    paths
}

pub fn fixed_drives() -> Vec<PathBuf> {
    let mask = unsafe { GetLogicalDrives() };
    (b'A'..=b'Z')
        .filter_map(|letter| {
            let path = format!("{}:\\", char::from(letter));
            let buffer = wide(&path);
            (mask & (1 << (letter - b'A')) != 0
                && unsafe { GetDriveTypeW(PCWSTR(buffer.as_ptr())) } == 3)
                .then(|| PathBuf::from(path))
        })
        .collect()
}

pub fn available_bytes(path: &Path) -> Result<u64, String> {
    let buffer = wide(path);
    let mut bytes = 0;
    unsafe { GetDiskFreeSpaceExW(PCWSTR(buffer.as_ptr()), Some(&mut bytes), None, None) }
        .map_err(|err| format!("无法读取游戏磁盘剩余空间：{err}"))?;
    Ok(bytes)
}

#[derive(Serialize)]
pub struct Monitor {
    index: usize,
    device: String,
    width: i32,
    height: i32,
    primary: bool,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn monitor_callback(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let monitors = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }.as_bool() {
            let rect = info.monitorInfo.rcMonitor;
            monitors.push(Monitor {
                index: 0,
                device: utf16z(&info.szDevice).to_string_lossy().into_owned(),
                width: rect.right - rect.left,
                height: rect.bottom - rect.top,
                primary: info.monitorInfo.dwFlags & 1 != 0,
            });
        }
        BOOL(1)
    }
    let mut monitors = Vec::<Monitor>::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(monitor_callback),
            LPARAM((&mut monitors as *mut Vec<Monitor>) as isize),
        );
    }
    for (index, monitor) in monitors.iter_mut().enumerate() {
        monitor.index = index + 1;
    }
    monitors
}

#[derive(Serialize)]
pub struct GameProcess {
    pub pid: u32,
    pub name: String,
}

fn process_image(handle: &Handle) -> windows::core::Result<PathBuf> {
    let mut buffer = vec![0; 32768];
    let mut len = buffer.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            handle.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut len,
        )?;
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..len as usize])))
}

fn same_file(first: &Path, second: &Path) -> bool {
    first
        .to_string_lossy()
        .eq_ignore_ascii_case(&second.to_string_lossy())
        || match (first.canonicalize(), second.canonicalize()) {
            (Ok(a), Ok(b)) => a
                .to_string_lossy()
                .eq_ignore_ascii_case(&b.to_string_lossy()),
            _ => false,
        }
}

pub(super) fn foreground_client_pid(path: &Path) -> Option<u32> {
    let window = unsafe { GetForegroundWindow() };
    let mut pid = 0;
    if window.0.is_null() || unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) } == 0 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let matched = process_image(&Handle(handle)).is_ok_and(|image| same_file(&image, path))
        && unsafe { GetForegroundWindow() } == window;
    matched.then_some(pid)
}

pub(super) fn is_foreground_client(path: &Path) -> bool {
    foreground_client_pid(path).is_some()
}

fn is_game_name(name: &str) -> bool {
    [CN_EXE, GLOBAL_EXE]
        .iter()
        .any(|exe| exe.eq_ignore_ascii_case(name))
}

pub(crate) fn is_game_process(pid: u32) -> bool {
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return false;
    };
    process_image(&Handle(handle))
        .ok()
        .and_then(|path| path.file_name().and_then(OsStr::to_str).map(is_game_name))
        .unwrap_or(false)
}

pub fn game_processes(custom: Option<&Path>) -> windows::core::Result<Vec<GameProcess>> {
    let snapshot = Handle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)? });
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut next = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    let mut processes = Vec::new();
    while next.is_ok() {
        let name = utf16z(&entry.szExeFile).to_string_lossy().into_owned();
        let pid = entry.th32ProcessID;
        let custom_match = custom.is_some_and(|exe| {
            exe.file_name()
                .is_some_and(|base| base.to_string_lossy().eq_ignore_ascii_case(&name))
                && unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
                    .map(Handle)
                    .and_then(|handle| process_image(&handle))
                    .is_ok_and(|image| same_file(&image, exe))
        });
        if is_game_name(&name) || custom_match {
            processes.push(GameProcess { pid, name });
        }
        next = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    match next {
        Err(err) if err.code() != ERROR_NO_MORE_FILES.to_hresult() => Err(err),
        _ => Ok(processes),
    }
}

pub fn stop_game(process: &GameProcess, custom: Option<&Path>) -> Result<(), String> {
    if !same_session(process.pid) {
        return Err("只能从当前 Windows 会话停止游戏".into());
    }
    let requested = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
    let handle = match unsafe { OpenProcess(requested, false, process.pid) } {
        Ok(handle) => Handle(handle),
        Err(err)
            if err.code() == ERROR_ACCESS_DENIED.to_hresult() && is_game_name(&process.name) =>
        {
            return request_elevated_stop(process);
        }
        Err(err) => return Err(format!("无法打开游戏进程 {}：{err}", process.pid)),
    };
    let image = process_image(&handle).map_err(|err| format!("无法验证游戏进程：{err}"))?;
    let matching = if is_game_name(&process.name) {
        image
            .file_name()
            .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(&process.name))
    } else {
        custom.is_some_and(|exe| same_file(&image, exe))
    };
    if !matching {
        return Err("游戏进程已变化，请刷新后重试".into());
    }
    unsafe { TerminateProcess(handle.0, 0) }.map_err(|err| format!("无法停止游戏：{err}"))
}

fn same_session(pid: u32) -> bool {
    let mut current = 0;
    let mut target = 0;
    unsafe {
        ProcessIdToSessionId(std::process::id(), &mut current).is_ok()
            && ProcessIdToSessionId(pid, &mut target).is_ok()
            && current == target
    }
}

fn creation_time(handle: &Handle) -> windows::core::Result<u64> {
    let mut start = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        GetProcessTimes(handle.0, &mut start, &mut exit, &mut kernel, &mut user)?;
    }
    Ok((u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime))
}

pub const STOP_GAME_COMMAND: &str = "--stop-elevated-game";

fn request_elevated_stop(process: &GameProcess) -> Result<(), String> {
    let current = Handle(
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process.pid) }
            .map_err(|err| format!("无法验证游戏进程：{err}"))?,
    );
    let image = process_image(&current).map_err(|err| format!("无法验证游戏进程：{err}"))?;
    if !image
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(OsStr::new(&process.name)))
    {
        return Err("游戏进程已变化，请刷新后重试".into());
    }
    let timestamp = creation_time(&current).map_err(|err| format!("无法验证游戏进程：{err}"))?;
    let exe = std::env::current_exe().map_err(|err| format!("无法定位启动器：{err}"))?;
    let dir = exe.parent().ok_or("无法定位启动器所在目录")?;
    let args = format!("{STOP_GAME_COMMAND} {} {timestamp}", process.pid);
    let child = shell_open(&exe, dir, &args, w!("runas"), SW_HIDE.0)
        .map_err(|err| format!("无法取得停止游戏的 Windows 权限：{err}"))?
        .ok_or("无法读取停止游戏的结果")?;
    let mut code = 0;
    if unsafe { WaitForSingleObject(child.0, 15000) } != WAIT_OBJECT_0 {
        return Err("等待游戏停止超时，请刷新进程状态".into());
    }
    unsafe { GetExitCodeProcess(child.0, &mut code) }
        .map_err(|err| format!("无法读取停止游戏的结果：{err}"))?;
    match code {
        0 => Ok(()),
        2 => Err("游戏进程已变化或已退出".into()),
        _ => Err("Windows 无法停止游戏进程".into()),
    }
}

pub fn stop_official_pid(pid: u32, expected_start: u64) -> i32 {
    if !same_session(pid) {
        return 2;
    }
    let Ok(handle) = (unsafe {
        OpenProcess(
            PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        )
    })
    .map(Handle) else {
        return 2;
    };
    if creation_time(&handle).ok() != Some(expected_start) {
        return 2;
    }
    let matches = process_image(&handle).is_ok_and(|exe| {
        exe.file_name()
            .is_some_and(|name| is_game_name(&name.to_string_lossy()))
    });
    if !matches {
        return 2;
    }
    if unsafe { TerminateProcess(handle.0, 0) }.is_ok() {
        0
    } else {
        1
    }
}

const HDR: PCWSTR = w!("WINDOWS_HDR_ON_h3132281285");
const GENERAL_DATA: PCWSTR = w!("GENERAL_DATA_h2389025596");

fn hdr_json(data: &[u8], enabled: bool) -> Result<Vec<u8>, String> {
    let len = data.iter().rposition(|n| *n != 0).map_or(0, |n| n + 1);
    let mut json: serde_json::Value = serde_json::from_slice(&data[..len])
        .map_err(|err| format!("游戏 GENERAL_DATA 格式无效：{err}"))?;
    json.as_object_mut()
        .ok_or("游戏 GENERAL_DATA 不是 JSON 对象")?
        .insert("enableHDR".into(), enabled.into());
    let mut bytes = serde_json::to_vec(&json).map_err(|err| err.to_string())?;
    bytes.resize(bytes.len() + data.len() - len, 0);
    Ok(bytes)
}

pub(super) struct HdrChange {
    game_key: Key,
    hdr: Option<(REG_VALUE_TYPE, Vec<u8>)>,
    general: Option<(REG_VALUE_TYPE, Vec<u8>)>,
}

impl HdrChange {
    pub(super) fn apply(oversea: bool, enabled: bool) -> Result<Self, String> {
        let path = if oversea {
            r"Software\miHoYo\Genshin Impact"
        } else {
            r"Software\miHoYo\原神"
        };
        let reg_error = |err| format!("无法更新游戏 HDR 注册表：{err}");
        let game_key = Key::create(path).map_err(reg_error)?;
        let hdr = game_key.value(HDR, RRF_RT_REG_DWORD).map_err(reg_error)?;
        let general = game_key
            .value(GENERAL_DATA, RRF_RT_REG_BINARY)
            .map_err(reg_error)?;
        let updated = general
            .as_ref()
            .map(|(_, bytes)| hdr_json(bytes, enabled))
            .transpose()?;
        game_key
            .set(HDR, REG_DWORD, &u32::from(enabled).to_le_bytes())
            .map_err(reg_error)?;
        if let Some(bytes) = updated
            && let Err(err) = game_key.set(GENERAL_DATA, REG_BINARY, &bytes)
        {
            game_key.restore(HDR, hdr.as_ref()).map_err(reg_error)?;
            return Err(reg_error(err));
        }
        Ok(Self {
            game_key,
            hdr,
            general,
        })
    }

    pub(super) fn restore(&self) -> windows::core::Result<()> {
        let general = self.game_key.restore(GENERAL_DATA, self.general.as_ref());
        self.game_key.restore(HDR, self.hdr.as_ref()).and(general)
    }
}

/// Apply the configured HDR policy and return the values needed to roll it back.
///
/// The setting is a persistent registry change (the game reads it at startup),
/// so it is only reverted when the launch itself fails.
pub(super) fn apply_hdr(mode: &str, oversea: bool) -> Result<Option<HdrChange>, String> {
    match mode {
        "enable" => Ok(Some(HdrChange::apply(oversea, true)?)),
        "disable" => Ok(Some(HdrChange::apply(oversea, false)?)),
        _ => Ok(None),
    }
}

pub fn launch(exe: &Path, args: &str, hdr_mode: &str, oversea: bool) -> Result<u32, String> {
    let dir = exe.parent().ok_or("游戏路径缺少父目录")?;
    let hdr = apply_hdr(hdr_mode, oversea)?;
    let parsed = shell_open(exe, dir, args, w!("open"), SW_SHOWNORMAL.0).or_else(|err| {
        if err.code() == ERROR_ELEVATION_REQUIRED.to_hresult() {
            shell_open(exe, dir, args, w!("runas"), SW_SHOWNORMAL.0)
        } else {
            Err(err)
        }
    });
    match parsed {
        Ok(handle) => Ok(handle.map_or(0, |handle| unsafe { GetProcessId(handle.0) })),
        Err(err) => {
            if let Some(hdr) = hdr
                && let Err(restore) = hdr.restore()
            {
                return Err(format!("游戏启动失败：{err}；HDR 设置恢复失败：{restore}"));
            }
            Err(format!("游戏启动失败：{err}"))
        }
    }
}

pub(super) fn shell_open(
    exe: &Path,
    directory: &Path,
    args: &str,
    verb: PCWSTR,
    show: i32,
) -> windows::core::Result<Option<Handle>> {
    let dir = wide(directory);
    let file = wide(exe);
    let args = wide(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb,
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        lpDirectory: PCWSTR(dir.as_ptr()),
        nShow: show,
        ..Default::default()
    };
    unsafe {
        let initialized =
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let launched = ShellExecuteExW(&mut info);
        if initialized {
            CoUninitialize();
        }
        launched?;
    }
    Ok((!info.hProcess.is_invalid()).then(|| Handle(info.hProcess)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdr_preserves_other_json_values_and_binary_terminators() {
        let bytes = super::hdr_json(b"{\"enableHDR\":false,\"unknown\":[1,2]}\0\0", true).unwrap();
        assert_eq!(bytes, b"{\"enableHDR\":true,\"unknown\":[1,2]}\0\0");
    }

    #[test]
    fn launcher_tracks_and_stops_a_real_windows_process() {
        let dir = tempfile::tempdir().unwrap();
        let source =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/ping.exe");
        let exe = dir.path().join("LauncherProcessTest.exe");
        std::fs::copy(source, &exe).unwrap();
        let handle = shell_open(&exe, dir.path(), "-t 127.0.0.1", w!("open"), SW_HIDE.0)
            .unwrap()
            .unwrap();
        let pid = unsafe { GetProcessId(handle.0) };
        let result = game_processes(Some(&exe)).unwrap();
        let game = result.iter().find(|process| process.pid == pid);
        let stopped = game.map(|process| stop_game(process, Some(&exe)));
        if stopped.as_ref().is_none_or(Result::is_err) {
            unsafe {
                let _ = TerminateProcess(handle.0, 1);
            }
        }
        stopped
            .expect("tracked the configured executable by its path")
            .unwrap();
        assert_eq!(
            unsafe { WaitForSingleObject(handle.0, 5000) },
            WAIT_OBJECT_0
        );
    }
}
