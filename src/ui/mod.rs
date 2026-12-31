//! Window frame, tabs and settings. Repaints only on input or a hotkey event.

mod augments_tab;
mod board_tab;
mod compact;
mod extras_tab;
mod hints;
mod odds_panel;
mod start_tab;
mod tempo_tab;
mod theme;

use std::{
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

use eframe::egui::{
    self, Align, Button, CornerRadius, Frame, Layout, Margin, Panel, Pos2, ResizeDirection,
    RichText, ScrollArea, Sense, Slider, Stroke, UiBuilder, Vec2, ViewportCommand, pos2, vec2,
};

use crate::{
    bench::Component,
    board,
    capture::{keep_on_top, on_a_screen},
    hints::{self as scan_hints, Hint},
    hotkey::{self, Event, Hotkeys, ScanConfig},
    hud::ROUND,
    icons::{Icons, Jobs, Pack},
    lang::{Lang, tr},
    model::{Comp, Key, KeyOf, Keys, Placement, Round, Tier, UserSettings},
    odds::Calculator,
    planner,
    preview::Preview,
    sources::{self, Lookup},
    store::Store,
    suggest::{Opener, differences, is_new_game},
    update::{self, Release},
};

use theme::{
    ACCENT, GOLD, MUTED, WARN, badge, card, cost_color, heading, paragraphs, section, tier_color,
};

/// Wide enough for all 16 champions of cost 3 in one row.
pub const SIZE: Vec2 = vec2(530.0, 620.0);
pub const MIN_SIZE: Vec2 = vec2(520.0, 300.0);
/// In Options, after this long.
const CHECK_AGAIN: Duration = Duration::from_secs(10 * 60);
const PARKED: Pos2 = pos2(-20_000.0, -20_000.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Start,
    Augments,
    Board,
    Tempo,
    Extras,
    Settings,
}

impl Tab {
    /// `--tab=board` opens a given tab; used by the CI smoke test.
    pub fn from_args(args: impl Iterator<Item = String>) -> Self {
        for arg in args {
            match arg.as_str() {
                "--tab=augments" => return Tab::Augments,
                "--tab=board" => return Tab::Board,
                "--tab=tempo" => return Tab::Tempo,
                "--tab=extras" => return Tab::Extras,
                "--tab=settings" => return Tab::Settings,
                _ => {}
            }
        }
        Tab::Start
    }
}

/// What is known about newer releases.
enum Updates {
    Checking,
    Latest,
    Available(Release),
    Installing(Release),
    /// Could not check, with the reason, for example offline.
    Unknown(String),
}

/// What the tabs need to draw champions and items.
struct View<'a> {
    store: &'a Store,
    icons: Option<&'a Icons>,
}

pub struct App {
    store: Store,
    tab: Tab,
    events: Receiver<Event>,
    sender: Sender<Event>,
    syncing: bool,
    updates: Updates,
    /// When the newest version was last looked up.
    checked: Instant,
    scan_config: Arc<Mutex<ScanConfig>>,
    hotkeys: Hotkeys,
    visible: bool,
    focused: Option<bool>,
    /// Where to put the window back after hiding.
    position: Pos2,
    status: Option<String>,
    settings_dirty: bool,
    augments: augments_tab::State,
    /// Index into `store.comps`, shared by the board and tempo tabs.
    comp: usize,
    /// The player picked that comp; until then it is only the top one.
    chosen: bool,
    opener: Opener,
    /// The last one that was read.
    round: Option<Round>,
    /// What was held and which comp was on after the last state scan.
    scanned: (Opener, usize),
    calculator: Calculator,
    /// What the last scan says about payouts and unlocks. Clicks do not
    /// change it, so nothing moves under the mouse.
    hints: Vec<Hint>,
    /// The numbers of the scan regions are on show in Options.
    regions_open: bool,
    extras: extras_tab::State,
    /// Place of the window in the last frame, for saving it at the end.
    place: Option<egui::Rect>,
    preview: Preview,
    /// The window is reduced to the bar with the pinned comp.
    compact: bool,
    /// Size of the full window while it is reduced.
    full_size: Vec2,
    /// Where the bar, or the full window, was before the last switch.
    other_position: Option<Pos2>,
    /// Start of the last opening effect. None when effects are off.
    opened: Option<Instant>,
    icons: Option<Icons>,
    logo: Option<egui::TextureHandle>,
}

fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/title.png")).ok()?;
    let size = [icon.width as usize, icon.height as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
    Some(ctx.load_texture("logo", image, egui::TextureOptions::LINEAR))
}

fn scan_config(settings: &UserSettings, components: Arc<[Component]>) -> ScanConfig {
    ScanConfig {
        keys: settings.keys,
        augments: settings.roi_augments,
        traits: settings.roi_traits,
        shop: settings.roi_shop,
        items: settings.read_items.then_some(settings.roi_items),
        components,
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, store: Store, tab: Tab) -> Self {
        let ctx = &cc.egui_ctx;
        theme::apply(ctx);
        if let Some(window) = crate::capture::overlay() {
            crate::frame::fill(window);
        }
        let scan_config = Arc::new(Mutex::new(scan_config(&store.settings, Arc::default())));
        let (sender, events) = channel();
        let hotkeys = hotkey::spawn(
            ctx.clone(),
            &store.data,
            Arc::clone(&scan_config),
            sender.clone(),
        );
        let bar = store.settings.window.bar.filter(|at| on_a_screen(*at));
        let bar = bar.map(|[x, y]| pos2(x, y));
        let mut app = Self {
            status: (!store.warnings.is_empty()).then(|| store.warnings.join("\n")),
            store,
            tab,
            events,
            sender,
            syncing: false,
            updates: Updates::Unknown(String::new()),
            checked: Instant::now(),
            scan_config,
            hotkeys,
            visible: true,
            focused: None,
            position: Pos2::ZERO,
            settings_dirty: false,
            augments: augments_tab::State::default(),
            comp: 0,
            chosen: false,
            opener: Opener::default(),
            round: None,
            scanned: (Opener::default(), 0),
            calculator: Calculator::default(),
            hints: Vec::new(),
            regions_open: false,
            extras: extras_tab::State::default(),
            place: None,
            preview: Preview::default(),
            compact: false,
            full_size: SIZE,
            other_position: bar,
            opened: None,
            icons: None,
            logo: load_logo(ctx),
        };
        app.comp = app.store.comp_order().first().copied().unwrap_or(0);
        if app.store.synced.is_stale(app.store.data.set) {
            app.start_sync(ctx);
        }
        app.load_icons(ctx);
        app.check_updates(ctx);
        app
    }

    fn check_updates(&mut self, ctx: &egui::Context) {
        if matches!(self.updates, Updates::Checking | Updates::Installing(_)) {
            return;
        }
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        let started = sources::spawn("release", move || {
            let _ = sender.send(Event::Release(update::check()));
            ctx.request_repaint();
        });
        self.checked = Instant::now();
        self.updates = match started {
            Ok(()) => Updates::Checking,
            Err(e) => Updates::Unknown(e),
        };
    }

    fn install_update(&mut self, release: Release, ctx: &egui::Context) {
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        let wanted = release.clone();
        let started = sources::spawn("install", move || {
            let _ = sender.send(Event::Installed(update::install(&wanted)));
            ctx.request_repaint();
        });
        match started {
            Ok(()) => self.updates = Updates::Installing(release),
            Err(e) => self.status = Some(e),
        }
    }

    /// Version of the program and what to do about a newer one.
    fn version_row(&mut self, ui: &mut egui::Ui) {
        // A program that runs for days should hear of a new version as well.
        if self.checked.elapsed() > CHECK_AGAIN {
            self.check_updates(&ui.ctx().clone());
        }
        let mut install = None;
        let mut check = false;
        let title = format!("TFT Lite Overlay {}", update::current());
        let new;
        let note = match &self.updates {
            Updates::Checking => tr("Sprawdzam wersję...", "Checking the version..."),
            Updates::Latest => tr("Najnowsza wersja", "The latest version"),
            Updates::Installing(_) => tr(
                "Aktualizuję, za chwilę uruchomi się ponownie...",
                "Updating, it will restart in a moment...",
            ),
            Updates::Unknown(_) => tr(
                "Nie udało się sprawdzić wersji",
                "Could not check the version",
            ),
            Updates::Available(release) => {
                let text = tr("Dostępna wersja", "Available version:");
                new = format!("{text} {}", release.version);
                &new
            }
        };
        let row = theme::row(ui, true, &title, note, |ui| match &self.updates {
            Updates::Available(release) => {
                let text = RichText::new(tr("Zaktualizuj", "Update")).color(GOLD);
                if ui.button(text).clicked() {
                    install = Some(release.clone());
                }
                if ui.button(tr("Co nowego", "What's new")).clicked() {
                    update::open_page(release);
                }
            }
            Updates::Latest | Updates::Unknown(_) => {
                check = ui.button(tr("Sprawdź", "Check")).clicked();
            }
            // The note says it; a spinner would redraw all the time.
            Updates::Checking | Updates::Installing(_) => {}
        });
        if let Updates::Unknown(reason) = &self.updates
            && !reason.is_empty()
        {
            row.on_hover_text(reason);
        }
        if check {
            self.check_updates(&ui.ctx().clone());
        }
        if let Some(release) = install {
            self.install_update(release, &ui.ctx().clone());
        }
    }

    fn start_sync(&mut self, ctx: &egui::Context) {
        if self.syncing {
            return;
        }
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        let lookup = Lookup::new(&self.store.data);
        let started = sources::spawn("sync", move || {
            let _ = sender.send(Event::Synced(Box::new(sources::download(&lookup))));
            ctx.request_repaint();
        });
        match started {
            Ok(()) => self.syncing = true,
            Err(e) => self.status = Some(e),
        }
    }

    /// From disk, or once per game patch from Data Dragon.
    fn load_icons(&mut self, ctx: &egui::Context) {
        let dir = self.store.cache_dir().map(std::path::Path::to_path_buf);
        let cached = dir
            .as_ref()
            .and_then(|dir| Pack::load(dir, &Jobs::version(&self.store.data)));
        if let Some(pack) = cached {
            self.use_icons(pack, ctx);
            return;
        }
        let jobs = Jobs::new(&self.store.data);
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        let started = sources::spawn("icons", move || {
            let _ = sender.send(Event::Icons(Pack::download(&jobs, dir.as_deref())));
            ctx.request_repaint();
        });
        if let Err(e) = started {
            self.status = Some(e);
        }
    }

    fn use_icons(&mut self, pack: Pack, ctx: &egui::Context) {
        let components = pack.components(&self.store.data);
        self.scan_config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .components = components.into();
        self.icons = Icons::upload(ctx, pack);
    }

    fn handle(&mut self, event: Event, ctx: &egui::Context) {
        match event {
            Event::ToggleVisible => self.set_visible(!self.visible, ctx),
            Event::Augments(Ok(found)) => {
                self.status = found.iter().all(Option::is_none).then(|| {
                    tr(
                        "Nie rozpoznano augmentów. Sprawdź obszar w Opcjach.",
                        "No augments found. Check the region in Options.",
                    )
                    .into()
                });
                self.augments.live = found.iter().any(Option::is_some);
                self.augments.scanned = None;
                self.augments.update(&self.store, found);
                self.open_tab(Tab::Augments);
                self.set_visible(true, ctx);
            }
            Event::AugmentsUpdate { cards, live } => {
                self.augments.live = live;
                // Not after "clear".
                if self.augments.scanned.is_some() {
                    self.augments.update(&self.store, cards);
                }
            }
            Event::State(Ok(scan)) => {
                let nothing =
                    scan.traits.is_empty() && scan.shop.is_empty() && scan.items.is_empty();
                self.status = nothing.then(|| {
                    tr(
                        "Nic nie rozpoznano. Sprawdź obszary w Opcjach.",
                        "Nothing found. Check the regions in Options.",
                    )
                    .into()
                });
                if is_new_game(self.round, scan.round) {
                    self.opener.start_over(&self.scanned.0);
                    // A comp picked since then is the plan for the new game.
                    self.chosen &= self.comp != self.scanned.1;
                    self.augments.scanned = None;
                    self.calculator = Calculator::default();
                    let text = tr(
                        "Nowa gra: wyczyszczono dane z poprzedniej.",
                        "New game: cleared what was left from the last one.",
                    );
                    self.status = Some(text.into());
                }
                let data = &self.store.data;
                self.opener.unread = scan.unread;
                self.opener.traits = scan
                    .traits
                    .iter()
                    .filter_map(|seen| Some(data.traits.get(seen.index)?.name.clone()))
                    .collect();
                let before = &self.opener.board | &self.opener.units;
                self.opener.board = board::infer(data, &scan.traits, scan.unread, &before);
                // The shop is on sale, not owned; clicks by hand stay.
                self.opener.shop = scan
                    .shop
                    .iter()
                    .filter_map(|i| Some(data.champions.get(*i)?.name.clone()))
                    .collect();
                self.opener
                    .update_items(&self.store, scan.items, scan.board_seen);
                // One unreadable scan does not make the game start over.
                self.round = scan.round.or(self.round);
                self.scanned = (self.opener.clone(), self.comp);
                self.calculator.update(scan.purse);
                let comp = self.store.comps.get(self.comp).filter(|_| self.chosen);
                let wanted = comp.into_iter().flat_map(|comp| &comp.board);
                self.hints = scan_hints::find(
                    data,
                    &self.opener,
                    &scan.shop,
                    scan.purse,
                    &wanted.map(|unit| unit.name.as_str()).collect(),
                );
                if !self.compact {
                    self.open_tab(Tab::Start);
                }
                self.set_visible(true, ctx);
            }
            Event::Augments(Err(e)) => self.status = Some(e),
            Event::State(Err(e)) => self.status = Some(e),
            Event::Synced(result) => {
                self.syncing = false;
                let selected = self.store.comps.get(self.comp).map(|c| c.source.clone());
                match self.store.apply_sync(*result) {
                    Ok(false) => {}
                    Ok(true) => {
                        let text = tr(
                            "Pobrano nowe dane gry. Uruchom nakładkę ponownie, aby ich użyć.",
                            "New game data is ready. Restart the overlay to use it.",
                        );
                        self.status = Some(text.into());
                    }
                    Err(e) => {
                        let intro = tr("Nie wszystko pobrano.", "Some downloads failed.");
                        self.status = Some(format!("{intro} {e}"));
                    }
                }
                // The list may have changed under the selected index.
                let same = selected
                    .and_then(|source| self.store.comps.iter().position(|c| c.source == source));
                self.chosen &= same.is_some();
                // Until the player chooses, the best rated variant is open.
                let same = same.map(|comp| {
                    if self.chosen {
                        comp
                    } else {
                        self.store.lead(comp)
                    }
                });
                self.comp = same
                    .or_else(|| self.store.comp_order().first().copied())
                    .unwrap_or(0);
            }
            Event::Release(Ok(Some(release))) => {
                let text = tr(
                    "Jest nowa wersja, zaktualizujesz ją w Opcjach (zębatka):",
                    "There is a new version, update it in Options (the gear):",
                );
                self.status = Some(format!("{text} {}", release.version));
                self.updates = Updates::Available(release);
            }
            Event::Release(Ok(None)) => self.updates = Updates::Latest,
            Event::Release(Err(e)) => self.updates = Updates::Unknown(e),
            Event::Installed(Ok(())) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Event::Installed(Err(e)) => {
                let text = tr("Aktualizacja się nie udała", "The update failed");
                self.status = Some(format!("{text}: {e}"));
                let before = std::mem::replace(&mut self.updates, Updates::Latest);
                if let Updates::Installing(release) = before {
                    // The page still offers the archive to unpack by hand.
                    update::open_page(&release);
                    self.updates = Updates::Available(release);
                }
            }
            Event::Icons(Ok(pack)) => self.use_icons(pack, ctx),
            Event::Icons(Err(e)) => {
                self.status = Some(format!("{}: {e}", tr("Brak ikon", "No icons")));
            }
            Event::Problem(text) => self.status = Some(text),
        }
    }

    /// Hiding parks the window off screen. A window hidden for real came back
    /// without transparency in the CI smoke test.
    fn set_visible(&mut self, visible: bool, ctx: &egui::Context) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if visible {
            self.play_opening();
        }
        let position = if visible {
            self.position
        } else {
            if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
                self.position = rect.min;
            }
            PARKED
        };
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(position));
    }

    /// Back to the size of the first start, in the middle of the screen.
    fn reset_window(&mut self, ctx: &egui::Context) {
        self.full_size = SIZE;
        self.other_position = None;
        self.store.settings.window = Placement::default();
        self.settings_dirty = true;
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(SIZE));
        if let Some(screen) = ctx.input(|i| i.viewport().monitor_size) {
            let middle = ((screen - SIZE) / 2.0).max(Vec2::ZERO);
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(middle.to_pos2()));
        }
    }

    fn play_opening(&mut self) {
        self.opened = self.store.settings.effects.then(Instant::now);
    }

    fn open_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.play_opening();
    }

    /// Switches between the full window and the bar. Each keeps its own place.
    fn set_compact(&mut self, compact: bool, ctx: &egui::Context) {
        if self.compact == compact {
            return;
        }
        self.compact = compact;
        self.play_opening();
        let (inner, outer) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().outer_rect));
        if compact {
            self.full_size = inner.map_or(SIZE, |rect| rect.size()).max(MIN_SIZE);
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(compact::SIZE));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(compact::SIZE));
        } else {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(self.full_size));
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_SIZE));
        }
        let here = outer.map(|rect| rect.min);
        if let Some(position) = std::mem::replace(&mut self.other_position, here) {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(position));
        }
    }

    /// The game has no other way in for a comp than a code from the clipboard.
    fn copy_for_planner(&mut self, confirm: bool) {
        let comp = self.store.comps.get(self.comp);
        let Some(code) = comp.and_then(|comp| planner::code(&self.store.data, comp)) else {
            let text = tr(
                "Brak numerów postaci do kodu. Zaktualizuj dane w Opcjach.",
                "The champion numbers for the code are missing. Update the data in Options.",
            );
            self.status = Some(text.into());
            return;
        };
        self.status = match planner::copy(&code) {
            Ok(()) => confirm.then(|| {
                let text = tr(
                    "Kod skopiowany. W grze otwórz Team Planner i wybierz Paste Team.",
                    "Code copied. In the game open Team Planner and choose Paste Team.",
                );
                text.into()
            }),
            Err(e) => {
                let text = tr("Nie skopiowano kodu", "The code was not copied");
                Some(format!("{text}: {e}"))
            }
        };
    }

    fn status_line(&mut self, ui: &mut egui::Ui) {
        let Some(status) = &self.status else {
            return;
        };
        let label = egui::Label::new(RichText::new(status).color(WARN).small())
            .wrap()
            .sense(Sense::click());
        let hint = tr("Kliknij, aby ukryć", "Click to hide");
        if ui.add(label).on_hover_text(hint).clicked() {
            self.status = None;
        }
    }

    fn compact_bar(&mut self, ui: &mut egui::Ui) {
        // Anything that is not a button drags the bar.
        let window = ui.ctx().content_rect();
        let drag = ui.interact(window, ui.scope_id().with("drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        self.status_line(ui);
        let view = View {
            store: &self.store,
            icons: self.icons.as_ref(),
        };
        let output = match self.augments.scanned {
            Some(cards) if self.augments.live => {
                compact::augments(ui, &view, &self.augments, cards, Some(self.comp))
            }
            _ => compact::show(
                ui,
                &view,
                &self.opener,
                &self.calculator,
                self.comp,
                self.round,
                &self.hints,
            ),
        };
        if let Some(comp) = output.pick {
            self.comp = comp;
            self.calculator.forget_target();
            self.play_opening();
        }
        if output.expand {
            self.set_compact(false, &ui.ctx().clone());
        }
    }

    fn title_bar(&mut self, ui: &mut egui::Ui) {
        // The whole top edge drags the window, margins included.
        let window = ui.ctx().content_rect();
        let bar = egui::Rect::from_min_max(
            window.min,
            pos2(
                window.max.x,
                ui.max_rect().bottom().min(window.min.y + 48.0),
            ),
        );
        ui.set_clip_rect(window);
        let drag = ui.interact(bar, ui.scope_id().with("drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        // A fixed height, so that everything is centred on one line.
        let size = vec2(ui.available_width(), theme::TITLE_HEIGHT);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(theme::TITLE_HEIGHT);
            ui.spacing_mut().item_spacing.x = 2.0;
            if let Some(logo) = &self.logo {
                ui.image((logo.id(), egui::vec2(24.0, 24.0)));
                ui.add_space(4.0);
            }
            for (tab, name) in [
                (Tab::Start, "Start"),
                (Tab::Augments, tr("Augmenty", "Augments")),
                (Tab::Board, tr("Plansza", "Board")),
                (Tab::Tempo, "Tempo"),
                (Tab::Extras, tr("Smaczki", "Extras")),
            ] {
                if theme::tab(ui, name, self.tab == tab).clicked() && self.tab != tab {
                    self.open_tab(tab);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let hint = format!(
                    "{} ({} {})",
                    tr("Zamknij", "Close"),
                    self.store.settings.keys.show.label(),
                    tr("tylko ukrywa", "only hides")
                );
                if theme::close_button(ui).on_hover_text(hint).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                ui.add_space(4.0);
                let open = self.tab == Tab::Settings;
                let gear = theme::gear_button(ui, open);
                if gear.on_hover_text(tr("Opcje", "Options")).clicked() && !open {
                    self.open_tab(Tab::Settings);
                }
            });
        });
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        theme::group(ui, tr("Aplikacja", "Application"), |ui| {
            self.version_row(ui);
            self.data_row(ui);
            theme::row(ui, false, tr("Język", "Language"), "", |ui| {
                let langs = [Lang::En, Lang::Pl];
                let current = usize::from(self.store.settings.lang == Lang::Pl);
                if let Some(index) = theme::segments(ui, 72.0, &["English", "Polski"], current) {
                    self.store.settings.lang = langs[index];
                    langs[index].activate();
                    self.settings_dirty = true;
                }
            });
        });

        let mut reset_window = false;
        theme::group(ui, tr("Wygląd", "Look"), |ui| {
            let settings = &mut self.store.settings;
            theme::row(ui, true, tr("Krycie tła", "Background opacity"), "", |ui| {
                ui.visuals_mut().selection.bg_fill = GOLD; // the filled part
                let slider = Slider::new(&mut settings.opacity, 0.3..=1.0).show_value(false);
                self.settings_dirty |= ui.add(slider).changed();
            });
            theme::row(ui, false, tr("Efekty", "Effects"), "", |ui| {
                if theme::toggle(ui, &mut settings.effects) {
                    self.settings_dirty = true;
                    // Shows at once what was switched on.
                    self.opened = settings.effects.then(Instant::now);
                }
            });
            let name = tr("Rozmiar i miejsce okna", "Window size and place");
            theme::row(ui, false, name, "", |ui| {
                reset_window = ui.button(tr("Przywróć", "Reset")).clicked();
            });
        });

        theme::group(ui, "Team Planner", |ui| {
            let name = tr(
                "Kopiuj kod przy przypinaniu paska",
                "Copy the code when pinning to the bar",
            );
            let note = tr(
                "Zastępuje to, co jest w schowku",
                "Replaces what is in the clipboard",
            );
            theme::row(ui, true, name, note, |ui| {
                self.settings_dirty |= theme::toggle(ui, &mut self.store.settings.planner_on_pin);
            });
        });

        theme::group(ui, tr("Klawisze", "Keys"), |ui| {
            self.settings_dirty |= key_picker(ui, &mut self.store.settings.keys);
        });

        theme::group(ui, tr("Odczyt ekranu", "Reading the screen"), |ui| {
            let name = tr(
                "Rozpoznawaj itemy na ławce i na postaciach",
                "Recognise items on the bench and on champions",
            );
            theme::row(ui, true, name, "", |ui| {
                self.settings_dirty |= theme::toggle(ui, &mut self.store.settings.read_items);
            });
            self.region_rows(ui);
        });
        if reset_window {
            self.reset_window(&ui.ctx().clone());
        }
    }

    fn data_row(&mut self, ui: &mut egui::Ui) {
        let patch = self.store.patch();
        let title = patch.as_deref().unwrap_or(tr("Dane gry", "Game data"));
        let note = if self.syncing {
            tr("Sprawdzam...", "Checking...").to_owned()
        } else {
            let checked = tr("Ostatnie sprawdzenie", "Last checked");
            format!("{checked}: {}", self.store.last_check())
        };
        let mut update = false;
        theme::row(ui, false, title, &note, |ui| {
            let button = Button::new(tr("Aktualizuj dane", "Update data"));
            update = ui.add_enabled(!self.syncing, button).clicked();
        });
        if update {
            let ctx = ui.ctx().clone();
            self.start_sync(&ctx);
            self.check_updates(&ctx);
        }
    }

    /// Where on the screen to read; the numbers stay hidden until asked for.
    fn region_rows(&mut self, ui: &mut egui::Ui) {
        let settings = &mut self.store.settings;
        let (mut show, mut moved) = (false, false);
        let name = tr("Obszary odczytu", "Scan regions");
        let note = tr(
            "Podgląd na ekranie trwa 6 s",
            "The preview on the screen takes 6 s",
        );
        theme::row(ui, false, name, note, |ui| {
            let hint = tr("Zrób to w grze", "Do it in the game");
            let button = ui.button(tr("Pokaż na ekranie", "Show on screen"));
            show = button.on_hover_text(hint).clicked();
            let text = if self.regions_open {
                tr("Gotowe", "Done")
            } else {
                tr("Dostosuj", "Adjust")
            };
            if ui.button(text).clicked() {
                self.regions_open = !self.regions_open;
            }
        });
        if self.regions_open {
            for (name, roi) in [
                (tr("Augmenty", "Augments"), &mut settings.roi_augments),
                (tr("Traity", "Traits"), &mut settings.roi_traits),
                (tr("Sklep", "Shop"), &mut settings.roi_shop),
                (tr("Itemy", "Items"), &mut settings.roi_items),
            ] {
                theme::row(ui, false, name, "", |ui| {
                    // From the right edge, so the last one goes first.
                    for (hint, value) in [
                        (tr("wysokość", "height"), &mut roi.h),
                        (tr("szerokość", "width"), &mut roi.w),
                        (tr("góra", "top"), &mut roi.y),
                        (tr("lewo", "left"), &mut roi.x),
                    ] {
                        let mut percent = *value * 100.0;
                        let drag = egui::DragValue::new(&mut percent)
                            .range(0.0..=100.0)
                            .speed(0.25)
                            .max_decimals(1)
                            .suffix("%");
                        let drag = ui.add_sized(vec2(58.0, 22.0), drag);
                        if drag.on_hover_text(hint).changed() {
                            *value = percent / 100.0;
                            moved = true;
                        }
                    }
                });
                roi.w = roi.w.clamp(0.01, 1.0);
                roi.h = roi.h.clamp(0.01, 1.0);
                roi.x = roi.x.clamp(0.0, 1.0 - roi.w);
                roi.y = roi.y.clamp(0.0, 1.0 - roi.h);
            }
            let name = tr("Domyślne obszary", "Default regions");
            theme::row(ui, false, name, "", |ui| {
                if ui.button(tr("Przywróć", "Reset")).clicked() {
                    let default = UserSettings::default();
                    settings.roi_augments = default.roi_augments;
                    settings.roi_traits = default.roi_traits;
                    settings.roi_shop = default.roi_shop;
                    settings.roi_items = default.roi_items;
                    moved = true;
                }
            });
        }
        self.settings_dirty |= moved;
        if show || moved {
            self.preview.show(vec![
                (tr("Augmenty", "Augments"), settings.roi_augments),
                (tr("Traity", "Traits"), settings.roi_traits),
                (tr("Sklep", "Shop"), settings.roi_shop),
                (tr("Itemy", "Items"), settings.roi_items),
                (tr("Runda", "Round"), ROUND),
            ]);
        }
    }
}

impl eframe::App for App {
    /// Also runs while hidden, which is what lets the hotkey bring the window back.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // At the start, and whenever the game or the overlay is clicked.
        let focused = Some(ctx.input(|i| i.viewport().focused.unwrap_or(false)));
        if self.focused != focused {
            self.focused = focused;
            keep_on_top();
        }
        if self.visible {
            self.place = ctx.input(|i| {
                let viewport = i.viewport();
                let corner = viewport.outer_rect?.min;
                Some(egui::Rect::from_min_size(
                    corner,
                    viewport.inner_rect?.size(),
                ))
            });
        }
        while let Ok(event) = self.events.try_recv() {
            self.handle(event, ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let alpha = (self.store.settings.opacity * 255.0) as u8;
        let background = Frame::new()
            .fill(theme::background(alpha))
            .corner_radius(CornerRadius::same(8))
            .stroke(Stroke::new(1.0, GOLD.gamma_multiply(0.6)))
            // Windows 11 draws a line of its own over the edge.
            .outer_margin(Margin::same(1))
            .inner_margin(Margin::same(8));
        let compact = self.compact;
        let mut pin = false;
        let mut star = false;
        let mut planner = false;
        let rarity = self
            .opener
            .encounter
            .as_ref()
            .and_then(|id| self.store.encounter(id)?.favours?.rarity());
        let before = self.comp;
        let shown = theme::progress(ui.ctx(), self.opened, 0.35);
        egui::CentralPanel::default()
            .frame(background)
            .show(ui, |ui| {
                if compact {
                    ui.set_opacity(shown);
                    self.compact_bar(ui);
                    return;
                }
                Panel::top("title")
                    .show_separator_line(false)
                    .frame(Frame::new().inner_margin(Margin {
                        top: 4,
                        bottom: 8,
                        ..Margin::ZERO
                    }))
                    .show(ui, |ui| self.title_bar(ui));
                if self.status.is_some() {
                    Panel::bottom("status")
                        .frame(Frame::new().inner_margin(Margin::symmetric(0, 4)))
                        .show(ui, |ui| self.status_line(ui));
                }
                // New content slides in and fades from the background.
                let slide = ((1.0 - shown) * 36.0) as i8;
                egui::CentralPanel::default()
                    .frame(Frame::new().inner_margin(Margin {
                        top: slide,
                        ..Margin::ZERO
                    }))
                    .show(ui, |ui| {
                        ui.set_opacity(shown);
                        match self.tab {
                            // Owns its scroll area, because its list is virtualised.
                            Tab::Augments => {
                                augments_tab::show(
                                    ui,
                                    &self.store,
                                    self.icons.as_ref(),
                                    &mut self.augments,
                                    self.chosen.then_some(self.comp),
                                    rarity,
                                );
                            }
                            tab => {
                                ScrollArea::vertical().auto_shrink(false).show(
                                    ui,
                                    |ui| match tab {
                                        Tab::Start => {
                                            let grown = theme::progress(ui.ctx(), self.opened, 0.7);
                                            let open = start_tab::show(
                                                ui,
                                                &self.store,
                                                self.icons.as_ref(),
                                                &mut self.opener,
                                                &mut self.hints,
                                                &mut self.comp,
                                                grown,
                                            );
                                            if open {
                                                self.chosen = true;
                                                self.open_tab(Tab::Board);
                                            }
                                        }
                                        Tab::Board => {
                                            let header = board_tab::show(
                                                ui,
                                                &self.store,
                                                self.icons.as_ref(),
                                                &mut self.comp,
                                                &self.opener,
                                            );
                                            pin |= header.pin;
                                            star |= header.star;
                                            planner |= header.planner;
                                        }
                                        Tab::Tempo => {
                                            let view = View {
                                                store: &self.store,
                                                icons: self.icons.as_ref(),
                                            };
                                            let header = tempo_tab::show(
                                                ui,
                                                &view,
                                                &mut self.comp,
                                                &self.opener,
                                                &mut self.calculator,
                                            );
                                            pin |= header.pin;
                                            star |= header.star;
                                            planner |= header.planner;
                                        }
                                        Tab::Extras => {
                                            let view = View {
                                                store: &self.store,
                                                icons: self.icons.as_ref(),
                                            };
                                            let comp = self.chosen.then_some(self.comp);
                                            extras_tab::show(ui, &view, &mut self.extras, comp);
                                        }
                                        _ => self.settings_tab(ui),
                                    },
                                );
                            }
                        }
                    });
            });

        self.chosen |= pin || self.comp != before;
        if star {
            self.store.toggle_favourite(self.comp);
            self.settings_dirty = true;
        } else if self.comp != before {
            self.calculator.forget_target();
        }
        if planner || pin && self.store.settings.planner_on_pin {
            self.copy_for_planner(planner);
        }
        if pin {
            self.set_compact(true, &ui.ctx().clone());
        }
        if !compact {
            resize_grip(ui);
        }

        // Wait for the mouse button, so dragging a slider is one write.
        if self.settings_dirty && !ui.ctx().input(|i| i.pointer.any_down()) {
            self.settings_dirty = false;
            let rebound = {
                let mut config = self.scan_config.lock().unwrap_or_else(|e| e.into_inner());
                let rebound = config.keys != self.store.settings.keys;
                *config = scan_config(&self.store.settings, Arc::clone(&config.components));
                rebound
            };
            if rebound {
                self.hotkeys.reload();
            }
            if let Err(e) = self.store.save_settings() {
                self.status = Some(format!(
                    "{}: {e}",
                    tr("Nie zapisano ustawień", "Settings not saved")
                ));
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let Some(place) = self.place else {
            return;
        };
        let (full, bar) = if self.compact {
            (self.other_position, Some(place.min))
        } else {
            self.full_size = place.size();
            (Some(place.min), self.other_position)
        };
        let corner = |at: Pos2| [at.x, at.y];
        let window = Placement {
            full: full.map(corner),
            size: Some([self.full_size.x, self.full_size.y]),
            bar: bar.map(corner),
        };
        if window != self.store.settings.window {
            self.store.settings.window = window;
            // Nobody is left to show an error to.
            let _ = self.store.save_settings();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

fn key_picker(ui: &mut egui::Ui, keys: &mut Keys) -> bool {
    let actions: [(&str, KeyOf); 3] = [
        (tr("Pokaż / ukryj", "Show / hide"), |keys| &mut keys.show),
        (tr("Augmenty", "Augments"), |keys| &mut keys.augments),
        (tr("Traity i sklep", "Traits, shop"), |keys| &mut keys.state),
    ];
    let mut changed = false;
    for (index, (name, action)) in actions.into_iter().enumerate() {
        theme::row(ui, index == 0, name, "", |ui| {
            let current = *action(keys);
            egui::ComboBox::from_id_salt(name)
                .width(64.0)
                .selected_text(current.label())
                .show_ui(ui, |ui| {
                    for (key, _, label) in Key::ALL {
                        if ui.selectable_label(key == current, label).clicked() && key != current {
                            keys.rebind(action, key);
                            changed = true;
                        }
                    }
                });
        });
    }
    changed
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

fn tier_text(tier: Option<Tier>) -> RichText {
    match tier {
        Some(tier) => RichText::new(tier.label())
            .strong()
            .monospace()
            .color(tier_color(tier)),
        None => RichText::new("-").monospace().color(MUTED),
    }
}

/// Clicks in the header of the board and tempo tabs.
#[derive(Default)]
struct Header {
    /// Pin the comp to the bar.
    pin: bool,
    /// Mark the comp as a favourite, or no longer.
    star: bool,
    /// Copy the comp's code for the game's Team Planner.
    planner: bool,
}

/// Chooses between guides to the same comp, if there is more than one.
fn variant_switch(ui: &mut egui::Ui, store: &Store, selected: &mut usize) {
    let variants = store.variants(*selected);
    let Some(current) = variants.iter().position(|comp| comp == selected) else {
        return;
    };
    // The best rated one is compared with the next, the rest with the best.
    let Some(other) = variants.get(usize::from(current == 0)) else {
        return;
    };
    let names: Vec<String> = variants
        .iter()
        .enumerate()
        .map(|(place, comp)| {
            let tier = store.comps[*comp].tier.map_or("-", |tier| tier.label());
            format!("{} {} ({tier})", tr("Wariant", "Variant"), place + 1)
        })
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    ui.horizontal(|ui| {
        if let Some(place) = theme::segments(ui, 92.0, &names, current) {
            *selected = variants[place];
        }
        let text = differences(store, &store.comps[variants[current]], &store.comps[*other]);
        ui.add(egui::Label::new(RichText::new(text).small().color(MUTED)).truncate());
    });
}

/// Comp picker, shared by the board and tempo tabs.
fn comp_header(ui: &mut egui::Ui, store: &Store, selected: &mut usize) -> Header {
    let mut header = Header::default();
    let Some(current) = store.comps.get(*selected) else {
        return header;
    };
    ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        badge(ui, 20.0, current.tier);
        let hint = tr("Ulubiona: na górze listy", "Favourite: first on the list");
        let star = theme::star_button(ui, store.is_favourite(*selected));
        header.star = star.on_hover_text(hint).clicked();
        egui::ComboBox::from_id_salt("comp")
            .width((ui.available_width() - 8.0).min(240.0))
            .height(420.0)
            .selected_text(store.comp_name(store.lead(*selected)))
            .show_ui(ui, |ui| {
                for index in store.comp_order() {
                    ui.horizontal(|ui| {
                        badge(ui, 17.0, store.comps[index].tier);
                        if store.is_favourite(index) {
                            let size = vec2(12.0, 12.0);
                            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                            theme::paint_star(ui.painter(), rect.center(), 6.0, GOLD);
                        }
                        let current = store.lead(*selected) == index;
                        let title = ui.selectable_label(current, store.comp_name(index));
                        let hint = store.comps[index].origin.label();
                        // Picking the open comp again keeps its variant.
                        if title.on_hover_text(hint).clicked() && !current {
                            *selected = index;
                        }
                    });
                }
            });
        let hint = tr(
            "Mały pasek na czas gry: co kupić, złożyć i kiedy levelować",
            "A small bar for the game: what to buy, build and when to level",
        );
        header.pin = ui
            .button(tr("Przypnij pasek", "Pin to bar"))
            .on_hover_text(hint)
            .clicked();
        let hint = tr(
            "Kopiuje kompozycję jako kod. W grze otwórz Team Planner i wybierz Paste Team.",
            "Copies the comp as a code. In the game open Team Planner and choose Paste Team.",
        );
        header.planner = ui.button("Planner").on_hover_text(hint).clicked();
    });
    variant_switch(ui, store, selected);
    let trend = store.comp_trend(*selected).map(|(_, before)| before);
    let text: Vec<String> = store.patch().into_iter().chain(trend).collect();
    ui.label(RichText::new(text.join(" | ")).small().color(MUTED));
    header
}

fn comp_notes(ui: &mut egui::Ui, comp: &Comp) {
    if comp.notes.is_empty() {
        return;
    }
    section(ui, tr("Porady", "Tips"), |ui| {
        paragraphs(ui, comp.notes.iter().map(|note| note.get()));
    });
}
