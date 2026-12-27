//! One-shot GDI capture of a screen region. Never touches the game process.

use std::ffi::c_void;

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, HALFTONE,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow, ReleaseDC, SRCCOPY, SelectObject,
    SetStretchBltMode, StretchBlt,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::{lang::tr, model::Roi};

/// Top-down BGRA pixels.
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Captures `roi` of the monitor showing the foreground window (the game),
/// enlarged `scale` times because OCR struggles with small text.
/// The result is kept within `max_side` pixels.
pub fn capture(roi: Roi, scale: u32, max_side: u32) -> Result<Image, String> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: plain queries; `info` outlives the call and has cbSize set.
    let found = unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut info).as_bool()
    };
    if !found {
        return Err(tr("nie znaleziono monitora", "no monitor found").into());
    }
    let area = info.rcMonitor;
    let (screen_w, screen_h) = (
        (area.right - area.left) as f32,
        (area.bottom - area.top) as f32,
    );
    let x = area.left + (roi.x * screen_w) as i32;
    let y = area.top + (roi.y * screen_h) as i32;
    let w = ((roi.w * screen_w) as i32).max(1);
    let h = ((roi.h * screen_h) as i32).max(1);

    let fit = (max_side as f32 / w.max(h) as f32).min(scale as f32);
    let out_w = ((w as f32 * fit) as i32).max(1);
    let out_h = ((h as f32 * fit) as i32).max(1);

    let mut pixels = vec![0u8; out_w as usize * out_h as usize * 4];
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: out_w,
            biHeight: -out_h, // negative = top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    // SAFETY: every handle is released below on all paths, and `pixels` holds
    // exactly out_w * out_h 32-bit pixels, as described by `header`.
    let (copied, lines) = unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, out_w, out_h);
        let previous = SelectObject(memory, bitmap.into());
        SetStretchBltMode(memory, HALFTONE);
        let copied = StretchBlt(
            memory,
            0,
            0,
            out_w,
            out_h,
            Some(screen),
            x,
            y,
            w,
            h,
            SRCCOPY,
        )
        .as_bool();
        SelectObject(memory, previous);
        let lines = GetDIBits(
            memory,
            bitmap,
            0,
            out_h as u32,
            Some(pixels.as_mut_ptr().cast::<c_void>()),
            &mut header,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        (copied, lines)
    };
    if !copied || lines != out_h {
        return Err(tr(
            "Windows nie zwrócił obrazu ekranu",
            "Windows returned no screen image",
        )
        .into());
    }
    // GDI leaves alpha at 0; OCR expects opaque pixels.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    Ok(Image {
        width: out_w as u32,
        height: out_h as u32,
        pixels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_and_respects_the_size_limit() {
        let roi = Roi::new(0.25, 0.25, 0.5, 0.25);
        let image = capture(roi, 2, 300).unwrap();
        assert!(image.width <= 300 && image.width > image.height);
        assert_eq!(
            image.pixels.len(),
            (image.width * image.height * 4) as usize
        );
        assert!(image.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }
}
