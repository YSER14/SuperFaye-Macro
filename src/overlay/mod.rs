//! Key/mouse overlay ("键鼠浮层") for SuperFaye Launcher.
//!
//! The overlay shows which keys and mouse buttons are currently down, so a
//! recorded run or a streamed game session is readable at a glance. It reuses the
//! existing global hook hub instead of polling the keyboard a second time.
//!
//! * [`settings`] — persisted configuration (`webui_overlay.json`)
//! * [`state`] — pressed-slot table fed by hook events
//! * [`runtime`] — subscription management and frame pumping
//! * [`window`] — Win32 click-through / anchoring / drag helpers

pub mod runtime;
pub mod settings;
pub mod state;
pub mod window;
