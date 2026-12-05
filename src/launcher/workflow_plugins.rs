use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::config::{LauncherConfig, LauncherConfigStore};
use super::logic_frame;
use super::plugins::{self, Edit, Field, Plugin, Settings};
use super::{LauncherService, game, win};
use crate::core::paths::AppPaths;

pub(crate) const MAX_MACRO_FPS: i32 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MacroFpsTarget {
    Plugin,
    Logic,
    Both,
}

impl MacroFpsTarget {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Plugin => "plugin",
            Self::Logic => "logic",
            Self::Both => "both",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Plugin => "插件帧率",
            Self::Logic => "逻辑帧率",
            Self::Both => "全部帧率",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MacroFpsSetting {
    Fps(i32),
    Off,
    Restore,
}

impl MacroFpsSetting {
    pub(crate) fn to_json_value(self) -> Value {
        match self {
            Self::Fps(fps) => json!(fps),
            Self::Off => json!("off"),
            Self::Restore => json!("restore"),
        }
    }
}

#[derive(Debug, Clone)]
struct SavedPluginEntry {
    id: String,
    name: String,
    settings: Settings,
}

#[derive(Debug, Clone)]
struct SavedPluginFps {
    root: PathBuf,
    entries: Vec<SavedPluginEntry>,
}

#[derive(Debug, Clone)]
struct SavedLogicFps {
    path: PathBuf,
    fps: i32,
}

/// Captures pre-macro framerate state per target so `["fps", "restore", ...]` can revert to it.
#[derive(Debug, Default)]
pub(crate) struct MacroFpsSnapshot {
    plugin: Option<SavedPluginFps>,
    logic: Option<SavedLogicFps>,
}

fn parse_fps_setting(value: &Value) -> Result<MacroFpsSetting, String> {
    let from_int = |n: i64| -> Result<MacroFpsSetting, String> {
        if n == 0 {
            Ok(MacroFpsSetting::Off)
        } else if (1..=i64::from(MAX_MACRO_FPS)).contains(&n) {
            Ok(MacroFpsSetting::Fps(n as i32))
        } else {
            Err(format!("帧率需在 1–{MAX_MACRO_FPS} 之间或为 restore/off"))
        }
    };
    match value {
        Value::Bool(false) => Ok(MacroFpsSetting::Off),
        Value::Bool(true) => Err(format!("帧率需为 1–{MAX_MACRO_FPS} 的整数或 restore/off")),
        Value::Number(num) => {
            if let Some(i) = num.as_i64() {
                from_int(i)
            } else if let Some(u) = num.as_u64() {
                i64::try_from(u)
                    .map_err(|_| format!("帧率需在 1–{MAX_MACRO_FPS} 之间或为 restore/off"))
                    .and_then(from_int)
            } else if let Some(f) = num.as_f64()
                && f.is_finite()
                && f.fract() == 0.0
                && f >= 0.0
                && f <= f64::from(MAX_MACRO_FPS)
            {
                from_int(f as i64)
            } else {
                Err(format!("帧率需为 1–{MAX_MACRO_FPS} 的整数或 restore/off"))
            }
        }
        Value::String(text) => {
            let trimmed = text.trim();
            let lower = trimmed.to_ascii_lowercase();
            if matches!(lower.as_str(), "restore" | "back" | "revert" | "reset")
                || matches!(trimmed, "切回" | "还原" | "恢复")
            {
                Ok(MacroFpsSetting::Restore)
            } else if matches!(
                lower.as_str(),
                "off" | "false" | "disable" | "disabled" | "0"
            ) || matches!(trimmed, "关" | "关闭")
            {
                Ok(MacroFpsSetting::Off)
            } else if let Ok(n) = trimmed.parse::<i64>() {
                from_int(n)
            } else {
                Err(format!(
                    "帧率参数 `{trimmed}` 无效，请填写 1–{MAX_MACRO_FPS} 的整数、restore 或 off"
                ))
            }
        }
        _ => Err("fps 指令缺少有效的帧率或切回参数".into()),
    }
}

fn parse_fps_target(value: Option<&Value>, default_target: MacroFpsTarget) -> Result<MacroFpsTarget, String> {
    match value {
        None | Some(Value::Null) => Ok(default_target),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            let lower = trimmed.to_ascii_lowercase();
            match lower.as_str() {
                "" => Ok(default_target),
                "plugin" | "unlock" | "unlocker" | "fufu" => Ok(MacroFpsTarget::Plugin),
                "logic" | "logicframe" | "logic_frame" | "logicalfps" => {
                    Ok(MacroFpsTarget::Logic)
                }
                "both" | "all" | "plugin+logic" => Ok(MacroFpsTarget::Both),
                _ => match trimmed {
                    "插件" | "芙芙插件" => Ok(MacroFpsTarget::Plugin),
                    "逻辑" => Ok(MacroFpsTarget::Logic),
                    "全部" | "双端" => Ok(MacroFpsTarget::Both),
                    _ => Err(format!(
                        "切帧对象 `{trimmed}` 无效，请使用 plugin、logic 或 both"
                    )),
                },
            }
        }
        Some(_) => Err("切帧对象需为字符串 (plugin / logic / both)".into()),
    }
}

/// Parses and validates a macro `["fps", value, target]` row.
pub(crate) fn parse_macro_fps_row(arr: &[Value]) -> Result<(MacroFpsSetting, MacroFpsTarget), String> {
    let setting_val = arr.get(1).ok_or("fps 指令缺少帧率或切回参数")?;
    let setting = parse_fps_setting(setting_val)?;
    let default_target = if setting == MacroFpsSetting::Restore {
        MacroFpsTarget::Both
    } else {
        MacroFpsTarget::Plugin
    };
    let target = parse_fps_target(arr.get(2), default_target)?;
    if target == MacroFpsTarget::Logic && setting == MacroFpsSetting::Off {
        return Err(
            "逻辑帧率 (logic) 不支持关闭开关，请填入 1–10000 的帧率、restore，或将对象改为 plugin".into(),
        );
    }
    Ok((setting, target))
}

fn find_macro_fps_field<'a>(plugin: &'a Plugin, id: &str, kind: &str) -> Option<&'a Field> {
    plugin
        .fields
        .iter()
        .rev()
        .find(|entry| normal_field(entry) && entry.kind == kind && entry.id.eq_ignore_ascii_case(id))
}

fn plan_plugin_fps_edits(
    root: &Path,
    setting: MacroFpsSetting,
) -> Result<(Vec<Edit>, Vec<String>, SavedPluginFps), String> {
    if root.as_os_str().is_empty() || !root.is_dir() {
        return Err(format!("插件目录不存在：{}", root.display()));
    }
    let mut candidates = Vec::<(Plugin, Settings, Settings)>::new();
    for id in plugins::config_ids(root)? {
        let Ok(plugin) = plugins::read_config(root, &id, None) else {
            continue;
        };
        if !plugin.file.eq_ignore_ascii_case("fufulauncher.unlockerisland.dll") {
            continue;
        }
        let unlock = find_macro_fps_field(&plugin, "fpsunlock", "bool");
        let target = find_macro_fps_field(&plugin, "targetfps", "int");
        let mut next_settings = Settings::new();
        let mut orig_settings = Settings::new();
        match setting {
            MacroFpsSetting::Fps(fps) => {
                let Some(target_field) = target else {
                    continue;
                };
                if let Some(unlock_field) = unlock {
                    orig_settings.insert(unlock_field.id.clone(), unlock_field.value.clone());
                    next_settings.insert(unlock_field.id.clone(), value_for_write(unlock_field, "1"));
                }
                orig_settings.insert(target_field.id.clone(), target_field.value.clone());
                next_settings.insert(target_field.id.clone(), fps.to_string());
            }
            MacroFpsSetting::Off => {
                let Some(unlock_field) = unlock else {
                    continue;
                };
                orig_settings.insert(unlock_field.id.clone(), unlock_field.value.clone());
                next_settings.insert(unlock_field.id.clone(), value_for_write(unlock_field, "0"));
            }
            MacroFpsSetting::Restore => continue,
        }
        candidates.push((plugin, next_settings, orig_settings));
    }
    if candidates.is_empty() {
        return Err("当前插件目录没有芙芙调帧插件的可用配置，请在插件中心确认该插件及帧率设置".into());
    }
    if candidates.iter().any(|(plugin, _, _)| plugin.enabled) {
        candidates.retain(|(plugin, _, _)| plugin.enabled);
    }
    let mut edits = Vec::new();
    let mut names = Vec::with_capacity(candidates.len());
    let mut saved_entries = Vec::with_capacity(candidates.len());
    for (plugin, next_settings, orig_settings) in candidates {
        names.push(plugin.name.clone());
        saved_entries.push(SavedPluginEntry {
            id: plugin.id.clone(),
            name: plugin.name.clone(),
            settings: orig_settings,
        });
        if let Some(edit) = plugins::plan_edit(root, &plugin.id, &next_settings, false)? {
            edits.push(edit);
        }
    }
    Ok((
        edits,
        names,
        SavedPluginFps {
            root: root.to_path_buf(),
            entries: saved_entries,
        },
    ))
}

fn plan_plugin_restore_edits(saved: &SavedPluginFps) -> Result<(Vec<Edit>, Vec<String>), String> {
    let mut edits = Vec::new();
    let mut names = Vec::with_capacity(saved.entries.len());
    for entry in &saved.entries {
        names.push(entry.name.clone());
        if let Some(edit) = plugins::plan_edit(&saved.root, &entry.id, &entry.settings, true)? {
            edits.push(edit);
        }
    }
    Ok((edits, names))
}

fn commit_fps_plans(
    plugin_edits: &[Edit],
    logic_update: Option<(&Path, i32, &str)>,
) -> Result<(), String> {
    let commit_logic = || -> Result<(), String> {
        if let Some((path, fps, rev)) = logic_update {
            logic_frame::set_value(path, fps, rev)?;
        }
        Ok(())
    };
    if !plugin_edits.is_empty() {
        plugins::apply_edits(plugin_edits, commit_logic)
    } else {
        commit_logic()
    }
}

// Workflows expose the ordinary display controls and shortcuts of these known plugins.
// Other fields remain readable through their published plugin descriptors.
const FUFU_DISPLAY: &[&str] = &[
    "fpsunlock",
    "targetfps",
    "lowrenderscale",
    "renderscalevalue",
    "vsync",
    "fovunlock",
    "fovvalue",
    "disablecamerasmooth",
    "disablecamerablend",
    "disablecameracollision",
    "enablecameradistance",
    "cameramaxdistance",
    "enablecameraoffset",
    "cameraoffsetx",
    "cameraoffsety",
    "cameraoffsetz",
    "cameraheightoffset",
    "disablefog",
    "hidegrass",
    "hideuid",
    "hidemainui",
    "enablefreecam",
];
const OVERLAY_DISPLAY: &[&str] = &[
    "showfps",
    "showcpu",
    "showgpu",
    "showtime",
    "showcustomtext",
    "customoverlaytext",
];
const COOLDOWN_DISPLAY: &[&str] = &[
    "showelementalskillcd",
    "showelementalburstcd",
    "showchargeindicators",
    "showelementalburstenergy",
];

fn normal_field(field: &Field) -> bool {
    !field.developer && field.kind != "banner"
}

fn can_write(file: &str, field: &str, kind: &str) -> bool {
    if !matches!(kind, "bool" | "int" | "float" | "string" | "enum") {
        return false;
    }
    let fields = match file.to_ascii_lowercase().as_str() {
        "fufulauncher.unlockerisland.dll" => FUFU_DISPLAY,
        "fps.dll" => OVERLAY_DISPLAY,
        "displaycd.dll" => COOLDOWN_DISPLAY,
        _ => return false,
    };
    fields.contains(&field.to_ascii_lowercase().as_str())
}

fn can_send_hotkey(file: &str, field: &str, kind: &str) -> bool {
    if kind != "key" {
        return false;
    }
    let field = field.to_ascii_lowercase();
    match file.to_ascii_lowercase().as_str() {
        "fufulauncher.unlockerisland.dll" => matches!(
            field.as_str(),
            "togglekey" | "cameraoffsetkey" | "freecamkey" | "freecamlockkey"
        ),
        "fps.dll" => field == "togglekey",
        _ => false,
    }
}

fn configured(paths: &AppPaths, cfg: &LauncherConfig) -> (PathBuf, game::Client) {
    let root = cfg.effective_plugins_dir(&paths.default_plugins_dir());
    (
        root,
        game::inspect(Path::new(&cfg.game_dir), &cfg.custom_game_exe),
    )
}

fn catalog(paths: &AppPaths, cfg: &LauncherConfig) -> Result<Value, String> {
    let (root, client) = configured(paths, cfg);
    let inventory = plugins::scan(
        &root,
        client.game_version.as_deref(),
        cfg.ignore_plugin_version_guard,
    )?;
    let items = inventory["plugins"].as_array().into_iter().flatten().map(|item| {
        let file = item["file"].as_str().unwrap_or_default();
        let fields: Vec<_> = item["fields"].as_array().into_iter().flatten().filter_map(|field| {
            let kind = field["kind"].as_str()?;
            if kind == "banner" || field["developer"] == true { return None; }
            let id = field["id"].as_str()?;
            Some(json!({
                "id": id, "name": field["name"], "kind": kind,
                "writable": can_write(file, id, kind),
                "shortcut": can_send_hotkey(file, id, kind),
            }))
        }).collect();
        json!({ "id": item["id"], "name": item["name"], "enabled": item["enabled"], "fields": fields })
    }).collect::<Vec<_>>();
    Ok(json!(items))
}

pub(crate) fn catalog_from_disk(paths: &AppPaths) -> Result<Value, String> {
    let cfg = LauncherConfigStore::load_or_default(&paths.launcher_config_path()).snapshot();
    catalog(paths, &cfg)
}

fn field<'a>(plugin: &'a Plugin, id: &str) -> Result<&'a Field, String> {
    plugin
        .fields
        .iter()
        .rev()
        .find(|entry| normal_field(entry) && entry.id == id)
        .ok_or_else(|| format!("插件没有可用的配置项 [{id}]"))
}

fn field_value(field: &Field) -> Value {
    let text = field.value.as_str();
    match field.kind.as_str() {
        "int" | "key" => text.parse::<i64>().ok().map(Value::from),
        "float" => text
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(Value::from),
        "bool" => plugins::bool_value(text).map(Value::from),
        _ => None,
    }
    .unwrap_or_else(|| json!(text))
}

fn value_for_write(field: &Field, value: &str) -> String {
    if field.kind != "bool" {
        return value.into();
    }
    let Some(wanted) = plugins::bool_value(value) else {
        return value.into();
    };
    plugins::format_bool_like(&field.value, wanted)
}

impl LauncherService {
    pub(crate) fn workflow_plugin_catalog(&self) -> Result<Value, String> {
        let _operation = self.plugin_operation.lock();
        catalog(&self.paths, &self.config.snapshot())
    }

    pub(crate) fn workflow_read_plugin(
        &self,
        id: &str,
        field_id: &str,
    ) -> Result<(bool, Value), String> {
        let _operation = self.plugin_operation.lock();
        let (root, client) = configured(&self.paths, &self.config.snapshot());
        let plugin = plugins::read_config(&root, id, client.game_version.as_deref())?;
        let value = if field_id.is_empty() {
            json!({ "id": plugin.id, "name": plugin.name, "enabled": plugin.enabled, "compatible": plugin.compatible })
        } else {
            field_value(field(&plugin, field_id)?)
        };
        Ok((plugin.enabled, value))
    }

    pub(crate) fn workflow_write_plugin(
        &self,
        id: &str,
        field_id: &str,
        value: &str,
    ) -> Result<(bool, Value), String> {
        let _operation = self.plugin_operation.lock();
        let (root, _) = configured(&self.paths, &self.config.snapshot());
        let current = plugins::read_config(&root, id, None)?;
        let previous_field = field(&current, field_id)?;
        let new_value = value_for_write(previous_field, value);
        let settings = Settings::from([(field_id.to_owned(), new_value)]);
        let edit = plugins::plan_edit_checked(&root, id, &settings, false, |plugin| {
            let field = field(plugin, field_id)?;
            if !can_write(&plugin.file, field_id, &field.kind) {
                return Err(format!("配置项 [{field_id}] 未开放给自动化写入"));
            }
            if plugin.file != current.file
                || field.kind != previous_field.kind
                || field.value != previous_field.value
            {
                return Err("插件参数已被其他程序更新，请重试".into());
            }
            Ok(())
        })?;
        if let Some(edit) = edit {
            plugins::apply_edits(&[edit], || Ok(()))?;
            self.sync_watcher_config_file(&self.config.snapshot(), &root, id);
            self.notify_plugins_ui_dirty_detail(true, false, false);
        }
        let plugin = plugins::read_config(&root, id, None)?;
        Ok((plugin.enabled, field_value(field(&plugin, field_id)?)))
    }

    pub(crate) fn workflow_plugin_hotkey(&self, id: &str, field_id: &str) -> Result<u16, String> {
        let _operation = self.plugin_operation.lock();
        let cfg = self.config.snapshot();
        let (root, client) = configured(&self.paths, &cfg);
        let plugin = plugins::read_config(&root, id, client.game_version.as_deref())?;
        let field = field(&plugin, field_id)?;
        if !plugin.enabled || !can_send_hotkey(&plugin.file, field_id, &field.kind) {
            return Err("此插件快捷键未启用或无法由自动化调用".into());
        }
        if plugin.compatible == Some(false) && !cfg.ignore_plugin_version_guard {
            return Err("当前游戏版本与该插件不兼容".into());
        }
        let key = field
            .value
            .parse::<u16>()
            .ok()
            .filter(|key| (8..=254).contains(key))
            .filter(|&key| crate::engine::hooks::vk_to_hook_key_name(key, false).is_some())
            .ok_or("插件快捷键未绑定到受支持的键盘按键")?;
        let target = client.executable.ok_or("请先配置游戏客户端")?;
        if !win::is_foreground_client(&target) {
            return Err("触发插件快捷键时，请让当前配置的游戏窗口处于前台".into());
        }
        Ok(key)
    }

    fn restore_macro_fps(
        &self,
        target: MacroFpsTarget,
        snapshot: &mut MacroFpsSnapshot,
    ) -> Result<String, String> {
        let want_plugin =
            matches!(target, MacroFpsTarget::Plugin | MacroFpsTarget::Both) && snapshot.plugin.is_some();
        let want_logic =
            matches!(target, MacroFpsTarget::Logic | MacroFpsTarget::Both) && snapshot.logic.is_some();
        if !want_plugin && !want_logic {
            let summary = "当前尚未切换过对应帧率，已跳过切回".to_string();
            self.console.info(format!("[宏切帧] {summary}"));
            return Ok(summary);
        }

        let _operation = self.plugin_operation.lock();
        let plugin_plan = if want_plugin
            && let Some(saved) = snapshot.plugin.as_ref()
        {
            Some(plan_plugin_restore_edits(saved)?)
        } else {
            None
        };
        let logic_plan = if want_logic
            && let Some(saved) = snapshot.logic.as_ref()
        {
            let info = logic_frame::status(&saved.path)?;
            let rev = info["revision"]
                .as_str()
                .ok_or("读取 LogicFrame.ini 版本失败")?
                .to_owned();
            Some((saved.path.clone(), saved.fps, rev))
        } else {
            None
        };

        let plugin_edits = plugin_plan.as_ref().map(|(edits, _)| edits.as_slice()).unwrap_or(&[]);
        let logic_update = logic_plan
            .as_ref()
            .map(|(path, fps, rev)| (path.as_path(), *fps, rev.as_str()));
        commit_fps_plans(plugin_edits, logic_update)?;

        let cfg = self.config.snapshot();
        let synced_plugin = !plugin_edits.is_empty();
        if synced_plugin && let Some(saved) = snapshot.plugin.as_ref() {
            for entry in &saved.entries {
                self.sync_watcher_config_file(&cfg, &saved.root, &entry.id);
            }
        }
        let synced_logic = logic_update.is_some();
        if let Some((path, _, _)) = &logic_plan {
            self.sync_watcher_logic_file(&cfg, Some(path.as_path()));
        }
        if synced_plugin || synced_logic {
            self.notify_plugins_ui_dirty_detail(synced_plugin, synced_logic, false);
        }

        if want_plugin {
            snapshot.plugin = None;
        }
        if want_logic {
            snapshot.logic = None;
        }

        let summary = match (&plugin_plan, &logic_plan) {
            (Some((_, names)), Some((path, fps, _))) => format!(
                "已同步切回 {} 与逻辑帧率 ({} -> {fps} FPS)",
                names.join("、"),
                path.display()
            ),
            (Some((_, names)), None) => format!("已切回 {} 原帧率设置", names.join("、")),
            (None, Some((path, fps, _))) => {
                format!("已切回逻辑帧率 ({}) 为 {fps} FPS", path.display())
            }
            (None, None) => "当前尚未切换过对应帧率，已跳过切回".into(),
        };
        self.console.info(format!("[宏切帧] {summary}"));
        Ok(summary)
    }

    /// Applies a macro framerate switch or restores the pre-macro framerate state stored in `snapshot`.
    pub(crate) fn apply_macro_fps(
        &self,
        target: MacroFpsTarget,
        setting: MacroFpsSetting,
        snapshot: &mut MacroFpsSnapshot,
    ) -> Result<String, String> {
        if setting == MacroFpsSetting::Restore {
            return self.restore_macro_fps(target, snapshot);
        }
        if target == MacroFpsTarget::Logic && setting == MacroFpsSetting::Off {
            return Err(
                "逻辑帧率 (logic) 不支持关闭开关，请填入 1–10000 的帧率、restore，或将对象改为 plugin".into(),
            );
        }
        let _operation = self.plugin_operation.lock();
        let cfg = self.config.snapshot();
        let want_plugin = matches!(target, MacroFpsTarget::Plugin | MacroFpsTarget::Both);
        let want_logic = target == MacroFpsTarget::Logic
            || (target == MacroFpsTarget::Both && matches!(setting, MacroFpsSetting::Fps(_)));

        let plugin_plan = if want_plugin {
            let root = cfg.effective_plugins_dir(&self.paths.default_plugins_dir());
            Some(plan_plugin_fps_edits(&root, setting)?)
        } else {
            None
        };
        let logic_plan = if want_logic {
            let path = self
                .logic_frame_path()
                .ok_or("未找到 LogicFrame.ini，请先在「插件与注入」中选择该文件")?;
            let info = logic_frame::status(&path)?;
            let rev = info["revision"]
                .as_str()
                .ok_or("读取 LogicFrame.ini 版本失败")?
                .to_owned();
            let prev_fps = info["value"]
                .as_str()
                .and_then(|raw| raw.trim().trim_matches('"').parse::<i32>().ok());
            Some((path, rev, prev_fps))
        } else {
            None
        };

        let plugin_edits = plugin_plan
            .as_ref()
            .map(|(edits, _, _)| edits.as_slice())
            .unwrap_or(&[]);
        let logic_update = match (&logic_plan, setting) {
            (Some((path, rev, _)), MacroFpsSetting::Fps(fps)) => {
                Some((path.as_path(), fps, rev.as_str()))
            }
            _ => None,
        };
        commit_fps_plans(plugin_edits, logic_update)?;

        let synced_plugin = !plugin_edits.is_empty();
        if synced_plugin && let Some((_, _, saved_plugin)) = &plugin_plan {
            for entry in &saved_plugin.entries {
                self.sync_watcher_config_file(&cfg, &saved_plugin.root, &entry.id);
            }
        }
        let synced_logic = logic_update.is_some();
        if let Some((path, _, _)) = &logic_update {
            self.sync_watcher_logic_file(&cfg, Some(path));
        }
        if synced_plugin || synced_logic {
            self.notify_plugins_ui_dirty_detail(synced_plugin, synced_logic, false);
        }

        if snapshot.plugin.is_none()
            && let Some((_, _, saved_plugin)) = &plugin_plan
        {
            snapshot.plugin = Some(saved_plugin.clone());
        }
        if snapshot.logic.is_none()
            && let Some((path, _, Some(prev_fps))) = &logic_plan
        {
            snapshot.logic = Some(SavedLogicFps {
                path: path.clone(),
                fps: *prev_fps,
            });
        }

        let summary = match (target, setting, &plugin_plan, &logic_plan) {
            (_, MacroFpsSetting::Off, Some((_, names, _)), _) => {
                format!("已关闭 {} 解帧开关", names.join("、"))
            }
            (MacroFpsTarget::Plugin, MacroFpsSetting::Fps(fps), Some((_, names, _)), _) => {
                format!("已将 {} 帧率切换为 {fps} FPS", names.join("、"))
            }
            (MacroFpsTarget::Logic, MacroFpsSetting::Fps(fps), _, Some((path, _, _))) => {
                format!("已将逻辑帧率 ({}) 切换为 {fps} FPS", path.display())
            }
            (MacroFpsTarget::Both, MacroFpsSetting::Fps(fps), Some((_, names, _)), Some((path, _, _))) => {
                format!(
                    "已同步切换 {} 与逻辑帧率 ({}) 为 {fps} FPS",
                    names.join("、"),
                    path.display()
                )
            }
            _ => "已应用宏帧率设置".into(),
        };
        self.console.info(format!("[宏切帧] {summary}"));
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::core::console::RingConsole;

    fn test_service(dir: &Path) -> LauncherService {
        let paths = AppPaths::from_root(dir.to_path_buf());
        LauncherService::new(paths, Arc::new(RingConsole::new(64)))
    }

    #[test]
    fn parse_macro_fps_row_normalizes_values_and_rejects_logic_off() {
        assert_eq!(
            parse_macro_fps_row(&[json!("fps"), json!(131)]).unwrap(),
            (MacroFpsSetting::Fps(131), MacroFpsTarget::Plugin)
        );
        assert_eq!(
            parse_macro_fps_row(&[json!("fps"), json!("restore")]).unwrap(),
            (MacroFpsSetting::Restore, MacroFpsTarget::Both)
        );
        assert_eq!(
            parse_macro_fps_row(&[json!("fps"), json!("切回"), json!("逻辑")]).unwrap(),
            (MacroFpsSetting::Restore, MacroFpsTarget::Logic)
        );
        assert_eq!(
            parse_macro_fps_row(&[json!("fps"), json!("off"), json!("插件")]).unwrap(),
            (MacroFpsSetting::Off, MacroFpsTarget::Plugin)
        );
        assert_eq!(
            parse_macro_fps_row(&[json!("fps"), json!("220"), json!("logic")]).unwrap(),
            (MacroFpsSetting::Fps(220), MacroFpsTarget::Logic)
        );
        assert_eq!(
            parse_macro_fps_row(&[json!("fps"), json!(false), json!("全部")]).unwrap(),
            (MacroFpsSetting::Off, MacroFpsTarget::Both)
        );
        assert!(parse_macro_fps_row(&[json!("fps"), json!("off"), json!("logic")]).is_err());
        assert!(parse_macro_fps_row(&[json!("fps"), json!(20000), json!("plugin")]).is_err());
        assert!(parse_macro_fps_row(&[json!("fps"), json!(120), json!("unknown")]).is_err());
    }

    #[test]
    fn apply_macro_fps_updates_and_restores_original_plugin_and_logic_fps() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_root = dir.path().join("Plugins");
        let fufu_dir = plugins_root.join("FuFuPlugin");
        std::fs::create_dir_all(&fufu_dir).unwrap();
        std::fs::write(fufu_dir.join("FufuLauncher.UnlockerIsland.dll.disabled"), [0; 16]).unwrap();
        let ini_path = fufu_dir.join("config.ini");
        std::fs::write(
            &ini_path,
            "[General]\r\nName = FuFuPlugin\r\nFile = FufuLauncher.UnlockerIsland.dll\r\n[FpsUnlock]\r\nType = bool\r\nValue = 0\r\n[TargetFps]\r\nType = int\r\nValue = 60\r\n",
        )
        .unwrap();
        let other_dir = plugins_root.join("OtherFps");
        std::fs::create_dir(&other_dir).unwrap();
        std::fs::write(other_dir.join("OtherFps.dll"), [0; 16]).unwrap();
        let other_ini = other_dir.join("config.ini");
        let other_original = "[General]\nName = OtherFps\nFile = OtherFps.dll\n[FpsUnlock]\nType = bool\nValue = 0\n[TargetFps]\nType = int\nValue = 72\n";
        std::fs::write(&other_ini, other_original).unwrap();
        let logic_path = dir.path().join("LogicFrame.ini");
        std::fs::write(&logic_path, "[LogicalFps]\nValue=60\n").unwrap();

        let service = test_service(dir.path());
        service
            .update_config(&json!({
                "plugins_dir": plugins_root,
            }))
            .unwrap();
        service.select_logic_frame(&logic_path).unwrap();

        let mut snapshot = MacroFpsSnapshot::default();
        service
            .apply_macro_fps(MacroFpsTarget::Both, MacroFpsSetting::Restore, &mut snapshot)
            .unwrap();

        service
            .apply_macro_fps(MacroFpsTarget::Plugin, MacroFpsSetting::Fps(131), &mut snapshot)
            .unwrap();
        service
            .apply_macro_fps(MacroFpsTarget::Plugin, MacroFpsSetting::Fps(165), &mut snapshot)
            .unwrap();
        let text = std::fs::read_to_string(&ini_path).unwrap();
        assert!(text.contains("[FpsUnlock]\r\nType = bool\r\nValue = 1"));
        assert!(text.contains("[TargetFps]\r\nType = int\r\nValue = 165"));
        assert_eq!(
            std::fs::read_to_string(&logic_path).unwrap(),
            "[LogicalFps]\nValue=60\n"
        );

        service
            .apply_macro_fps(MacroFpsTarget::Logic, MacroFpsSetting::Fps(220), &mut snapshot)
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&logic_path).unwrap(),
            "[LogicalFps]\nValue=220\n"
        );

        // Restoring with Both restores the original pre-switch plugin (0, 60) AND logic (60).
        service
            .apply_macro_fps(MacroFpsTarget::Both, MacroFpsSetting::Restore, &mut snapshot)
            .unwrap();
        let text = std::fs::read_to_string(&ini_path).unwrap();
        assert!(text.contains("[FpsUnlock]\r\nType = bool\r\nValue = 0"));
        assert!(text.contains("[TargetFps]\r\nType = int\r\nValue = 60"));
        assert_eq!(
            std::fs::read_to_string(&logic_path).unwrap(),
            "[LogicalFps]\nValue=60\n"
        );

        // Changing only plugin without touching logic, then restoring Both leaves LogicFrame untouched.
        service
            .apply_macro_fps(MacroFpsTarget::Plugin, MacroFpsSetting::Fps(144), &mut snapshot)
            .unwrap();
        service
            .apply_macro_fps(MacroFpsTarget::Both, MacroFpsSetting::Restore, &mut snapshot)
            .unwrap();
        let text = std::fs::read_to_string(&ini_path).unwrap();
        assert!(text.contains("[FpsUnlock]\r\nType = bool\r\nValue = 0"));
        assert!(text.contains("[TargetFps]\r\nType = int\r\nValue = 60"));
        assert_eq!(std::fs::read_to_string(&other_ini).unwrap(), other_original);

        std::fs::remove_file(&ini_path).unwrap();
        let error = service
            .apply_macro_fps(MacroFpsTarget::Plugin, MacroFpsSetting::Fps(120), &mut snapshot)
            .unwrap_err();
        assert!(error.contains("芙芙调帧插件"));
        assert_eq!(std::fs::read_to_string(other_ini).unwrap(), other_original);
    }
}
