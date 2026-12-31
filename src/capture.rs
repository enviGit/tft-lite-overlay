//! One-shot GDI capture of a screen region. Never touches the game process.

use std::{
    ffi::c_void,
    sync::atomic::{AtomicBool, Ordering},
};

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, HALFTONE,
    MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    MonitorFromWindow, ReleaseDC, SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Dwm::DwmFlush,
        UI::WindowsAndMessaging::{
            FindWindowW, GetForegroundWindow, GetWindowRect, HWND_TOPMOST, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SetWindowDisplayAffinity, SetWindowPos, WDA_EXCLUDEFROMCAPTURE,
            WDA_NONE,
        },
    },
    core::{HSTRING, PCWSTR},
};

use crate::{lang::tr, model::Roi};

pub const WINDOW_TITLE: &str = "TFT Lite Overlay";

/// Set while captures show what is behind the overlay.
static SEE_THROUGH: AtomicBool = AtomicBool::new(false);

/// While this lives, captures show the game behind the overlay; on the screen
/// nothing changes. Only for the time of a scan, or the overlay would also be
/// missing from the player's own screenshots and streams.
pub struct SeeThrough(Option<HWND>);

impl SeeThrough {
    pub fn new() -> Self {
        // SAFETY: the handle is used right away and belongs to this process.
        let window = unsafe {
            overlay()
                .filter(|window| SetWindowDisplayAffinity(*window, WDA_EXCLUDEFROMCAPTURE).is_ok())
        };
        if window.is_some() {
            // It takes effect with the next frames of the desktop.
            for _ in 0..2 {
                // SAFETY: only waits.
                let _ = unsafe { DwmFlush() };
            }
            SEE_THROUGH.store(true, Ordering::Relaxed);
        }
        Self(window)
    }
}

impl Drop for SeeThrough {
    fn drop(&mut self) {
        SEE_THROUGH.store(false, Ordering::Relaxed);
        if let Some(window) = self.0 {
            // SAFETY: fails harmlessly when the window is gone.
            let _ = unsafe { SetWindowDisplayAffinity(window, WDA_NONE) };
        }
    }
}

pub fn overlay() -> Option<HWND> {
    let title = HSTRING::from(WINDOW_TITLE);
    // SAFETY: `title` outlives the call.
    unsafe { FindWindowW(PCWSTR::null(), &title) }.ok()
}

/// Top-down BGRA pixels.
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The monitor that shows the foreground window, normally the game.
pub fn monitor_area() -> Result<RECT, String> {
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
    Ok(info.rcMonitor)
}

/// Whether the top left part of a window there could be seen and dragged. The
/// monitor may have been unplugged since the place was saved.
pub fn on_a_screen([x, y]: [f32; 2]) -> bool {
    let point = POINT {
        x: x as i32 + 60,
        y: y as i32 + 15,
    };
    // SAFETY: a plain query.
    !unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) }.is_invalid()
}

/// Describes 32-bit pixels, row by row from the top.
pub fn bitmap_header(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // negative = top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Captures `roi` of the monitor showing the foreground window (the game),
/// enlarged `scale` times because OCR struggles with small text.
/// The result is kept within `max_side` pixels.
pub fn capture(roi: Roi, scale: u32, max_side: u32) -> Result<Image, String> {
    let area = monitor_area()?;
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
    let mut header = bitmap_header(out_w, out_h);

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
    let mut image = Image {
        width: out_w as u32,
        height: out_h as u32,
        pixels,
    };
    // Older Windows cannot hide the overlay from captures. Without this it
    // would read the names it shows itself.
    if !SEE_THROUGH.load(Ordering::Relaxed)
        && let Some(own) = own_window()
    {
        let column = |at: i32| (at - x) as f32 / w as f32;
        let row = |at: i32| (at - y) as f32 / h as f32;
        image.blank(
            [column(own.left), row(own.top)],
            [column(own.right), row(own.bottom)],
        );
    }
    Ok(image)
}

/// Puts the overlay back above the game, in case another window covered it.
pub fn keep_on_top() {
    if let Some(window) = overlay() {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: the handle is used right away.
        let _ = unsafe { SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
    }
}

fn own_window() -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: `rect` outlives the call.
    unsafe { GetWindowRect(overlay()?, &mut rect) }.ok()?;
    Some(rect)
}

impl Image {
    /// Puts pictures of the same size under each other.
    pub fn stack(pictures: &[Self]) -> Self {
        let width = pictures.first().map_or(0, |picture| picture.width);
        Self {
            width,
            height: pictures.iter().map(|picture| picture.height).sum(),
            pixels: pictures.iter().flat_map(|p| &p.pixels).copied().collect(),
        }
    }

    /// Dark text on white, enlarged, from a part of the image given as
    /// fractions. Coloured text on a busy background becomes readable for OCR.
    pub fn clear_text(&self, area: Roi, scale: u32, padding: u32) -> Self {
        let (width, height) = (self.width as f32, self.height as f32);
        let (left, top) = (area.x * width, area.y * height);
        let wide = ((area.w * width) as u32 * scale).max(1);
        let tall = ((area.h * height) as u32 * scale).max(1);
        let bright = |x: usize, y: usize| {
            let x = x.min(self.width as usize - 1);
            let y = y.min(self.height as usize - 1);
            let at = (y * self.width as usize + x) * 4;
            let [b, g, r] = [0, 1, 2].map(|channel| self.pixels[at + channel]);
            f32::from(b.max(g).max(r))
        };
        let mut light = Vec::with_capacity((wide * tall) as usize);
        for y in 0..tall {
            for x in 0..wide {
                let place =
                    |at: u32, start: f32| (start + (at as f32 + 0.5) / scale as f32 - 0.5).max(0.0);
                let (x, y) = (place(x, left), place(y, top));
                let (column, row) = (x as usize, y as usize);
                let (dx, dy) = (x.fract(), y.fract());
                let upper = bright(column, row) * (1.0 - dx) + bright(column + 1, row) * dx;
                let lower = bright(column, row + 1) * (1.0 - dx) + bright(column + 1, row + 1) * dx;
                light.push(upper * (1.0 - dy) + lower * dy);
            }
        }
        // The darkest fifth counts as the background.
        let mut sorted = light.clone();
        sorted.sort_by(f32::total_cmp);
        let (low, high) = (sorted[sorted.len() / 5], sorted[sorted.len() - 1]);
        let (full_w, full_h) = (wide + 2 * padding, tall + 2 * padding);
        let mut pixels = vec![255; (full_w * full_h * 4) as usize];
        for (index, value) in light.into_iter().enumerate() {
            let (x, y) = (index as u32 % wide + padding, index as u32 / wide + padding);
            let dark = ((value - low) / (high - low + 1.0)).clamp(0.0, 1.0);
            let at = ((y * full_w + x) * 4) as usize;
            pixels[at..at + 3].fill((255.0 * (1.0 - dark)) as u8);
        }
        Self {
            width: full_w,
            height: full_h,
            pixels,
        }
    }

    /// Blackens a rectangle given as fractions of the image size.
    fn blank(&mut self, min: [f32; 2], max: [f32; 2]) {
        let (width, height) = (self.width as usize, self.height as usize);
        let clamp = |at: f32, size: usize| (at.clamp(0.0, 1.0) * size as f32) as usize;
        let (left, right) = (clamp(min[0], width), clamp(max[0], width));
        if left >= right {
            return;
        }
        for y in clamp(min[1], height)..clamp(max[1], height) {
            let row = &mut self.pixels[y * width * 4..][..width * 4];
            row.as_chunks_mut::<4>().0[left..right].fill([0, 0, 0, 255]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blanks_only_the_covered_part() {
        let mut image = Image {
            width: 4,
            height: 2,
            pixels: vec![255; 32],
        };
        image.blank([-1.0, 0.5], [0.5, 9.0]);
        let black: Vec<bool> = image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[0] == 0)
            .collect();
        assert_eq!(
            black,
            [false, false, false, false, true, true, false, false]
        );
        image.blank([2.0, 2.0], [3.0, 3.0]); // off the image
        assert_eq!(image.pixels.iter().filter(|p| **p == 0).count(), 6);
    }

    #[test]
    fn a_place_far_away_is_on_no_screen() {
        assert!(on_a_screen([0.0, 0.0]));
        assert!(!on_a_screen([90_000.0, 90_000.0]));
    }

    #[test]
    fn clear_text_turns_bright_letters_dark() {
        // One purple dot on a dark ground.
        let mut image = Image {
            width: 10,
            height: 10,
            pixels: [20, 10, 15, 255].repeat(100),
        };
        image.pixels[(5 * 10 + 5) * 4..][..3].copy_from_slice(&[220, 60, 200]);
        let clear = image.clear_text(Roi::new(0.0, 0.0, 1.0, 1.0), 3, 4);
        assert_eq!((clear.width, clear.height), (38, 38));
        let at = |x: usize, y: usize| clear.pixels[(y * 38 + x) * 4];
        assert_eq!(at(0, 0), 255);
        assert!(at(6, 6) > 240);
        assert!(at(4 + 16, 4 + 16) < 40);
    }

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
