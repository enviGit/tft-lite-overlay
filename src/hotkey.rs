//! Global hotkeys. The worker sleeps in GetMessageW, so it costs nothing until
//! a key is pressed. RegisterHotKey is used on purpose: no keyboard hooks.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
        mpsc::Sender,
    },
    thread,
    time::{Duration, Instant},
};

use eframe::egui;
use windows::Win32::{
    System::{
        Threading::{
            GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        },
        WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    },
    UI::{
        Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey},
        WindowsAndMessaging::{
            DispatchMessageW, GetMessageW, KillTimer, MSG, PostThreadMessageW, SetTimer, WM_APP,
            WM_HOTKEY, WM_TIMER,
        },
    },
};

use crate::{
    bench::{self, ARENA, ARENA_MAX_SIDE, Component},
    board::{SeenTrait, read_panel},
    capture::{SeeThrough, capture, keep_on_top},
    hud::{self, ROUND, TRAIT_ROWS},
    icons::Pack,
    lang::tr,
    marks::{Drawing, Marks},
    model::{DataSet, Keys, Roi, Round},
    ocr::{Ocr, find_augments, find_cards, find_placed},
    odds::Purse,
    sources::SyncResult,
    store::NameIndex,
    update::Release,
};

const SHOW_HIDE: i32 = 1;
const AUGMENTS: i32 = 2;
const STATE: i32 = 3;
const BOARD: i32 = 4;
/// Sent to the worker after the keys were changed in Options.
const RELOAD_KEYS: u32 = WM_APP;
/// There is something new to draw on the game, or nothing any more.
const DRAW: u32 = WM_APP + 1;
/// A click that does the same as the board key.
const TOGGLE_BOARD: u32 = WM_APP + 2;

/// After the augment key the choice is read again, so that rerolls show up on their own.
const FOLLOW_EVERY_MS: u32 = 1200;
const FOLLOW_AT_MOST: Duration = Duration::from_secs(90);
/// Reads without any augment after which the choice counts as closed.
const FOLLOW_MISSES: u8 = 3;
/// Tallest item strip worth comparing; more pixels only cost time.
const ITEMS_MAX_SIDE: u32 = 750;

type Cards = [Option<usize>; 3];

/// Keeps the shown cards steady while OCR misses one during an animation.
struct Follow {
    timer: usize,
    until: Instant,
    shown: Cards,
    misses: [u8; 3],
}

impl Follow {
    fn new(shown: Cards) -> Self {
        Self {
            timer: 0,
            until: Instant::now() + FOLLOW_AT_MOST,
            shown,
            misses: [0; 3],
        }
    }

    /// Takes a new read; returns true when a card changed.
    fn update(&mut self, found: Cards) -> bool {
        let before = self.shown;
        let closed = found.iter().all(Option::is_none);
        for (slot, card) in found.into_iter().enumerate() {
            if card.is_some() {
                self.shown[slot] = card;
                self.misses[slot] = 0;
            } else {
                self.misses[slot] = self.misses[slot].saturating_add(1);
                // Better "not recognised" than the augment from before a reroll.
                if self.misses[slot] >= 2 && !closed {
                    self.shown[slot] = None;
                }
            }
        }
        self.shown != before
    }

    fn is_over(&self) -> bool {
        self.misses.iter().all(|misses| *misses >= FOLLOW_MISSES) || Instant::now() >= self.until
    }
}

#[derive(Debug, Clone, Default)]
pub struct StateScan {
    pub traits: Vec<SeenTrait>,
    /// Champions on sale in the shop from left to right, repeats included.
    pub shop: Vec<usize>,
    /// Item name to the number on the item bench and on champions.
    pub items: BTreeMap<String, u8>,
    /// The player's own board was in sight.
    pub board_seen: bool,
    pub round: Option<Round>,
    pub purse: Purse,
    /// Traits that were there but could not be read.
    pub unread: usize,
}

pub enum Event {
    ToggleVisible,
    Augments(Result<Cards, String>),
    /// Cards that changed after a scan; `live` is false once following ends.
    AugmentsUpdate {
        cards: Cards,
        live: bool,
    },
    State(Result<StateScan, String>),
    /// The plan is wanted on the board of the game.
    Board,
    /// Splash art of a champion. None when there is no such picture.
    Art {
        id: String,
        pixels: Option<Vec<u8>>,
        last: bool,
    },
    Synced(Box<SyncResult>),
    Icons(Result<Pack, String>),
    /// A newer release, if there is one.
    Release(Result<Option<Release>, String>),
    /// The newer release is in place.
    Installed(Result<(), String>),
    Problem(String),
}

/// The part of the settings the worker needs.
#[derive(Clone)]
pub struct ScanConfig {
    pub keys: Keys,
    pub augments: Roi,
    pub traits: Roi,
    pub shop: Roi,
    /// None when reading items is switched off.
    pub items: Option<Roi>,
    /// Empty until the icons are loaded.
    pub components: Arc<[Component]>,
}

struct Worker {
    config: Arc<Mutex<ScanConfig>>,
    /// Created on first use, so the OCR engine takes no memory before that.
    ocr: Option<Ocr>,
    augments: NameIndex,
    traits: NameIndex,
    champions: NameIndex,
    follow: Option<Follow>,
    marks: Marks,
    drawing: Shared,
    /// XP that each level needs.
    xp: Vec<u32>,
}

type Shared = Arc<Mutex<Option<Drawing>>>;

/// Reaches the worker, which owns the hotkeys and what is drawn on the game.
pub struct Hotkeys {
    thread: Arc<AtomicU32>,
    drawing: Shared,
}

impl Hotkeys {
    /// Call after putting new keys into the config.
    pub fn reload(&self) {
        self.post(RELOAD_KEYS);
    }

    /// Replaces what is drawn on the game. None removes it.
    pub fn draw(&self, drawing: Option<Drawing>) {
        *self.drawing.lock().unwrap_or_else(|e| e.into_inner()) = drawing;
        self.post(DRAW);
    }

    pub fn toggle_board(&self) {
        self.post(TOGGLE_BOARD);
    }

    fn post(&self, message: u32) {
        let thread = self.thread.load(Ordering::SeqCst);
        // SAFETY: carries no pointers. If the worker is still starting, this
        // fails; it reads the newest keys anyway.
        let _ =
            unsafe { PostThreadMessageW(thread, message, Default::default(), Default::default()) };
    }
}

pub fn spawn(
    ctx: egui::Context,
    data: &DataSet,
    config: Arc<Mutex<ScanConfig>>,
    sender: Sender<Event>,
) -> Hotkeys {
    let thread_id = Arc::new(AtomicU32::new(0));
    let worker_id = Arc::clone(&thread_id);
    let drawing = Shared::default();
    let worker_drawing = Arc::clone(&drawing);
    let augments = NameIndex::augments(data);
    let traits = NameIndex::traits(data);
    let champions = NameIndex::champions(data);
    let xp = data.shop.as_ref().map(|shop| shop.xp.clone());
    let thread_sender = sender.clone();
    let spawned = thread::Builder::new()
        .name("hotkeys".into())
        .spawn(move || {
            // SAFETY: a plain query. Stored before the config is first read.
            worker_id.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
            // Made here, because windows must stay on their thread.
            let worker = Worker {
                config,
                ocr: None,
                augments,
                traits,
                champions,
                follow: None,
                marks: Marks::default(),
                drawing: worker_drawing,
                xp: xp.unwrap_or_default(),
            };
            worker.run(&ctx, &thread_sender);
        });
    if let Err(e) = spawned {
        let _ = sender.send(Event::Problem(format!(
            "{}: {e}",
            tr("skróty nie działają", "hotkeys do not work")
        )));
    }
    Hotkeys {
        thread: thread_id,
        drawing,
    }
}

impl Worker {
    fn run(mut self, ctx: &egui::Context, sender: &Sender<Event>) {
        // SAFETY: affects only this thread, which owns no COM objects yet.
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            // Let the game win any fight for CPU time during OCR.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        self.register_keys(ctx, sender);

        let mut message = MSG::default();
        // SAFETY: `message` is a valid, writable MSG. -1 means error, 0 WM_QUIT.
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            if !message.hwnd.is_invalid() {
                // For the window with the drawings.
                // SAFETY: `message` came from GetMessageW.
                unsafe { DispatchMessageW(&message) };
                continue;
            }
            match message.message {
                RELOAD_KEYS => {
                    self.register_keys(ctx, sender);
                    continue;
                }
                DRAW => {
                    let drawing = self.drawing.lock();
                    let drawing = drawing.unwrap_or_else(|e| e.into_inner()).take();
                    match drawing {
                        Some(drawing) => self.marks.draw(&drawing),
                        None => self.marks.clear(),
                    }
                    continue;
                }
                WM_HOTKEY => {
                    keep_on_top();
                    self.marks.aim();
                }
                _ => {}
            }
            let event = match (message.message, message.wParam.0 as i32) {
                (WM_TIMER, _) if self.marks.time_is_up(message.wParam.0) => continue,
                (WM_TIMER, _) => match self.follow_up() {
                    Some(event) => event,
                    None => continue,
                },
                (WM_HOTKEY, SHOW_HIDE) => Event::ToggleVisible,
                (WM_HOTKEY, BOARD) | (TOGGLE_BOARD, _) => {
                    if self.marks.has_board() {
                        self.marks.clear();
                        continue;
                    }
                    Event::Board
                }
                (WM_HOTKEY, AUGMENTS) => {
                    // Own drawings must not end up in the picture.
                    self.marks.clear();
                    let cards = self.scan_augments();
                    self.stop_following();
                    if let Ok(cards) = &cards
                        && cards.iter().any(Option::is_some)
                    {
                        self.start_following(*cards);
                    }
                    Event::Augments(cards)
                }
                (WM_HOTKEY, STATE) => {
                    self.marks.clear();
                    match self.open_choice() {
                        // One key is enough: the choice covers the board anyway.
                        Some(cards) => {
                            self.stop_following();
                            self.start_following(cards);
                            Event::Augments(Ok(cards))
                        }
                        None => Event::State(self.scan_state()),
                    }
                }
                _ => continue,
            };
            if sender.send(event).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    }

    fn register_keys(&self, ctx: &egui::Context, sender: &Sender<Event>) {
        let keys = self.config().keys;
        let wanted = [
            (SHOW_HIDE, keys.show),
            (AUGMENTS, keys.augments),
            (STATE, keys.state),
            (BOARD, keys.board),
        ];
        // All of them first, because two actions may have swapped keys.
        for (id, _) in wanted {
            // SAFETY: fails harmlessly for a key that was not registered.
            let _ = unsafe { UnregisterHotKey(None, id) };
        }
        for (id, key) in wanted {
            // SAFETY: no window handle; the hotkey posts to this thread's queue.
            if unsafe { RegisterHotKey(None, id, MOD_NOREPEAT, key.code()) }.is_err() {
                let _ = sender.send(Event::Problem(format!(
                    "{}: {}",
                    key.label(),
                    tr(
                        "klawisz zajął inny program, wybierz inny w Opcjach",
                        "taken by another program, pick another key in Options"
                    )
                )));
                ctx.request_repaint();
            }
        }
    }

    fn start_following(&mut self, cards: Cards) {
        let mut follow = Follow::new(cards);
        // SAFETY: no window and no callback; WM_TIMER lands in this queue.
        follow.timer = unsafe { SetTimer(None, 0, FOLLOW_EVERY_MS, None) };
        self.follow = Some(follow);
    }

    fn stop_following(&mut self) {
        if let Some(follow) = self.follow.take() {
            // SAFETY: the timer was created by this thread.
            let _ = unsafe { KillTimer(None, follow.timer) };
        }
    }

    /// One more read of the augment choice. None when nothing changed.
    fn follow_up(&mut self) -> Option<Event> {
        self.follow.as_ref()?;
        let found = self.scan_augments().unwrap_or_default();
        self.marks.show_grades(found.iter().any(Option::is_some));
        let follow = self.follow.as_mut()?;
        let changed = follow.update(found);
        let (cards, live) = (follow.shown, !follow.is_over());
        if !live {
            self.stop_following();
            self.marks.clear_grades();
        }
        (changed || !live).then_some(Event::AugmentsUpdate { cards, live })
    }

    fn config(&self) -> ScanConfig {
        self.config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn ocr(&mut self) -> Result<&Ocr, String> {
        if self.ocr.is_none() {
            self.ocr = Some(Ocr::new()?);
        }
        self.ocr
            .as_ref()
            .ok_or_else(|| tr("brak OCR", "no OCR").into())
    }

    /// The cards when augments are on offer right now. Costs a second read
    /// only in the rounds that have them.
    fn open_choice(&mut self) -> Option<Cards> {
        let see_through = SeeThrough::new();
        let image = capture(ROUND, 1, hud::ROUND_SIDE).ok()?;
        drop(see_through);
        let round = hud::read_round(self.ocr().ok()?, &image).ok()??;
        if !round.has_augments() {
            return None;
        }
        let cards = self.scan_augments().ok()?;
        // A single name could be a misread word on the board.
        (cards.iter().flatten().count() >= 2).then_some(cards)
    }

    fn scan_augments(&mut self) -> Result<Cards, String> {
        let roi = self.config().augments;
        let ocr = self.ocr()?;
        let see_through = SeeThrough::new();
        let image = capture(roi, 2, ocr.max_side)?;
        drop(see_through);
        let lines = ocr.read(&image)?;
        Ok(find_augments(&lines, &self.augments))
    }

    fn scan_state(&mut self) -> Result<StateScan, String> {
        let config = self.config();
        // Creates it on first use; borrowed as a field next to the names.
        self.ocr()?;
        let Some(ocr) = &self.ocr else {
            return Err(tr("brak OCR", "no OCR").into());
        };
        let see_through = SeeThrough::new();
        let panel = capture(config.traits, 2, ocr.max_side)?;
        let shop = capture(config.shop, 2, ocr.max_side)?;
        let round = capture(ROUND, 1, hud::ROUND_SIDE)?;
        let rows = capture(TRAIT_ROWS, 1, hud::ROWS_SIDE)?;
        let level = capture(hud::LEVEL, 1, hud::LEVEL_SIDE)?;
        let gold = capture(hud::GOLD, 1, hud::GOLD_SIDE)?;
        let bench = config
            .items
            .filter(|_| !config.components.is_empty())
            .map(|roi| capture(roi, 1, ITEMS_MAX_SIDE))
            .transpose()?;
        let arena = bench
            .as_ref()
            .map(|_| capture(ARENA, 1, ARENA_MAX_SIDE))
            .transpose()?;
        let small_shop = capture(config.shop, 1, ocr.max_side)?;
        // All pictures are taken, so the overlay hides for the shortest time.
        drop(see_through);
        let mut shop = ocr.read(&shop)?;
        shop.extend(ocr.read(&small_shop)?);
        let round = hud::read_round(ocr, &round)?;
        let purse = hud::read_purse(ocr, &level, &gold, &self.xp)?;

        // Row by row finds nearly everything, but only where the usual
        // interface has its rows. The whole panel follows the set region.
        let rows = hud::read_traits(ocr, &rows, &self.traits)?;
        let mut traits = if rows.names.is_empty() || rows.unread > 0 {
            find_placed(&ocr.read(&panel)?, &self.traits)
        } else {
            Vec::new()
        };
        let extra = traits
            .iter()
            .filter(|(name, _)| rows.names.iter().all(|(other, _)| other != name))
            .count();
        let unread = rows.unread.saturating_sub(extra);
        for (name, left) in rows.names {
            if traits.iter().all(|(known, _)| *known != name) {
                let roi = config.traits;
                traits.push((name, (left - roi.x) / roi.w));
            }
        }
        let mut items = bench
            .map(|bench| bench::count(&bench, &config.components))
            .unwrap_or_default();
        let worn = arena.and_then(|arena| bench::worn(&arena, &config.components));
        let board_seen = worn.is_some();
        for (name, held) in worn.into_iter().flatten() {
            *items.entry(name).or_insert(0) += held;
        }
        Ok(StateScan {
            items,
            board_seen,
            round,
            purse,
            unread,
            traits: read_panel(&traits, config.traits, (panel.width, panel.height)),
            shop: find_cards(&shop, &self.champions),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_rerolls_and_ends_when_the_choice_closes() {
        let mut follow = Follow::new([Some(1), Some(2), Some(3)]);
        assert!(!follow.update([Some(1), Some(2), Some(3)]));
        // One missed read during the animation, then the new card.
        assert!(!follow.update([Some(1), None, Some(3)]));
        assert!(follow.update([Some(1), Some(9), Some(3)]));
        assert_eq!(follow.shown, [Some(1), Some(9), Some(3)]);
        // A card that stays unreadable must not keep its old name.
        assert!(!follow.update([None, Some(9), Some(3)]));
        assert!(follow.update([None, Some(9), Some(3)]));
        assert_eq!(follow.shown[0], None);
        // Closed: the last cards stay visible.
        for _ in 0..FOLLOW_MISSES {
            assert!(!follow.is_over());
            assert!(!follow.update([None; 3]));
        }
        assert!(follow.is_over());
        assert_eq!(follow.shown, [None, Some(9), Some(3)]);
    }
}
