//! Window frame, tabs and settings. Repaints only on input or a hotkey event.

mod augments_tab;
mod board_tab;
mod tempo_tab;

use std::sync::{
    Arc, Mutex,
    mpsc::{Receiver, Sender, channel},
};

use eframe::egui::{
    self, Align, Button, Color32, CornerRadius, Frame, Layout, Margin, Panel, ResizeDirection,
    RichText, ScrollArea, Sense, Slider, Stroke, UiBuilder, ViewportCommand, pos2, vec2,
};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::HWND,
    Graphics::{
        Dwm::{DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DwmEnableBlurBehindWindow},
        Gdi::{CreateRectRgn, DeleteObject},
    },
};

use crate::{
    hotkey::{self, Event, ScanConfig, StateScan},
    model::{Comp, Mode, Tier, UserSettings},
    sources::{self, Lookup},
    store::Store,
};

const ACCENT: Color32 = Color32::from_rgb(110, 190, 255);
const MUTED: Color32 = Color32::from_rgb(160, 168, 184);
const WARN: Color32 = Color32::from_rgb(255, 190, 90);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Augments,
    Board,
    Tempo,
    Settings,
}

impl Tab {
    /// `--tab=board` opens a given tab; used by the CI smoke test.
    pub fn from_args(args: impl Iterator<Item = String>) -> Self {
        for arg in args {
            match arg.as_str() {
                "--tab=board" => return Tab::Board,
                "--tab=tempo" => return Tab::Tempo,
                "--tab=settings" => return Tab::Settings,
                _ => {}
            }
        }
        Tab::Augments
    }
}

pub struct App {
    store: Store,
    tab: Tab,
    events: Receiver<Event>,
    sender: Sender<Event>,
    syncing: bool,
    window: Option<HWND>,
    /// Frames left in which to restore transparency, see [`make_transparent`].
    restore_transparency: u8,
    scan_config: Arc<Mutex<ScanConfig>>,
    visible: bool,
    click_through: bool,
    status: Option<String>,
    settings_dirty: bool,
    augments: augments_tab::State,
    /// Index into `store.comps`, shared by the board and tempo tabs.
    comp: usize,
    scan: Option<StateScan>,
}

fn scan_config(settings: &UserSettings) -> ScanConfig {
    ScanConfig {
        augments: settings.roi_augments,
        traits: settings.roi_traits,
        shop: settings.roi_shop,
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, store: Store, tab: Tab) -> Self {
        let ctx = &cc.egui_ctx;
        ctx.set_theme(egui::Theme::Dark);
        ctx.all_styles_mut(|style| {
            style.animation_time = 0.0; // no repaints for animations
            style.visuals.override_text_color = Some(Color32::from_rgb(232, 236, 244));
            style.interaction.selectable_labels = false;
        });
        let scan_config = Arc::new(Mutex::new(scan_config(&store.settings)));
        let (sender, events) = channel();
        hotkey::spawn(
            ctx.clone(),
            &store.data,
            Arc::clone(&scan_config),
            sender.clone(),
        );
        let window = cc
            .window_handle()
            .ok()
            .and_then(|handle| match handle.as_raw() {
                RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
                _ => None,
            });
        let mut app = Self {
            status: (!store.warnings.is_empty()).then(|| store.warnings.join("\n")),
            store,
            tab,
            events,
            sender,
            syncing: false,
            window,
            restore_transparency: 0,
            scan_config,
            visible: true,
            click_through: false,
            settings_dirty: false,
            augments: augments_tab::State::default(),
            comp: 0,
            scan: None,
        };
        if app.store.synced.is_stale(app.store.data.set) {
            app.start_sync(ctx);
        }
        app
    }

    fn start_sync(&mut self, ctx: &egui::Context) {
        if self.syncing {
            return;
        }
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        let started = sources::spawn(Lookup::new(&self.store.data), move |result| {
            let _ = sender.send(Event::Synced(Box::new(result)));
            ctx.request_repaint();
        });
        match started {
            Ok(()) => self.syncing = true,
            Err(e) => self.status = Some(format!("Pobieranie nie ruszyło: {e}")),
        }
    }

    fn handle(&mut self, event: Event, ctx: &egui::Context) {
        match event {
            Event::ToggleVisible => self.set_visible(!self.visible, ctx),
            Event::ToggleClickThrough => self.set_click_through(!self.click_through, ctx),
            Event::Augments(Ok(found)) => {
                self.status = found
                    .iter()
                    .all(Option::is_none)
                    .then(|| "F9: nie rozpoznano augmentów. Sprawdź obszar w Opcjach.".into());
                self.augments.scanned = Some(found);
                self.tab = Tab::Augments;
                self.set_visible(true, ctx);
            }
            Event::State(Ok(scan)) => {
                self.status = (scan.traits.is_empty() && scan.champions.is_empty())
                    .then(|| "F10: nic nie rozpoznano. Sprawdź obszary w Opcjach.".into());
                self.scan = Some(scan);
                self.tab = Tab::Board;
                self.set_visible(true, ctx);
            }
            Event::Augments(Err(e)) => self.status = Some(format!("F9: {e}")),
            Event::State(Err(e)) => self.status = Some(format!("F10: {e}")),
            Event::Synced(result) => {
                self.syncing = false;
                let selected = self.store.comps.get(self.comp).map(|c| c.source.clone());
                if let Err(e) = self.store.apply_sync(*result) {
                    self.status = Some(format!("Nie wszystko pobrano. {e}"));
                }
                // Keep a comp the user already picked, otherwise show the first one.
                self.comp = selected
                    .filter(|_| self.comp != 0)
                    .and_then(|source| self.store.comps.iter().position(|c| c.source == source))
                    .unwrap_or(0);
            }
            Event::Problem(text) => self.status = Some(text),
        }
    }

    fn set_visible(&mut self, visible: bool, ctx: &egui::Context) {
        if self.visible != visible {
            self.visible = visible;
            self.restore_transparency = 2;
            ctx.send_viewport_cmd(ViewportCommand::Visible(visible));
        }
    }

    fn set_click_through(&mut self, enabled: bool, ctx: &egui::Context) {
        self.click_through = enabled;
        self.restore_transparency = 2;
        // winit sets WS_EX_TRANSPARENT | WS_EX_LAYERED for this.
        ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(enabled));
    }

    fn title_bar(&mut self, ui: &mut egui::Ui) {
        let bar = ui.max_rect();
        let drag = ui.interact(bar, ui.scope_id().with("drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        ui.horizontal(|ui| {
            for (tab, name) in [
                (Tab::Augments, "Augmenty"),
                (Tab::Board, "Plansza"),
                (Tab::Tempo, "Tempo"),
                (Tab::Settings, "Opcje"),
            ] {
                ui.selectable_value(&mut self.tab, tab, name);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(Button::new("X").frame(false)).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                let label = if self.click_through {
                    "F8: klik wraca"
                } else {
                    "F8: klik przez okno"
                };
                if ui
                    .add(Button::new(RichText::new(label).small()).frame(false))
                    .clicked()
                {
                    self.set_click_through(true, &ui.ctx().clone());
                }
            });
        });
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let button = ui.add_enabled(!self.syncing, Button::new("Pobierz tier listy"));
            if button.clicked() {
                self.start_sync(&ui.ctx().clone());
            }
            let synced = &self.store.synced;
            let text = if self.syncing {
                "pobieram...".to_owned()
            } else if synced.fetched == 0 {
                "jeszcze nic nie pobrano".to_owned()
            } else {
                format!(
                    "{} h temu | TFTAcademy {} + {} kompozycji | MetaTFT {}",
                    sources::now().saturating_sub(synced.fetched) / 3600,
                    synced.academy.len(),
                    synced.comps.len(),
                    synced.metatft.len()
                )
            };
            ui.label(RichText::new(text).small().color(MUTED));
        });
        let settings = &mut self.store.settings;
        ui.horizontal(|ui| {
            ui.label("Krycie tła");
            self.settings_dirty |= ui
                .add(Slider::new(&mut settings.opacity, 0.3..=1.0).show_value(false))
                .changed();
        });
        ui.separator();
        ui.label("Obszary odczytu (% ekranu: lewo, góra, szerokość, wysokość)");
        for (name, roi) in [
            ("F9 augmenty", &mut settings.roi_augments),
            ("F10 traity", &mut settings.roi_traits),
            ("F10 sklep", &mut settings.roi_shop),
        ] {
            ui.horizontal(|ui| {
                ui.add_sized(vec2(90.0, 18.0), egui::Label::new(name));
                for value in [&mut roi.x, &mut roi.y, &mut roi.w, &mut roi.h] {
                    let mut percent = *value * 100.0;
                    let drag = egui::DragValue::new(&mut percent)
                        .range(0.0..=100.0)
                        .speed(0.25)
                        .max_decimals(1);
                    if ui.add(drag).changed() {
                        *value = percent / 100.0;
                        self.settings_dirty = true;
                    }
                }
            });
            roi.w = roi.w.clamp(0.01, 1.0);
            roi.h = roi.h.clamp(0.01, 1.0);
            roi.x = roi.x.clamp(0.0, 1.0 - roi.w);
            roi.y = roi.y.clamp(0.0, 1.0 - roi.h);
        }
        if ui.button("Przywróć domyślne obszary").clicked() {
            let default = UserSettings::default();
            settings.roi_augments = default.roi_augments;
            settings.roi_traits = default.roi_traits;
            settings.roi_shop = default.roi_shop;
            self.settings_dirty = true;
        }
        ui.separator();
        ui.label("F7 pokaż / ukryj    F8 klik przez okno    F9 augmenty    F10 plansza");
        ui.separator();
        let data = &self.store.data;
        ui.label(format!(
            "Set {} | patch {} | Data Dragon {} | {}",
            data.set, data.patch, data.data_version, data.updated
        ));
        for source in &data.sources {
            ui.label(
                RichText::new(format!("{}: {}", source.name, source.used_for))
                    .small()
                    .color(MUTED),
            )
            .on_hover_text(&source.url);
        }
    }
}

impl eframe::App for App {
    /// Also runs while hidden, which is what lets F7 bring the window back.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.events.try_recv() {
            self.handle(event, ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.restore_transparency > 0 {
            self.restore_transparency -= 1;
            if let Some(window) = self.window {
                make_transparent(window);
            }
            ui.ctx().request_repaint();
        }
        let alpha = (self.store.settings.opacity * 255.0) as u8;
        let background = Frame::new()
            .fill(Color32::from_rgba_unmultiplied(16, 18, 26, alpha))
            .corner_radius(CornerRadius::same(8))
            .stroke(Stroke::new(1.0, Color32::from_rgb(60, 68, 88)))
            .inner_margin(Margin::same(8));
        egui::CentralPanel::default()
            .frame(background)
            .show(ui, |ui| {
                Panel::top("title")
                    .frame(Frame::new().inner_margin(Margin::symmetric(0, 4)))
                    .show(ui, |ui| self.title_bar(ui));
                if let Some(status) = self.status.clone() {
                    Panel::bottom("status")
                        .frame(Frame::new().inner_margin(Margin::symmetric(0, 4)))
                        .show(ui, |ui| {
                            let label = egui::Label::new(RichText::new(status).color(WARN).small())
                                .wrap()
                                .sense(Sense::click());
                            if ui.add(label).on_hover_text("Kliknij, aby ukryć").clicked() {
                                self.status = None;
                            }
                        });
                }
                egui::CentralPanel::default()
                    .frame(Frame::new())
                    .show(ui, |ui| match self.tab {
                        // Owns its scroll area, because its list is virtualised.
                        Tab::Augments => {
                            self.settings_dirty |=
                                augments_tab::show(ui, &mut self.store, &mut self.augments);
                        }
                        tab => {
                            ScrollArea::vertical()
                                .auto_shrink(false)
                                .show(ui, |ui| match tab {
                                    Tab::Board => board_tab::show(
                                        ui,
                                        &self.store,
                                        &mut self.comp,
                                        self.scan.as_ref(),
                                    ),
                                    Tab::Tempo => {
                                        tempo_tab::show(ui, &self.store, &mut self.comp);
                                    }
                                    _ => self.settings_tab(ui),
                                });
                        }
                    });
            });

        resize_grip(ui);

        // Wait for the mouse button, so dragging a slider is one write.
        if self.settings_dirty && !ui.ctx().input(|i| i.pointer.any_down()) {
            self.settings_dirty = false;
            *self.scan_config.lock().unwrap_or_else(|e| e.into_inner()) =
                scan_config(&self.store.settings);
            if let Err(e) = self.store.save_settings() {
                self.status = Some(format!("Nie zapisano ustawień: {e}"));
            }
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

/// winit asks for a see-through window only once, at creation, and Windows
/// forgets it after the window is hidden or its extended style changes.
fn make_transparent(window: HWND) {
    // SAFETY: the handle is our own live window; the region is freed after use.
    unsafe {
        let region = CreateRectRgn(0, 0, -1, -1); // empty: no blur, only alpha
        let blur = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: true.into(),
            hRgnBlur: region,
            ..Default::default()
        };
        let _ = DwmEnableBlurBehindWindow(window, &blur);
        let _ = DeleteObject(region.into());
    }
}

/// The window has no native border, so it needs its own handle.
fn resize_grip(ui: &mut egui::Ui) {
    let corner = ui.ctx().content_rect().max;
    let rect = egui::Rect::from_min_max(corner - vec2(16.0, 16.0), corner);
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        let grip = ui.interact(rect, ui.scope_id().with("resize"), Sense::drag());
        if grip.drag_started() {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::BeginResize(ResizeDirection::SouthEast));
        }
        for step in [4.0, 8.0] {
            ui.painter().line_segment(
                [
                    pos2(corner.x - 3.0 - step, corner.y - 3.0),
                    pos2(corner.x - 3.0, corner.y - 3.0 - step),
                ],
                Stroke::new(1.0, MUTED),
            );
        }
    });
}

fn tier_color(tier: Tier) -> Color32 {
    match tier {
        Tier::S => Color32::from_rgb(255, 126, 126),
        Tier::A => Color32::from_rgb(255, 188, 110),
        Tier::B => Color32::from_rgb(248, 226, 120),
        Tier::C => Color32::from_rgb(150, 220, 140),
        Tier::D => Color32::from_rgb(150, 180, 220),
    }
}

fn tier_text(tier: Option<Tier>) -> RichText {
    match tier {
        Some(tier) => RichText::new(tier.label())
            .strong()
            .monospace()
            .color(tier_color(tier)),
        None => RichText::new("-").monospace().color(MUTED),
    }
}

fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Tockers => "Tocker's Trials",
        Mode::Ranked => "Ranked",
        Mode::DoubleUp => "Double Up",
    }
}

fn comp_picker(ui: &mut egui::Ui, store: &Store, selected: &mut usize) {
    let Some(current) = store.comps.get(*selected) else {
        return;
    };
    let title = |comp: &Comp| {
        let tier = comp.tier.map_or("X", Tier::label);
        format!("[{tier}] {}", comp.name)
    };
    egui::ComboBox::from_id_salt("comp")
        .width(ui.available_width().min(300.0))
        .height(420.0)
        .selected_text(title(current))
        .show_ui(ui, |ui| {
            let mut origin = None;
            for (index, comp) in store.comps.iter().enumerate() {
                if origin != Some(comp.origin) {
                    origin = Some(comp.origin);
                    ui.label(RichText::new(comp.origin.label()).small().color(ACCENT));
                }
                ui.selectable_value(selected, index, title(comp));
            }
        });
}
