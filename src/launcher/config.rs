use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::macro_io::parser::write_text_atomic;

pub const VALID_DISPLAY_MODES: &[&str] = &["borderless", "fullscreen", "windowed"];
pub const VALID_HDR_MODES: &[&str] = &["keep", "enable", "disable"];
pub const VALID_POST_LAUNCH: &[&str] = &["none", "minimize", "exit"];
pub const VALID_SERVER_SCHEMES: &[&str] = &["cn_official", "bilibili", "oversea"];
/// Priority applied to the launcher while a game runs (FufuLauncher-style knob).
pub const VALID_GAME_PRIORITIES: &[&str] = &[
    "idle",
    "below_normal",
    "normal",
    "above_normal",
    "high",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LaunchArgsConfig {
    pub display_mode: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub monitor: Option<u32>,
    pub custom_args_enabled: bool,
    pub custom_args: String,
}

impl Default for LaunchArgsConfig {
    fn default() -> Self {
        Self {
            display_mode: "borderless".to_string(),
            width: None,
            height: None,
            monitor: None,
            custom_args_enabled: false,
            custom_args: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct LauncherConfig {
    pub version: u32,
    pub game_dir: String,
    pub custom_game_exe: String,
    pub plugins_dir: String,
    pub logic_frame_ini: String,
    pub ignore_plugin_version_guard: bool,
    pub launch_args: LaunchArgsConfig,
    pub hdr_mode: String,
    pub post_launch: String,
    pub auto_start_macro_listeners: bool,
    pub auto_show_overlay: bool,
    pub selected_server_scheme: String,
    /// Trim the launcher working set during gameplay and on minimize.
    pub performance_mode: bool,
    /// Process priority the launcher switches to while a game is running.
    pub game_priority: String,
    /// Minutes between working-set trims while gaming (3–60).
    pub memory_trim_minutes: u32,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            version: 1,
            game_dir: String::new(),
            custom_game_exe: String::new(),
            plugins_dir: String::new(),
            logic_frame_ini: String::new(),
            ignore_plugin_version_guard: false,
            launch_args: LaunchArgsConfig::default(),
            hdr_mode: "keep".to_string(),
            post_launch: "none".to_string(),
            auto_start_macro_listeners: false,
            auto_show_overlay: false,
            selected_server_scheme: "cn_official".to_string(),
            performance_mode: true,
            game_priority: "below_normal".to_string(),
            memory_trim_minutes: 10,
        }
    }
}

impl LauncherConfig {
    /// Normalize enum/string fields and validate structural invariants.
    pub fn normalize_and_validate(&mut self) -> Result<(), String> {
        self.version = 1;
        self.game_dir = self.game_dir.trim().to_string();
        self.custom_game_exe = self.custom_game_exe.trim().to_string();
        self.plugins_dir = self.plugins_dir.trim().to_string();
        self.logic_frame_ini = self.logic_frame_ini.trim().to_string();
        self.launch_args.custom_args = self.launch_args.custom_args.trim().to_string();

        if self.game_dir.chars().any(|c| (c as u32) < 0x20) {
            return Err("游戏目录路径包含非法控制字符".to_string());
        }
        if self.plugins_dir.chars().any(|c| (c as u32) < 0x20) {
            return Err("插件目录路径包含非法控制字符".to_string());
        }
        if self.logic_frame_ini.chars().any(|c| (c as u32) < 0x20) {
            return Err("逻辑帧率配置文件路径包含非法控制字符".to_string());
        }
        if !self.custom_game_exe.is_empty()
            && (self
                .custom_game_exe
                .contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
                || self.custom_game_exe.chars().any(char::is_control)
                || !self.custom_game_exe.to_ascii_lowercase().ends_with(".exe"))
        {
            return Err("自定义可执行文件应为当前游戏目录内的 .exe 文件名".to_string());
        }

        validate_enum(
            &mut self.launch_args.display_mode,
            VALID_DISPLAY_MODES,
            "显示模式",
        )?;
        validate_enum(&mut self.hdr_mode, VALID_HDR_MODES, "HDR 模式")?;
        validate_enum(&mut self.post_launch, VALID_POST_LAUNCH, "启动后动作")?;
        validate_enum(
            &mut self.selected_server_scheme,
            VALID_SERVER_SCHEMES,
            "目标服务器方案",
        )?;
        validate_enum(
            &mut self.game_priority,
            VALID_GAME_PRIORITIES,
            "游戏运行优先级",
        )?;
        self.memory_trim_minutes = self.memory_trim_minutes.clamp(3, 60);

        if let Some(w) = self.launch_args.width {
            if !(320..=16384).contains(&w) {
                return Err("窗口宽度必须在 320 到 16384 之间".to_string());
            }
        }
        if let Some(h) = self.launch_args.height {
            if !(240..=16384).contains(&h) {
                return Err("窗口高度必须在 240 到 16384 之间".to_string());
            }
        }
        if let Some(m) = self.launch_args.monitor {
            if !(1..=32).contains(&m) {
                return Err("显示器序号必须在 1 到 32 之间".to_string());
            }
        }
        Ok(())
    }

    pub fn effective_plugins_dir(&self, default_plugins_dir: &Path) -> PathBuf {
        if self.plugins_dir.is_empty() {
            default_plugins_dir.to_path_buf()
        } else {
            PathBuf::from(&self.plugins_dir)
        }
    }
}

fn validate_enum(slot: &mut String, allowed: &[&str], label: &str) -> Result<(), String> {
    let norm = slot.trim().to_ascii_lowercase();
    if allowed.contains(&norm.as_str()) {
        *slot = norm;
        Ok(())
    } else {
        Err(format!("不支持的{label}: {slot}"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ConfigStamp {
    modified: Option<SystemTime>,
    len: u64,
}

fn config_file_stamp(path: &Path) -> Option<ConfigStamp> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if (meta.file_attributes() & 0x400 != 0) || !meta.is_file() {
        return None;
    }
    Some(ConfigStamp {
        modified: meta.modified().ok(),
        len: meta.len(),
    })
}

/// Thread-safe launcher config store backed by `webui_launcher_config.json`.
pub struct LauncherConfigStore {
    config_path: PathBuf,
    inner: RwLock<LauncherConfig>,
    last_stamp: Mutex<Option<ConfigStamp>>,
}

impl LauncherConfigStore {
    pub fn load_or_default(config_path: &Path) -> Self {
        let stamp = config_file_stamp(config_path);
        let mut cfg = std::fs::read_to_string(config_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<LauncherConfig>(&raw).ok())
            .unwrap_or_default();
        if cfg.normalize_and_validate().is_err() {
            cfg = LauncherConfig::default();
        }
        Self {
            config_path: config_path.to_path_buf(),
            inner: RwLock::new(cfg),
            last_stamp: Mutex::new(stamp),
        }
    }

    pub fn snapshot(&self) -> LauncherConfig {
        self.inner.read().clone()
    }

    /// Re-reads `webui_launcher_config.json` when its disk stamp changed externally.
    pub fn reload_if_modified(&self) -> Option<LauncherConfig> {
        let current_stamp = config_file_stamp(&self.config_path);
        if *self.last_stamp.lock() == current_stamp {
            return None;
        }
        let mut current = self.inner.write();
        let current_stamp = config_file_stamp(&self.config_path);
        if *self.last_stamp.lock() == current_stamp {
            return None;
        }
        let Some(_) = current_stamp else {
            *self.last_stamp.lock() = None;
            return None;
        };
        let Ok(raw) = std::fs::read_to_string(&self.config_path) else {
            return None;
        };
        let Ok(mut next) = serde_json::from_str::<LauncherConfig>(&raw) else {
            *self.last_stamp.lock() = current_stamp;
            return None;
        };
        if next.normalize_and_validate().is_err() {
            *self.last_stamp.lock() = current_stamp;
            return None;
        }
        *self.last_stamp.lock() = current_stamp;
        if *current == next {
            return None;
        }
        *current = next.clone();
        Some(next)
    }

    pub fn apply_patch(&self, patch: &Value) -> Result<LauncherConfig, String> {
        let Some(obj) = patch.as_object() else {
            return Err("启动器配置参数必须为 JSON 对象".to_string());
        };
        let mut current = self.inner.write();
        let mut next = current.clone();
        merge_patch(&mut next, obj)?;
        next.normalize_and_validate()?;
        self.write(&next)?;
        *current = next.clone();
        Ok(next)
    }

    pub(super) fn set_logic_frame_ini(&self, path: &Path) -> Result<(), String> {
        let mut current = self.inner.write();
        let mut next = current.clone();
        next.logic_frame_ini = path.to_str().ok_or("INI 路径包含无法表示的字符")?.to_owned();
        next.normalize_and_validate()?;
        self.write(&next)?;
        *current = next;
        Ok(())
    }

    fn write(&self, next: &LauncherConfig) -> Result<(), String> {
        let serialized = serde_json::to_string_pretty(&next)
            .map_err(|e| format!("序列化启动器配置失败: {e}"))?;
        write_text_atomic(&self.config_path, &format!("{serialized}\n"))
            .map_err(|e| format!("保存启动器配置失败: {e}"))?;
        *self.last_stamp.lock() = config_file_stamp(&self.config_path);
        Ok(())
    }
}

fn merge_patch(cfg: &mut LauncherConfig, obj: &Map<String, Value>) -> Result<(), String> {
    for (key, val) in obj {
        match key.as_str() {
            "game_dir" => cfg.game_dir = expect_str(val, key)?,
            "custom_game_exe" => cfg.custom_game_exe = expect_str(val, key)?,
            "plugins_dir" => cfg.plugins_dir = expect_str(val, key)?,
            "logic_frame_ini" => cfg.logic_frame_ini = expect_str(val, key)?,
            "ignore_plugin_version_guard" => {
                cfg.ignore_plugin_version_guard = expect_bool(val, key)?
            }
            "hdr_mode" => cfg.hdr_mode = expect_str(val, key)?,
            "post_launch" => cfg.post_launch = expect_str(val, key)?,
            "auto_start_macro_listeners" => cfg.auto_start_macro_listeners = expect_bool(val, key)?,
            "auto_show_overlay" => cfg.auto_show_overlay = expect_bool(val, key)?,
            "selected_server_scheme" => cfg.selected_server_scheme = expect_str(val, key)?,
            "performance_mode" => cfg.performance_mode = expect_bool(val, key)?,
            "game_priority" => cfg.game_priority = expect_str(val, key)?,
            "memory_trim_minutes" => {
                let minutes = val
                    .as_u64()
                    .ok_or_else(|| "字段 memory_trim_minutes 必须为正整数".to_string())?;
                cfg.memory_trim_minutes =
                    u32::try_from(minutes).map_err(|_| "memory_trim_minutes 超出整数范围")?;
            }
            "launch_args" => {
                let Some(sub) = val.as_object() else {
                    return Err("launch_args 必须为 JSON 对象".to_string());
                };
                merge_launch_args(&mut cfg.launch_args, sub)?;
            }
            "version" => {}
            other => return Err(format!("未知的启动器配置项: {other}")),
        }
    }
    Ok(())
}

fn merge_launch_args(args: &mut LaunchArgsConfig, obj: &Map<String, Value>) -> Result<(), String> {
    for (key, val) in obj {
        match key.as_str() {
            "display_mode" => args.display_mode = expect_str(val, key)?,
            "width" => args.width = expect_opt_u32(val, key)?,
            "height" => args.height = expect_opt_u32(val, key)?,
            "monitor" => args.monitor = expect_opt_u32(val, key)?,
            "custom_args_enabled" => args.custom_args_enabled = expect_bool(val, key)?,
            "custom_args" => args.custom_args = expect_str(val, key)?,
            other => return Err(format!("未知的启动参数项: {other}")),
        }
    }
    Ok(())
}

fn expect_str(val: &Value, key: &str) -> Result<String, String> {
    val.as_str()
        .map(ToString::to_string)
        .ok_or_else(|| format!("字段 {key} 必须为字符串"))
}

fn expect_bool(val: &Value, key: &str) -> Result<bool, String> {
    val.as_bool()
        .ok_or_else(|| format!("字段 {key} 必须为布尔值"))
}

fn expect_opt_u32(val: &Value, key: &str) -> Result<Option<u32>, String> {
    if val.is_null() {
        return Ok(None);
    }
    if let Some(n) = val.as_u64() {
        return u32::try_from(n)
            .map(Some)
            .map_err(|_| format!("字段 {key} 超出整数范围"));
    }
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        return trimmed
            .parse::<u32>()
            .map(Some)
            .map_err(|_| format!("字段 {key} 必须为正整数"));
    }
    Err(format!("字段 {key} 必须为正整数或 null"))
}

pub fn server_schemes_catalog() -> Value {
    json!([
        {
            "id": "cn_official",
            "label": "国服官服",
            "exe": "YuanShen.exe",
            "channel": 1,
            "sub_channel": 1,
            "cps": "mihoyo",
            "region": "cn",
        },
        {
            "id": "bilibili",
            "label": "Bilibili 服",
            "exe": "YuanShen.exe",
            "channel": 14,
            "sub_channel": 0,
            "cps": "bilibili",
            "region": "cn",
        },
        {
            "id": "oversea",
            "label": "国际服 (Global)",
            "exe": "GenshinImpact.exe",
            "channel": 1,
            "sub_channel": 0,
            "cps": "mihoyo",
            "region": "oversea",
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_config_persists_patches_and_rejects_invalid_values() {
        let dir = tempfile::tempdir().unwrap();
        let cfg_path = dir.path().join("webui_launcher_config.json");
        let default_plugins = dir.path().join("Plugins");

        let store = LauncherConfigStore::load_or_default(&cfg_path);
        let initial = store.snapshot();
        assert!(initial.performance_mode);
        assert_eq!(initial.game_priority, "below_normal");
        assert_eq!(initial.memory_trim_minutes, 10);
        assert_eq!(initial.launch_args.display_mode, "borderless");
        assert_eq!(
            initial.effective_plugins_dir(&default_plugins),
            default_plugins
        );

        let updated = store
            .apply_patch(&json!({
                "game_dir": "E:\\Games\\Genshin Impact Game",
                "plugins_dir": "E:\\CustomPlugins",
                "auto_start_macro_listeners": true,
                "launch_args": {
                    "display_mode": "windowed",
                    "width": 1920,
                    "height": 1080,
                }
            }))
            .unwrap();
        assert_eq!(updated.game_dir, "E:\\Games\\Genshin Impact Game");
        assert_eq!(
            updated.effective_plugins_dir(&default_plugins),
            PathBuf::from("E:\\CustomPlugins")
        );
        assert_eq!(updated.launch_args.width, Some(1920));
        assert!(cfg_path.is_file());

        // Reloading reads persisted values back cleanly.
        let reloaded = LauncherConfigStore::load_or_default(&cfg_path).snapshot();
        assert_eq!(reloaded, updated);

        // Unknown keys and out-of-range dimensions are rejected without corrupting state.
        assert!(store.apply_patch(&json!({ "unknown_key": 1 })).is_err());
        assert!(
            store
                .apply_patch(&json!({ "launch_args": { "width": 50 } }))
                .is_err()
        );
        assert_eq!(store.snapshot(), updated);

        // Performance fields validate their enum and clamp the trim interval.
        let tuned = store
            .apply_patch(&json!({
                "performance_mode": false,
                "game_priority": "idle",
                "memory_trim_minutes": 1,
            }))
            .unwrap();
        assert!(!tuned.performance_mode);
        assert_eq!(tuned.game_priority, "idle");
        assert_eq!(tuned.memory_trim_minutes, 3);
        assert!(
            store
                .apply_patch(&json!({ "game_priority": "turbo" }))
                .is_err()
        );
        assert_eq!(store.snapshot(), tuned);
    }
}
