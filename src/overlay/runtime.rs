//! Runtime glue between the global input hooks, the persisted settings and the
//! overlay webview.
//!
//! Threading model:
//! * hook fanout → [`OverlayRuntime::on_event`] (slot update, no UI work)
//! * pump thread → wake the UI when the state revision changes
//! * UI thread → render the latest state to the overlay webview, then
//!   [`OverlayRuntime::mark_sent`] so idle frames are skipped entirely

use std::sync::Arc;
use std::sync::Weak;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::time::Instant;

use parking_lot::{Mutex, RwLock};
use serde_json::{Value, json};
use tao::event_loop::EventLoopProxy;

use crate::engine::hooks::{GlobalHookHub, HookEvent};
use crate::overlay::settings::{
    OverlaySettings, OverlaySettingsStore, WHEEL_DOWN, WHEEL_UP, key_label,
};
use crate::overlay::state::OverlayState;
use crate::webview_host::UserEvent;

pub struct OverlayRuntime {
    settings: OverlaySettingsStore,
    settings_update: Mutex<()>,
    state: Mutex<OverlayState>,
    proxy: RwLock<Option<EventLoopProxy<UserEvent>>>,
    hook_sub: AtomicU64,
    hook_error: RwLock<String>,
    last_sent_rev: AtomicU64,
    frame_queued: AtomicBool,
    /// Odd revisions identify active drags. Each arm gets a different revision.
    drag_revision: AtomicU64,
    /// Content box reported by the overlay page (logical px, scale 1.0).
    base_size: RwLock<Option<(f64, f64)>>,
    /// Raw `HWND` of the overlay window, so worker threads can reposition it.
    hwnd: AtomicIsize,
    /// Self-reference used to build hook subscriptions without a leaked cycle.
    me: Weak<Self>,
    start: Instant,
}

impl OverlayRuntime {
    /// Load settings from `path` and start listening when the overlay is enabled.
    pub fn new(settings_path: impl Into<std::path::PathBuf>) -> Arc<Self> {
        let runtime = Arc::new_cyclic(|weak| Self {
            settings: OverlaySettingsStore::load(settings_path),
            settings_update: Mutex::new(()),
            state: Mutex::new(OverlayState::new()),
            proxy: RwLock::new(None),
            hook_sub: AtomicU64::new(0),
            hook_error: RwLock::new(String::new()),
            last_sent_rev: AtomicU64::new(0),
            frame_queued: AtomicBool::new(false),
            drag_revision: AtomicU64::new(0),
            base_size: RwLock::new(None),
            hwnd: AtomicIsize::new(0),
            me: weak.clone(),
            start: Instant::now(),
        });
        runtime.sync_subscription();
        runtime
    }

    pub fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    pub fn settings(&self) -> OverlaySettings {
        self.settings.snapshot()
    }

    pub fn settings_json(&self) -> Value {
        self.settings.to_value()
    }

    pub fn should_render(&self) -> bool {
        self.settings.is_shown() && self.base_size().is_some()
    }

    /// Register the UI-thread proxy used to wake the event loop.
    pub fn attach_proxy(&self, proxy: EventLoopProxy<UserEvent>) {
        *self.proxy.write() = Some(proxy);
    }

    pub fn is_dragging(&self) -> bool {
        self.drag_revision.load(Ordering::Acquire) % 2 == 1
    }

    /// Remember the raw window handle so worker threads (drag, jump-to-cursor)
    /// can move the overlay without reaching into the event loop.
    pub fn set_hwnd(&self, hwnd: isize) {
        self.hwnd.store(hwnd, Ordering::Release);
        if hwnd == 0 {
            *self.base_size.write() = None;
        }
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd.load(Ordering::Acquire)
    }

    /// Content size reported by the overlay page. Resizing is driven by this so
    /// the PNG-free HTML/CSS layout stays the single source of truth.
    pub fn set_base_size(&self, width: f64, height: f64) {
        if !width.is_finite() || !height.is_finite() || width < 1.0 || height < 1.0 {
            return;
        }
        let size = (width.round(), height.round());
        let mut guard = self.base_size.write();
        if *guard != Some(size) {
            *guard = Some(size);
            drop(guard);
            self.notify();
        }
    }

    pub fn base_size(&self) -> Option<(f64, f64)> {
        *self.base_size.read()
    }

    pub fn start_drag(&self) -> Result<Option<u64>, String> {
        let _update = self.settings_update.lock();
        if !self.settings.is_shown() {
            return Err("请先启用并显示浮层".to_string());
        }
        if !crate::overlay::window::is_visible(self.hwnd()) {
            return Err("浮层窗口尚未就绪".to_string());
        }
        if self.is_dragging() {
            return Ok(None);
        }
        let drag = self.drag_revision.fetch_add(1, Ordering::AcqRel) + 1;
        self.notify();
        Ok(Some(drag))
    }

    pub fn is_current_drag(&self, drag: u64) -> bool {
        self.drag_revision.load(Ordering::Acquire) == drag
    }

    fn stop_drag(&self) -> bool {
        if self.is_dragging() {
            self.drag_revision.fetch_add(1, Ordering::AcqRel);
            return true;
        }
        false
    }

    pub fn cancel_drag(&self) {
        let _update = self.settings_update.lock();
        if self.stop_drag() {
            self.notify();
        }
    }

    pub fn finish_drag(&self, drag: u64, position: Option<(i32, i32)>) {
        let _update = self.settings_update.lock();
        if !self.is_current_drag(drag) {
            return;
        }
        self.stop_drag();
        if let Some((x, y)) = position {
            let _ = self.settings.update(&json!({ "pos_x": x, "pos_y": y }));
        }
        self.notify();
    }

    /// Apply a settings patch, restart the hook subscription when needed and ask
    /// the UI thread to re-apply window geometry.
    pub fn update_settings(&self, patch: &Value) -> Result<OverlaySettings, String> {
        let _update = self.settings_update.lock();
        let after = self.settings.update(patch)?;
        self.apply_settings(&after);
        Ok(after)
    }

    /// Replace the whole configuration (settings reset).
    pub fn replace_settings(&self, settings: OverlaySettings) -> Result<OverlaySettings, String> {
        let _update = self.settings_update.lock();
        let after = self.settings.replace(settings)?;
        self.stop_drag();
        self.apply_settings(&after);
        Ok(after)
    }

    fn apply_settings(&self, settings: &OverlaySettings) {
        if !settings.enabled || !settings.visible {
            self.stop_drag();
            self.release_all();
        }
        self.sync_subscription();
        self.last_sent_rev.store(0, Ordering::Release);
        self.notify();
    }

    /// Wake the UI thread so it re-reads settings and applies window geometry.
    pub fn notify(&self) {
        if let Some(proxy) = self.proxy.read().as_ref() {
            let _ = proxy.send_event(UserEvent::OverlaySync);
        }
    }

    /// Subscribe to the global hook hub when enabled, release when disabled.
    /// The hub is reference-counted: releasing our slot never stops hooks that
    /// the executor, recorder or automation engine still need.
    fn sync_subscription(&self) {
        let enabled = self.settings.snapshot().enabled;
        let current = self.hook_sub.load(Ordering::Acquire);
        if enabled {
            let hub = GlobalHookHub::global();
            if current == 0 {
                let weak = self.me.clone();
                let sub = hub.subscribe(move |event| {
                    if let Some(rt) = weak.upgrade() {
                        rt.on_event(event);
                    }
                });
                self.hook_sub.store(sub, Ordering::Release);
            }
            if !hub.is_running() {
                match hub.ensure_started() {
                    Ok(()) => self.hook_error.write().clear(),
                    Err(err) => *self.hook_error.write() = err,
                }
            } else {
                self.hook_error.write().clear();
            }
        } else if !enabled && current != 0 {
            let hub = GlobalHookHub::global();
            hub.unsubscribe(current);
            self.hook_sub.store(0, Ordering::Release);
            self.state.lock().clear();
            self.last_sent_rev.store(0, Ordering::Release);
            hub.stop_if_unused();
            self.hook_error.write().clear();
        }
    }

    fn on_event(&self, event: &HookEvent) {
        if matches!(
            event,
            HookEvent::MouseMove { .. } | HookEvent::MouseRawMove { .. }
        ) {
            return;
        }
        let mut state = self.state.lock();
        if self.settings.enabled() {
            state.apply(event, self.now_ms());
        }
    }

    /// Age out released keys and queue at most one outstanding redraw.
    pub fn queue_frame(&self) -> bool {
        let hold_ms = self.settings.hold_ms();
        let mut state = self.state.lock();
        state.expire(self.now_ms(), hold_ms);
        state.rev() != self.last_sent_rev.load(Ordering::Acquire)
            && !self.frame_queued.swap(true, Ordering::AcqRel)
    }

    pub fn finish_frame(&self) {
        self.frame_queued.store(false, Ordering::Release);
    }

    /// Build a snapshot on demand so a delayed redraw cannot replay old settings.
    pub fn next_frame_script(&self) -> Option<(u64, String)> {
        let settings = self.settings.snapshot();
        let (rev, mut frame) = {
            let mut state = self.state.lock();
            state.expire(self.now_ms(), settings.hold_ms);
            let rev = state.rev();
            if rev == self.last_sent_rev.load(Ordering::Acquire) {
                return None;
            }
            (rev, state.frame(settings.highlight_injected))
        };
        frame.keys.retain(|key| settings.highlights_key(key));
        frame.injected.retain(|key| settings.highlights_key(key));
        if (frame.wheel > 0 && !settings.highlights_key(WHEEL_UP))
            || (frame.wheel < 0 && !settings.highlights_key(WHEEL_DOWN))
        {
            frame.wheel = 0;
        }
        let payload = json!({
            "keys": frame.keys,
            "inj": frame.injected,
            "wheelDir": frame.wheel,
            "wheelInj": frame.wheel != 0 && frame.wheel_injected,
        });
        Some((rev, format!("window.__overlayFrame({payload})")))
    }

    pub fn mark_sent(&self, rev: u64) {
        self.last_sent_rev.store(rev, Ordering::Release);
    }

    /// Configuration the overlay webview needs before its first frame.
    pub fn page_config(&self) -> Value {
        let settings = self.settings.snapshot();
        let (active, injected) = settings.highlight_colors();
        let labels = if settings.layout == "custom" {
            settings
                .custom_keys
                .iter()
                .map(|key| (key.clone(), Value::String(key_label(key))))
                .collect()
        } else {
            serde_json::Map::new()
        };
        json!({
            "layout": settings.layout,
            "scale": settings.scale,
            "opacity": settings.opacity,
            "activeColor": active,
            "injectedColor": injected,
            "strokeColor": settings.stroke_color(),
            "rows": settings.keyboard_rows(),
            "keyLabels": labels,
            "highlightKeys": settings.whitelist_enabled.then_some(&settings.highlight_keys),
            "bg": settings.show_bg,
            "labels": settings.show_labels,
            "mouseKeys": settings.mouse_keys(),
            "dragging": self.is_dragging(),
        })
    }

    pub fn status(&self) -> Value {
        let hub = GlobalHookHub::global();
        let settings = self.settings.snapshot();
        let state = self.state.lock();
        json!({
            "enabled": settings.enabled,
            "visible": settings.visible,
            "window_visible": crate::overlay::window::is_visible(self.hwnd()),
            "has_visible_keys": settings.has_visible_keys(),
            "layout": settings.layout,
            "scale": settings.scale,
            "settings_revision": self.settings.revision(),
            "hooks_running": hub.is_running(),
            "subscribed": self.hook_sub.load(Ordering::Acquire) != 0,
            "hook_error": self.hook_error.read().clone(),
            "pressed": state.pressed_count_matching(|key| settings.highlights_key(key)),
            "dragging": self.is_dragging(),
            "settings_path": self.settings.path().to_string_lossy().to_string(),
        })
    }

    /// Reset every held key (hook restart, window hide, macro stop-all).
    pub fn release_all(&self) {
        self.state.lock().clear();
        self.last_sent_rev.store(0, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::settings::OverlaySettings;

    fn runtime_with(settings: OverlaySettings) -> (Arc<OverlayRuntime>, std::path::PathBuf) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("sf_rt_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("webui_overlay.json");
        std::fs::write(&path, serde_json::to_string(&settings).unwrap()).unwrap();
        (OverlayRuntime::new(path.clone()), path)
    }

    #[test]
    fn disabled_overlay_does_not_subscribe_to_hooks() {
        let settings = OverlaySettings {
            enabled: false,
            ..Default::default()
        };
        let (rt, path) = runtime_with(settings);
        let status = rt.status();
        assert_eq!(status["enabled"], false);
        assert_eq!(status["subscribed"], false);
        // One frame is always emitted so a freshly loaded page paints once.
        if let Some((rev, _)) = rt.next_frame_script() {
            rt.mark_sent(rev);
        }
        assert!(
            rt.next_frame_script().is_none(),
            "an idle overlay must not repaint"
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn update_settings_persists_and_bumps_revision() {
        let (rt, path) = runtime_with(OverlaySettings::default());
        let rev = rt.status()["settings_revision"].as_u64().unwrap_or(0);
        let updated = rt
            .update_settings(&json!({ "scale": 1.4, "layout": "wide" }))
            .expect("patch applies");
        assert_eq!(updated.scale, 1.4);
        assert_eq!(updated.layout, "wide");
        assert!(
            rt.status()["settings_revision"].as_u64().unwrap_or(0) > rev,
            "settings revision must advance so the UI can detect changes"
        );
        assert!(rt.settings_json()["scale"].as_f64().is_some());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn frame_script_is_produced_once_per_change() {
        let (rt, path) = runtime_with(OverlaySettings {
            enabled: false,
            ..Default::default()
        });
        // Seed pseudo input directly through the state machine.
        rt.state.lock().apply(
            &HookEvent::MouseClick {
                button: "mouse_left",
                pressed: true,
                x: 0,
                y: 0,
                is_self_injected: false,
                is_injected: false,
                ts_ns: 0,
            },
            rt.now_ms(),
        );
        let first = rt.next_frame_script().expect("first frame after change");
        assert!(first.1.contains("__overlayFrame"));
        assert!(first.1.contains("mouse_left"));
        rt.mark_sent(first.0);
        assert!(
            rt.next_frame_script().is_none(),
            "unchanged state must not repaint"
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn filters_side_button_and_each_wheel_direction_before_rendering() {
        let (rt, path) = runtime_with(OverlaySettings {
            whitelist_enabled: true,
            highlight_keys: vec!["wheel_down".into(), "mouse_middle".into()],
            ..Default::default()
        });
        let read_frame = || {
            let (revision, script) = rt.next_frame_script().unwrap();
            rt.mark_sent(revision);
            serde_json::from_str::<Value>(
                script
                    .strip_prefix("window.__overlayFrame(")
                    .unwrap()
                    .strip_suffix(')')
                    .unwrap(),
            )
            .unwrap()
        };
        {
            let mut state = rt.state.lock();
            for button in ["mouse_x1", "mouse_middle"] {
                state.apply(
                    &HookEvent::MouseClick {
                        button,
                        pressed: true,
                        x: 0,
                        y: 0,
                        is_self_injected: true,
                        is_injected: true,
                        ts_ns: 0,
                    },
                    rt.now_ms(),
                );
            }
        }
        let wheel = |delta| HookEvent::MouseWheel {
            delta,
            raw_delta: delta * 120,
            x: 0,
            y: 0,
            is_self_injected: true,
            is_injected: true,
            ts_ns: 0,
        };
        rt.state.lock().apply(&wheel(1), rt.now_ms());
        let frame = read_frame();
        assert_eq!(frame["keys"], json!(["mouse_middle"]));
        assert_eq!(frame["inj"], json!(["mouse_middle"]));
        assert_eq!(frame["wheelDir"], 0);
        assert_eq!(rt.status()["pressed"], 1);
        rt.state.lock().apply(&wheel(-1), rt.now_ms());
        let frame = read_frame();
        assert_eq!(frame["wheelDir"], -1);
        assert_eq!(frame["wheelInj"], true);
        rt.update_settings(&json!({"highlight_keys": []})).unwrap();
        let frame = read_frame();
        assert_eq!(frame["keys"], json!([]));
        assert_eq!(frame["wheelDir"], 0);
        assert_eq!(rt.status()["pressed"], 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn redraw_requests_are_coalesced_until_processed() {
        let (rt, path) = runtime_with(OverlaySettings {
            enabled: false,
            ..Default::default()
        });
        assert!(rt.queue_frame());
        assert!(!rt.queue_frame());
        rt.finish_frame();
        assert!(rt.queue_frame());
        let (rev, _) = rt.next_frame_script().unwrap();
        rt.mark_sent(rev);
        rt.finish_frame();
        assert!(!rt.queue_frame());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn cancelled_drag_cannot_persist_an_old_position() {
        let (rt, path) = runtime_with(OverlaySettings::default());
        rt.drag_revision.store(1, Ordering::Release);
        rt.cancel_drag();
        rt.drag_revision.store(3, Ordering::Release);
        rt.finish_drag(1, Some((50, 70)));
        assert!(rt.is_current_drag(3));
        assert_eq!(rt.settings().pos_x, None);
        rt.finish_drag(3, Some((100, 120)));
        assert!(!rt.is_dragging());
        assert_eq!(rt.settings().pos_y, Some(120));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
