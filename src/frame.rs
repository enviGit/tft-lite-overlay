//! Lets the overlay draw on its whole window.
//!
//! For a window without decorations winit moves the drawn area down by one
//! pixel: the top row stays black and the bottom row is cut off.

use std::sync::OnceLock;

use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, GWLP_WNDPROC, IsZoomed, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WM_NCCALCSIZE,
        WNDPROC,
    },
};

/// Window procedure of winit, which still handles everything else.
static ORIGINAL: OnceLock<isize> = OnceLock::new();

/// Call it once, from the thread that owns the window.
pub fn fill(window: HWND) {
    if ORIGINAL.get().is_some() {
        return;
    }
    let ours = procedure as *const () as isize;
    // SAFETY: the window belongs to this thread, so no message can arrive
    // before the original procedure is stored.
    let original = unsafe { SetWindowLongPtrW(window, GWLP_WNDPROC, ours) };
    if original == 0 {
        return;
    }
    let _ = ORIGINAL.set(original);
    let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    // Makes Windows ask for the drawn area again.
    let _ = unsafe { SetWindowPos(window, None, 0, 0, 0, 0, flags) };
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Zero with the rectangle untouched: the drawn area is the whole window.
    if message == WM_NCCALCSIZE && wparam.0 != 0 && !unsafe { IsZoomed(window) }.as_bool() {
        return LRESULT(0);
    }
    match ORIGINAL.get() {
        Some(&original) => {
            // SAFETY: this is the value that Windows gave for the procedure.
            let original = unsafe { std::mem::transmute::<isize, WNDPROC>(original) };
            unsafe { CallWindowProcW(original, window, message, wparam, lparam) }
        }
        None => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
