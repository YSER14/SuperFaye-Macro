use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::Serialize;

use super::{config::LauncherConfig, ini, win};

pub const CN_EXE: &str = "YuanShen.exe";
pub const GLOBAL_EXE: &str = "GenshinImpact.exe";

#[derive(Default, Debug, Serialize)]
pub struct Client {
    pub game_version: Option<String>,
    pub channel: Option<u32>,
    pub sub_channel: Option<u32>,
    pub cps: Option<String>,
    pub server: Option<&'static str>,
    pub executable: Option<PathBuf>,
    pub general_sections: usize,
    pub config_error: Option<String>,
}

pub fn valid_version(value: &str) -> bool {
    value.split('.').count() >= 2 && value.split('.').all(|n| n.parse::<u32>().is_ok())
}

fn parse_general(text: &str) -> Client {
    let mut result = Client::default();
    let mut general = false;
    for line in text.lines() {
        if let Some(name) = ini::section(line) {
            general = name.eq_ignore_ascii_case("General");
            result.general_sections += usize::from(general);
        } else if general && let Some((key, value)) = ini::assignment(line) {
            let value = value.split([';', '#']).next().unwrap_or_default().trim();
            match key.to_ascii_lowercase().as_str() {
                "game_version" if valid_version(value) => result.game_version = Some(value.into()),
                "channel" if let Ok(number) = value.parse() => result.channel = Some(number),
                "sub_channel" if let Ok(number) = value.parse() => {
                    result.sub_channel = Some(number)
                }
                "cps" if !value.is_empty() => result.cps = Some(value.into()),
                _ => {}
            }
        }
    }
    result
}

pub fn inspect(dir: &Path, custom_exe: &str) -> Client {
    if dir.as_os_str().is_empty() || !dir.is_dir() {
        return Client::default();
    }
    let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    let parsed = std::fs::read(dir.join("config.ini"))
        .map_err(|err| format!("无法读取游戏 config.ini：{err}"))
        .and_then(|bytes| ini::IniText::decode(&bytes));
    let mut client = match parsed {
        Ok(ini) => parse_general(&ini.text),
        Err(err) => Client {
            config_error: Some(err),
            ..Client::default()
        },
    };
    let cn = dir.join(CN_EXE);
    let global = dir.join(GLOBAL_EXE);
    let global_assets = dir.join("GenshinImpact_Data").is_dir();
    let cn_assets = dir.join("YuanShen_Data").is_dir();
    let explicit_global = custom_exe.eq_ignore_ascii_case(GLOBAL_EXE);
    let explicit_cn = custom_exe.eq_ignore_ascii_case(CN_EXE);
    let is_global = explicit_global
        || (!explicit_cn
            && match (cn.is_file(), global.is_file()) {
                (false, true) => true,
                (false, false) => global_assets && !cn_assets,
                _ => false,
            });
    let is_cn = explicit_cn || (!is_global && (cn.is_file() || cn_assets));
    client.server = if is_global {
        Some("oversea")
    } else if is_cn {
        match (
            client.channel,
            client
                .cps
                .as_deref()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
        ) {
            (Some(14), _) | (_, "bilibili") => Some("bilibili"),
            (Some(1), _) | (_, "mihoyo") => Some("cn_official"),
            _ => None,
        }
    } else {
        None
    };
    let exe = if custom_exe.is_empty() {
        if is_global { global } else { cn }
    } else {
        dir.join(custom_exe)
    };
    client.executable = exe.is_file().then_some(exe);
    client
}

pub fn scan(configured: &str) -> Vec<(PathBuf, Client)> {
    let mut bases = Vec::new();
    if !configured.is_empty() {
        bases.push(PathBuf::from(configured));
    }
    bases.extend(win::registered_game_paths());
    let launchers = [
        "HoYoPlay",
        "miHoYo Launcher",
        "Genshin Impact",
        "原神",
        "HoYoPlay Global",
    ];
    let mut roots = win::fixed_drives();
    roots.extend(
        ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from),
    );
    for root in roots {
        for name in launchers {
            bases.push(root.join(name));
            bases.push(root.join("Games").join(name));
            bases.push(root.join("Epic Games").join(name));
        }
        bases.push(root);
    }
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    for base in bases {
        let games = base.join("games");
        let mut candidates = vec![base.clone(), games.clone()];
        for parent in [&base, &games] {
            candidates.extend(
                [
                    "Genshin Impact Game",
                    "Genshin Impact",
                    "Genshin Impact game (Bilibili)",
                    "原神",
                    "原神 B 服",
                ]
                .map(|name| parent.join(name)),
            );
            if let Ok(entries) = std::fs::read_dir(parent) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_lowercase();
                    if name.contains("genshin") || name.contains("原神") || name.starts_with("hk4e")
                    {
                        candidates.push(entry.path());
                    }
                }
            }
        }
        for candidate in candidates {
            if !candidate.join(CN_EXE).is_file() && !candidate.join(GLOBAL_EXE).is_file() {
                continue;
            }
            let key = std::fs::canonicalize(&candidate)
                .unwrap_or_else(|_| candidate.clone())
                .to_string_lossy()
                .to_lowercase();
            if seen.insert(key) {
                let client = inspect(&candidate, "");
                found.push((candidate, client));
            }
        }
    }
    found
}

#[derive(Clone, Default, Serialize)]
pub struct DirectorySize {
    status: &'static str,
    bytes: u64,
    unreadable: u64,
}

#[derive(Default)]
pub struct SizeScan {
    current: Mutex<Option<(PathBuf, Arc<Mutex<DirectorySize>>)>>,
}

impl SizeScan {
    /// Cached size only. Never touches the filesystem when nothing was measured
    /// yet, so the 2 s status poll cannot start a 100 GB directory walk while the
    /// game is loading.
    pub fn status(&self, path: &Path) -> DirectorySize {
        let mut current = self.current.lock();
        if path.as_os_str().is_empty() || !path.is_dir() {
            *current = None;
            return DirectorySize {
                status: "unavailable",
                ..DirectorySize::default()
            };
        }
        if let Some((previous, status)) = current.as_ref()
            && previous == path
        {
            return status.lock().clone();
        }
        DirectorySize {
            status: "idle",
            ..DirectorySize::default()
        }
    }

    /// Explicit refresh: starts one background walk (low thread priority) unless
    /// a scan is already running.
    pub fn refresh(&self, path: &Path) -> DirectorySize {
        let mut current = self.current.lock();
        if path.as_os_str().is_empty() || !path.is_dir() {
            *current = None;
            return DirectorySize {
                status: "unavailable",
                ..DirectorySize::default()
            };
        }
        if let Some((previous, status)) = current.as_ref()
            && previous == path
        {
            let status = status.lock().clone();
            if status.status == "scanning" {
                return status;
            }
        }
        let status = Arc::new(Mutex::new(DirectorySize {
            status: "scanning",
            ..DirectorySize::default()
        }));
        let weak = Arc::downgrade(&status);
        let dir = path.to_path_buf();
        if std::thread::Builder::new()
            .name("GameDirectorySize".into())
            .spawn(move || {
                // Keep the walk out of the way even when the user asks for it
                // while a game is running.
                unsafe {
                    let _ = windows::Win32::System::Threading::SetThreadPriority(
                        windows::Win32::System::Threading::GetCurrentThread(),
                        windows::Win32::System::Threading::THREAD_PRIORITY_LOWEST,
                    );
                }
                let mut pending = vec![dir];
                let mut result = DirectorySize {
                    status: "ready",
                    ..DirectorySize::default()
                };
                while let Some(directory) = pending.pop() {
                    if weak.strong_count() == 0 {
                        return;
                    }
                    let Ok(entries) = std::fs::read_dir(directory) else {
                        result.unreadable += 1;
                        continue;
                    };
                    for entry in entries {
                        use std::os::windows::fs::MetadataExt;
                        let Ok((path, metadata)) = entry.and_then(|entry| {
                            Ok((entry.path(), std::fs::symlink_metadata(entry.path())?))
                        }) else {
                            result.unreadable += 1;
                            continue;
                        };
                        if metadata.file_attributes() & 0x400 != 0 {
                            continue;
                        }
                        if metadata.is_dir() {
                            pending.push(path);
                        } else if metadata.is_file() {
                            result.bytes = result.bytes.saturating_add(metadata.len());
                        }
                    }
                }
                if let Some(status) = weak.upgrade() {
                    *status.lock() = result;
                }
            })
            .is_err()
        {
            status.lock().status = "unavailable";
        }
        *current = Some((path.to_path_buf(), status.clone()));
        let result = status.lock().clone();
        result
    }
}

pub fn arguments(config: &LauncherConfig) -> String {
    let args = &config.launch_args;
    let mode = match args.display_mode.as_str() {
        "fullscreen" => "-screen-fullscreen 1 -window-mode exclusive",
        "windowed" => "-screen-fullscreen 0",
        _ => "-popupwindow -screen-fullscreen 0",
    };
    let mut result = mode.to_string();
    for (name, value) in [
        ("-screen-width", args.width),
        ("-screen-height", args.height),
        ("-monitor", args.monitor),
    ] {
        if let Some(value) = value {
            use std::fmt::Write;
            let _ = write!(result, " {name} {value}");
        }
    }
    if args.custom_args_enabled && !args.custom_args.is_empty() {
        result.push(' ');
        result.push_str(&args.custom_args);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_merges_general_sections_without_losing_channel() {
        let game = tempfile::tempdir().unwrap();
        std::fs::write(game.path().join(CN_EXE), []).unwrap();
        std::fs::write(game.path().join("config.ini"), "\u{feff}[General]\r\nchannel=14\r\ncps=bilibili\r\nsub_channel=0\r\ngame_version=7.0.0\r\n[General]\r\ngame_version=7.2.0\r\n[Other]\r\nchannel=1").unwrap();
        let client = inspect(game.path(), "");
        assert_eq!(client.game_version.as_deref(), Some("7.2.0"));
        assert_eq!(client.general_sections, 2);
        assert_eq!(client.channel, Some(14));
        assert_eq!(client.sub_channel, Some(0));
        assert_eq!(client.server, Some("bilibili"));
    }

    #[test]
    fn appends_custom_windows_arguments_without_reinterpreting_quotes() {
        let mut config = LauncherConfig::default();
        config.launch_args.width = Some(1920);
        config.launch_args.monitor = Some(2);
        config.launch_args.custom_args_enabled = true;
        config.launch_args.custom_args = r#"-example "multiple words""#.into();
        assert_eq!(
            arguments(&config),
            r#"-popupwindow -screen-fullscreen 0 -screen-width 1920 -monitor 2 -example "multiple words""#
        );
    }
}
