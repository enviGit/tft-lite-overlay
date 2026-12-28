//! Draws the scan regions on the screen for a few seconds, over everything and
//! without catching clicks, to check whether they hit what they should.

use std::{
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, RECT},
        Graphics::Gdi::{
            CreateSolidBrush, DeleteObject, FillRect, GetDC, HDC, ReleaseDC, SetBkMode,
            SetTextColor, TRANSPARENT, TextOutW,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, LWA_COLORKEY, MSG, PM_REMOVE,
            PeekMessageW, SW_SHOWNOACTIVATE, SetLayeredWindowAttributes, ShowWindow, WINDOW_STYLE,
            WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
            WS_POPUP,
        },
    },
    core::w,
};

use crate::{capture::monitor_area, model::Roi};

const SHOWN_FOR: Duration = Duration::from_secs(6);
const THICKNESS: i32 = 3;
/// Everything painted in this colour is see-through.
const CLEAR: COLORREF = COLORREF(0);
/// Blue, green, red; one per region.
const COLORS: [u32; 5] = [0x0068_B2D6, 0x00D8_C856, 0x006C_D86C, 0x00FF_82C4, 0x00FF_FFFF];

#[derive(Default)]
struct State {
    frames: Vec<(&'static str, Roi)>,
    until: Option<Instant>,
    running: bool,
}

/// Uses no window and no thread until something is shown.
#[derive(Clone, Default)]
pub struct Preview(Arc<Mutex<State>>);

impl Preview {
    /// Shows the regions, or moves those already on the screen.
    pub fn show(&self, frames: Vec<(&'static str, Roi)>) {
        let mut state = self.lock();
        state.frames = frames;
        state.until = Some(Instant::now() + SHOWN_FOR);
        if state.running {
            return;
        }
        let preview = self.clone();
        let started = thread::Builder::new()
            .name("preview".into())
            .spawn(move || {
                if !preview.run() {
                    preview.lock().running = false;
                }
            });
        state.running = started.is_ok();
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Returns false when there was no window to draw in.
    fn run(&self) -> bool {
        let Ok(area) = monitor_area() else {
            return false;
        };
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let style = WS_EX_LAYERED
            | WS_EX_TRANSPARENT
            | WS_EX_TOPMOST
            | WS_EX_NOACTIVATE
            | WS_EX_TOOLWINDOW;
        // The system's own window class is enough; 4 is SS_BLACKRECT.
        let kind = WS_POPUP | WINDOW_STYLE(4);
        // SAFETY: plain calls; the window is destroyed on this thread below.
        let window = unsafe {
            CreateWindowExW(
                style,
                w!("STATIC"),
                w!("TFT Lite Overlay regions"),
                kind,
                area.left,
                area.top,
                width,
                height,
                None,
                None,
                None,
                None,
            )
        };
        let Ok(window) = window else {
            return false;
        };
        // SAFETY: `window` is valid and belongs to this thread.
        unsafe {
            let _ = SetLayeredWindowAttributes(window, CLEAR, 0, LWA_COLORKEY);
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        let mut drawn = Vec::new();
        loop {
            pump(window);
            let frames = {
                let mut state = self.lock();
                if state.until.is_none_or(|until| Instant::now() >= until) {
                    // Under the lock, so the next call starts a new thread.
                    state.running = false;
                    break;
                }
                state.frames.clone()
            };
            if frames != drawn {
                draw(window, &frames, width, height);
                drawn = frames;
            }
            thread::sleep(Duration::from_millis(50));
        }
        // SAFETY: created above by this thread.
        let _ = unsafe { DestroyWindow(window) };
        true
    }
}

/// Without this Windows would take the window for a hung one.
fn pump(window: HWND) {
    let mut message = MSG::default();
    // SAFETY: `message` is valid and writable; the window is of this thread.
    unsafe {
        while PeekMessageW(&mut message, Some(window), 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

fn draw(window: HWND, frames: &[(&'static str, Roi)], width: i32, height: i32) {
    // SAFETY: the context is released and every brush deleted.
    unsafe {
        let dc = GetDC(Some(window));
        fill(dc, [0, 0, width, height], CLEAR);
        SetBkMode(dc, TRANSPARENT);
        for ((name, roi), color) in frames.iter().zip(COLORS) {
            let color = COLORREF(color);
            let at = |part: f32, whole: i32| (part * whole as f32) as i32;
            let (left, top) = (at(roi.x, width), at(roi.y, height));
            let (right, bottom) = (at(roi.x + roi.w, width), at(roi.y + roi.h, height));
            for side in [
                [left, top, right, top + THICKNESS],
                [left, bottom - THICKNESS, right, bottom],
                [left, top, left + THICKNESS, bottom],
                [right - THICKNESS, top, right, bottom],
            ] {
                fill(dc, side, color);
            }
            SetTextColor(dc, color);
            let text: Vec<u16> = name.encode_utf16().collect();
            let _ = TextOutW(dc, left + 8, top + 6, &text);
        }
        ReleaseDC(Some(window), dc);
    }
}

/// `area` is left, top, right, bottom.
fn fill(dc: HDC, area: [i32; 4], color: COLORREF) {
    let [left, top, right, bottom] = area;
    let rect = RECT {
        left,
        top,
        right,
        bottom,
    };
    // SAFETY: `rect` outlives the call and the brush is deleted.
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, &rect, brush);
        let _ = DeleteObject(brush.into());
    }
}
