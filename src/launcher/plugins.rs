use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};

use super::ini::{self, IniText};
use crate::macro_io::parser::write_bytes_atomic;

pub const QUARANTINE: &str = ".launcher-quarantine";
pub type Settings = BTreeMap<String, String>;

#[derive(Default)]
struct Section<'a> {
    name: &'a str,
    fields: HashMap<String, (&'a str, Range<usize>)>,
}

impl<'a> Section<'a> {
    fn get(&self, key: &str) -> &'a str {
        self.fields.get(key).map_or("", |field| field.0)
    }
}

fn sections(text: &str) -> Vec<Section<'_>> {
    let mut sections = Vec::<Section<'_>>::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let line_text = line.trim_end_matches(['\r', '\n']);
        if let Some(name) = ini::section(line_text) {
            sections.push(Section {
                name,
                ..Section::default()
            });
        } else if let Some(section) = sections.last_mut()
            && let Some((key, raw)) = ini::assignment(line_text)
        {
            let relative = ini::value_span(raw);
            let start = offset + line_text.len() - raw.len();
            section.fields.insert(
                key.to_ascii_lowercase(),
                (
                    &raw[relative.clone()],
                    start + relative.start..start + relative.end,
                ),
            );
        }
        offset += line.len();
    }
    sections
}

#[derive(Serialize)]
pub struct OptionItem {
    pub label: String,
    pub value: String,
}

fn options(raw: &str, current: &str) -> Vec<OptionItem> {
    let Ok(values) = serde_json::from_str::<Vec<Value>>(raw) else {
        return Vec::new();
    };
    fn scalar(value: &Value) -> Option<String> {
        match value {
            Value::String(value) => Some(value.clone()),
            Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
            _ => None,
        }
    }
    values
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| match &item {
            Value::String(label) => Some(OptionItem {
                label: label.clone(),
                value: if current.parse::<usize>().is_ok() {
                    index.to_string()
                } else {
                    label.clone()
                },
            }),
            Value::Object(map) => {
                let field = |name: &str| {
                    map.iter()
                        .find(|(key, _)| key.eq_ignore_ascii_case(name))
                        .map(|(_, value)| value)
                };
                let value = field("value")
                    .and_then(scalar)
                    .unwrap_or_else(|| index.to_string());
                let label = ["label", "name", "text"]
                    .into_iter()
                    .find_map(|key| field(key).and_then(scalar))
                    .unwrap_or_else(|| value.clone());
                Some(OptionItem { label, value })
            }
            _ => scalar(&item).map(|value| OptionItem {
                label: value.clone(),
                value,
            }),
        })
        .collect()
}

#[derive(Serialize)]
pub struct Field {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub value: String,
    pub developer: bool,
    pub starred: bool,
    pub help: String,
    pub options: Vec<OptionItem>,
    #[serde(skip)]
    span: Option<Range<usize>>,
}

#[derive(Serialize)]
pub struct Plugin {
    pub id: String,
    pub name: String,
    description: String,
    developer: String,
    pub(super) file: String,
    version: String,
    game_version: String,
    pub enabled: bool,
    pub(super) compatible: Option<bool>,
    issues: Vec<String>,
    pub fields: Vec<Field>,
}

struct OpenPlugin {
    config: IniText,
    path: PathBuf,
    original: Vec<u8>,
    plugin: Plugin,
    dll: Option<PathBuf>,
    disabled: Vec<PathBuf>,
}

fn version_matches(version: &str, requirement: &str) -> Option<bool> {
    fn parts(value: &str) -> Option<Vec<u32>> {
        value
            .trim()
            .trim_start_matches('v')
            .split('.')
            .map(|part| part.parse().ok())
            .collect()
    }
    let version = parts(version)?;
    let mut known = false;
    for requirement in requirement
        .split([',', ';', '|', '/', ' '])
        .filter(|value| !value.is_empty())
    {
        if requirement == "*" {
            return Some(true);
        }
        let Some(required) = parts(requirement.trim_end_matches(".*")) else {
            continue;
        };
        known = true;
        if version.starts_with(&required) {
            return Some(true);
        }
    }
    known.then_some(false)
}

fn exists(path: &Path) -> bool {
    regular_metadata(path).is_some_and(|metadata| metadata.is_file())
}

pub fn regular_metadata(path: &Path) -> Option<std::fs::Metadata> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    (metadata.file_attributes() & 0x400 == 0).then_some(metadata)
}

pub fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.components().all(|component| {
            let Component::Normal(name) = component else {
                return false;
            };
            let name = name.to_string_lossy();
            let base = name
                .split('.')
                .next()
                .unwrap_or_default()
                .trim_end()
                .to_ascii_uppercase();
            let device = matches!(
                base.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            ) || ["COM", "LPT"].iter().any(|prefix| {
                base.strip_prefix(prefix).is_some_and(|suffix| {
                    matches!(
                        suffix,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
            });
            !device
                && !name.ends_with(['.', ' '])
                && !name.contains([':', '<', '>', '|', '?', '*', '"'])
                && !name.chars().any(char::is_control)
        })
}

pub fn checked_join(root: &Path, relative: &Path) -> Result<PathBuf, String> {
    if !safe_relative(relative) {
        return Err(format!("路径无效：{}", relative.display()));
    }
    let mut path = root.to_path_buf();
    for component in relative.components() {
        path.push(component);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_attributes() & 0x400 != 0 => {
                return Err(format!("路径含重解析点：{}", path.display()));
            }
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(format!("无法检查 {}：{err}", path.display())),
        }
    }
    Ok(path)
}

fn read_plugin(root: &Path, id: &str, game_version: Option<&str>) -> Result<OpenPlugin, String> {
    let path = checked_join(root, Path::new(id))?;
    if !path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("config.ini"))
    {
        return Err("插件配置文件必须是 config.ini".into());
    }
    let original = std::fs::read(&path).map_err(|err| format!("无法读取 {id}：{err}"))?;
    let config = IniText::decode(&original)?;
    let parsed = sections(&config.text);
    let general = parsed
        .iter()
        .find(|section| section.name.eq_ignore_ascii_case("General"))
        .ok_or("缺少 [General]")?;
    let file = general.get("file");
    let file = if file.to_ascii_lowercase().ends_with(".dll.disabled") {
        &file[..file.len() - 9]
    } else {
        file
    };
    let folder = path.parent().ok_or("插件目录无效")?;
    let name = general.get("name");
    let requirement = general.get("gameversion");
    let compatible = if requirement.is_empty() {
        Some(true)
    } else {
        game_version.and_then(|version| version_matches(version, requirement))
    };
    let mut issues = Vec::new();
    let mut disabled = Vec::new();
    let mut enabled = false;
    let dll = if safe_relative(Path::new(file))
        && Path::new(file).components().count() == 1
        && file.to_ascii_lowercase().ends_with(".dll")
    {
        let dll = folder.join(file);
        disabled.extend(
            [
                folder.join(format!("{file}.disabled")),
                dll.with_extension("disabled"),
            ]
            .into_iter()
            .filter(|path| exists(path)),
        );
        enabled = exists(&dll);
        if disabled.len() + usize::from(enabled) > 1 {
            issues.push("存在多个同一 DLL 的启用或禁用副本".into());
        }
        if let Some(physical) = if enabled {
            Some(&dll)
        } else {
            disabled.first()
        } {
            if regular_metadata(physical).is_none_or(|metadata| metadata.len() < 64) {
                issues.push("DLL 文件体积异常".into());
            }
        } else {
            issues.push("声明的 DLL 文件不存在".into());
        }
        Some(dll)
    } else {
        issues.push("[General] File 缺少有效的 DLL 文件名".into());
        None
    };
    let fields = parsed
        .iter()
        .filter_map(|section| {
            let banner = section.name.eq_ignore_ascii_case("DEV");
            let kind = section.get("type").to_ascii_lowercase();
            if !banner
                && !matches!(
                    kind.as_str(),
                    "bool" | "int" | "float" | "string" | "key" | "enum" | "gamepad"
                )
            {
                return None;
            }
            let value = section.fields.get("value");
            if !banner && value.is_none() {
                return None;
            }
            let name = section.get("name");
            let name = if name.is_empty() { section.name } else { name };
            Some(Field {
                id: section.name.to_string(),
                name: name.to_string(),
                kind: if banner { "banner".into() } else { kind },
                value: value.map_or("", |value| value.0).to_string(),
                developer: !banner
                    && (name.to_ascii_uppercase().contains("(DEV)")
                        || section.name.to_ascii_uppercase().contains("(DEV)")),
                starred: name.contains('★') || section.name.contains('★'),
                help: section.get("help").to_string(),
                options: options(section.get("options"), section.get("value")),
                span: (!banner)
                    .then(|| value.map(|value| value.1.clone()))
                    .flatten(),
            })
        })
        .collect();
    let plugin = Plugin {
        id: id.to_string(),
        name: if name.is_empty() {
            folder
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            name.into()
        },
        description: general.get("description").into(),
        developer: general.get("developer").into(),
        file: file.into(),
        version: general.get("version").into(),
        game_version: requirement.into(),
        enabled,
        compatible,
        issues,
        fields,
    };
    Ok(OpenPlugin {
        config,
        path,
        original,
        plugin,
        dll,
        disabled,
    })
}

pub(super) fn config_ids(root: &Path) -> Result<Vec<String>, String> {
    let mut pending = vec![root.to_path_buf()];
    let mut ids = Vec::new();
    while let Some(dir) = pending.pop() {
        let entries =
            std::fs::read_dir(&dir).map_err(|err| format!("无法扫描 {}：{err}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|err| err.to_string())?;
            let path = entry.path();
            let Some(metadata) = regular_metadata(&path) else {
                continue;
            };
            if metadata.is_dir() && !entry.file_name().eq_ignore_ascii_case(QUARANTINE) {
                pending.push(path);
            } else if dir != root
                && metadata.is_file()
                && entry.file_name().eq_ignore_ascii_case("config.ini")
            {
                ids.push(
                    path.strip_prefix(root)
                        .expect("path below root")
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    ids.sort_by_key(|path| path.to_lowercase());
    Ok(ids)
}

fn loose_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(root).map_err(|err| format!("无法读取插件目录：{err}"))?
    {
        let entry = entry.map_err(|err| err.to_string())?;
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.eq_ignore_ascii_case("desktop.ini")
            && [".dll", ".ini", ".config"]
                .iter()
                .any(|ext| name.ends_with(ext))
            && exists(&entry.path())
        {
            names.push(entry.path());
        }
    }
    names.sort();
    Ok(names)
}

pub fn scan(
    root: &Path,
    game_version: Option<&str>,
    ignore_versions: bool,
) -> Result<Value, String> {
    let mut plugins = Vec::new();
    let mut errors = Vec::new();
    let mut dlls = BTreeMap::<String, Vec<String>>::new();
    for id in config_ids(root)? {
        match read_plugin(root, &id, game_version) {
            Ok(entry) => {
                let plugin = entry.plugin;
                if plugin.enabled {
                    dlls.entry(plugin.file.to_ascii_lowercase())
                        .or_default()
                        .push(id);
                }
                plugins.push(plugin);
            }
            Err(error) => errors.push(json!({ "id": id, "error": error })),
        }
    }
    let conflicts: BTreeMap<_, _> = dlls.into_iter().filter(|(_, ids)| ids.len() > 1).collect();
    let loose = loose_files(root)?
        .into_iter()
        .filter_map(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "plugins": plugins, "errors": errors, "conflicts": conflicts, "loose": loose,
        "game_version": game_version, "ignore_versions": ignore_versions,
    }))
}

pub fn quarantine(root: &Path) -> Result<Value, String> {
    let files = loose_files(root)?;
    if files.is_empty() {
        return Ok(json!({ "count": 0 }));
    }
    let base = checked_join(root, Path::new(QUARANTINE))?;
    std::fs::create_dir_all(&base).map_err(|err| format!("无法创建隔离目录：{err}"))?;
    let session = base.join(format!("{:032x}", rand::random::<u128>()));
    std::fs::create_dir(&session).map_err(|err| format!("无法创建隔离子目录：{err}"))?;
    let mut moved = Vec::<(&Path, PathBuf)>::new();
    for source in &files {
        let target = session.join(source.file_name().ok_or("隔离文件名无效")?);
        if let Err(err) = std::fs::rename(source, &target) {
            let restore = moved
                .iter()
                .rev()
                .filter_map(|(source, target)| {
                    std::fs::rename(target, source)
                        .err()
                        .map(|err| format!("{}：{err}", source.display()))
                })
                .collect::<Vec<_>>();
            return Err(format!(
                "隔离 {} 失败：{err}{}",
                source.display(),
                if restore.is_empty() {
                    String::new()
                } else {
                    format!("；恢复失败：{}", restore.join("、"))
                }
            ));
        }
        moved.push((source, target));
    }
    Ok(json!({ "count": moved.len(), "path": session }))
}

pub fn set_enabled(
    root: &Path,
    id: &str,
    enable: bool,
    game_version: Option<&str>,
    ignore_versions: bool,
) -> Result<(), String> {
    let entry = read_plugin(root, id, game_version)?;
    let Some(dll) = entry.dll else {
        return Err("插件缺少有效的 DLL 声明".into());
    };
    if enable && entry.plugin.compatible == Some(false) && !ignore_versions {
        return Err(format!(
            "插件要求游戏版本 {}，当前版本不匹配",
            entry.plugin.game_version
        ));
    }
    if entry.plugin.enabled == enable {
        return Ok(());
    }
    if enable && !entry.plugin.issues.is_empty() {
        return Err(entry.plugin.issues.join("；"));
    }
    let (source, target) = if enable {
        (
            entry
                .disabled
                .first()
                .ok_or("禁用的 DLL 文件不存在")?
                .clone(),
            dll,
        )
    } else {
        let target = dll.with_extension("dll.disabled");
        (dll, target)
    };
    let target_exists = match std::fs::symlink_metadata(&target) {
        Ok(_) => true,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(err) => return Err(format!("无法检查 DLL 目标路径：{err}")),
    };
    if target_exists || !entry.disabled.is_empty() && !enable {
        return Err("同名 DLL 副本已存在，请先解决冲突".into());
    }
    std::fs::rename(&source, target).map_err(|err| format!("无法切换 {}：{err}", source.display()))
}

pub fn disable_mismatches(root: &Path, game_version: Option<&str>) -> Result<Vec<String>, String> {
    let mut disabled = Vec::new();
    for id in config_ids(root)? {
        if let Ok(entry) = read_plugin(root, &id, game_version)
            && entry.plugin.enabled
            && entry.plugin.compatible == Some(false)
        {
            set_enabled(root, &id, false, game_version, false)?;
            disabled.push(entry.plugin.name);
        }
    }
    Ok(disabled)
}

pub(super) fn bool_value(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "0" | "false" | "off" | "no" => Some(false),
        "1" | "true" | "on" | "yes" => Some(true),
        _ => None,
    }
}

pub(super) fn format_bool_like(current: &str, wanted: bool) -> String {
    if bool_value(current) == Some(wanted) {
        return current.to_string();
    }
    let (off, on) = match current.trim().to_ascii_lowercase().as_str() {
        "true" | "false" => ("false", "true"),
        "on" | "off" => ("off", "on"),
        "yes" | "no" => ("no", "yes"),
        _ => ("0", "1"),
    };
    if wanted { on.into() } else { off.into() }
}

pub(super) fn toggle_bool_value(current: &str) -> Option<(bool, String)> {
    let next = !bool_value(current)?;
    Some((next, format_bool_like(current, next)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ToggleHotkeyTarget {
    pub id: String,
    pub name: String,
    pub file: String,
    pub enable_field_id: String,
    pub enable_field_name: String,
    pub vk: u16,
}

fn is_reload_key_name(name: &str) -> bool {
    name.contains("重载")
        || name.contains("加载配置")
        || name.to_ascii_lowercase().contains("reload")
}

pub(super) fn toggle_hotkey_spec(plugin: &Plugin) -> Option<(&Field, u16)> {
    let enable = plugin.fields.iter().rev().find(|field| {
        field.kind == "bool" && matches!(field.id.to_ascii_lowercase().as_str(), "enabled" | "enable")
    })?;
    let hotkey = plugin.fields.iter().rev().find(|field| {
        field.kind == "key"
            && (field.id.eq_ignore_ascii_case("togglehotkey")
                || (field.id.eq_ignore_ascii_case("togglekey") && !is_reload_key_name(&field.name)))
    })?;
    let vk = hotkey
        .value
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|vk| (1..=254).contains(vk))?;
    Some((enable, vk))
}

pub(super) fn toggle_hotkey_targets(
    root: &Path,
    game_version: Option<&str>,
    ignore_versions: bool,
) -> Result<Vec<ToggleHotkeyTarget>, String> {
    if root.as_os_str().is_empty() || !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut targets = Vec::new();
    for id in config_ids(root)? {
        let Ok(entry) = read_plugin(root, &id, game_version) else {
            continue;
        };
        if !entry.plugin.enabled
            || (entry.plugin.compatible == Some(false) && !ignore_versions)
        {
            continue;
        }
        if let Some((enable, vk)) = toggle_hotkey_spec(&entry.plugin) {
            let enable_field_id = enable.id.clone();
            let enable_field_name = enable.name.clone();
            targets.push(ToggleHotkeyTarget {
                id,
                name: entry.plugin.name,
                file: entry.plugin.file,
                enable_field_id,
                enable_field_name,
                vk,
            });
        }
    }
    Ok(targets)
}

fn accepted(field: &Field, value: &str) -> bool {
    if value.contains(['\0', '\r', '\n']) {
        return false;
    }
    if value == field.value {
        return true;
    }
    match field.kind.as_str() {
        "bool" => bool_value(value).is_some(),
        "int" => value.parse::<i64>().is_ok(),
        "float" => value.parse::<f64>().is_ok_and(f64::is_finite),
        "key" => value.parse::<u8>().is_ok(),
        "enum" => field.options.iter().any(|option| option.value == value),
        "string" | "gamepad" => ini::value_span(value) == (0..value.len()),
        _ => false,
    }
}

pub struct Edit {
    pub path: PathBuf,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
}

pub fn plan_edit(
    root: &Path,
    id: &str,
    settings: &Settings,
    skip_missing: bool,
) -> Result<Option<Edit>, String> {
    plan_edit_checked(root, id, settings, skip_missing, |_| Ok(()))
}

pub(super) fn read_config(root: &Path, id: &str, game_version: Option<&str>) -> Result<Plugin, String> {
    Ok(read_plugin(root, id, game_version)?.plugin)
}

pub(super) fn plan_edit_checked(
    root: &Path,
    id: &str,
    settings: &Settings,
    skip_missing: bool,
    check: impl FnOnce(&Plugin) -> Result<(), String>,
) -> Result<Option<Edit>, String> {
    let entry = read_plugin(root, id, None)?;
    check(&entry.plugin)?;
    let mut edits = Vec::new();
    for (id, value) in settings {
        let found = entry.plugin.fields.iter().rev().find_map(|field| {
            (field.id == *id)
                .then(|| field.span.as_ref().map(|span| (field, span)))
                .flatten()
        });
        let Some((field, span)) = found else {
            if skip_missing {
                continue;
            }
            return Err(format!("没有可编辑的配置段 [{id}]"));
        };
        if !accepted(field, value) {
            return Err(format!("[{id}] 的值格式不正确"));
        }
        if &field.value != value {
            edits.push((span.clone(), value));
        }
    }
    if edits.is_empty() {
        return Ok(None);
    }
    edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    let mut text = entry.config.text.clone();
    for (range, value) in edits {
        text.replace_range(range, value);
    }
    let after = entry.config.encode(&text)?;
    Ok(Some(Edit {
        path: entry.path,
        before: entry.original,
        after,
    }))
}

pub fn apply_edits(
    edits: &[Edit],
    commit: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let mut applied = Vec::<&Edit>::new();
    let result = (|| {
        for edit in edits {
            if std::fs::read(&edit.path).map_err(|err| err.to_string())? != edit.before {
                return Err(format!(
                    "{} 已被其他程序更新，请刷新后重试",
                    edit.path.display()
                ));
            }
            write_bytes_atomic(&edit.path, &edit.after)?;
            applied.push(edit);
        }
        commit()
    })();
    if let Err(error) = result {
        let failures: Vec<_> = applied
            .into_iter()
            .rev()
            .filter_map(|edit| write_bytes_atomic(&edit.path, &edit.before).err())
            .collect();
        return Err(if failures.is_empty() {
            error
        } else {
            format!("{error}；恢复配置失败：{}", failures.join("、"))
        });
    }
    Ok(())
}

pub fn capture(root: &Path) -> Result<BTreeMap<String, Settings>, String> {
    let mut captured = BTreeMap::new();
    for id in config_ids(root)? {
        let entry = read_plugin(root, &id, None).map_err(|err| format!("{id}：{err}"))?;
        let fields: Settings = entry
            .plugin
            .fields
            .into_iter()
            .filter(|field| field.span.is_some())
            .map(|field| (field.id, field.value))
            .collect();
        if !fields.is_empty() {
            captured.insert(id, fields);
        }
    }
    Ok(captured)
}

pub fn key_options() -> Value {
    let mouse = [
        (1, "鼠标左键"),
        (2, "鼠标右键"),
        (4, "鼠标中键"),
        (5, "鼠标侧键 1"),
        (6, "鼠标侧键 2"),
    ];
    let mut keys = vec![json!({ "value": "0", "label": "未绑定" })];
    keys.extend(mouse.map(|(vk, name)| json!({ "value": vk.to_string(), "label": name })));
    for vk in 8..=254 {
        if let Some(name) = crate::engine::hooks::vk_to_hook_key_name(vk, false) {
            keys.push(json!({ "value": vk.to_string(), "label": name }));
        }
    }
    json!(keys)
}

pub fn help_image(root: &Path, plugin_id: &str, field_id: &str) -> Result<Option<String>, String> {
    use base64::Engine;
    let entry = read_plugin(root, plugin_id, None)?;
    let field = entry
        .plugin
        .fields
        .iter()
        .find(|field| field.id == field_id)
        .ok_or("插件帮助项不存在")?;
    let path = Path::new(&field.help);
    let mime = match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("gif") => "image/gif",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        _ => return Ok(None),
    };
    let plugin_dir = entry.path.parent().ok_or("插件目录无效")?;
    let mut candidates = vec![checked_join(plugin_dir, path)?, checked_join(root, path)?];
    if path
        .iter()
        .next()
        .is_some_and(|component| component.eq_ignore_ascii_case("Assets"))
        && let Some(launcher_dir) = root.parent()
    {
        candidates.push(checked_join(launcher_dir, path)?);
    }
    for candidate in candidates {
        if regular_metadata(&candidate)
            .is_some_and(|meta| meta.is_file() && meta.len() <= 4 * 1024 * 1024)
        {
            use std::io::Read;
            let mut bytes = Vec::new();
            std::fs::File::open(&candidate)
                .and_then(|file| file.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes))
                .map_err(|err| format!("无法读取插件帮助图片：{err}"))?;
            if bytes.len() > 4 * 1024 * 1024 {
                return Err("插件帮助图片体积过大".into());
            }
            return Ok(Some(format!(
                "data:{mime};base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            )));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_plugin_edit_preserves_bom_comments_order_and_line_endings() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = dir.path().join("p");
        std::fs::create_dir(&plugin).unwrap();
        let file = plugin.join("config.ini");
        let old = "\u{feff}; 注释\r\n[General]\r\nName = 示例\r\nFile=x.dll\r\nGameVersion=7.2\r\n[Sample]\r\nType = int\r\nValue = 1  ; keep\r\n[DEV]\r\nName=提示";
        std::fs::write(&file, old).unwrap();
        std::fs::write(plugin.join("x.disabled"), [0; 64]).unwrap();
        let id = "p/config.ini";
        let plan = plan_edit(
            dir.path(),
            id,
            &Settings::from([("Sample".into(), "2".into())]),
            false,
        )
        .unwrap()
        .unwrap();
        apply_edits(&[plan], || Ok(())).unwrap();
        assert_eq!(
            std::fs::read_to_string(file).unwrap(),
            old.replace("Value = 1", "Value = 2")
        );
        assert!(set_enabled(dir.path(), id, true, Some("7.1.0"), false).is_err());
        set_enabled(dir.path(), id, true, Some("7.2.0"), false).unwrap();
        assert!(plugin.join("x.dll").exists());
        assert_eq!(
            disable_mismatches(dir.path(), Some("7.3.0")).unwrap(),
            ["示例"]
        );
        assert!(plugin.join("x.dll.disabled").exists());
    }



    #[test]
    fn toggle_hotkey_spec_matches_toggle_plugins_and_skips_reload_hotkeys() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        let dash = root.join("NoDashCooldown");
        std::fs::create_dir_all(&dash).unwrap();
        std::fs::write(dash.join("NoDashCooldown.dll"), [0u8; 128]).unwrap();
        std::fs::write(
            dash.join("config.ini"),
            "[General]\nName=取消冲刺冷却\nFile=NoDashCooldown.dll\n[Enabled]\nName=启用\nType=bool\nValue=1\n[ToggleHotkey]\nName=开关\nType=key\nValue=119\n",
        )
        .unwrap();

        let fps = root.join("FPS");
        std::fs::create_dir_all(&fps).unwrap();
        std::fs::write(fps.join("FPS.dll"), [0u8; 128]).unwrap();
        std::fs::write(
            fps.join("config.ini"),
            "[General]\nName=帧数\nFile=FPS.dll\n[Enabled]\nType=bool\nValue=1\n[ToggleKey]\nName=重新加载配置快捷键\nType=key\nValue=118\n",
        )
        .unwrap();

        let targets = toggle_hotkey_targets(root, None, true).unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].id, "NoDashCooldown\\config.ini");
        assert_eq!(targets[0].enable_field_id, "Enabled");
        assert_eq!(targets[0].vk, 119);

        assert_eq!(toggle_bool_value("1"), Some((false, "0".into())));
        assert_eq!(toggle_bool_value("false"), Some((true, "true".into())));
    }

}
