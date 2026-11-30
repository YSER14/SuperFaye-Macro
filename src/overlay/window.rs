//! Win32 helpers for the overlay window: click-through, work-area anchoring,
//! jump-to-cursor and the drag loop.
//!
//! These functions only touch an `HWND` (integers), so the bridge worker threads
//! can call them without borrowing the event-loop-owned `tao::Window`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, HWND_TOPMOST, IsWindowVisible, SPI_GETWORKAREA, SWP_NOACTIVATE,
    SWP_NOSIZE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowPos, SystemParametersInfoW,
};

use crate::overlay::runtime::OverlayRuntime;

/// Screen furniture to keep the overlay inside the usable desktop area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl WorkArea {
    /// Kept for callers that want to reason about the desktop box (tests, future
    /// multi-monitor anchoring); geometry math below uses the edges directly.
    #[allow(dead_code)]
    pub fn width(self) -> i32 {
        self.right - self.left
    }

    #[allow(dead_code)]
    pub fn height(self) -> i32 {
        self.bottom - self.top
    }
}

/// Primary monitor work area in physical pixels (taskbar excluded).
/// Falls back to the primary screen size when `SPI_GETWORKAREA` fails.
pub fn primary_work_area() -> WorkArea {
    let mut rect = RECT::default();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rect as *mut RECT as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_ok() && rect.right > rect.left && rect.bottom > rect.top {
        return WorkArea {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        };
    }
    WorkArea {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }
}

/// Anchor a box of `width`x`height` (physical px) with logical offsets.
pub fn anchored_position(
    anchor: &str,
    offset_x: i32,
    offset_y: i32,
    width: i32,
    height: i32,
    scale_factor: f64,
) -> (i32, i32) {
    let area = primary_work_area();
    let sf = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    let ox = (offset_x as f64 * sf).round() as i32;
    let oy = (offset_y as f64 * sf).round() as i32;
    match anchor {
        "bottom-right" => (area.right - width - ox, area.bottom - height - oy),
        "top-left" => (area.left + ox, area.top + oy),
        "top-right" => (area.right - width - ox, area.top + oy),
        _ => (area.left + ox, area.bottom - height - oy),
    }
}

pub fn is_visible(hwnd: isize) -> bool {
    hwnd != 0 && unsafe { IsWindowVisible(HWND(hwnd as *mut core::ffi::c_void)).as_bool() }
}

/// Current window rectangle in physical screen coordinates.
pub fn window_rect(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    if hwnd == 0 {
        return None;
    }
    let mut rect = RECT::default();
    let ok = unsafe { GetWindowRect(HWND(hwnd as *mut core::ffi::c_void), &mut rect) };
    ok.ok()
        .map(|_| (rect.left, rect.top, rect.right, rect.bottom))
}

pub fn cursor_position() -> (i32, i32) {
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_ok() {
        (point.x, point.y)
    } else {
        (0, 0)
    }
}

fn left_button_down() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 }
}

fn move_window_to(hwnd: isize, x: i32, y: i32) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let _ = SetWindowPos(
            HWND(hwnd as *mut core::ffi::c_void),
            Some(HWND_TOPMOST),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Keep a box of `width`x`height` at least partially reachable inside the work area.
pub fn clamp_to_work_area(x: i32, y: i32, width: i32, height: i32) -> (i32, i32) {
    let area = primary_work_area();
    // Always leave a sliver of the overlay grabable, never push it fully off-screen.
    let min_visible_x = (width / 2).min(120);
    let min_visible_y = (height / 2).min(80);
    let max_x = area.right - min_visible_x;
    let max_y = area.bottom - min_visible_y;
    let min_x = area.left - (width - min_visible_x);
    let min_y = area.top - (height - min_visible_y);
    (
        x.clamp(min_x.min(max_x), max_x),
        y.clamp(min_y.min(max_y), max_y),
    )
}

/// Move the overlay under the mouse pointer and remember that position.
pub fn jump_to_cursor(runtime: &Arc<OverlayRuntime>) -> Result<(), String> {
    let hwnd = runtime.hwnd();
    let Some((left, top, right, bottom)) = window_rect(hwnd) else {
        return Err("浮层窗口尚未就绪".to_string());
    };
    let (cx, cy) = cursor_position();
    let width = (right - left).max(0);
    let height = (bottom - top).max(0);
    let (x, y) = clamp_to_work_area(cx - width / 2, cy - height / 2, width, height);
    runtime.update_settings(&serde_json::json!({
        "pos_x": x,
        "pos_y": y,
    }))?;
    Ok(())
}

/// Arm an interactive drag: the overlay stops being click-through, waits for the
/// user to press the left button inside it, then follows the cursor until release.
///
/// Runs on a worker thread; each arm has its own token so a cancelled worker
/// cannot finish a subsequently armed drag.
pub fn begin_move_drag(runtime: Arc<OverlayRuntime>) -> Result<(), String> {
    let hwnd = runtime.hwnd();
    if hwnd == 0 {
        return Err("浮层窗口尚未就绪".to_string());
    }
    let Some(drag) = runtime.start_drag()? else {
        return Ok(());
    };

    std::thread::spawn(move || {
        let armed_at = Instant::now();
        let mut grab: Option<(i32, i32, i32, i32)> = None;
        loop {
            if !runtime.is_current_drag(drag) || runtime.hwnd() != hwnd {
                break;
            }
            // Give up after a minute of no interaction so the window never stays
            // permanently interactive (and keeps swallowing clicks).
            if grab.is_none() && armed_at.elapsed() > Duration::from_secs(60) {
                break;
            }
            let Some((left, top, right, bottom)) = window_rect(hwnd) else {
                break;
            };
            let (cx, cy) = cursor_position();

            match grab {
                None => {
                    let inside = cx >= left && cx < right && cy >= top && cy < bottom;
                    if inside && left_button_down() {
                        grab = Some((left, top, cx, cy));
                    } else {
                        std::thread::sleep(Duration::from_millis(12));
                    }
                }
                Some((win_x, win_y, grab_x, grab_y)) => {
                    let dx = cx - grab_x;
                    let dy = cy - grab_y;
                    move_window_to(hwnd, win_x + dx, win_y + dy);
                    if !left_button_down() {
                        let (final_left, final_top, _, _) =
                            window_rect(hwnd).unwrap_or((win_x + dx, win_y + dy, 0, 0));
                        runtime.finish_drag(drag, Some((final_left, final_top)));
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(8));
                }
            }
        }
        runtime.finish_drag(drag, None);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_stay_inside_the_work_area() {
        let area = primary_work_area();
        assert!(area.width() > 0 && area.height() > 0);
        for anchor in ["bottom-left", "bottom-right", "top-left", "top-right"] {
            let (x, y) = anchored_position(anchor, 40, 40, 400, 200, 1.0);
            assert!(x >= area.left, "{anchor} left edge escaped: {x}");
            assert!(y >= area.top, "{anchor} top edge escaped: {y}");
            assert!(x + 400 <= area.right, "{anchor} overflows right edge");
            assert!(y + 200 <= area.bottom, "{anchor} overflows bottom edge");
        }
    }

    #[test]
    fn scale_factor_scales_logical_offsets() {
        let (x1, _) = anchored_position("top-left", 40, 40, 100, 100, 1.0);
        let (x2, _) = anchored_position("top-left", 40, 40, 100, 100, 2.0);
        assert_eq!(x2 - x1, 40);
    }

    #[test]
    fn missing_window_is_not_visible() {
        assert!(!is_visible(0));
        assert!(window_rect(0).is_none());
    }

    #[test]
    fn clamped_jump_keeps_part_of_the_overlay_on_screen() {
        let area = primary_work_area();
        let (w, h) = (600, 400);
        let (x, y) = clamp_to_work_area(area.left - 5000, area.top - 5000, w, h);
        assert!(x + w > area.left, "left edge must stay reachable");
        assert!(y + h > area.top, "top edge must stay reachable");
        let (x2, y2) = clamp_to_work_area(area.right + 5000, area.bottom + 5000, w, h);
        assert!(x2 < area.right, "right edge must stay reachable");
        assert!(y2 < area.bottom, "bottom edge must stay reachable");
        // A position already inside is returned untouched.
        let (x3, y3) = clamp_to_work_area(area.left + 50, area.top + 40, w, h);
        assert_eq!((x3, y3), (area.left + 50, area.top + 40));
    }
}
