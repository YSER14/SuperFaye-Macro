use std::path::Path;

use serde_json::{Value, json};

use crate::bridge::AppState;
use crate::core::response::{err_msg, ok_fields};

pub fn get_overview(state: &AppState, refresh_size: bool) -> Value {
    let active_macros = state.executor.active_macro_count();
    let listener_running = state
        .executor
        .get_listener_state()
        .get("running")
        .and_then(|v| v.as_bool())
        == Some(true);
    let overlay_enabled = state.overlay.settings().enabled;
    let payload = state.launcher.get_overview(
        active_macros,
        listener_running,
        overlay_enabled,
        refresh_size,
    );
    ok_fields([("overview", payload)])
}

pub fn scan_game_dirs(state: &AppState) -> Value {
    ok_fields([("matches", state.launcher.scan_game_dirs())])
}

pub fn game_status(state: &AppState) -> Value {
    match state.launcher.game_status() {
        Ok(status) => ok_fields([("status", status)]),
        Err(err) => err_msg(err),
    }
}

pub fn launch_game(state: &AppState) -> Value {
    let launch = match state.launcher.launch_game() {
        Ok(launch) => launch,
        Err(err) => return err_msg(err),
    };
    let crate::launcher::GameLaunch {
        pid,
        config: cfg,
    } = launch;
    let mut warnings = Vec::new();
    if cfg.auto_start_macro_listeners {
        let result = state.executor.start_listeners();
        if let Some(error) = result["error"].as_str() {
            warnings.push(format!("宏监听：{error}"));
        }
    }
    if cfg.auto_show_overlay
        && let Err(err) = state
            .overlay
            .update_settings(&json!({ "enabled": true, "visible": true }))
    {
        warnings.push(format!("键鼠浮层：{err}"));
    }
    for warning in &warnings {
        state.console.warn(format!("[启动器] {warning}"));
    }
    ok_fields([
        ("pid", json!(pid)),
        ("post_launch", json!(cfg.post_launch)),
        ("warnings", json!(warnings)),
    ])
}

pub fn performance_action(state: &AppState, action: &str) -> Value {
    match state.launcher.performance_action(action) {
        Ok(status) => ok_fields([("status", status)]),
        Err(err) => err_msg(err),
    }
}

pub fn stop_game(state: &AppState, pid: Option<u64>) -> Value {
    let Some(pid) = pid.and_then(|pid| u32::try_from(pid).ok()) else {
        return err_msg("游戏进程 PID 无效");
    };
    match state.launcher.stop_game(pid) {
        Ok(()) => ok_fields([]),
        Err(err) => err_msg(err),
    }
}

pub fn plugin_action(state: &AppState, action: &str, arg: &Value) -> Value {
    match state.launcher.plugin_action(action, arg) {
        Ok(data) => ok_fields([("data", data)]),
        Err(err) => err_msg(err),
    }
}

pub fn plugin_tool(state: &AppState, action: &str, arg: &Value) -> Value {
    match state.launcher.plugin_tool(action, arg) {
        Ok(data) => ok_fields([("data", data)]),
        Err(error) => err_msg(error),
    }
}

pub fn pick_logic_frame(state: &AppState) -> Value {
    let initial = state.launcher.logic_frame_path().as_deref().and_then(Path::parent).map(Path::to_path_buf);
    let picked = std::thread::Builder::new().name("LauncherLogicFrameDialog".into()).spawn(move || {
        let mut dialog = rfd::FileDialog::new().set_title("选择 LogicFrame.ini").add_filter("INI 配置", &["ini"]);
        if let Some(dir) = initial.filter(|path| path.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        dialog.pick_file()
    }).map_err(|err| format!("打开文件对话框失败：{err}"))
        .and_then(|thread| thread.join().map_err(|_| "文件对话框异常退出".to_string()));
    match picked {
        Ok(Some(path)) => match state.launcher.select_logic_frame(&path) {
            Ok(data) => ok_fields([("data", data)]),
            Err(error) => err_msg(error),
        },
        Ok(None) => ok_fields([("canceled", json!(true))]),
        Err(error) => err_msg(error),
    }
}

pub fn preset_action(state: &AppState, action: &str, arg: &Value) -> Value {
    match state.launcher.preset_action(action, arg) {
        Ok(data) => ok_fields([("data", data)]),
        Err(err) => err_msg(err),
    }
}

pub fn server_action(state: &AppState, action: &str, target: Option<&str>) -> Value {
    match state.launcher.server_action(action, target) {
        Ok(status) => ok_fields([("status", status)]),
        Err(err) => err_msg(err),
    }
}

pub fn get_config(state: &AppState) -> Value {
    let payload = state.launcher.get_config();
    let Some(map) = payload.as_object() else {
        return err_msg("读取启动器配置失败");
    };
    let mut res = map.clone();
    res.insert("ok".into(), json!(true));
    Value::Object(res)
}

pub fn update_config(state: &AppState, patch: &Value) -> Value {
    match state.launcher.update_config(patch) {
        Ok(payload) => {
            let mut res = payload.as_object().cloned().unwrap_or_default();
            res.insert("ok".into(), json!(true));
            Value::Object(res)
        }
        Err(err) => err_msg(err),
    }
}

pub fn pick_game_dir(state: &AppState) -> Value {
    let initial = state.launcher.get_config()["config"]["game_dir"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let res = pick_folder_sta(
        "选择游戏安装目录（含 YuanShen.exe / GenshinImpact.exe）",
        &initial,
    );
    if res["ok"] == true && res["canceled"] != true {
        if let Some(path) = res["path"].as_str() {
            return update_config(state, &json!({ "game_dir": path }));
        }
    }
    res
}

pub fn pick_plugins_dir(state: &AppState) -> Value {
    let cfg = state.launcher.get_config();
    let initial = cfg["effective_plugins_dir"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let res = pick_folder_sta("选择外部 Plugins 插件目录", &initial);
    if res["ok"] == true && res["canceled"] != true {
        if let Some(path) = res["path"].as_str() {
            return update_config(state, &json!({ "plugins_dir": path }));
        }
    }
    res
}

pub fn reset_plugins_dir(state: &AppState) -> Value {
    if let Err(err) = state.paths.ensure_default_plugins_dir() {
        return err_msg(format!("无法创建内置插件目录：{err}"));
    }
    update_config(state, &json!({ "plugins_dir": "" }))
}

pub fn open_builtin_plugins_dir(state: &AppState) -> Value {
    let path = match state.paths.ensure_default_plugins_dir() {
        Ok(path) => path,
        Err(err) => return err_msg(format!("无法创建内置插件目录：{err}")),
    };
    match std::process::Command::new("explorer.exe").arg(path).spawn() {
        Ok(_) => ok_fields([]),
        Err(err) => err_msg(format!("无法打开内置插件目录：{err}")),
    }
}

fn pick_folder_sta(title: &str, initial_dir: &str) -> Value {
    let title = title.to_string();
    let initial = initial_dir.trim().to_string();
    let joined = std::thread::Builder::new()
        .name("LauncherFolderDialog".into())
        .spawn(move || {
            let mut dlg = rfd::FileDialog::new().set_title(title);
            if !initial.is_empty() {
                let p = Path::new(&initial);
                if p.is_dir() {
                    dlg = dlg.set_directory(p);
                }
            }
            dlg.pick_folder()
        })
        .map_err(|e| format!("启动目录选择对话框失败: {e}"))
        .and_then(|h| h.join().map_err(|_| "目录选择对话框异常退出".to_string()));
    match joined {
        Ok(Some(p)) => ok_fields([("path", json!(p.to_string_lossy()))]),
        Ok(None) => ok_fields([("canceled", json!(true))]),
        Err(err) => err_msg(err),
    }
}
