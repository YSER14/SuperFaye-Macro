#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assistant;
mod automation;
mod bridge;
mod core;
mod engine;
mod executor;
mod launcher;
mod lyre;
mod macro_io;
mod overlay;
mod recorder;
mod webview_host;

#[cfg(test)]
mod release_safety_tests;

use std::sync::Arc;

use bridge::AppState;
use core::console::RingConsole;
use core::paths::AppPaths;

fn main() {
    if let Some(code) = lyre::handle_cli() {
        std::process::exit(code);
    }
    if let Some(code) = launcher::handle_outbound_pause_command() {
        std::process::exit(code);
    }
    if let Some(code) = launcher::handle_stop_game_command() {
        std::process::exit(code);
    }
    let smoke = std::env::args_os().any(|arg| arg == "--smoke-health");
    #[cfg(not(debug_assertions))]
    if smoke {
        unsafe {
            unsafe extern "system" {
                fn AttachConsole(dw_process_id: u32) -> i32;
            }
            let _ = AttachConsole(u32::MAX);
        }
    }

    // Lock PerMonitorV2 DPI awareness and AppUserModelID before AppState spins up hooks/drivers.
    webview_host::init_windows_process_ui();

    let paths = AppPaths::detect();
    if let Err(err) = paths.ensure_dirs() {
        let message = format!("初始化目录失败: {err}");
        if smoke {
            println!("{}", core::response::err_msg(message));
            std::process::exit(1);
        }
        eprintln!("{message}");
        webview_host::show_error_dialog("SuperFaye Launcher 启动失败", &message);
        std::process::exit(1);
    }
    let console = Arc::new(RingConsole::default());
    let state = Arc::new(AppState::new(paths, console));

    if smoke {
        let res = state.dispatch("health", vec![]);
        println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
        return;
    }

    if let Err(err) = webview_host::run_desktop_app(state) {
        let message = format!("启动桌面窗口失败:\n\n{err}");
        eprintln!("{message}");
        webview_host::show_error_dialog("SuperFaye Launcher 启动失败", &message);
        std::process::exit(1);
    }
}
