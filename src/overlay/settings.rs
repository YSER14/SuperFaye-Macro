//! Key/mouse overlay settings: defaults, validation and JSON persistence.
//!
//! The overlay is configured independently from the executor parameter tree so a
//! half-written overlay config can never break macro execution. Settings live in
//! `webui_overlay.json` next to `webui_param_config.json`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::engine::hooks::vk_to_hook_key_static;
use crate::macro_io::parser::write_text_atomic;
use crate::overlay::state::canonical_key;

/// Supported keycap layouts. The overlay page owns the actual geometry; the name
/// only selects which layout to render and gives the window a sane initial size.
pub const LAYOUTS: [&str; 5] = ["classic", "extended", "wide", "wasd", "custom"];
/// Screen anchors used whenever the overlay has no dragged position yet.
pub const ANCHORS: [&str; 4] = ["bottom-left", "bottom-right", "top-left", "top-right"];
/// Highlight palettes offered by the settings page.
pub const THEMES: [&str; 9] = [
    "amber",
    "coral",
    "cyan",
    "azure",
    "violet",
    "magenta",
    "lime",
    "mono",
    "custom",
];

pub const WHEEL_UP: &str = "wheel_up";
pub const WHEEL_DOWN: &str = "wheel_down";
const MOUSE_KEYS: [&str; 7] = [
    "mouse_left",
    "mouse_right",
    "mouse_middle",
    "mouse_x1",
    "mouse_x2",
    WHEEL_UP,
    WHEEL_DOWN,
];
const CUSTOM_COLUMNS: usize = 8;
const DEFAULT_ACTIVE_COLOR: &str = "#f3dc72";
const DEFAULT_INJECTED_COLOR: &str = "#68ddf0";
const DEFAULT_STROKE_COLOR: &str = "#f3f1e9";

fn default_stroke_color() -> String {
    DEFAULT_STROKE_COLOR.to_string()
}

fn preset_rows(layout: &str) -> &'static [&'static [&'static str]] {
    match layout {
        "classic" => &[
            &["", "q", "w", "e"],
            &["shift", "a", "s", "d"],
            &["ctrl", "space"],
        ],
        "wide" => &[
            &["", "1", "2", "3", "4", "5"],
            &["tab", "q", "w", "e", "r", "t"],
            &["shift", "a", "s", "d", "f", "g"],
            &["ctrl", "z", "x", "c", "v", "b"],
            &["space"],
        ],
        "wasd" => &[&["", "w"], &["a", "s", "d"], &["space"]],
        _ => &[
            &["1", "2", "3", "4", "5"],
            &["tab", "q", "w", "e", "r"],
            &["shift", "a", "s", "d", "f"],
            &["ctrl", "z", "x", "c", "v"],
            &["space"],
        ],
    }
}

fn key_sort_rank(key: &str) -> (u8, usize, &str) {
    if let Some(pos) = MOUSE_KEYS.iter().position(|&k| k == key) {
        return (0, pos, key);
    }
    const COMMON: [&str; 11] = [
        "esc", "tab", "caps_lock", "shift", "ctrl", "win", "alt", "space", "enter", "backspace",
        "menu",
    ];
    if let Some(pos) = COMMON.iter().position(|&k| k == key) {
        return (1, pos, key);
    }
    if key.len() == 1 && key.as_bytes()[0].is_ascii_lowercase() {
        return (2, (key.as_bytes()[0] - b'a') as usize, key);
    }
    const DIGITS: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
    if let Some(pos) = DIGITS.iter().position(|&k| k == key) {
        return (3, pos, key);
    }
    if let Some(num) = key.strip_prefix('f').and_then(|s| s.parse::<usize>().ok()) {
        return (4, num, key);
    }
    const NAV: [&str; 13] = [
        "up",
        "down",
        "left",
        "right",
        "insert",
        "delete",
        "home",
        "end",
        "page_up",
        "page_down",
        "print_screen",
        "scroll_lock",
        "pause",
    ];
    if let Some(pos) = NAV.iter().position(|&k| k == key) {
        return (5, pos, key);
    }
    const NUMPAD: [&str; 16] = [
        "num_lock",
        "num0",
        "num1",
        "num2",
        "num3",
        "num4",
        "num5",
        "num6",
        "num7",
        "num8",
        "num9",
        "num_multiply",
        "num_add",
        "num_subtract",
        "num_decimal",
        "num_divide",
    ];
    if let Some(pos) = NUMPAD.iter().position(|&k| k == key) {
        return (6, pos, key);
    }
    const SYMBOLS: [&str; 11] = ["`", "-", "=", "[", "]", "\\", ";", "'", ",", ".", "/"];
    if let Some(pos) = SYMBOLS.iter().position(|&k| k == key) {
        return (7, pos, key);
    }
    (8, 0, key)
}

static KNOWN_KEYS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut keys: Vec<_> = (1..=254)
        .flat_map(|vk| {
            [
                vk_to_hook_key_static(vk, false),
                vk_to_hook_key_static(vk, true),
            ]
        })
        .flatten()
        .map(canonical_key)
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys.extend(MOUSE_KEYS);
    keys.sort_by(|a, b| key_sort_rank(a).cmp(&key_sort_rank(b)));
    keys
});

pub fn key_label(key: &str) -> String {
    match key {
        "mouse_left" => "鼠标左键",
        "mouse_right" => "鼠标右键",
        "mouse_middle" => "鼠标中键",
        "mouse_x1" => "侧键 X1",
        "mouse_x2" => "侧键 X2",
        WHEEL_UP => "滚轮上滚",
        WHEEL_DOWN => "滚轮下滚",
        "space" => "空格",
        "backspace" => "Back",
        "caps_lock" => "Caps",
        "page_up" => "PgUp",
        "page_down" => "PgDn",
        "print_screen" => "PrtSc",
        "scroll_lock" => "ScrLk",
        "num_lock" => "NumLock",
        "num_multiply" => "Num ×",
        "num_add" => "Num +",
        "num_subtract" => "Num −",
        "num_decimal" => "Num .",
        "num_divide" => "Num /",
        "left" => "←",
        "up" => "↑",
        "right" => "→",
        "down" => "↓",
        other => return other.to_ascii_uppercase(),
    }
    .to_string()
}

fn key_keywords(key: &str) -> &'static str {
    match key {
        "mouse_left" => "鼠标 左键 左击 lmb",
        "mouse_right" => "鼠标 右键 右击 rmb",
        "mouse_middle" => "鼠标 中键 滚轮按下 mmb",
        "mouse_x1" => "鼠标 侧键 后退 x1",
        "mouse_x2" => "鼠标 侧键 前进 x2",
        WHEEL_UP => "鼠标 滚轮 上滚 向上",
        WHEEL_DOWN => "鼠标 滚轮 下滚 向下",
        "space" => "空格 空白",
        "enter" => "回车 确认 return",
        "esc" => "退出 取消 escape",
        "backspace" => "退格 删除 back",
        "caps_lock" => "大写锁定",
        "shift" => "上档",
        "ctrl" => "控制 control",
        "win" => "系统 徽标 cmd meta",
        "delete" => "删除 del",
        "insert" => "插入 ins",
        "home" => "行首",
        "end" => "行尾",
        "page_up" => "上页 翻页 pgup",
        "page_down" => "下页 翻页 pgdn",
        "up" => "方向 箭头 上",
        "down" => "方向 箭头 下",
        "left" => "方向 箭头 左",
        "right" => "方向 箭头 右",
        "print_screen" => "截图 截屏",
        "scroll_lock" => "滚动锁定",
        "pause" => "暂停",
        "menu" => "菜单 右键菜单",
        k if k.starts_with("num") => "小键盘 数字键盘",
        k if k.starts_with('f') && k.len() >= 2 && k[1..].bytes().all(|b| b.is_ascii_digit()) => {
            "功能键"
        }
        _ => "",
    }
}

pub fn preset_display_keys() -> Value {
    let layouts = LAYOUTS
        .into_iter()
        .filter(|layout| *layout != "custom")
        .map(|layout| {
            let keys: Vec<_> = preset_rows(layout)
                .iter()
                .flat_map(|row| row.iter().copied())
                .filter(|key| !key.is_empty())
                .chain(MOUSE_KEYS)
                .collect();
            (layout.to_string(), json!(keys))
        });
    Value::Object(layouts.collect())
}

pub fn key_catalog() -> Value {
    json!(
        KNOWN_KEYS
            .iter()
            .map(|key| json!({
                "id": key,
                "label": key_label(key),
                "mouse": MOUSE_KEYS.contains(key),
                "keywords": key_keywords(key),
            }))
            .collect::<Vec<_>>()
    )
}

fn normalize_keys(keys: &mut Vec<String>) {
    let mut seen = HashSet::new();
    keys.retain_mut(|key| {
        *key = canonical_key(&key.trim().to_ascii_lowercase()).to_string();
        KNOWN_KEYS.contains(&key.as_str()) && seen.insert(key.clone())
    });
}

fn parse_keys(value: &Value, field: &str) -> Result<Vec<String>, String> {
    let values = value
        .as_array()
        .ok_or_else(|| format!("{field} 需要按键列表"))?;
    values
        .iter()
        .map(|key| {
            let name = key
                .as_str()
                .ok_or_else(|| format!("{field} 需要按键名称"))?;
            let name = name.trim().to_ascii_lowercase();
            let key = canonical_key(&name);
            if !KNOWN_KEYS.contains(&key) {
                return Err(format!("未知浮层按键：{name}"));
            }
            Ok(key.to_string())
        })
        .collect()
}

fn parse_color(color: &str) -> Option<String> {
    let color = color.trim();
    let hex = color.strip_prefix('#').unwrap_or(color);
    (hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| format!("#{}", hex.to_ascii_lowercase()))
}

fn patch_color(value: &Value) -> Result<String, String> {
    value
        .as_str()
        .and_then(parse_color)
        .ok_or_else(|| "请输入六位十六进制颜色，例如 #f3dc72".to_string())
}

pub const SCALE_MIN: f64 = 0.6;
pub const SCALE_MAX: f64 = 2.4;
pub const OPACITY_MIN: f64 = 0.35;
pub const HOLD_MIN_MS: i64 = 0;
pub const HOLD_MAX_MS: i64 = 400;
pub const OFFSET_LIMIT: i32 = 4000;

/// Persisted overlay configuration. `#[serde(default)]` keeps old files loadable
/// after new fields are introduced.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySettings {
    /// Whether the overlay pumps key state at all (owning global input hooks).
    pub enabled: bool,
    /// Whether the overlay window is on screen.
    pub visible: bool,
    pub layout: String,
    pub scale: f64,
    /// Content opacity, applied inside the page (the window itself stays fully
    /// transparent so no layered-window tricks are needed).
    pub opacity: f64,
    pub anchor: String,
    pub offset_x: i32,
    pub offset_y: i32,
    /// Physical screen position remembered after a drag; wins over `anchor`.
    pub pos_x: Option<i32>,
    pub pos_y: Option<i32>,
    pub show_mouse: bool,
    pub show_wheel: bool,
    /// Draw the dark rounded backdrop behind the keycaps.
    pub show_bg: bool,
    /// Show the letter labels on keycaps.
    pub show_labels: bool,
    /// Colour keys pressed by the macro engine differently from real input.
    pub highlight_injected: bool,
    /// How long a key stays lit after release, in milliseconds.
    pub hold_ms: i64,
    /// Mouse pass-through while not in move mode.
    pub click_through: bool,
    pub theme: String,
    pub active_color: String,
    pub injected_color: String,
    #[serde(default = "default_stroke_color")]
    pub stroke_color: String,
    pub custom_keys: Vec<String>,
    pub whitelist_enabled: bool,
    pub highlight_keys: Vec<String>,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            visible: true,
            layout: "extended".to_string(),
            scale: 1.0,
            opacity: 1.0,
            anchor: "bottom-left".to_string(),
            offset_x: 40,
            offset_y: 40,
            pos_x: None,
            pos_y: None,
            show_mouse: true,
            show_wheel: true,
            show_bg: true,
            show_labels: true,
            highlight_injected: true,
            hold_ms: 90,
            click_through: true,
            theme: "amber".to_string(),
            active_color: DEFAULT_ACTIVE_COLOR.to_string(),
            injected_color: DEFAULT_INJECTED_COLOR.to_string(),
            stroke_color: DEFAULT_STROKE_COLOR.to_string(),
            custom_keys: preset_rows("extended")
                .iter()
                .flat_map(|row| row.iter().copied())
                .chain(MOUSE_KEYS)
                .map(str::to_string)
                .collect(),
            whitelist_enabled: false,
            highlight_keys: Vec::new(),
        }
    }
}

fn clamp_f64(value: f64, min: f64, max: f64) -> f64 {
    if !value.is_finite() {
        return min;
    }
    value.clamp(min, max)
}

fn as_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn as_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn as_bool(value: &Value) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_i64().map(|i| i != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Some(true),
            "0" | "false" | "no" | "off" | "" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

impl OverlaySettings {
    /// Clamp every field into its supported range and repair unknown enum values.
    /// Returns `true` when something had to change.
    pub fn normalize(&mut self) -> bool {
        let before = self.clone();
        self.layout = if LAYOUTS.contains(&self.layout.as_str()) {
            self.layout.clone()
        } else {
            "extended".to_string()
        };
        self.anchor = if ANCHORS.contains(&self.anchor.as_str()) {
            self.anchor.clone()
        } else {
            "bottom-left".to_string()
        };
        self.theme = if THEMES.contains(&self.theme.as_str()) {
            self.theme.clone()
        } else {
            "amber".to_string()
        };
        self.scale = (clamp_f64(self.scale, SCALE_MIN, SCALE_MAX) * 100.0).round() / 100.0;
        self.opacity = (clamp_f64(self.opacity, OPACITY_MIN, 1.0) * 100.0).round() / 100.0;
        self.offset_x = self.offset_x.clamp(-OFFSET_LIMIT, OFFSET_LIMIT);
        self.offset_y = self.offset_y.clamp(-OFFSET_LIMIT, OFFSET_LIMIT);
        self.hold_ms = self.hold_ms.clamp(HOLD_MIN_MS, HOLD_MAX_MS);
        self.pos_x = self
            .pos_x
            .map(|v| v.clamp(-OFFSET_LIMIT * 4, OFFSET_LIMIT * 4));
        self.pos_y = self
            .pos_y
            .map(|v| v.clamp(-OFFSET_LIMIT * 4, OFFSET_LIMIT * 4));
        self.active_color =
            parse_color(&self.active_color).unwrap_or_else(|| DEFAULT_ACTIVE_COLOR.to_string());
        self.injected_color =
            parse_color(&self.injected_color).unwrap_or_else(|| DEFAULT_INJECTED_COLOR.to_string());
        self.stroke_color =
            parse_color(&self.stroke_color).unwrap_or_else(|| DEFAULT_STROKE_COLOR.to_string());
        normalize_keys(&mut self.custom_keys);
        normalize_keys(&mut self.highlight_keys);
        *self != before
    }

    /// Merge a JSON patch (as sent by the settings page) into this config.
    /// Unknown keys are rejected so a UI typo fails loudly instead of silently.
    pub fn apply_patch(&mut self, patch: &Value) -> Result<(), String> {
        let Some(obj) = patch.as_object() else {
            return Err("设置补丁必须是 JSON 对象".to_string());
        };
        let mut next = self.clone();
        for (key, value) in obj {
            match key.as_str() {
                "enabled" => next.enabled = as_bool(value).ok_or("enabled 需要布尔值")?,
                "visible" => next.visible = as_bool(value).ok_or("visible 需要布尔值")?,
                "layout" => {
                    let layout = value
                        .as_str()
                        .ok_or("layout 需要字符串")?
                        .trim()
                        .to_string();
                    if !LAYOUTS.contains(&layout.as_str()) {
                        return Err(format!("未知布局: {layout}"));
                    }
                    next.layout = layout;
                }
                "scale" => {
                    next.scale = as_f64(value).ok_or("scale 需要数字")?;
                }
                "opacity" => {
                    next.opacity = as_f64(value).ok_or("opacity 需要数字")?;
                }
                "anchor" => {
                    let anchor = value
                        .as_str()
                        .ok_or("anchor 需要字符串")?
                        .trim()
                        .to_string();
                    if !ANCHORS.contains(&anchor.as_str()) {
                        return Err(format!("未知锚点: {anchor}"));
                    }
                    next.anchor = anchor;
                }
                "offset_x" => next.offset_x = as_i64(value).ok_or("offset_x 需要整数")? as i32,
                "offset_y" => next.offset_y = as_i64(value).ok_or("offset_y 需要整数")? as i32,
                "pos_x" => {
                    next.pos_x = if value.is_null() {
                        None
                    } else {
                        Some(as_i64(value).ok_or("pos_x 需要整数")? as i32)
                    }
                }
                "pos_y" => {
                    next.pos_y = if value.is_null() {
                        None
                    } else {
                        Some(as_i64(value).ok_or("pos_y 需要整数")? as i32)
                    }
                }
                "show_mouse" => next.show_mouse = as_bool(value).ok_or("show_mouse 需要布尔值")?,
                "show_wheel" => next.show_wheel = as_bool(value).ok_or("show_wheel 需要布尔值")?,
                "show_bg" => next.show_bg = as_bool(value).ok_or("show_bg 需要布尔值")?,
                "show_labels" => {
                    next.show_labels = as_bool(value).ok_or("show_labels 需要布尔值")?
                }
                "highlight_injected" => {
                    next.highlight_injected =
                        as_bool(value).ok_or("highlight_injected 需要布尔值")?
                }
                "hold_ms" => next.hold_ms = as_i64(value).ok_or("hold_ms 需要整数")?,
                "click_through" => {
                    next.click_through = as_bool(value).ok_or("click_through 需要布尔值")?
                }
                "theme" => {
                    let theme = value.as_str().ok_or("theme 需要字符串")?.trim().to_string();
                    if !THEMES.contains(&theme.as_str()) {
                        return Err(format!("未知配色: {theme}"));
                    }
                    next.theme = theme;
                }
                "active_color" => next.active_color = patch_color(value)?,
                "injected_color" => next.injected_color = patch_color(value)?,
                "stroke_color" => next.stroke_color = patch_color(value)?,
                "custom_keys" => next.custom_keys = parse_keys(value, key)?,
                "whitelist_enabled" => {
                    next.whitelist_enabled = as_bool(value).ok_or("白名单开关需要布尔值")?
                }
                "highlight_keys" => next.highlight_keys = parse_keys(value, key)?,
                other => return Err(format!("未知设置项: {other}")),
            }
        }
        next.normalize();
        *self = next;
        Ok(())
    }

    pub fn highlight_colors(&self) -> (&str, &str) {
        match self.theme.as_str() {
            "custom" => (&self.active_color, &self.injected_color),
            "coral" => ("#ff786e", "#68ddf0"),
            "cyan" => ("#62ddeb", "#f3dc72"),
            "azure" => ("#66a3ff", "#f3dc72"),
            "violet" => ("#b98eff", "#68ddf0"),
            "magenta" => ("#f398c8", "#86dcf5"),
            "lime" => ("#b7e978", "#ffd18a"),
            "mono" => ("#f3f1e9", "#aebbc9"),
            _ => (DEFAULT_ACTIVE_COLOR, DEFAULT_INJECTED_COLOR),
        }
    }

    pub fn stroke_color(&self) -> &str {
        if self.theme == "custom" {
            &self.stroke_color
        } else {
            DEFAULT_STROKE_COLOR
        }
    }

    pub fn keyboard_rows(&self) -> Vec<Vec<&str>> {
        if self.layout != "custom" {
            return preset_rows(&self.layout)
                .iter()
                .map(|row| row.to_vec())
                .collect();
        }
        let keys: Vec<_> = self
            .custom_keys
            .iter()
            .map(String::as_str)
            .filter(|key| !MOUSE_KEYS.contains(key))
            .collect();
        keys.chunks(CUSTOM_COLUMNS).map(<[_]>::to_vec).collect()
    }

    pub fn mouse_keys(&self) -> Vec<&'static str> {
        MOUSE_KEYS
            .into_iter()
            .filter(|key| self.shows_key(key))
            .collect()
    }

    fn shows_key(&self, key: &str) -> bool {
        if MOUSE_KEYS.contains(&key) {
            return self.show_mouse
                && (self.show_wheel || !matches!(key, WHEEL_UP | WHEEL_DOWN))
                && (self.layout != "custom" || self.custom_keys.iter().any(|name| name == key));
        }
        if self.layout == "custom" {
            return self.custom_keys.iter().any(|name| name == key);
        }
        preset_rows(&self.layout)
            .iter()
            .any(|row| row.contains(&key))
    }

    pub fn has_visible_keys(&self) -> bool {
        self.layout != "custom" || self.custom_keys.iter().any(|key| self.shows_key(key))
    }

    pub fn highlights_key(&self, key: &str) -> bool {
        self.shows_key(key)
            && (!self.whitelist_enabled || self.highlight_keys.iter().any(|name| name == key))
    }

    /// Initial logical window size for `layout`, before the page reports its own
    /// measured content box. Only a fallback: the overlay page is authoritative.
    pub fn fallback_base_size(&self) -> (f64, f64) {
        let (keys, height, mouse) = match self.layout.as_str() {
            "classic" => (192.0, 138.0, 82.0),
            "wide" => (286.0, 220.0, 94.0),
            "wasd" => (136.0, 138.0, 82.0),
            _ => (239.0, 220.0, 94.0),
        };
        let mouse_section = if self.show_mouse { mouse + 18.0 } else { 0.0 };
        (keys + 24.0 + mouse_section, height)
    }

    /// Fallback window size including the current scale factor.
    pub fn fallback_window_size(&self) -> (f64, f64) {
        let (w, h) = self.fallback_base_size();
        (w * self.scale, h * self.scale)
    }
}

/// Thread-safe settings holder with a monotonic revision counter.
pub struct OverlaySettingsStore {
    path: PathBuf,
    inner: RwLock<OverlaySettings>,
    writer: Mutex<()>,
    revision: AtomicU64,
}

impl OverlaySettingsStore {
    /// Load settings from `path`, falling back to defaults when absent or corrupt.
    pub fn load(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let mut settings = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<OverlaySettings>(&text).ok())
            .unwrap_or_default();
        settings.normalize();
        Self {
            path,
            inner: RwLock::new(settings),
            writer: Mutex::new(()),
            revision: AtomicU64::new(1),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn snapshot(&self) -> OverlaySettings {
        self.inner.read().clone()
    }

    pub fn enabled(&self) -> bool {
        self.inner.read().enabled
    }

    pub fn hold_ms(&self) -> i64 {
        self.inner.read().hold_ms
    }

    pub fn is_shown(&self) -> bool {
        let settings = self.inner.read();
        settings.enabled && settings.visible
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Apply a patch, persist it, and bump the revision. Returns the new settings.
    pub fn update(&self, patch: &Value) -> Result<OverlaySettings, String> {
        let _write = self.writer.lock();
        let mut candidate = self.snapshot();
        candidate.apply_patch(patch)?;
        self.commit(candidate)
    }

    /// Replace the whole config (used by reset).
    pub fn replace(&self, settings: OverlaySettings) -> Result<OverlaySettings, String> {
        let _write = self.writer.lock();
        let mut settings = settings;
        settings.normalize();
        self.commit(settings)
    }

    fn commit(&self, settings: OverlaySettings) -> Result<OverlaySettings, String> {
        self.persist(&settings)
            .map_err(|err| format!("写入浮层设置失败: {err}"))?;
        *self.inner.write() = settings.clone();
        self.revision.fetch_add(1, Ordering::AcqRel);
        Ok(settings)
    }

    fn persist(&self, settings: &OverlaySettings) -> Result<(), String> {
        let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
        write_text_atomic(&self.path, &json)
    }

    /// JSON view for the settings page.
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self.snapshot()).expect("overlay settings can be serialized")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_normalizing_is_idempotent() {
        let mut s = OverlaySettings::default();
        assert!(
            !s.normalize(),
            "defaults must already be inside every range"
        );
        assert!(!s.normalize(), "second pass must be a no-op");
        assert!(LAYOUTS.contains(&s.layout.as_str()));
        assert!(ANCHORS.contains(&s.anchor.as_str()));
        assert!(THEMES.contains(&s.theme.as_str()));
    }

    #[test]
    fn normalize_clamps_out_of_range_values() {
        let mut s = OverlaySettings {
            scale: 9.0,
            opacity: 0.01,
            hold_ms: 9_999,
            offset_x: 99_999,
            layout: "nope".into(),
            anchor: "middle".into(),
            theme: "rainbow".into(),
            ..Default::default()
        };
        s.normalize();
        assert_eq!(s.scale, SCALE_MAX);
        assert_eq!(s.opacity, OPACITY_MIN);
        assert_eq!(s.hold_ms, HOLD_MAX_MS);
        assert_eq!(s.offset_x, OFFSET_LIMIT);
        assert_eq!(s.layout, "extended");
        assert_eq!(s.anchor, "bottom-left");
        assert_eq!(s.theme, "amber");
    }

    #[test]
    fn normalize_rejects_non_finite_numbers() {
        let mut s = OverlaySettings {
            scale: f64::NAN,
            opacity: f64::INFINITY,
            ..Default::default()
        };
        s.normalize();
        assert_eq!(s.scale, SCALE_MIN);
        assert_eq!(s.opacity, OPACITY_MIN);
    }

    #[test]
    fn patch_accepts_known_keys_and_coerces_types() {
        let mut s = OverlaySettings::default();
        s.apply_patch(&json!({
            "enabled": "true",
            "scale": "1.35",
            "hold_ms": 120.6,
            "layout": "wide",
            "pos_x": null,
            "show_bg": 0
        }))
        .expect("patch applies");
        assert!(s.enabled);
        assert_eq!(s.scale, 1.35);
        assert_eq!(s.hold_ms, 121);
        assert_eq!(s.layout, "wide");
        assert_eq!(s.pos_x, None);
        assert!(!s.show_bg);
    }

    #[test]
    fn patch_rejects_unknown_keys_and_bad_enums() {
        let mut s = OverlaySettings::default();
        assert!(s.apply_patch(&json!({ "scael": 1.0 })).is_err());
        assert!(s.apply_patch(&json!({ "layout": "tiny" })).is_err());
        assert!(s.apply_patch(&json!({ "theme": "neon" })).is_err());
        assert!(s.apply_patch(&json!([])).is_err());
        // A rejected patch must not partially mutate the config.
        assert_eq!(s, OverlaySettings::default());
    }

    #[test]
    fn legacy_config_keeps_its_theme_and_unrestricted_highlight() {
        let settings: OverlaySettings =
            serde_json::from_str(r#"{"layout":"wasd","theme":"cyan","hold_ms":0}"#).unwrap();
        assert_eq!(settings.highlight_colors(), ("#62ddeb", "#f3dc72"));
        assert!(settings.highlights_key("w"));
        assert!(settings.highlights_key("mouse_x1"));
        assert!(!settings.highlights_key("q"));
        assert!(!settings.whitelist_enabled);
        assert_eq!(settings.hold_ms, 0);
    }

    #[test]
    fn custom_keys_and_colors_are_validated_and_whitelist_is_independent() {
        let mut settings = OverlaySettings::default();
        settings.apply_patch(&json!({
            "layout":"custom", "custom_keys":["F12", "w", "ctrl_l", "ctrl_r", "mouse_x1", "wheel_down"],
            "theme":"custom", "active_color":"091ABC", "injected_color":"#F8D484", "stroke_color":"#E2E8F0",
            "whitelist_enabled":true, "highlight_keys":["w", "wheel_down", "mouse_left"]
        })).unwrap();
        assert_eq!(settings.keyboard_rows(), vec![vec!["f12", "w", "ctrl"]]);
        assert_eq!(settings.mouse_keys(), vec!["mouse_x1", "wheel_down"]);
        assert_eq!(settings.highlight_colors(), ("#091abc", "#f8d484"));
        assert_eq!(settings.stroke_color(), "#e2e8f0");
        assert!(settings.highlights_key("w"));
        assert!(settings.highlights_key("wheel_down"));
        assert!(!settings.highlights_key("mouse_x1"));
        assert!(!settings.highlights_key("mouse_left"));
        assert!(settings.has_visible_keys());

        for patch in [
            json!({"active_color":"red"}),
            json!({"stroke_color":"nope"}),
            json!({"highlight_keys":["invalid"]}),
        ] {
            let before = settings.clone();
            assert!(settings.apply_patch(&patch).is_err());
            assert_eq!(settings, before);
        }

        settings.apply_patch(&json!({"theme": "violet"})).unwrap();
        assert_eq!(settings.highlight_colors(), ("#b98eff", "#68ddf0"));
        assert_eq!(settings.stroke_color(), "#f3f1e9");

        let catalog = key_catalog();
        let entries = catalog.as_array().unwrap();
        let f2 = entries.iter().position(|e| e["id"] == "f2").unwrap();
        let f10 = entries.iter().position(|e| e["id"] == "f10").unwrap();
        assert!(f2 < f10, "function keys should be sorted numerically");
        assert!(entries.iter().any(|e| e["id"] == "mouse_x1" && e["keywords"].as_str().is_some_and(|k| k.contains("侧键"))));

        settings.apply_patch(&json!({"custom_keys": []})).unwrap();
        assert!(!settings.has_visible_keys());
    }

    #[test]
    fn store_round_trips_through_disk() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("sf_overlay_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("webui_overlay.json");

        let store = OverlaySettingsStore::load(&path);
        let rev0 = store.revision();
        let applied = store
            .update(&json!({ "enabled": true, "scale": 1.5, "layout": "classic" }))
            .expect("update works");
        assert!(applied.enabled);
        assert_eq!(store.revision(), rev0 + 1);

        let reloaded = OverlaySettingsStore::load(&path);
        let snapshot = reloaded.snapshot();
        assert!(snapshot.enabled);
        assert_eq!(snapshot.scale, 1.5);
        assert_eq!(snapshot.layout, "classic");

        // Corrupt files fall back to defaults instead of failing to start.
        std::fs::write(&path, "{not json").unwrap();
        let recovered = OverlaySettingsStore::load(&path);
        assert_eq!(recovered.snapshot(), OverlaySettings::default());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fallback_window_size_scales_with_settings() {
        let mut s = OverlaySettings {
            layout: "wasd".into(),
            scale: 2.0,
            ..Default::default()
        };
        let (base_w, base_h) = s.fallback_base_size();
        assert_eq!(s.fallback_window_size(), (base_w * 2.0, base_h * 2.0));
        assert_eq!(
            s.fallback_window_size(),
            (base_w * 2.0, base_h * 2.0),
            "window size must follow the per-layout base box"
        );
        s.scale = 0.5;
        s.normalize();
        let (w, h) = s.fallback_window_size();
        assert!(w > 0.0 && h > 0.0 && w < base_w);
    }

    #[test]
    fn failed_save_leaves_settings_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("webui_overlay.json");
        std::fs::create_dir(&path).unwrap();
        let store = OverlaySettingsStore::load(path);
        let revision = store.revision();
        assert!(store.update(&json!({ "enabled": true })).is_err());
        assert_eq!(store.snapshot(), OverlaySettings::default());
        assert_eq!(store.revision(), revision);
    }
}
