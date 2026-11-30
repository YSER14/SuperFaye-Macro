//! Bridge commands for the key/mouse overlay (`window.pywebview.api.overlay_*`).
//!
//! Every command is pure JSON in/out so the JS settings page needs no special
//! casing, and every mutating command routes through the runtime so settings,
//! hook lifetime and window geometry stay in sync.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::core::response::{err_msg, ok_fields};
use crate::overlay::runtime::OverlayRuntime;
use crate::overlay::settings::{
    ANCHORS, HOLD_MAX_MS, HOLD_MIN_MS, LAYOUTS, OPACITY_MIN, SCALE_MAX, SCALE_MIN, THEMES,
    key_catalog, preset_display_keys,
};
use crate::overlay::window;

fn limits() -> Value {
    json!({
        "layouts": LAYOUTS,
        "preset_keys": preset_display_keys(),
        "keys": key_catalog(),
        "anchors": ANCHORS,
        "themes": THEMES,
        "scale_min": SCALE_MIN,
        "scale_max": SCALE_MAX,
        "opacity_min": OPACITY_MIN,
        "hold_min_ms": HOLD_MIN_MS,
        "hold_max_ms": HOLD_MAX_MS,
    })
}

/// `overlay_get_settings` — current config, live status and accepted value ranges.
pub fn get_settings(runtime: &Arc<OverlayRuntime>) -> Value {
    ok_fields([
        ("settings", runtime.settings_json()),
        ("status", runtime.status()),
        ("limits", limits()),
    ])
}

/// `overlay_status` — cheap poll target for the settings page status strip.
pub fn status(runtime: &Arc<OverlayRuntime>) -> Value {
    ok_fields([
        ("status", runtime.status()),
        ("settings", runtime.settings_json()),
    ])
}

/// `overlay_update_settings` — merge a patch, persist it and re-apply geometry.
pub fn update_settings(runtime: &Arc<OverlayRuntime>, patch: Value) -> Value {
    match runtime.update_settings(&patch) {
        Ok(settings) => ok_fields([
            (
                "settings",
                serde_json::to_value(settings).unwrap_or(Value::Null),
            ),
            ("status", runtime.status()),
        ]),
        Err(err) => err_msg(err),
    }
}

/// `overlay_set_enabled` — master switch; stops the hook subscription when off.
pub fn set_enabled(runtime: &Arc<OverlayRuntime>, enabled: bool) -> Value {
    let patch = if enabled {
        json!({ "enabled": true, "visible": true })
    } else {
        json!({ "enabled": false })
    };
    update_settings(runtime, patch)
}

/// `overlay_set_visible` — hide/show without dropping the hook subscription.
pub fn set_visible(runtime: &Arc<OverlayRuntime>, visible: bool) -> Value {
    update_settings(runtime, json!({ "visible": visible }))
}

/// `overlay_reset_settings` — restore defaults while preserving the master switch.
pub fn reset_settings(runtime: &Arc<OverlayRuntime>) -> Value {
    let mut defaults = crate::overlay::settings::OverlaySettings::default();
    defaults.enabled = runtime.settings().enabled;
    match runtime.replace_settings(defaults) {
        Ok(settings) => ok_fields([
            (
                "settings",
                serde_json::to_value(settings).unwrap_or(Value::Null),
            ),
            ("status", runtime.status()),
        ]),
        Err(err) => err_msg(err),
    }
}

/// `overlay_begin_move` — arm the drag handle (overlay becomes interactive).
pub fn begin_move(runtime: &Arc<OverlayRuntime>) -> Value {
    match window::begin_move_drag(Arc::clone(runtime)) {
        Ok(()) => ok_fields([("status", runtime.status())]),
        Err(err) => err_msg(err),
    }
}

/// `overlay_cancel_move` — abort dragging and restore click-through.
pub fn cancel_move(runtime: &Arc<OverlayRuntime>) -> Value {
    runtime.cancel_drag();
    ok_fields([("status", runtime.status())])
}

/// `overlay_jump_to_cursor` — centre the overlay on the pointer.
pub fn jump_to_cursor(runtime: &Arc<OverlayRuntime>) -> Value {
    match window::jump_to_cursor(runtime) {
        Ok(()) => ok_fields([("status", runtime.status())]),
        Err(err) => err_msg(err),
    }
}

/// `overlay_reset_position` — forget the dragged position, fall back to the anchor.
pub fn reset_position(runtime: &Arc<OverlayRuntime>) -> Value {
    update_settings(runtime, json!({ "pos_x": null, "pos_y": null }))
}

/// `overlay_page_size` — the overlay page reports its measured content box so the
/// native window can size itself around it after every layout change.
pub fn page_size(runtime: &Arc<OverlayRuntime>, width: f64, height: f64) -> Value {
    runtime.set_base_size(width, height);
    ok_fields([("base", json!({ "width": width, "height": height }))])
}

/// `overlay_release_keys` — drop every held key (used by "停止全部" style flows).
pub fn release_keys(runtime: &Arc<OverlayRuntime>) -> Value {
    runtime.release_all();
    ok_fields([("status", runtime.status())])
}
