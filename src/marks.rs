//! Drawings on top of the game: where the champions of the plan stand, and the
//! grades of the offered augments. A picture is painted once into a window that
//! lets every click through; there is no window while nothing is shown.
//! Everything here is known before the game. Nothing reacts to what happens
//! on the board.

use std::{collections::HashSet, ffi::c_void, path::PathBuf};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, RECT, SIZE},
        Graphics::Gdi::{
            AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BLENDFUNCTION, CLIP_DEFAULT_PRECIS,
            CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS,
            DeleteDC, DeleteObject, FW_SEMIBOLD, GdiFlush, GetTextExtentPoint32W, HBITMAP, HDC,
            HGDIOBJ, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
            TextOutW,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, KillTimer, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SetTimer, SetWindowPos, ShowWindow, ULW_ALPHA,
            UpdateLayeredWindow, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
            WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::w,
};

use crate::{
    capture::{bitmap_header, monitor_area, overlay},
    icons::{CELL, Pack},
};

/// As long as a planning phase; a note goes sooner.
const BOARD_MS: u32 = 30_000;
const NOTE_MS: u32 = 4_000;

/// From hexes to the screen, measured on the grid that the game shows while a
/// champion is dragged. The camera never moves on the player's own board.
/// Columns: across, down, constant; the result is a part of the screen height
/// and of the width of a 16:9 screen of that height.
const CAMERA: [[f32; 3]; 3] = [
    [0.034_482, -0.010_837, 0.292_788],
    [0.000_016, 0.032_748, 0.414_232],
    [0.000_001, -0.021_803, 1.0],
];
/// Hexes are drawn a little smaller, so that neighbours do not touch.
const HEX: f32 = 0.93;
/// Width of a front hex at a height of 1080, which the sizes below refer to.
const HEX_WIDTH: f32 = 114.7;

/// Centres of the three augment cards.
const CARDS: [f32; 3] = [0.2757, 0.5, 0.7236];
/// Between the cards and their reroll buttons, below the scanned region.
const GRADES_AT: f32 = 0.769;
const GRADE_HEIGHT: f32 = 0.030;

type Color = [u8; 3];
const DARK: Color = [12, 16, 26];
const WHITE: Color = [240, 238, 230];
const GOLD: Color = [214, 178, 104];

/// One champion on its hex.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub row: usize,
    pub col: usize,
    pub color: Color,
    /// Stands in for a missing icon.
    pub name: String,
    pub id: Option<String>,
    pub items: Vec<String>,
    pub stars: u8,
}

/// The grade of one card and what else there is to say about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Grade {
    pub text: String,
    pub color: Color,
    pub note: Option<String>,
    /// The one to take.
    pub best: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Drawing {
    Board {
        caption: String,
        /// Without any, the caption is a note.
        units: Vec<Placed>,
        /// Where the icons are kept.
        icons: Option<PathBuf>,
    },
    Grades([Option<Grade>; 3]),
}

// ------------------------------------------------------------------- window

/// Belongs to the thread that made it, like every window.
#[derive(Default)]
pub struct Marks {
    window: Option<HWND>,
    /// The board is on show, not the grades.
    board: bool,
    timer: usize,
    /// The monitor with the game, as of the last hotkey.
    area: Option<RECT>,
}

impl Marks {
    /// Remembers the monitor of the window in front. Called when a hotkey is
    /// pressed; a click on the overlay would find the overlay's own monitor.
    pub fn aim(&mut self) {
        self.area = monitor_area().ok().or(self.area);
    }

    pub fn has_board(&self) -> bool {
        self.window.is_some() && self.board
    }

    pub fn draw(&mut self, drawing: &Drawing) {
        self.clear();
        let Some(area) = self.area.or_else(|| monitor_area().ok()) else {
            return;
        };
        let size = [area.right - area.left, area.bottom - area.top];
        let Some(canvas) = compose(drawing, size) else {
            return;
        };
        let Some(window) = open_window() else {
            return;
        };
        self.window = Some(window);
        if !upload(window, &canvas, area) {
            self.clear();
            return;
        }
        show(window, true);
        self.board = false;
        if let Drawing::Board { units, .. } = drawing {
            self.board = true;
            let time = if units.is_empty() { NOTE_MS } else { BOARD_MS };
            // SAFETY: no window and no callback; WM_TIMER lands in this queue.
            self.timer = unsafe { SetTimer(None, 0, time, None) };
        }
    }

    /// Hides the grades while the cards are out of sight.
    pub fn show_grades(&self, visible: bool) {
        if let Some(window) = self.window.filter(|_| !self.board) {
            show(window, visible);
        }
    }

    /// Whether this timer was the one for the board, which is gone then.
    pub fn time_is_up(&mut self, timer: usize) -> bool {
        let mine = self.timer != 0 && timer == self.timer;
        if mine {
            self.clear();
        }
        mine
    }

    pub fn clear_grades(&mut self) {
        if !self.board {
            self.clear();
        }
    }

    pub fn clear(&mut self) {
        if self.timer != 0 {
            // SAFETY: the timer was created by this thread.
            let _ = unsafe { KillTimer(None, self.timer) };
            self.timer = 0;
        }
        if let Some(window) = self.window.take() {
            // SAFETY: created by this thread.
            let _ = unsafe { DestroyWindow(window) };
        }
        self.board = false;
    }
}

fn open_window() -> Option<HWND> {
    let style =
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    // SAFETY: plain call; the system's own window class is enough.
    unsafe {
        CreateWindowExW(
            style,
            w!("STATIC"),
            w!("TFT Lite Overlay marks"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )
    }
    .ok()
}

fn show(window: HWND, visible: bool) {
    let how = if visible { SW_SHOWNOACTIVATE } else { SW_HIDE };
    // SAFETY: `window` belongs to this thread; the other one is only a place
    // in the order, right behind the overlay.
    unsafe {
        let _ = ShowWindow(window, how);
        if let Some(overlay) = overlay().filter(|_| visible) {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            let _ = SetWindowPos(window, Some(overlay), 0, 0, 0, 0, flags);
        }
    }
}

fn upload(window: HWND, canvas: &Canvas, area: RECT) -> bool {
    let size = SIZE {
        cx: canvas.width as i32,
        cy: canvas.height as i32,
    };
    let Some(mut bitmap) = Bitmap::new(size) else {
        return false;
    };
    bitmap.pixels().copy_from_slice(&canvas.pixels);
    let place = POINT {
        x: area.left + canvas.left,
        y: area.top + canvas.top,
    };
    let source = POINT::default();
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    // SAFETY: every pointer outlives the call; Windows copies the picture.
    unsafe {
        UpdateLayeredWindow(
            window,
            None,
            Some(&place),
            Some(&size),
            Some(bitmap.dc),
            Some(&source),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
    }
    .is_ok()
}

/// A picture that GDI can draw into, with its pixels in reach.
struct Bitmap {
    dc: HDC,
    handle: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
    bytes: usize,
}

impl Bitmap {
    fn new(size: SIZE) -> Option<Self> {
        if size.cx <= 0 || size.cy <= 0 {
            return None;
        }
        let header = bitmap_header(size.cx, size.cy);
        let mut bits: *mut c_void = std::ptr::null_mut();
        // SAFETY: `header` and `bits` outlive the calls; released in drop.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let handle = CreateDIBSection(Some(dc), &header, DIB_RGB_COLORS, &mut bits, None, 0);
            let Ok(handle) = handle else {
                let _ = DeleteDC(dc);
                return None;
            };
            Some(Self {
                dc,
                handle,
                previous: SelectObject(dc, handle.into()),
                bits: bits.cast(),
                bytes: size.cx as usize * size.cy as usize * 4,
            })
        }
    }

    fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: the section holds this many bytes until it is deleted, and
        // GdiFlush makes sure that nothing is still being drawn.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.bytes)
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: all of them were created in `new`.
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.handle.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

// ------------------------------------------------------------------ geometry

/// Turns parts of the screen into pixels. Other shapes than 16:9 show more at
/// the sides, so everything keeps its distance from the middle.
struct Screen {
    middle: f32,
    height: f32,
}

impl Screen {
    fn new([width, height]: [i32; 2]) -> Self {
        Self {
            middle: width as f32 / 2.0,
            height: height as f32,
        }
    }

    fn at(&self, x: f32, y: f32) -> [f32; 2] {
        let wide = self.height * 16.0 / 9.0;
        [self.middle + (x - 0.5) * wide, y * self.height]
    }

    /// A point of the board. The unit is the radius of a hex, counted from the
    /// centre of the front left one.
    fn board(&self, x: f32, y: f32) -> [f32; 2] {
        let [across, down, depth] = CAMERA.map(|row| row[0] * x + row[1] * y + row[2]);
        self.at(across / depth, down / depth)
    }

    fn hex(&self, row: usize, col: usize) -> [[f32; 2]; 6] {
        let (x, y) = hex_center(row, col);
        std::array::from_fn(|corner| {
            let angle = std::f32::consts::FRAC_PI_3 * (corner as f32 + 0.5);
            self.board(x + HEX * angle.cos(), y + HEX * angle.sin())
        })
    }
}

fn hex_center(row: usize, col: usize) -> (f32, f32) {
    let shift = if row % 2 == 1 { 0.5 } else { 0.0 };
    (3_f32.sqrt() * (col as f32 + shift), 1.5 * row as f32)
}

// ------------------------------------------------------------------- painting

fn compose(drawing: &Drawing, size: [i32; 2]) -> Option<Canvas> {
    let screen = Screen::new(size);
    match drawing {
        Drawing::Board {
            caption,
            units,
            icons,
        } => {
            let ids = units
                .iter()
                .flat_map(|unit| unit.id.iter().chain(&unit.items));
            let ids: HashSet<&str> = ids.map(String::as_str).collect();
            let icons = icons.as_ref().map(|dir| Pack::pick(dir, &ids));
            let icons = icons.unwrap_or_default();
            let [left, top] = screen.at(0.235, 0.325);
            let [right, bottom] = screen.at(0.75, 0.68);
            let mut canvas = Canvas::new([left, top, right, bottom]);
            for unit in units {
                paint_unit(&mut canvas, &screen, unit, &icons);
            }
            let middle = screen.board(3_f32.sqrt() * 3.25, -1.5);
            let scale = screen.height / 1080.0;
            canvas.label(
                middle,
                34.0 * scale,
                None,
                Some((caption.as_str(), WHITE)),
                false,
            );
            Some(canvas)
        }
        Drawing::Grades(grades) => {
            if grades.iter().all(Option::is_none) {
                return None;
            }
            let half = GRADE_HEIGHT / 2.0 + 0.002;
            let [left, top] = screen.at(0.15, GRADES_AT - half);
            let [right, bottom] = screen.at(0.85, GRADES_AT + half);
            let mut canvas = Canvas::new([left, top, right, bottom]);
            for (x, grade) in CARDS.into_iter().zip(grades) {
                let Some(grade) = grade else {
                    continue;
                };
                let color = if grade.best { GOLD } else { WHITE };
                canvas.label(
                    screen.at(x, GRADES_AT),
                    GRADE_HEIGHT * screen.height,
                    Some((grade.text.as_str(), grade.color)),
                    grade.note.as_deref().map(|note| (note, color)),
                    grade.best,
                );
            }
            Some(canvas)
        }
    }
}

fn paint_unit(
    canvas: &mut Canvas,
    screen: &Screen,
    unit: &Placed,
    icons: &std::collections::HashMap<String, Vec<u8>>,
) {
    let hex = screen.hex(unit.row, unit.col);
    let (x, y) = hex_center(unit.row, unit.col);
    let [x, y] = screen.board(x, y);
    // Hexes near the player look larger.
    let width = hex[0][0].max(hex[5][0]) - hex[2][0].min(hex[3][0]);
    let scale = width / HEX / HEX_WIDTH;

    canvas.polygon(&hex, DARK, 0.62, None);
    canvas.polygon(&hex, unit.color, 0.95, Some(3.0 * scale));
    let (center, radius) = ([x, y - 6.0 * scale], 25.0 * scale);
    let icon = unit.id.as_ref().and_then(|id| icons.get(id));
    match icon {
        Some(icon) => canvas.icon(center, radius * 2.0, icon, radius),
        None => {
            let short: String = unit.name.chars().take(7).collect();
            canvas.text(center, 0.5, 17.0 * scale, &short, WHITE);
        }
    }
    canvas.ring(center, radius + scale, unit.color, 2.0 * scale);
    let size = 20.0 * scale;
    let middle = (unit.items.len() as f32 - 1.0) / 2.0;
    for (slot, item) in unit.items.iter().enumerate() {
        let at = [
            x + (slot as f32 - middle) * (size + 2.0 * scale),
            y + 26.0 * scale,
        ];
        if let Some(icon) = icons.get(item) {
            canvas.icon(at, size, icon, 4.0 * scale);
        }
    }
    let middle = (f32::from(unit.stars) - 1.0) / 2.0;
    for star in 0..unit.stars {
        let at = [
            x + (f32::from(star) - middle) * 11.0 * scale,
            y - 35.0 * scale,
        ];
        canvas.disc(at, 5.0 * scale, DARK);
        canvas.disc(at, 3.6 * scale, GOLD);
    }
}

/// Premultiplied BGRA, the form that Windows blends over the screen. Shapes
/// are given in pixels of the monitor.
struct Canvas {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    fn new([left, top, right, bottom]: [f32; 4]) -> Self {
        let (left, top) = (left.floor() as i32, top.floor() as i32);
        let width = (right.ceil() as i32 - left).max(1) as usize;
        let height = (bottom.ceil() as i32 - top).max(1) as usize;
        Self {
            left,
            top,
            width,
            height,
            pixels: vec![0; width * height * 4],
        }
    }

    fn blend(&mut self, column: usize, row: usize, color: Color, alpha: f32) {
        let start = (row * self.width + column) * 4;
        let [red, green, blue] = color;
        let source = [blue, green, red, 255];
        for (under, over) in self.pixels[start..start + 4].iter_mut().zip(source) {
            *under = (f32::from(over) * alpha + f32::from(*under) * (1.0 - alpha)).round() as u8;
        }
    }

    /// Calls `pixel` for each pixel around a shape, with its centre, and mixes
    /// in what it returns.
    fn paint(&mut self, around: [f32; 4], pixel: impl Fn(f32, f32) -> Option<(Color, f32)>) {
        let [left, top, right, bottom] = around;
        let clip = |value: f32, start: i32, size: usize| {
            (value as i32 - start).clamp(0, size as i32) as usize
        };
        let columns =
            clip(left - 1.0, self.left, self.width)..clip(right + 2.0, self.left, self.width);
        for row in clip(top - 1.0, self.top, self.height)..clip(bottom + 2.0, self.top, self.height)
        {
            let y = self.top as f32 + row as f32 + 0.5;
            for column in columns.clone() {
                let x = self.left as f32 + column as f32 + 0.5;
                if let Some((color, alpha)) = pixel(x, y).filter(|(_, alpha)| *alpha > 0.0) {
                    self.blend(column, row, color, alpha);
                }
            }
        }
    }

    /// Fills a convex shape, or draws a line of some width along its inside.
    fn polygon(&mut self, points: &[[f32; 2]], color: Color, alpha: f32, line: Option<f32>) {
        let distance = |x: f32, y: f32| {
            let next = points.iter().cycle().skip(1);
            points.iter().zip(next).fold(f32::MIN, |far, (from, to)| {
                let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
                let out = (dy * (x - from[0]) - dx * (y - from[1])) / dx.hypot(dy);
                far.max(out)
            })
        };
        let ends = |axis: usize| {
            let values = points.iter().map(|point| point[axis]);
            values.fold((f32::MAX, f32::MIN), |(low, high), v| {
                (low.min(v), high.max(v))
            })
        };
        let ((left, right), (top, bottom)) = (ends(0), ends(1));
        self.paint([left, top, right, bottom], |x, y| {
            let cover = cover(outline(distance(x, y), line));
            Some((color, cover * alpha))
        });
    }

    fn disc(&mut self, center: [f32; 2], radius: f32, color: Color) {
        self.paint(square(center, radius), |x, y| {
            let away = (x - center[0]).hypot(y - center[1]) - radius;
            Some((color, cover(away)))
        });
    }

    fn ring(&mut self, center: [f32; 2], radius: f32, color: Color, line: f32) {
        self.paint(square(center, radius), |x, y| {
            let away = (x - center[0]).hypot(y - center[1]) - radius;
            Some((color, cover(outline(away, Some(line)))))
        });
    }

    fn rounded(
        &mut self,
        rect: [f32; 4],
        radius: f32,
        color: Color,
        alpha: f32,
        line: Option<f32>,
    ) {
        self.paint(rect, |x, y| {
            let away = rounded_distance(rect, radius, x, y);
            Some((color, cover(outline(away, line)) * alpha))
        });
    }

    /// An icon of the pack, smoothly scaled, with rounded corners.
    fn icon(&mut self, center: [f32; 2], size: f32, pixels: &[u8], radius: f32) {
        let rect = square(center, size / 2.0);
        self.paint(rect, |x, y| {
            let part = |value: f32, start: f32| {
                let at = (value - start) / size * CELL as f32 - 0.5;
                at.clamp(0.0, CELL as f32 - 1.0)
            };
            let (u, v) = (part(x, rect[0]), part(y, rect[1]));
            let (column, row) = (u as usize, v as usize);
            let (right, down) = (u.fract(), v.fract());
            let sample = |column: usize, row: usize, channel: usize| {
                let (column, row) = (column.min(CELL - 1), row.min(CELL - 1));
                f32::from(pixels[(row * CELL + column) * 4 + channel])
            };
            let mixed: [f32; 4] = std::array::from_fn(|channel| {
                let top = sample(column, row, channel) * (1.0 - right)
                    + sample(column + 1, row, channel) * right;
                let bottom = sample(column, row + 1, channel) * (1.0 - right)
                    + sample(column + 1, row + 1, channel) * right;
                top * (1.0 - down) + bottom * down
            });
            let cover = cover(rounded_distance(rect, radius, x, y));
            let [red, green, blue, alpha] = mixed;
            Some(([red as u8, green as u8, blue as u8], alpha / 255.0 * cover))
        });
    }

    /// `anchor` is the part of the text left of the given point.
    fn text(&mut self, at: [f32; 2], anchor: f32, size: f32, text: &str, color: Color) {
        let Some(mask) = Mask::new(text, size) else {
            return;
        };
        // Whole pixels, or the letters get blurred.
        let left = (at[0] - mask.width as f32 * anchor).round();
        let top = (at[1] - mask.height as f32 / 2.0).round();
        let (right, bottom) = (left + mask.width as f32, top + mask.height as f32);
        self.paint([left, top, right, bottom], |x, y| {
            if x < left || y < top || x >= right || y >= bottom {
                return None;
            }
            let (column, row) = ((x - left) as usize, (y - top) as usize);
            let cover = *mask.cover.get(row * mask.width + column)?;
            Some((color, f32::from(cover) / 255.0))
        });
    }

    /// A dark capsule with a grade, a text, or both.
    fn label(
        &mut self,
        center: [f32; 2],
        height: f32,
        grade: Option<(&str, Color)>,
        text: Option<(&str, Color)>,
        framed: bool,
    ) {
        let size = height * 0.56;
        let gap = height * 0.32;
        let text_width = text.map_or(0.0, |(text, _)| {
            Mask::new(text, size).map_or(0.0, |mask| mask.width as f32) + gap * 2.0
        });
        let grade_width = if grade.is_some() { height * 1.3 } else { 0.0 };
        let width = (text_width + grade_width).max(height);
        let (left, top) = (center[0] - width / 2.0, center[1] - height / 2.0);
        let rect = [left, top, left + width, top + height];
        let radius = height * 0.3;
        self.rounded(rect, radius, DARK, 0.88, None);
        if let Some((grade, color)) = grade {
            let rect = [left, top, left + grade_width, top + height];
            self.rounded(rect, radius, color, 1.0, None);
            let middle = [left + grade_width / 2.0, center[1]];
            self.text(middle, 0.5, height * 0.74, grade, DARK);
        }
        if let Some((text, color)) = text {
            self.text(
                [left + grade_width + gap, center[1]],
                0.0,
                size,
                text,
                color,
            );
        }
        if framed {
            self.rounded(rect, radius, GOLD, 1.0, Some(height * 0.07));
        }
    }
}

/// How much of a pixel is inside, from the distance to the edge.
fn cover(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

/// Keeps only a line of this width inside the edge.
fn outline(distance: f32, line: Option<f32>) -> f32 {
    line.map_or(distance, |width| {
        (distance + width / 2.0).abs() - width / 2.0
    })
}

fn square([x, y]: [f32; 2], half: f32) -> [f32; 4] {
    [x - half, y - half, x + half, y + half]
}

fn rounded_distance([left, top, right, bottom]: [f32; 4], radius: f32, x: f32, y: f32) -> f32 {
    let across = (x - (left + right) / 2.0).abs() - (right - left) / 2.0 + radius;
    let down = (y - (top + bottom) / 2.0).abs() - (bottom - top) / 2.0 + radius;
    across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0) - radius
}

/// A line of text as Windows draws it: how much of each pixel is covered.
struct Mask {
    width: usize,
    height: usize,
    cover: Vec<u8>,
}

impl Mask {
    fn new(text: &str, size: f32) -> Option<Self> {
        let text: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: the font is deselected and deleted on every path.
        unsafe {
            let font = CreateFontW(
                -(size.round() as i32).max(1),
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let dc = CreateCompatibleDC(None);
            let previous = SelectObject(dc, font.into());
            let mut extent = SIZE::default();
            let measured = GetTextExtentPoint32W(dc, &text, &mut extent).as_bool();
            SelectObject(dc, previous);
            let _ = DeleteDC(dc);

            let bitmap = Bitmap::new(extent).filter(|_| measured && !text.is_empty());
            let mask = bitmap.map(|mut bitmap| {
                let previous = SelectObject(bitmap.dc, font.into());
                SetBkMode(bitmap.dc, TRANSPARENT);
                SetTextColor(bitmap.dc, COLORREF(0x00FF_FFFF));
                let _ = TextOutW(bitmap.dc, 0, 0, &text);
                // White on black, so any channel tells the cover.
                let cover = bitmap.pixels().iter().skip(1).step_by(4).copied();
                let cover = cover.collect();
                SelectObject(bitmap.dc, previous);
                Self {
                    width: extent.cx as usize,
                    height: extent.cy as usize,
                    cover,
                }
            });
            let _ = DeleteObject(font.into());
            mask
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::UserSettings;

    const FULL_HD: [i32; 2] = [1920, 1080];

    impl Canvas {
        /// Blue, green, red, alpha at a point of the monitor.
        fn pixel(&self, x: f32, y: f32) -> [u8; 4] {
            let column = (x as i32 - self.left) as usize;
            let row = (y as i32 - self.top) as usize;
            let start = (row * self.width + column) * 4;
            self.pixels[start..start + 4].try_into().unwrap()
        }

        fn is_premultiplied(&self) -> bool {
            let (pixels, _) = self.pixels.as_chunks::<4>();
            pixels
                .iter()
                .all(|p| p[..3].iter().all(|channel| *channel <= p[3]))
        }
    }

    fn unit(row: usize, col: usize) -> Placed {
        Placed {
            row,
            col,
            color: [196, 84, 222],
            name: "Ahri".into(),
            id: None,
            items: Vec::new(),
            stars: 3,
        }
    }

    fn board(units: Vec<Placed>) -> Drawing {
        Drawing::Board {
            caption: "Ahri".into(),
            units,
            icons: None,
        }
    }

    #[test]
    fn hexes_lie_where_the_game_has_them() {
        // Read off a frame of the game with the grid switched on.
        let screen = Screen::new(FULL_HD);
        for (row, left, right, y) in [
            (0, 0.2928, 0.6511, 0.414),
            (1, 0.3168, 0.6872, 0.479),
            (2, 0.2785, 0.6619, 0.548),
            (3, 0.3037, 0.7010, 0.623),
        ] {
            for (col, x) in [(0, left), (6, right)] {
                let (hex_x, hex_y) = hex_center(row, col);
                let [found_x, found_y] = screen.board(hex_x, hex_y);
                assert!((found_x / 1920.0 - x).abs() < 0.001, "{row} {col}");
                assert!((found_y / 1080.0 - y).abs() < 0.001, "{row} {col}");
            }
        }
        // On a wider screen the board stays in the middle.
        let wide = Screen::new([2560, 1080]);
        let [x, y] = screen.board(1.0, 1.0);
        assert_eq!(wide.board(1.0, 1.0), [x + 320.0, y]);
    }

    #[test]
    fn only_the_hexes_of_the_plan_are_painted() {
        let canvas = compose(&board(vec![unit(3, 6), unit(0, 0)]), FULL_HD).unwrap();
        let screen = Screen::new(FULL_HD);
        let alpha = |row, col| {
            let (x, y) = hex_center(row, col);
            // Beside the name, which may leave a hole in the middle.
            let [x, y] = screen.board(x, y + 0.6);
            canvas.pixel(x, y)[3]
        };
        assert!(alpha(3, 6) > 120 && alpha(0, 0) > 120);
        assert_eq!((alpha(3, 5), alpha(1, 3)), (0, 0));
        assert!(canvas.is_premultiplied());
        // Nothing is cut off at the edges, not even in the last row.
        for row in 0..4 {
            for corner in screen.hex(row, 0).iter().chain(&screen.hex(row, 6)) {
                let x = corner[0] as i32 - canvas.left;
                let y = corner[1] as i32 - canvas.top;
                assert!(x > 2 && x < canvas.width as i32 - 2);
                assert!(y > 2 && y < canvas.height as i32 - 2);
            }
        }
    }

    #[test]
    fn a_line_stays_inside_its_shape() {
        let mut canvas = Canvas::new([0.0, 0.0, 40.0, 40.0]);
        let shape = [[35.0, 35.0], [5.0, 35.0], [5.0, 5.0], [35.0, 5.0]];
        canvas.polygon(&shape, [255, 0, 0], 1.0, Some(4.0));
        assert_eq!(canvas.pixel(7.0, 20.0), [0, 0, 255, 255]);
        assert_eq!(canvas.pixel(20.0, 20.0), [0; 4]);
        assert_eq!(canvas.pixel(3.0, 20.0), [0; 4]);
        canvas.polygon(&shape, [0, 0, 255], 0.5, None);
        assert_eq!(canvas.pixel(20.0, 20.0), [128, 0, 0, 128]);
        assert!(canvas.is_premultiplied());
    }

    #[test]
    fn icons_keep_their_colours_and_lose_their_corners() {
        let mut canvas = Canvas::new([0.0, 0.0, 60.0, 60.0]);
        let icon: Vec<u8> = [10, 200, 30, 255].repeat(CELL * CELL);
        canvas.icon([30.0, 30.0], 50.0, &icon, 25.0);
        assert_eq!(canvas.pixel(30.0, 30.0), [30, 200, 10, 255]);
        assert_eq!(canvas.pixel(7.0, 7.0), [0; 4]);
    }

    #[test]
    fn grades_leave_the_scanned_region_alone() {
        let grade = |text: &str, best| Grade {
            text: text.into(),
            color: [255, 118, 118],
            note: Some("best pick".into()),
            best,
        };
        let drawing = Drawing::Grades([Some(grade("S-", true)), None, Some(grade("B", false))]);
        let canvas = compose(&drawing, FULL_HD).unwrap();
        let scanned = UserSettings::default().roi_augments;
        assert!(canvas.top as f32 >= (scanned.y + scanned.h) * 1080.0);
        assert!(canvas.is_premultiplied());
        let column = |x: f32| {
            let x = x * 1920.0;
            (0..canvas.height).any(|row| canvas.pixel(x, (canvas.top + row as i32) as f32)[3] > 0)
        };
        assert!(column(CARDS[0]) && !column(CARDS[1]) && column(CARDS[2]));
        assert!(compose(&Drawing::Grades([None, None, None]), FULL_HD).is_none());
    }

    #[test]
    fn text_has_a_shape() {
        let mask = Mask::new("Ahri żółć", 20.0).unwrap();
        assert_eq!(mask.cover.len(), mask.width * mask.height);
        assert!(mask.width > 50 && mask.cover.iter().any(|cover| *cover > 200));
        assert!(Mask::new("", 20.0).is_none());
    }
}
