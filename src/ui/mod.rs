//! Window frame, tabs and settings. Repaints only on input or a hotkey event.

mod augments_tab;
mod board_tab;
mod comps_tab;
mod extras_tab;
mod hints;
mod now_tab;
mod odds_panel;
mod on_game;
mod practice_tab;
mod splash;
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
    self, Align, Align2, Button, CornerRadius, FontId, Frame, Layout, Margin, Panel, Pos2,
    ResizeDirection, RichText, ScrollArea, Sense, Slider, Stroke, UiBuilder, Vec2, ViewportCommand,
    pos2, vec2,
};

use crate::{
    art::Gallery,
    bench::Component,
    board,
    capture::keep_on_top,
    hints::{self as scan_hints, Hint},
    hotkey::{self, Event, Hotkeys, ScanConfig},
    hud::ROUND,
    icons::{Icons, Jobs, Pack},
    lang::{Lang, tr},
    model::{Comp, Key, KeyOf, Keys, Mode, Placement, Round, Tier, UserSettings},
    odds::Calculator,
    preview::Preview,
    sources::{self, Lookup},
    store::Store,
    suggest::{Opener, differences, is_new_game},
    update::{self, Release},
};

use splash::Side;
use theme::{
    ACCENT, GOLD, LINE, MUTED, WARN, badge, bold, card, cost_color, heading, paragraphs, section,
    tier_color,
};

/// Wide enough for all 16 champions of cost 3 in one row.
pub const SIZE: Vec2 = vec2(530.0, 620.0);
pub const MIN_SIZE: Vec2 = vec2(520.0, 300.0);
/// In Options, after this long.
const CHECK_AGAIN: Duration = Duration::from_secs(10 * 60);
/// The start screen: as narrow as a glance needs, and as tall as its content.
pub const NOW_SIZE: Vec2 = vec2(400.0, 330.0);
pub const NOW_MIN: Vec2 = vec2(400.0, 80.0);
/// Frame and margins below the content of the start screen.
const NOW_EDGE: f32 = 9.0;
const PARKED: Pos2 = pos2(-20_000.0, -20_000.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// What to do right now; the only page needed during a round.
    Now,
    /// Corrects what the player holds.
    Held,
    Comps,
    /// One comp: its board and items, its levels and rolls, or a drill.
    Board,
    Tempo,
    Practice,
    Augments,
    Extras,
    Settings,
}

impl Tab {
    /// `--tab=board` opens a given tab; used by the CI smoke test.
    pub fn from_args(args: impl Iterator<Item = String>) -> Self {
        for arg in args {
            match arg.as_str() {
                "--tab=held" => return Tab::Held,
                "--tab=comps" => return Tab::Comps,
                "--tab=board" => return Tab::Board,
                "--tab=tempo" => return Tab::Tempo,
                "--tab=practice" => return Tab::Practice,
                "--tab=augments" => return Tab::Augments,
                "--tab=extras" => return Tab::Extras,
                "--tab=settings" => return Tab::Settings,
                _ => {}
            }
        }
        Tab::Now
    }

    /// Needs the large window. The rest is for browsing between rounds.
    pub fn is_large(self) -> bool {
        self != Tab::Now
    }

    /// The entry of the title bar that this page belongs to.
    fn entry(self) -> Self {
        match self {
            Tab::Held => Tab::Now,
            Tab::Board | Tab::Tempo | Tab::Practice => Tab::Comps,
            Tab::Extras => Tab::Augments,
            other => other,
        }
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

/// The window grows with its content and must not reach over the edge.
struct Moved {
    /// Where the player had put it.
    home: Pos2,
    /// Where it was when it was told to move, and where to.
    from: Pos2,
    to: Pos2,
}

/// What the tabs need to draw champions and items.
struct View<'a> {
    store: &'a Store,
    icons: Option<&'a Icons>,
    art: &'a Gallery,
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
    /// Index into `store.comps`: the plan for this game.
    comp: usize,
    /// The player picked that comp; until then it is only the top one.
    chosen: bool,
    /// The comp whose guide is open, which may be another one.
    viewed: usize,
    opener: Opener,
    /// The last one that was read.
    round: Option<Round>,
    /// The shop, level and gold are still those of the last scan. An augment
    /// choice opens a new round, with another shop.
    fresh: bool,
    /// What was held and which comp was on after the last state scan.
    scanned: (Opener, usize),
    calculator: Calculator,
    /// What the last scan says about payouts and unlocks. Clicks do not
    /// change it, so nothing moves under the mouse.
    hints: Vec<Hint>,
    /// The numbers of the scan regions are on show in Options.
    regions_open: bool,
    extras: extras_tab::State,
    practice: practice_tab::State,
    art: Gallery,
    /// Place of the window in the last frame, for saving it at the end.
    place: Option<egui::Rect>,
    preview: Preview,
    /// The part of the start screen that is unfolded before there is a plan.
    unfolded: now_tab::Unfolded,
    /// Only the advice is left of the start screen.
    folded: bool,
    /// The window has its large size.
    large: bool,
    /// The large size, while the window is small.
    full_size: Vec2,
    /// Height that the start screen asked for last.
    asked: f32,
    /// Set when the window was moved to fit on the screen.
    moved: Option<Moved>,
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
        let full_size = store
            .settings
            .window
            .size
            .map_or(SIZE, |[width, height]| vec2(width, height).max(MIN_SIZE));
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
            viewed: 0,
            opener: Opener::default(),
            round: None,
            fresh: false,
            scanned: (Opener::default(), 0),
            calculator: Calculator::default(),
            hints: Vec::new(),
            regions_open: false,
            extras: extras_tab::State::default(),
            practice: practice_tab::State::default(),
            art: Gallery::default(),
            place: None,
            preview: Preview::default(),
            unfolded: now_tab::Unfolded::default(),
            folded: false,
            large: tab.is_large(),
            full_size,
            asked: 0.0,
            moved: None,
            opened: None,
            icons: None,
            logo: load_logo(ctx),
        };
        app.comp = app.store.comp_order().first().copied().unwrap_or(0);
        app.viewed = app.comp;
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
                self.fresh &= !self.augments.live;
                self.augments.scanned = None;
                self.augments.update(&self.store, found);
                self.draw_grades();
                self.open_tab(Tab::Now);
                self.set_visible(true, ctx);
            }
            Event::AugmentsUpdate { cards, live } => {
                self.augments.live = live;
                // Not after "clear".
                if self.augments.scanned.is_some() {
                    self.augments.update(&self.store, cards);
                }
                if live {
                    self.draw_grades();
                }
            }
            Event::Board => {
                // The open guide counts only while it can be seen.
                let guide = matches!(self.tab, Tab::Board | Tab::Tempo | Tab::Practice);
                let comp = if self.visible && guide {
                    Some(self.viewed)
                } else {
                    self.chosen.then_some(self.comp)
                };
                let view = View {
                    store: &self.store,
                    icons: self.icons.as_ref(),
                    art: &self.art,
                };
                self.hotkeys.draw(Some(on_game::board(&view, comp)));
            }
            Event::Art { id, pixels, last } => self.art.receive(ctx, id, pixels, last),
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
                self.fresh = true;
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
                self.augments.live = false;
                self.open_tab(Tab::Now);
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
                self.viewed = self.comp;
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
        } else {
            // Hidden means out of the way altogether.
            self.hotkeys.draw(None);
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

    /// Puts the grades on the cards of the game.
    fn draw_grades(&self) {
        let cards = self.augments.scanned.filter(|_| self.augments.live);
        if !self.store.settings.draw_grades {
            return;
        }
        let view = View {
            store: &self.store,
            icons: self.icons.as_ref(),
            art: &self.art,
        };
        let comp = self.chosen.then_some(self.comp);
        self.hotkeys
            .draw(cards.map(|cards| on_game::grades(&view, cards, comp)));
    }

    /// Back to the size of the first start, in the middle of the screen.
    fn reset_window(&mut self, ctx: &egui::Context) {
        self.full_size = SIZE;
        self.moved = None;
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

    /// Gives the window the size of the open page. It stays where it is, unless
    /// the large one would reach over the edge of the screen.
    fn fit_window(&mut self, ctx: &egui::Context) {
        let large = self.tab.is_large();
        if self.large == large {
            return;
        }
        self.large = large;
        let inner = ctx.input(|i| i.viewport().inner_rect);
        if large {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(self.full_size));
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_SIZE));
            self.keep_on_screen(self.full_size, ctx);
        } else {
            if let Some(inner) = inner {
                self.full_size = inner.size().max(MIN_SIZE);
            }
            self.asked = 0.0;
            ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(NOW_MIN));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(NOW_SIZE));
            self.keep_on_screen(NOW_SIZE, ctx);
        }
    }

    /// Moves a window that is about to be `size` large back onto the screen,
    /// and to its old place as soon as it fits there again.
    fn keep_on_screen(&mut self, size: Vec2, ctx: &egui::Context) {
        let (outer, screen) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().monitor_size));
        let (Some(outer), Some(screen)) = (outer.filter(|_| self.visible), screen) else {
            return;
        };
        let here = outer.min;
        // The system may not have carried out the last move yet.
        let last = self
            .moved
            .take()
            .filter(|moved| here.distance(moved.to) < 3.0 || here.distance(moved.from) < 3.0);
        let home = last.as_ref().map_or(here, |moved| moved.home);
        // Places outside belong to another screen of unknown size.
        if !egui::Rect::from_min_size(Pos2::ZERO, screen).contains(home) {
            return;
        }
        let to = home.min((screen - size).max(Vec2::ZERO).to_pos2());
        if to != last.map_or(here, |moved| moved.to) {
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(to));
        }
        self.moved = Some(Moved {
            home,
            from: here,
            to,
        });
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

    /// The start screen; makes the window as tall as what it has to say.
    fn now(&mut self, ui: &mut egui::Ui) {
        let view = View {
            store: &self.store,
            icons: self.icons.as_ref(),
            art: &self.art,
        };
        let game = now_tab::Game {
            opener: &mut self.opener,
            unfolded: &mut self.unfolded,
            calculator: &self.calculator,
            augments: &self.augments,
            round: self.round,
            fresh: self.fresh,
            hints: &self.hints,
        };
        let plan = self.chosen.then_some(self.comp);
        let output = now_tab::show(ui, &view, game, plan, self.folded);
        if let Some(comp) = output.pick {
            self.choose(comp);
        }
        if output.draw {
            self.hotkeys.toggle_board();
        }
        if output.forget {
            self.chosen = false;
            self.folded = false;
        }
        if let Some(tab) = output.open {
            self.viewed = self.comp;
            self.open_tab(tab);
        }
        self.status_line(ui);

        let top = ui.ctx().content_rect().top();
        let height = (ui.cursor().top() - top + NOW_EDGE).ceil();
        // Asked for once, in case the system does not allow this size.
        if (height - self.asked).abs() >= 1.0 {
            self.asked = height;
            let size = vec2(NOW_SIZE.x, height);
            ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(size));
            self.keep_on_screen(size, ui.ctx());
        }
    }

    /// Makes a comp the plan for this game.
    fn choose(&mut self, comp: usize) {
        self.comp = comp;
        self.viewed = comp;
        self.chosen = true;
        self.unfolded = now_tab::Unfolded::Nothing;
        self.calculator.forget_target();
        self.open_tab(Tab::Now);
    }

    /// Pages that need the large window, apart from the augments.
    fn page(&mut self, ui: &mut egui::Ui) {
        match self.tab {
            Tab::Held => {
                let view = View {
                    store: &self.store,
                    icons: self.icons.as_ref(),
                    art: &self.art,
                };
                if start_tab::show(ui, &view, &mut self.opener, &mut self.hints) {
                    self.open_tab(Tab::Now);
                }
            }
            Tab::Comps => {
                let view = View {
                    store: &self.store,
                    icons: self.icons.as_ref(),
                    art: &self.art,
                };
                let plan = self.chosen.then_some(self.comp);
                if let Some(comp) = comps_tab::show(ui, &view, &self.opener, plan) {
                    self.viewed = comp;
                    self.open_tab(Tab::Board);
                }
            }
            Tab::Board | Tab::Tempo | Tab::Practice => self.guide(ui),
            Tab::Extras => {
                let view = View {
                    store: &self.store,
                    icons: self.icons.as_ref(),
                    art: &self.art,
                };
                let comp = self.chosen.then_some(self.comp);
                extras_tab::show(ui, &view, &mut self.extras, comp);
            }
            _ => self.settings_tab(ui),
        }
    }

    /// Everything about one comp.
    fn guide(&mut self, ui: &mut egui::Ui) {
        let plan = self.chosen.then_some(self.comp);
        let view = View {
            store: &self.store,
            icons: self.icons.as_ref(),
            art: &self.art,
        };
        let header = comp_header(ui, &view, &mut self.viewed, plan);
        let pages = [Tab::Board, Tab::Tempo, Tab::Practice];
        let names = [
            tr("Plansza i itemy", "Board and items"),
            tr("Poziomy i rolowanie", "Levels and rolls"),
            tr("Trening", "Practice"),
        ];
        let current = pages.iter().position(|page| *page == self.tab);
        let clicked = theme::segments(ui, 140.0, &names, current.unwrap_or(0));
        ui.add_space(4.0);
        match self.tab {
            Tab::Tempo => {
                tempo_tab::show(ui, &view, self.viewed, &self.opener, &mut self.calculator);
            }
            Tab::Practice => {
                if let Some(comp) = self.store.comps.get(self.viewed) {
                    practice_tab::show(ui, &view, comp, &mut self.practice);
                }
            }
            _ => board_tab::show(ui, &view, &mut self.viewed, &self.opener),
        }
        if let Some(index) = clicked {
            self.open_tab(pages[index]);
        }
        if header.draw {
            self.hotkeys.toggle_board();
        }
        if header.star {
            self.store.toggle_favourite(self.viewed);
            self.settings_dirty = true;
        }
        if header.back {
            self.open_tab(Tab::Comps);
        }
        if header.play {
            self.choose(self.viewed);
        }
    }

    /// One row for everything there is to look up.
    fn library_switch(&mut self, ui: &mut egui::Ui) {
        use extras_tab::Page;
        let pages = [Page::Unlocks, Page::Payouts, Page::Pool, Page::Eggs];
        let names = [
            tr("Augmenty", "Augments"),
            tr("Odblokowania", "Unlocks"),
            tr("Wypłaty", "Payouts"),
            tr("Pula postaci", "Champion pool"),
            tr("Sekrety i triki", "Secrets"),
        ];
        let current = match self.tab {
            Tab::Extras => {
                1 + pages
                    .iter()
                    .position(|p| *p == self.extras.page)
                    .unwrap_or(0)
            }
            _ => 0,
        };
        if let Some(index) = theme::segments(ui, 100.0, &names, current) {
            if index > 0 {
                self.extras.page = pages[index - 1];
                self.open_tab(Tab::Extras);
            } else {
                self.open_tab(Tab::Augments);
            }
        }
        ui.add_space(4.0);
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
                (Tab::Now, tr("Teraz", "Now")),
                (Tab::Comps, tr("Kompozycje", "Comps")),
                (Tab::Augments, tr("Wiedza", "Library")),
            ] {
                if theme::tab(ui, name, self.tab.entry() == tab).clicked() && self.tab != tab {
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
                ui.add_space(4.0);
                // Applies to every tab, so it lives next to them.
                self.settings_dirty |= mode_switch(ui, &mut self.store);
                if self.tab == Tab::Now && self.chosen && !self.augments.live {
                    ui.add_space(4.0);
                    let hint = if self.folded {
                        tr("Pokaż cały plan", "Show the whole plan")
                    } else {
                        tr("Zostaw same porady", "Leave only the advice")
                    };
                    if theme::fold_button(ui, self.folded)
                        .on_hover_text(hint)
                        .clicked()
                    {
                        self.folded = !self.folded;
                    }
                }
                // The cards belong to a later round than the last full scan.
                if let Some(round) = self.round.filter(|_| self.fresh) {
                    ui.add_space(4.0);
                    let text = RichText::new(round.to_string())
                        .font(bold(13.5))
                        .color(GOLD);
                    ui.label(text).on_hover_text(tr(
                        "Runda z ostatniego odczytu",
                        "The round of the last scan",
                    ));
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
            let name = tr(
                "Oceny augmentów na kartach w grze",
                "Augment grades on the cards in the game",
            );
            theme::row(ui, false, name, "", |ui| {
                self.settings_dirty |= theme::toggle(ui, &mut settings.draw_grades);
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
            .stroke(Stroke::new(1.0, LINE))
            // Windows 11 draws a line of its own over the edge.
            .outer_margin(Margin::same(1))
            .inner_margin(Margin::same(8));
        let rarity = self
            .opener
            .encounter
            .as_ref()
            .and_then(|id| self.store.encounter(id)?.favours?.rarity());
        let shown = theme::progress(ui.ctx(), self.opened, 0.35);
        let large = self.tab.is_large();
        egui::CentralPanel::default()
            .frame(background)
            .show(ui, |ui| {
                Panel::top("title")
                    .show_separator_line(false)
                    .frame(Frame::new().inner_margin(Margin {
                        top: 4,
                        bottom: 8,
                        ..Margin::ZERO
                    }))
                    .show(ui, |ui| self.title_bar(ui));
                if !large {
                    egui::CentralPanel::default()
                        .frame(Frame::new())
                        .show(ui, |ui| {
                            ui.set_opacity(shown);
                            self.now(ui);
                        });
                    return;
                }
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
                        if matches!(self.tab, Tab::Augments | Tab::Extras) {
                            self.library_switch(ui);
                        }
                        // Owns its scroll area, because its list is virtualised.
                        if self.tab == Tab::Augments {
                            let view = View {
                                store: &self.store,
                                icons: self.icons.as_ref(),
                                art: &self.art,
                            };
                            augments_tab::show(
                                ui,
                                &view,
                                &mut self.augments,
                                self.chosen.then_some(self.comp),
                                rarity,
                            );
                            return;
                        }
                        ScrollArea::vertical()
                            .auto_shrink(false)
                            .show(ui, |ui| self.page(ui));
                    });
            });
        if large {
            resize_grip(ui);
        }
        let ctx = ui.ctx().clone();
        self.fit_window(&ctx);
        // The same patch as the icons.
        let version = &self.store.data.data_version;
        self.art
            .load(&ctx, self.store.cache_dir(), version, &self.sender);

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
        if self.large {
            self.full_size = place.size();
        }
        let window = Placement {
            full: Some([place.min.x, place.min.y]),
            size: Some([self.full_size.x, self.full_size.y]),
            // Only older versions have a bar with a place of its own.
            bar: self.store.settings.window.bar,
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
    let actions: [(&str, KeyOf); 4] = [
        (tr("Pokaż / ukryj", "Show / hide"), |keys| &mut keys.show),
        (tr("Tylko augmenty", "Augments only"), |keys| {
            &mut keys.augments
        }),
        (tr("Odczytaj grę", "Read the game"), |keys| &mut keys.state),
        (
            tr("Plan na planszy w grze", "Plan on the board of the game"),
            |keys| &mut keys.board,
        ),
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

fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Ranked => "Ranked",
        Mode::DoubleUp => "Double Up",
    }
}

/// Returns true when the mode changed.
fn mode_switch(ui: &mut egui::Ui, store: &mut Store) -> bool {
    let mode = store.settings.mode;
    let other = match mode {
        Mode::Ranked => Mode::DoubleUp,
        Mode::DoubleUp => Mode::Ranked,
    };
    let hint = format!(
        "{}\n{} {}",
        mode_label(mode),
        tr("Kliknij, aby przełączyć na", "Click to switch to"),
        mode_label(other)
    );
    let button = theme::mode_button(ui, mode == Mode::DoubleUp);
    let clicked = button.on_hover_text(hint).clicked();
    if clicked {
        store.settings.mode = other;
    }
    clicked
}

/// Clicks in the header of a guide.
#[derive(Default)]
struct Header {
    /// Back to the list.
    back: bool,
    /// Make it the plan.
    play: bool,
    /// Mark the comp as a favourite, or no longer.
    star: bool,
    /// Show it on the board of the game, or no longer.
    draw: bool,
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

/// Name and results of a comp, with what can be done with it.
fn comp_header(
    ui: &mut egui::Ui,
    view: &View,
    selected: &mut usize,
    plan: Option<usize>,
) -> Header {
    let mut header = Header::default();
    let store = view.store;
    let Some(current) = store.comps.get(*selected) else {
        return header;
    };
    let width = (ui.available_width() - 10.0).max(300.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 72.0), Sense::hover());
    ui.painter().rect_filled(rect, 8.0, theme::CARD);
    if let Some(carry) = &current.carry {
        let art = rect.with_min_x(rect.left() + width * 0.42);
        view.splash(ui.painter(), art, carry, Side::Right, 0.8);
    }
    let line = rect.shrink2(vec2(9.0, 7.0)).with_max_y(rect.top() + 37.0);
    let line = UiBuilder::new()
        .max_rect(line)
        .layout(Layout::left_to_right(Align::Center));
    // A scope would move the cursor back into the card.
    {
        let ui = &mut ui.new_child(line);
        header.back = ui.button(tr("Lista", "List")).clicked();
        badge(ui, 22.0, current.tier);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if plan == Some(*selected) {
                let text = RichText::new(tr("Twój plan", "Your plan"));
                ui.label(text.font(bold(13.5)).color(ACCENT));
            } else {
                let text = RichText::new(tr("Gram to", "Play this")).font(bold(13.5));
                header.play = ui.button(text.color(GOLD)).clicked();
            }
            let hint = tr("Ulubiona: na górze listy", "Favourite: first on the list");
            let star = theme::star_button(ui, store.is_favourite(*selected));
            header.star = star.on_hover_text(hint).clicked();
            header.draw = board_button(ui, store).clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let name = RichText::new(store.comp_name(*selected)).font(bold(17.0));
                ui.add(egui::Label::new(name).truncate());
            });
        });
    }
    let mode = mode_label(store.settings.mode);
    let text = match store.comp_stat(*selected) {
        Some(stat) => format!(
            "{mode}: {} {:.2} ({} {})",
            tr("średnie miejsce", "average placement"),
            stat.average,
            stat.games,
            tr("gier, najbliższa plansza", "games, closest board"),
        ),
        None => current.style.clone(),
    };
    let trend = store.comp_trend(*selected);
    let text = trend.map_or(text.clone(), |(_, before)| format!("{text} | {before}"));
    let parts = [Some(text).filter(|text| !text.is_empty()), store.patch()];
    let text: Vec<String> = parts.into_iter().flatten().collect();
    ui.painter().with_clip_rect(rect).text(
        pos2(rect.left() + 11.0, rect.bottom() - 17.0),
        Align2::LEFT_CENTER,
        text.join(" | "),
        FontId::proportional(12.0),
        MUTED,
    );
    variant_switch(ui, store, selected);
    header
}

/// Puts a comp on the board of the game.
fn board_button(ui: &mut egui::Ui, store: &Store) -> egui::Response {
    let hint = format!(
        "{} ({})",
        tr("Pokaż na planszy w grze", "Show on the board of the game"),
        store.settings.keys.board.label()
    );
    theme::board_button(ui).on_hover_text(hint)
}

fn comp_notes(ui: &mut egui::Ui, comp: &Comp) {
    if comp.notes.is_empty() {
        return;
    }
    section(ui, tr("Porady", "Tips"), |ui| {
        paragraphs(ui, comp.notes.iter().map(|note| note.get()));
    });
}
