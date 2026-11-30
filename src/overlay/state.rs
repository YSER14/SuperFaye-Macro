//! Pressed-key state machine fed by the global hook hub.
//!
//! The overlay never polls the keyboard itself: it subscribes to
//! [`crate::engine::hooks::GlobalHookHub`], which is the same low-level hook the
//! macro engine already runs. Events update a small slot table; a monotonic
//! revision counter lets the window pump skip idle frames.

use std::collections::{HashMap, HashSet};

use crate::engine::hooks::HookEvent;

/// A single keycap or mouse button slot.
///
/// `sources` holds the physical keys currently held down for this cap, so the two
/// Shift keys (which share one cap) stay lit until *both* are released.
#[derive(Debug, Clone, PartialEq, Default)]
struct KeySlot {
    sources: HashSet<(&'static str, bool)>,
    released_injected: bool,
    released_at: u64,
}

impl KeySlot {
    pub fn is_pressed(&self) -> bool {
        !self.sources.is_empty()
    }

    fn is_injected(&self) -> bool {
        if self.is_pressed() {
            self.sources.iter().all(|(_, injected)| *injected)
        } else {
            self.released_injected
        }
    }
}

/// Everything the overlay page needs for one frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub keys: Vec<&'static str>,
    pub injected: Vec<&'static str>,
    /// `1` wheel up, `-1` wheel down, `0` idle.
    pub wheel: i32,
    pub wheel_injected: bool,
}

/// Canonical keycap name: left/right modifier variants collapse onto one cap, and
/// aliases the page does not draw stay untouched so nothing is silently lost.
pub fn canonical_key(name: &str) -> &str {
    match name {
        "shift_l" | "shift_r" => "shift",
        "ctrl_l" | "ctrl_r" => "ctrl",
        "alt_l" | "alt_r" => "alt",
        "cmd" | "cmd_r" => "win",
        "numpad_enter" => "enter",
        other => other,
    }
}

/// Wheel highlight lifetime, matching the "one notch lights up briefly" behaviour.
const WHEEL_PULSE_MS: u64 = 220;

#[derive(Debug)]
pub struct OverlayState {
    slots: HashMap<&'static str, KeySlot>,
    wheel_dir: i32,
    wheel_injected: bool,
    wheel_ms: u64,
    rev: u64,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self {
            slots: HashMap::new(),
            wheel_dir: 0,
            wheel_injected: false,
            wheel_ms: 0,
            rev: 1,
        }
    }
}

impl OverlayState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    fn bump(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// Feed one hook event. Returns `true` when the visible state changed.
    pub fn apply(&mut self, event: &HookEvent, now_ms: u64) -> bool {
        let changed = match event {
            HookEvent::Key {
                name,
                pressed,
                is_self_injected,
                is_injected,
                ..
            } => {
                let injected = *is_self_injected || *is_injected;
                self.set_source(canonical_key(name), name, *pressed, injected, now_ms)
            }
            HookEvent::MouseClick {
                button,
                pressed,
                is_self_injected,
                is_injected,
                ..
            } => {
                let injected = *is_self_injected || *is_injected;
                self.set_source(button, button, *pressed, injected, now_ms)
            }
            HookEvent::MouseWheel {
                delta,
                is_self_injected,
                is_injected,
                ..
            } => {
                if *delta == 0 {
                    false
                } else {
                    let dir = if *delta > 0 { 1 } else { -1 };
                    // Re-arm the pulse on every notch, even when the direction repeats.
                    self.wheel_dir = dir;
                    self.wheel_injected = *is_self_injected || *is_injected;
                    self.wheel_ms = now_ms;
                    true
                }
            }
            _ => false,
        };
        if changed {
            self.bump();
        }
        changed
    }

    /// Track one physical source (`shift_l`, `mouse_left`, ...) for a cap.
    fn set_source(
        &mut self,
        cap: &'static str,
        source: &'static str,
        pressed: bool,
        injected: bool,
        now_ms: u64,
    ) -> bool {
        let source = (source, injected);
        if pressed {
            return self.slots.entry(cap).or_default().sources.insert(source);
        }
        let Some(slot) = self.slots.get_mut(cap) else {
            return false;
        };
        if !slot.sources.remove(&source) {
            return false;
        }
        if !slot.is_pressed() {
            slot.released_at = now_ms;
            slot.released_injected = injected;
        }
        true
    }

    /// Drop released slots after their hold window and expire the wheel pulse.
    pub fn expire(&mut self, now_ms: u64, hold_ms: i64) -> bool {
        let hold = hold_ms.max(0) as u64;
        let before = self.slots.len();
        // `< hold` rather than `<=`: a zero hold must drop the key on the same tick.
        self.slots
            .retain(|_, slot| slot.is_pressed() || now_ms.saturating_sub(slot.released_at) < hold);
        let mut changed = self.slots.len() != before;
        if self.wheel_dir != 0 && now_ms.saturating_sub(self.wheel_ms) >= WHEEL_PULSE_MS {
            self.wheel_dir = 0;
            changed = true;
        }
        if changed {
            self.bump();
        }
        changed
    }

    /// Snapshot of everything currently lit, sorted for deterministic output.
    ///
    /// Released keys stay in the table for their hold window, so this lists every
    /// tracked slot and the page decides how to fade them out.
    pub fn frame(&self, highlight_injected: bool) -> Frame {
        let mut keys: Vec<_> = self.slots.keys().copied().collect();
        keys.sort();
        let injected = keys
            .iter()
            .copied()
            .filter(|name| highlight_injected && self.slots[name].is_injected())
            .collect();
        Frame {
            keys,
            injected,
            wheel: self.wheel_dir,
            wheel_injected: self.wheel_dir != 0 && highlight_injected && self.wheel_injected,
        }
    }

    /// Reset every held key, used when the overlay stops or the hooks restart.
    pub fn clear(&mut self) {
        if !self.slots.is_empty() || self.wheel_dir != 0 {
            self.slots.clear();
            self.wheel_dir = 0;
            self.wheel_ms = 0;
            self.bump();
        }
    }

    pub fn pressed_count_matching(&self, include: impl Fn(&str) -> bool) -> usize {
        self.slots
            .iter()
            .filter(|(key, slot)| slot.is_pressed() && include(key))
            .count()
    }

    #[cfg(test)]
    fn pressed_count(&self) -> usize {
        self.pressed_count_matching(|_| true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &'static str, pressed: bool, self_injected: bool) -> HookEvent {
        HookEvent::Key {
            name,
            vk: 0,
            scan: 0,
            extended: false,
            pressed,
            is_self_injected: self_injected,
            is_injected: self_injected,
            ts_ns: 0,
        }
    }

    fn mouse(button: &'static str, pressed: bool) -> HookEvent {
        HookEvent::MouseClick {
            button,
            pressed,
            x: 0,
            y: 0,
            is_self_injected: false,
            is_injected: false,
            ts_ns: 0,
        }
    }

    fn wheel(delta: i32) -> HookEvent {
        HookEvent::MouseWheel {
            delta,
            raw_delta: delta * 120,
            x: 0,
            y: 0,
            is_self_injected: false,
            is_injected: false,
            ts_ns: 0,
        }
    }

    #[test]
    fn canonical_names_collapse_modifier_sides() {
        assert_eq!(canonical_key("shift_l"), "shift");
        assert_eq!(canonical_key("shift_r"), "shift");
        assert_eq!(canonical_key("ctrl_r"), "ctrl");
        assert_eq!(canonical_key("alt_l"), "alt");
        assert_eq!(canonical_key("cmd"), "win");
        assert_eq!(canonical_key("numpad_enter"), "enter");
        assert_eq!(canonical_key("w"), "w");
        assert_eq!(canonical_key("mouse_left"), "mouse_left");
    }

    #[test]
    fn press_and_release_light_a_cap_then_expire_after_hold() {
        let mut st = OverlayState::new();
        assert!(st.apply(&key("w", true, false), 1_000));
        assert_eq!(st.frame(true).keys, vec!["w".to_string()]);

        assert!(st.apply(&key("w", false, false), 1_050));
        // Still visible during the hold window.
        assert_eq!(st.frame(true).keys, vec!["w".to_string()]);
        assert!(!st.expire(1_100, 90));
        assert_eq!(st.frame(true).keys, vec!["w".to_string()]);
        // Gone once the hold window elapses.
        assert!(st.expire(1_200, 90));
        assert!(st.frame(true).keys.is_empty());
    }

    #[test]
    fn zero_hold_drops_the_key_immediately() {
        let mut st = OverlayState::new();
        st.apply(&key("a", true, false), 10);
        st.apply(&key("a", false, false), 20);
        assert!(st.expire(20, 0));
        assert!(st.frame(true).keys.is_empty());
    }

    #[test]
    fn left_and_right_shift_share_one_cap() {
        let mut st = OverlayState::new();
        st.apply(&key("shift_l", true, false), 10);
        st.apply(&key("shift_r", true, false), 11);
        assert_eq!(st.frame(true).keys, vec!["shift".to_string()]);

        // Releasing one side keeps the cap lit while the other side is still down.
        st.apply(&key("shift_l", false, false), 12);
        assert_eq!(st.frame(true).keys, vec!["shift".to_string()]);
        assert_eq!(st.pressed_count(), 1);

        // Only when both sides are up does the cap go dark (after the hold window).
        st.apply(&key("shift_r", false, false), 13);
        assert_eq!(st.pressed_count(), 0);
        assert!(st.expire(500, 90));
        assert!(st.frame(true).keys.is_empty());
    }

    #[test]
    fn injected_input_is_reported_separately() {
        let mut st = OverlayState::new();
        st.apply(&key("w", true, true), 10);
        st.apply(&mouse("mouse_left", true), 10);
        let frame = st.frame(true);
        assert_eq!(frame.keys, vec!["mouse_left".to_string(), "w".to_string()]);
        assert_eq!(frame.injected, vec!["w".to_string()]);

        assert!(st.frame(false).injected.is_empty());
        assert_eq!(st.frame(true).injected, vec!["w"]);
    }

    #[test]
    fn physical_and_injected_presses_of_the_same_key_release_independently() {
        let mut st = OverlayState::new();
        st.apply(&key("w", true, false), 10);
        st.apply(&key("w", true, true), 11);
        assert!(st.frame(true).injected.is_empty());
        st.apply(&key("w", false, true), 12);
        st.expire(100, 0);
        assert_eq!(st.frame(true).keys, vec!["w"]);

        st.apply(&key("w", true, true), 110);
        st.apply(&key("w", false, false), 111);
        assert_eq!(st.frame(true).injected, vec!["w"]);
        st.apply(&key("w", false, true), 112);
        st.expire(150, 0);
        assert!(st.frame(true).keys.is_empty());
    }

    #[test]
    fn release_without_press_is_not_a_visible_change() {
        let mut st = OverlayState::new();
        assert!(!st.apply(&key("z", false, false), 10));
        assert!(st.frame(true).keys.is_empty());
    }

    #[test]
    fn wheel_pulses_and_expires() {
        let mut st = OverlayState::new();
        assert!(st.apply(&wheel(2), 100));
        assert_eq!(st.frame(true).wheel, 1);
        assert!(st.apply(&wheel(1), 300));
        assert!(!st.expire(500, 90));
        assert_eq!(st.frame(true).wheel, 1);
        assert!(st.expire(520, 90));
        assert_eq!(st.frame(true).wheel, 0);

        st.apply(&wheel(-1), 900);
        assert_eq!(st.frame(true).wheel, -1);
        // A zero-delta wheel event must not disturb the pulse.
        assert!(!st.apply(&wheel(0), 950));
        assert_eq!(st.frame(true).wheel, -1);
    }

    #[test]
    fn revision_only_moves_on_visible_changes() {
        let mut st = OverlayState::new();
        let rev = st.rev();
        st.apply(&key("q", false, false), 1);
        assert_eq!(st.rev(), rev);
        st.apply(&key("q", true, false), 2);
        assert!(st.rev() > rev);
    }

    #[test]
    fn clear_releases_held_keys() {
        let mut st = OverlayState::new();
        st.apply(&key("w", true, false), 5);
        st.apply(&wheel(1), 5);
        st.clear();
        let frame = st.frame(true);
        assert!(frame.keys.is_empty());
        assert_eq!(frame.wheel, 0);
        assert_eq!(st.pressed_count(), 0);
    }
}
