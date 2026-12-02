pub mod config;
mod game;
mod hoyoplay;
mod ini;
mod logic_frame;
mod outbound_pause;
mod perf;
mod plugins;
mod presets;
mod server;
mod sophon;
mod transaction;
mod watch;
mod win;
mod workflow_plugins;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::{Mutex, RwLock};
use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;

use crate::core::console::RingConsole;
use crate::core::paths::AppPaths;
use crate::launcher::config::{LauncherConfig, LauncherConfigStore, server_schemes_catalog};
use crate::webview_host::UserEvent;

pub(crate) use outbound_pause::{MacroOutboundError, MacroOutboundSetting, parse_macro_outbound_row};
pub(crate) use win::is_game_process;
pub(crate) use workflow_plugins::{
    MacroFpsSetting, MacroFpsSnapshot, MacroFpsTarget,
    catalog_from_disk as workflow_plugin_catalog_from_disk, parse_macro_fps_row,
};

pub fn handle_outbound_pause_command() -> Option<i32> {
    outbound_pause::handle_command()
}

pub fn handle_stop_game_command() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != win::STOP_GAME_COMMAND {
        return None;
    }
    let pid = args
        .next()
        .and_then(|arg| arg.to_str()?.parse::<u32>().ok());
    let timestamp = args
        .next()
        .and_then(|arg| arg.to_str()?.parse::<u64>().ok());
    match (pid, timestamp, args.next()) {
        (Some(pid), Some(timestamp), None) => Some(win::stop_official_pid(pid, timestamp)),
        _ => Some(2),
    }
}

/// Result of a successful launch request.
pub struct GameLaunch {
    pub pid: u32,
    pub config: LauncherConfig,
}

/// Core backend coordinator for game launching, plugin management, and server switching.
pub struct LauncherService {
    paths: AppPaths,
    console: Arc<RingConsole>,
    config: Arc<LauncherConfigStore>,
    perf: Arc<perf::PerfMonitor>,
    size_scan: game::SizeScan,
    game_operation: Arc<Mutex<()>>,
    plugin_operation: Mutex<()>,
    outbound_pause: outbound_pause::OutboundPause,
    server_job: Arc<server::ServerJob>,
    toggle_hotkeys: RwLock<Vec<plugins::ToggleHotkeyTarget>>,
    held_plugin_vks: Mutex<HashSet<u16>>,
    ui_proxy: RwLock<Option<EventLoopProxy<UserEvent>>>,
    watcher: watch::ConfigWatcher,
}

impl std::fmt::Debug for LauncherService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LauncherService").finish_non_exhaustive()
    }
}

impl LauncherService {
    pub fn new(paths: AppPaths, console: Arc<RingConsole>) -> Self {
        let config = Arc::new(LauncherConfigStore::load_or_default(
            &paths.launcher_config_path(),
        ));
        let perf = perf::PerfMonitor::start(Arc::clone(&config), Arc::clone(&console));
        let service = Self {
            paths,
            console,
            config,
            perf,
            size_scan: game::SizeScan::default(),
            game_operation: Arc::new(Mutex::new(())),
            plugin_operation: Mutex::new(()),
            outbound_pause: outbound_pause::OutboundPause::default(),
            server_job: Arc::new(server::ServerJob::default()),
            toggle_hotkeys: RwLock::new(Vec::new()),
            held_plugin_vks: Mutex::new(HashSet::new()),
            ui_proxy: RwLock::new(None),
            watcher: watch::ConfigWatcher::default(),
        };
        let initial_cfg = service.config.snapshot();
        service.refresh_toggle_hotkeys_from(&initial_cfg);
        service.sync_watcher_baseline_from(&initial_cfg);
        service
    }

    pub fn start_config_watcher(self: &Arc<Self>) {
        if cfg!(test) || self.watcher.mark_started() {
            return;
        }
        let cfg = self.config.snapshot();
        self.sync_watcher_baseline_from(&cfg);
        let service = Arc::clone(self);
        if let Err(err) = std::thread::Builder::new()
            .name("LauncherConfigWatch".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(watch::WATCH_INTERVAL);
                    service.poll_config_changes_once(watch::SETTLE_DELAY);
                }
            })
        {
            self.watcher.clear_started();
            self.console
                .warn(format!("[热重载] 无法启动配置自动监听线程：{err}"));
        }
    }

    pub(crate) fn poll_config_changes_once(&self, settle: Duration) {
        let config_reloaded = self.config.reload_if_modified();
        let mut cfg = config_reloaded
            .clone()
            .unwrap_or_else(|| self.config.snapshot());
        let mut root = cfg.effective_plugins_dir(&self.paths.default_plugins_dir());
        let mut logic_path = self.logic_frame_path_from(&cfg);

        if config_reloaded.is_none()
            && !self.watcher.needs_rescan(&root, logic_path.as_deref())
        {
            return;
        }

        if settle > Duration::ZERO {
            std::thread::sleep(settle);
            cfg = self.config.snapshot();
            root = cfg.effective_plugins_dir(&self.paths.default_plugins_dir());
            logic_path = self.logic_frame_path_from(&cfg);
        }

        let diff = {
            let _operation = self.plugin_operation.lock();
            let diff = self.watcher.refresh(&root, logic_path.as_deref());
            if diff.plugins_changed || config_reloaded.is_some() {
                self.refresh_toggle_hotkeys_from(&cfg);
            }
            diff
        };

        if config_reloaded.is_some() {
            self.console
                .info("[热重载] 检测到启动器配置变更，已自动重载");
        }
        if diff.plugins_changed {
            let detail = diff.summary();
            if detail.is_empty() {
                self.console
                    .info("[热重载] 检测到插件配置变更，已自动重载");
            } else {
                self.console
                    .info(format!("[热重载] 检测到插件配置变更，已自动重载（{detail}）"));
            }
        }
        if diff.logic_changed {
            self.console
                .info("[热重载] 检测到 LogicFrame.ini 变更，已自动重载");
        }
        if config_reloaded.is_some() || diff.any() {
            self.notify_plugins_ui_dirty_detail(
                diff.plugins_changed,
                diff.logic_changed,
                config_reloaded.is_some(),
            );
        }
    }

    /// Lets the performance monitor know the main window handle for minimize checks.
    pub fn set_main_window(&self, hwnd: isize) {
        self.perf.set_main_window(hwnd);
    }

    pub fn set_ui_proxy(&self, proxy: EventLoopProxy<UserEvent>) {
        *self.ui_proxy.write() = Some(proxy);
    }

    fn refresh_toggle_hotkeys_from(&self, cfg: &LauncherConfig) {
        let root = cfg.effective_plugins_dir(&self.paths.default_plugins_dir());
        let client = game::inspect(Path::new(&cfg.game_dir), &cfg.custom_game_exe);
        let targets = plugins::toggle_hotkey_targets(
            &root,
            client.game_version.as_deref(),
            cfg.ignore_plugin_version_guard,
        )
        .unwrap_or_default();
        *self.toggle_hotkeys.write() = targets;
    }

    fn notify_plugins_ui_dirty_detail(&self, plugins: bool, logic: bool, config: bool) {
        if let Some(proxy) = self.ui_proxy.read().as_ref() {
            let script = format!(
                "window.dispatchEvent(new CustomEvent('superfaye-plugins-dirty', {{ detail: {{ plugins: {plugins}, logic: {logic}, config: {config} }} }}));"
            );
            let _ = proxy.send_event(UserEvent::EvalJs(script));
        }
    }

    fn sync_watcher_baseline_from(&self, cfg: &LauncherConfig) {
        let root = cfg.effective_plugins_dir(&self.paths.default_plugins_dir());
        let logic_path = self.logic_frame_path_from(cfg);
        self.watcher.sync_baseline(&root, logic_path.as_deref());
    }

    pub(super) fn sync_watcher_config_file(&self, cfg: &LauncherConfig, root: &Path, id: &str) {
        if let Ok(path) = plugins::checked_join(root, Path::new(id)) {
            let logic_path = self.logic_frame_path_from(cfg);
            self.watcher
                .sync_config_file(root, &path, logic_path.as_deref());
        }
    }

    pub(super) fn sync_watcher_logic_file(&self, cfg: &LauncherConfig, logic_path: Option<&Path>) {
        let root = cfg.effective_plugins_dir(&self.paths.default_plugins_dir());
        self.watcher.sync_logic_file(&root, logic_path);
    }

    pub(crate) fn clear_held_plugin_vks(&self) {
        self.held_plugin_vks.lock().clear();
    }

    /// Sync plugin INI `[Enabled]` switches when the user presses a plugin toggle hotkey inside the game.
    /// When the launcher window itself is focused, the WebUI handles keydown directly so there is no double toggle.
    pub(crate) fn on_global_key_event(self: &Arc<Self>, vk: u16, pressed: bool) {
        if !pressed {
            let mut held = self.held_plugin_vks.lock();
            if !held.is_empty() {
                held.remove(&vk);
            }
            return;
        }
        if !self.toggle_hotkeys.read().iter().any(|target| target.vk == vk) {
            return;
        }
        if !self.held_plugin_vks.lock().insert(vk) {
            return;
        }
        let service = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("PluginHotkeySync".into())
            .spawn(move || service.sync_toggle_hotkey_in_foreground_game(vk));
    }

    fn sync_toggle_hotkey_in_foreground_game(&self, vk: u16) {
        let cfg = self.config.snapshot();
        let client = game::inspect(Path::new(&cfg.game_dir), &cfg.custom_game_exe);
        let Some(exe) = client.executable.as_deref() else {
            return;
        };
        if win::foreground_client_pid(exe).is_none() {
            return;
        }
        let _operation = self.plugin_operation.lock();
        let root = cfg.effective_plugins_dir(&self.paths.default_plugins_dir());
        let changed = self.toggle_matching_plugins(
            &root,
            client.game_version.as_deref(),
            cfg.ignore_plugin_version_guard,
            vk,
        );
        if changed {
            self.notify_plugins_ui_dirty_detail(true, false, false);
        }
    }

    fn toggle_matching_plugins(
        &self,
        root: &Path,
        game_version: Option<&str>,
        ignore_versions: bool,
        vk: u16,
    ) -> bool {
        let Ok(targets) = plugins::toggle_hotkey_targets(root, game_version, ignore_versions) else {
            return false;
        };
        *self.toggle_hotkeys.write() = targets.clone();
        let mut changed = false;
        for target in targets.into_iter().filter(|target| target.vk == vk) {
            let Ok(plugin) = plugins::read_config(root, &target.id, game_version) else {
                continue;
            };
            let Some(field) = plugin
                .fields
                .iter()
                .rev()
                .find(|field| field.id == target.enable_field_id)
            else {
                continue;
            };
            let Some((next_state, next_value)) = plugins::toggle_bool_value(&field.value) else {
                continue;
            };
            let settings = plugins::Settings::from([(target.enable_field_id.clone(), next_value)]);
            match plugins::plan_edit(root, &target.id, &settings, false)
                .and_then(|edit| edit.map_or(Ok(()), |e| plugins::apply_edits(&[e], || Ok(()))))
            {
                Ok(()) => {
                    changed = true;
                    self.sync_watcher_config_file(&self.config.snapshot(), root, &target.id);
                    let label = if next_state { "开启" } else { "关闭" };
                    self.console.info(format!(
                        "[插件] 已通过热键{label} {}（{}）",
                        target.name, target.enable_field_name
                    ));
                }
                Err(err) => {
                    self.console.warn(format!(
                        "[插件] 同步切换 {} 失败：{err}",
                        target.name
                    ));
                }
            }
        }
        changed
    }

    /// Actions for the performance card (`status`, `trim`).
    pub fn performance_action(&self, action: &str) -> Result<Value, String> {
        match action {
            "status" => Ok(self.perf.status()),
            "trim" => {
                self.perf.trim_now("手动回收")?;
                Ok(self.perf.status())
            }
            _ => Err("未知的性能操作".into()),
        }
    }

    pub fn get_config(&self) -> Value {
        let cfg = self.config.snapshot();
        let default_plugins = self.paths.default_plugins_dir();
        let effective_plugins = cfg.effective_plugins_dir(&default_plugins);
        json!({
            "config": cfg,
            "default_plugins_dir": default_plugins.to_string_lossy(),
            "effective_plugins_dir": effective_plugins.to_string_lossy(),
            "using_custom_plugins_dir": !cfg.plugins_dir.is_empty(),
            "config_file": self.paths.launcher_config_path().to_string_lossy(),
        })
    }

    pub fn logic_frame_path(&self) -> Option<PathBuf> {
        self.logic_frame_path_from(&self.config.snapshot())
    }

    pub(super) fn logic_frame_path_from(&self, cfg: &LauncherConfig) -> Option<PathBuf> {
        if !cfg.logic_frame_ini.is_empty() {
            return Some(cfg.logic_frame_ini.clone().into());
        }
        let root = cfg.effective_plugins_dir(&self.paths.default_plugins_dir());
        let mut candidates = vec![root.join(logic_frame::FILE_NAME)];
        if !cfg.game_dir.is_empty() {
            candidates.push(Path::new(&cfg.game_dir).join(logic_frame::FILE_NAME));
        }
        if root.is_dir()
            && let Ok(entries) = std::fs::read_dir(&root)
        {
            let mut subdirs: Vec<_> = entries
                .flatten()
                .filter_map(|entry| {
                    let path = entry.path();
                    let meta = plugins::regular_metadata(&path)?;
                    (meta.is_dir()
                        && !entry
                            .file_name()
                            .eq_ignore_ascii_case(plugins::QUARANTINE))
                    .then_some(path)
                })
                .collect();
            subdirs.sort_by_key(|p| p.to_string_lossy().to_lowercase());
            for sub in subdirs {
                candidates.push(sub.join(logic_frame::FILE_NAME));
            }
        }
        candidates
            .into_iter()
            .find(|path| path.is_absolute() && plugins::regular_metadata(path).is_some())
    }

    pub fn select_logic_frame(&self, path: &Path) -> Result<Value, String> {
        let _operation = self.plugin_operation.lock();
        let status = logic_frame::status(path)?;
        self.config.set_logic_frame_ini(path)?;
        self.sync_watcher_logic_file(&self.config.snapshot(), Some(path));
        Ok(status)
    }

    pub fn plugin_tool(&self, action: &str, arg: &Value) -> Result<Value, String> {
        match action {
            "logic_status" | "logic_save" => {
                let _operation = self.plugin_operation.lock();
                let cfg = self.config.snapshot();
                let path = self.logic_frame_path_from(&cfg);
                if action == "logic_status" {
                    return match path {
                        Some(path) => logic_frame::status(&path),
                        None => Ok(json!({ "path": null, "value": null })),
                    };
                }
                let path = path.ok_or("请先选择 LogicFrame.ini")?;
                if arg["path"].as_str() != path.to_str() {
                    return Err("当前选中的 LogicFrame.ini 已更改，请先重新读取".into());
                }
                let fps = arg["value"].as_i64().and_then(|v| i32::try_from(v).ok())
                    .ok_or("逻辑帧率需要填入整数")?;
                let revision = arg["revision"].as_str().ok_or("请先读取 LogicFrame.ini")?;
                let saved = logic_frame::set_value(&path, fps, revision)?;
                self.sync_watcher_logic_file(&cfg, Some(&path));
                self.console.info(format!("[逻辑帧率] 已将 {} 的 LogicalFps.Value 保存为 {fps}", path.display()));
                Ok(saved)
            }
            "outbound_status" | "outbound_start" | "outbound_restore" => {
                if action == "outbound_restore" {
                    self.outbound_pause.restore();
                }
                let cfg = self.config.snapshot();
                let exe = game::inspect(Path::new(&cfg.game_dir), &cfg.custom_game_exe).executable;
                if action == "outbound_start" {
                    let path = exe.clone().ok_or("请先在「游戏与切服」中配置游戏目录")?;
                    if arg["target"].as_str() != path.to_str() {
                        return Err("游戏客户端路径已变更，请确认新的阻断目标".into());
                    }
                    let duration = arg["duration_ms"].as_u64().ok_or("请填写阻断时长")?;
                    self.outbound_pause.start(path, duration)?;
                }
                Ok(self.outbound_pause.status(exe.as_deref()))
            }
            _ => Err("未知的插件工具操作".into()),
        }
    }

    pub(crate) fn apply_macro_outbound(
        &self,
        setting: MacroOutboundSetting,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<(), MacroOutboundError> {
        match setting {
            MacroOutboundSetting::PauseMs(ms) => {
                let cfg = self.config.snapshot();
                let exe = game::inspect(Path::new(&cfg.game_dir), &cfg.custom_game_exe)
                    .executable
                    .ok_or_else(|| {
                        MacroOutboundError::Failed(
                            "请先在「游戏与切服」中配置有效的游戏客户端路径".into(),
                        )
                    })?;
                self.outbound_pause.start_for_macro(exe, ms, stop)?;
                self.console
                    .info(format!("[宏网络] 已开启出站阻断（{:.1} 秒）", f64::from(ms) / 1000.0));
                Ok(())
            }
            MacroOutboundSetting::Restore => {
                if self.outbound_pause.restore_for_macro(Some(stop)) {
                    self.console.info("[宏网络] 已恢复游戏出站连接");
                } else {
                    self.console.info("[宏网络] 当前未处于出站阻断，已跳过恢复");
                }
                Ok(())
            }
        }
    }

    pub(crate) fn restore_macro_outbound_on_abort(&self) {
        if self.outbound_pause.restore_for_macro(None) {
            self.console.info("[宏网络] 宏已中止，已立即恢复游戏出站连接");
        }
    }

    #[cfg(test)]
    pub(crate) fn set_test_outbound_monitor(
        &self,
        handler: impl Fn(u32, &dyn Fn(), &dyn Fn() -> bool) -> Result<(), String>
            + Send
            + Sync
            + 'static,
    ) {
        self.outbound_pause.set_test_monitor(handler);
    }

    pub fn update_config(&self, patch: &Value) -> Result<Value, String> {
        let _game_operation =
            if patch.get("game_dir").is_some() || patch.get("custom_game_exe").is_some() {
                let guard = self.game_operation.try_lock().ok_or("游戏目录正在使用")?;
                if self.server_job.busy() {
                    return Err("请先完成或取消当前切服任务".into());
                }
                Some(guard)
            } else {
                None
            };
        let _plugin_operation = self.plugin_operation.lock();
        let updated = self.config.apply_patch(patch)?;
        self.perf.on_config_changed();
        self.refresh_toggle_hotkeys_from(&updated);
        self.sync_watcher_baseline_from(&updated);
        self.console.info("[启动器] 已更新启动器配置");
        let default_plugins = self.paths.default_plugins_dir();
        let effective_plugins = updated.effective_plugins_dir(&default_plugins);
        Ok(json!({
            "config": updated,
            "default_plugins_dir": default_plugins.to_string_lossy(),
            "effective_plugins_dir": effective_plugins.to_string_lossy(),
            "using_custom_plugins_dir": !updated.plugins_dir.is_empty(),
        }))
    }

    pub fn get_overview(
        &self,
        active_macros: usize,
        listener_running: bool,
        overlay_enabled: bool,
        refresh_size: bool,
    ) -> Value {
        let cfg = self.config.snapshot();
        let default_plugins = self.paths.default_plugins_dir();
        let effective_plugins = cfg.effective_plugins_dir(&default_plugins);
        let dir = Path::new(&cfg.game_dir);
        let game_dir_exists = !cfg.game_dir.is_empty() && dir.is_dir();
        let client = game::inspect(dir, &cfg.custom_game_exe);
        let plugins_dir_exists = effective_plugins.is_dir();
        let disk_usage = if refresh_size {
            self.size_scan.refresh(dir)
        } else {
            self.size_scan.status(dir)
        };
        json!({
            "app_name": "SuperFaye Launcher",
            "phase": 5,
            "config": cfg,
            "default_plugins_dir": default_plugins.to_string_lossy(),
            "effective_plugins_dir": effective_plugins.to_string_lossy(),
            "using_custom_plugins_dir": !cfg.plugins_dir.is_empty(),
            "game_dir_exists": game_dir_exists,
            "client": client,
            "disk_usage": disk_usage,
            "monitors": win::monitors(),
            "server_transaction_pending": transaction::pending(dir),
            "plugins_dir_exists": plugins_dir_exists,
            "server_schemes": server_schemes_catalog(),
            "performance": self.perf.status(),
            "macro_integration": {
                "active_macros": active_macros,
                "listener_running": listener_running,
                "overlay_enabled": overlay_enabled,
            },
            "capabilities": {
                "game_launch": true,
                "plugin_management": true,
                "server_switch_cn": true,
                "server_switch_oversea": true,
            }
        })
    }

    pub fn scan_game_dirs(&self) -> Value {
        let cfg = self.config.snapshot();
        let matches = game::scan(&cfg.game_dir)
            .into_iter()
            .map(|(path, client)| json!({ "path": path, "client": client }))
            .collect::<Vec<_>>();
        json!(matches)
    }

    pub fn game_status(&self) -> Result<Value, String> {
        let cfg = self.config.snapshot();
        let path = Path::new(&cfg.game_dir);
        let exe = (!cfg.custom_game_exe.is_empty()).then(|| path.join(&cfg.custom_game_exe));
        let processes = win::game_processes(exe.as_deref())
            .map_err(|err| format!("读取游戏进程失败：{err}"))?;
        Ok(json!({
            "processes": processes,
            "game_dir": cfg.game_dir,
            "disk_usage": self.size_scan.status(path),
            "server_transaction_pending": transaction::pending(path),
        }))
    }

    pub fn launch_game(&self) -> Result<GameLaunch, String> {
        let _operation = self
            .game_operation
            .try_lock()
            .ok_or("已有游戏操作正在进行")?;
        let cfg = self.config.snapshot();
        if self.server_job.busy() {
            return Err("请先完成或取消当前切服任务".into());
        }
        if transaction::pending(Path::new(&cfg.game_dir)) {
            return Err("检测到未清理的切服事务，请先恢复".into());
        }
        let client = game::inspect(Path::new(&cfg.game_dir), &cfg.custom_game_exe);
        let exe = client
            .executable
            .as_deref()
            .ok_or("请先设置包含游戏可执行文件的安装目录")?;
        if !win::game_processes(Some(exe))
            .map_err(|err| format!("读取游戏进程失败：{err}"))?
            .is_empty()
        {
            return Err("游戏已经在运行".into());
        }
        let oversea = client.server == Some("oversea");
        if cfg.hdr_mode != "keep"
            && client.server.is_none()
            && !exe
                .file_name()
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(game::CN_EXE))
        {
            return Err(
                "无法识别客户端的 HDR 注册表位置，请检查游戏目录或将 HDR 策略设为保持原设置".into(),
            );
        }
        let args = game::arguments(&cfg);
        let pid = win::launch(exe, &args, &cfg.hdr_mode, oversea)?;
        self.console
            .info(format!("[启动器] 已启动 {}（PID {pid}）", exe.display()));
        self.perf.note_launch();
        Ok(GameLaunch { pid, config: cfg })
    }

    pub fn stop_game(&self, pid: u32) -> Result<(), String> {
        let _operation = self
            .game_operation
            .try_lock()
            .ok_or("已有游戏操作正在进行")?;
        let cfg = self.config.snapshot();
        let exe = (!cfg.custom_game_exe.is_empty())
            .then(|| Path::new(&cfg.game_dir).join(&cfg.custom_game_exe));
        let processes = win::game_processes(exe.as_deref())
            .map_err(|err| format!("读取游戏进程失败：{err}"))?;
        let process = processes
            .iter()
            .find(|process| process.pid == pid)
            .ok_or("游戏进程已退出或已变化")?;
        win::stop_game(process, exe.as_deref())?;
        self.console.info(format!("[启动器] 已停止游戏进程 {pid}"));
        Ok(())
    }

    pub fn plugin_action(&self, action: &str, arg: &Value) -> Result<Value, String> {
        let _operation = self.plugin_operation.lock();
        let cfg = self.config.snapshot();
        let root = cfg.effective_plugins_dir(&self.paths.default_plugins_dir());
        let client = game::inspect(Path::new(&cfg.game_dir), &cfg.custom_game_exe);
        let version = client.game_version.as_deref();
        let id = || arg["id"].as_str().ok_or_else(|| "参数缺少 ID".to_string());
        if action == "help" {
            let field = arg["field"].as_str().ok_or("参数缺少字段 ID")?;
            return Ok(json!({ "image": plugins::help_image(&root, id()?, field)? }));
        }
        let payload = match action {
            "list" => Value::Null,
            "set_enabled" => {
                let enable = arg["enabled"].as_bool().ok_or("参数缺少启用状态")?;
                plugins::set_enabled(
                    &root,
                    id()?,
                    enable,
                    version,
                    cfg.ignore_plugin_version_guard,
                )?;
                self.sync_watcher_baseline_from(&cfg);
                Value::Null
            }
            "edit" => {
                let plugin_id = id()?;
                let values = serde_json::from_value(arg["settings"].clone())
                    .map_err(|err| format!("插件设置格式无效：{err}"))?;
                if let Some(edit) = plugins::plan_edit(&root, plugin_id, &values, false)? {
                    plugins::apply_edits(&[edit], || Ok(()))?;
                }
                self.sync_watcher_config_file(&cfg, &root, plugin_id);
                Value::Null
            }
            "quarantine" => {
                let res = plugins::quarantine(&root)?;
                self.sync_watcher_baseline_from(&cfg);
                res
            }
            "disable_mismatches" if cfg.ignore_plugin_version_guard => {
                return Err("当前已开启忽略版本限制".into());
            }
            "disable_mismatches" if version.is_none() => {
                return Err("请先配置可读取版本的游戏目录".into());
            }
            "disable_mismatches" => {
                let disabled = plugins::disable_mismatches(&root, version)?;
                self.sync_watcher_baseline_from(&cfg);
                json!({ "disabled": disabled })
            }
            _ => return Err("未知的插件操作".into()),
        };
        let mut result = plugins::scan(&root, version, cfg.ignore_plugin_version_guard)?;
        self.refresh_toggle_hotkeys_from(&cfg);
        result["details"] = payload;
        result["keys"] = plugins::key_options();
        result["root"] = json!(root);
        Ok(result)
    }

    pub fn server_action(&self, action: &str, target: Option<&str>) -> Result<Value, String> {
        if action == "status" {
            return Ok(self.server_job.status());
        }
        if action == "cancel" {
            self.server_job.cancel()?;
            return Ok(self.server_job.status());
        }
        let _operation = self
            .game_operation
            .try_lock()
            .ok_or("已有游戏操作正在进行")?;
        let cfg = self.config.snapshot();
        let root = Path::new(&cfg.game_dir);
        let cache = self.paths.launcher_server_cache_dir();
        match action {
            "prepare" => {
                if self.server_job.busy() {
                    return Err("已有切服任务".into());
                }
                let target =
                    hoyoplay::Channel::from_id(target.unwrap_or(&cfg.selected_server_scheme))?;
                let request = server::Request::new(root, &cfg.custom_game_exe, target)?;
                self.server_job
                    .start(request, cache, self.game_operation.clone())?;
            }
            "apply" => {
                self.server_job
                    .apply(cache, self.game_operation.clone(), self.config.clone())?
            }
            "recover" => {
                if self.server_job.busy() {
                    return Err("请先结束当前切服任务".into());
                }
                server::recover(root, &cfg.custom_game_exe)?;
                self.console.info("[启动器] 切服事务恢复完成");
            }
            _ => return Err("未知的切服操作".into()),
        }
        Ok(self.server_job.status())
    }

    pub fn preset_action(&self, action: &str, arg: &Value) -> Result<Value, String> {
        let _operation = self.plugin_operation.lock();
        let cfg = self.config.snapshot();
        let root = cfg.effective_plugins_dir(&self.paths.default_plugins_dir());
        let dir = self.paths.launcher_presets_dir();
        let presets = presets::Presets::new(&dir, &root)?;
        let id = || {
            arg["id"]
                .as_str()
                .ok_or_else(|| "参数缺少预设 ID".to_string())
        };
        let name = || {
            arg["name"]
                .as_str()
                .ok_or_else(|| "参数缺少预设名称".to_string())
        };
        let mut skipped = Vec::new();
        match action {
            "list" => {}
            "create" => presets.create(name()?)?,
            "apply" => skipped = presets.apply(Some(id()?))?,
            "reset" => skipped = presets.apply(None)?,
            "rename" => presets.update(id()?, Some(name()?))?,
            "update" => presets.update(id()?, None)?,
            "delete" => presets.delete(id()?)?,
            _ => return Err("未知的预设操作".into()),
        }
        let mut result = presets.list()?;
        if matches!(action, "apply" | "reset") {
            self.refresh_toggle_hotkeys_from(&cfg);
            self.sync_watcher_baseline_from(&cfg);
        }
        result["skipped"] = json!(skipped);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_matching_plugins_flips_enabled_field_and_preserves_ini() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_root = dir.path().join("Plugins");
        let dash = plugins_root.join("NoDashCooldown");
        std::fs::create_dir_all(&dash).unwrap();
        std::fs::write(dash.join("NoDashCooldown.dll"), [0u8; 128]).unwrap();
        let ini_path = dash.join("config.ini");
        std::fs::write(
            &ini_path,
            "[General]\nName = 取消冲刺冷却\nFile = NoDashCooldown.dll\n\n[Enabled]\nName = 启用取消冲刺冷却\nType = bool\nValue = 1\n\n[ToggleHotkey]\nName = 开启/关闭插件\nType = key\nValue = 119\n",
        )
        .unwrap();

        let cfg_path = dir.path().join("webui_launcher_config.json");
        std::fs::write(
            &cfg_path,
            json!({
                "plugins_dir": plugins_root.to_string_lossy(),
                "ignore_plugin_version_guard": true
            })
            .to_string(),
        )
        .unwrap();

        let mut paths = AppPaths::detect();
        paths.project_root = dir.path().to_path_buf();
        let service = LauncherService::new(paths, Arc::new(RingConsole::new(32)));
        assert_eq!(service.toggle_hotkeys.read().len(), 1);
        assert_eq!(service.toggle_hotkeys.read()[0].vk, 119);

        assert!(service.toggle_matching_plugins(&plugins_root, None, true, 119));
        let off_cfg = plugins::read_config(&plugins_root, "NoDashCooldown\\config.ini", None).unwrap();
        assert_eq!(
            off_cfg.fields.iter().find(|f| f.id == "Enabled").unwrap().value,
            "0"
        );

        assert!(service.toggle_matching_plugins(&plugins_root, None, true, 119));
        let on_cfg = plugins::read_config(&plugins_root, "NoDashCooldown\\config.ini", None).unwrap();
        assert_eq!(
            on_cfg.fields.iter().find(|f| f.id == "Enabled").unwrap().value,
            "1"
        );
    }

    #[test]
    fn poll_config_changes_hot_reloads_toggle_hotkeys_and_discovers_nested_logic_frame() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_root = dir.path().join("Plugins");
        let dash = plugins_root.join("NoDashCooldown");
        let logic_dir = plugins_root.join("LogicFrame");
        std::fs::create_dir_all(&dash).unwrap();
        std::fs::create_dir_all(&logic_dir).unwrap();
        std::fs::write(dash.join("NoDashCooldown.dll"), [0u8; 128]).unwrap();
        let ini_path = dash.join("config.ini");
        std::fs::write(
            &ini_path,
            "[General]\nName = 取消冲刺冷却\nFile = NoDashCooldown.dll\n\n[Enabled]\nType = bool\nValue = 1\n\n[ToggleHotkey]\nType = key\nValue = 119\n",
        )
        .unwrap();
        let logic_path = logic_dir.join("LogicFrame.ini");
        std::fs::write(&logic_path, "[LogicalFps]\nValue=120\n").unwrap();

        let cfg_path = dir.path().join("webui_launcher_config.json");
        std::fs::write(
            &cfg_path,
            json!({
                "plugins_dir": plugins_root.to_string_lossy(),
                "ignore_plugin_version_guard": true
            })
            .to_string(),
        )
        .unwrap();

        let paths = AppPaths::from_root(dir.path().to_path_buf());
        let service = LauncherService::new(paths, Arc::new(RingConsole::new(64)));
        assert_eq!(service.logic_frame_path().as_deref(), Some(logic_path.as_path()));
        assert_eq!(service.toggle_hotkeys.read()[0].vk, 119);

        // External edit to ToggleHotkey in config.ini should hot-reload toggle_hotkeys on poll.
        std::fs::write(
            &ini_path,
            "[General]\nName = 取消冲刺冷却\nFile = NoDashCooldown.dll\n\n[Enabled]\nType = bool\nValue = 1\n\n[ToggleHotkey]\nType = key\nValue = 120\n",
        )
        .unwrap();
        service.poll_config_changes_once(Duration::ZERO);
        assert_eq!(service.toggle_hotkeys.read()[0].vk, 120);

        // External edit to LogicFrame.ini is picked up and reflected by logic_status.
        std::fs::write(&logic_path, "[LogicalFps]\nValue=220\n").unwrap();
        service.poll_config_changes_once(Duration::ZERO);
        let status = service.plugin_tool("logic_status", &Value::Null).unwrap();
        assert_eq!(status["value"], "220");
    }
}
