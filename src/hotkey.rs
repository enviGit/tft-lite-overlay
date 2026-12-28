//! Global hotkeys. The worker sleeps in GetMessageW, so it costs nothing until
//! a key is pressed. RegisterHotKey is used on purpose: no keyboard hooks.

use std::{
    collections::{BTreeMap, BTreeSet},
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
            GetMessageW, KillTimer, MSG, PostThreadMessageW, SetTimer, WM_APP, WM_HOTKEY, WM_TIMER,
        },
    },
};

use crate::{
    bench::{self, ARENA, ARENA_MAX_SIDE, Component},
    board::{SeenTrait, read_panel},
    capture::{SeeThrough, capture, keep_on_top},
    icons::Pack,
    lang::tr,
    model::{DataSet, Keys, Roi, Round},
    ocr::{Ocr, find_augments, find_names, find_placed},
    sources::SyncResult,
    store::NameIndex,
};

const SHOW_HIDE: i32 = 1;
const AUGMENTS: i32 = 2;
const STATE: i32 = 3;
/// Sent to the worker after the keys were changed in Options.
const RELOAD_KEYS: u32 = WM_APP;

/// After the augment key the choice is read again, so that rerolls show up on their own.
const FOLLOW_EVERY_MS: u32 = 1200;
const FOLLOW_AT_MOST: Duration = Duration::from_secs(90);
/// Reads without any augment after which the choice counts as closed.
const FOLLOW_MISSES: u8 = 3;
/// Tallest item strip worth comparing; more pixels only cost time.
const ITEMS_MAX_SIDE: u32 = 750;
/// Between two pictures of the trait panel.
const PANEL_AGAIN: Duration = Duration::from_millis(80);

/// Where the game shows the round. Small text, so it needs more enlarging.
pub const ROUND: Roi = Roi::new(0.36, 0.0, 0.08, 0.045);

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
    /// Champions on sale in the shop.
    pub champions: BTreeSet<usize>,
    /// Item name to the number on the item bench and on champions.
    pub items: BTreeMap<String, u8>,
    /// The player's own board was in sight.
    pub board_seen: bool,
    pub round: Option<Round>,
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
    Synced(Box<SyncResult>),
    Icons(Result<Pack, String>),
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
}

/// Reaches the worker, which owns the hotkeys.
pub struct Hotkeys(Arc<AtomicU32>);

impl Hotkeys {
    /// Call after putting new keys into the config.
    pub fn reload(&self) {
        let thread = self.0.load(Ordering::SeqCst);
        // SAFETY: carries no pointers. If the worker is still starting, this
        // fails and the worker reads the new keys anyway.
        let _ = unsafe {
            PostThreadMessageW(thread, RELOAD_KEYS, Default::default(), Default::default())
        };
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
    let worker = Worker {
        config,
        ocr: None,
        augments: NameIndex::augments(data),
        traits: NameIndex::traits(data),
        champions: NameIndex::champions(data),
        follow: None,
    };
    let thread_sender = sender.clone();
    let spawned = thread::Builder::new()
        .name("hotkeys".into())
        .spawn(move || {
            // SAFETY: a plain query. Stored before the config is first read.
            worker_id.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
            worker.run(&ctx, &thread_sender);
        });
    if let Err(e) = spawned {
        let _ = sender.send(Event::Problem(format!(
            "{}: {e}",
            tr("skróty nie działają", "hotkeys do not work")
        )));
    }
    Hotkeys(thread_id)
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
            if message.message == RELOAD_KEYS {
                self.register_keys(ctx, sender);
                continue;
            }
            if message.message == WM_HOTKEY {
                keep_on_top();
            }
            let event = match (message.message, message.wParam.0 as i32) {
                (WM_TIMER, _) => match self.follow_up() {
                    Some(event) => event,
                    None => continue,
                },
                (WM_HOTKEY, SHOW_HIDE) => Event::ToggleVisible,
                (WM_HOTKEY, AUGMENTS) => {
                    let cards = self.scan_augments();
                    self.stop_following();
                    if let Ok(cards) = &cards
                        && cards.iter().any(Option::is_some)
                    {
                        self.start_following(*cards);
                    }
                    Event::Augments(cards)
                }
                (WM_HOTKEY, STATE) => Event::State(self.scan_state()),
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
        let follow = self.follow.as_mut()?;
        let changed = follow.update(found);
        let (cards, live) = (follow.shown, !follow.is_over());
        if !live {
            self.stop_following();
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
        let ocr = self.ocr()?;
        let see_through = SeeThrough::new();
        let panel = capture(config.traits, 2, ocr.max_side)?;
        let shop = capture(config.shop, 2, ocr.max_side)?;
        let round = capture(ROUND, 4, ocr.max_side)?;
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
        // The game moves behind the half-transparent panel, so another moment
        // and size bring out names that the first picture hides.
        thread::sleep(PANEL_AGAIN);
        let small = capture(config.traits, 1, ocr.max_side)?;
        let large = capture(config.traits, 3, ocr.max_side)?;
        // All pictures are taken, so the overlay hides for the shortest time.
        drop(see_through);
        let trait_lines = ocr.read(&panel)?;
        let small_lines = ocr.read(&small)?;
        let mut shop = ocr.read(&shop)?;
        shop.extend(ocr.read(&small_shop)?);
        let round = ocr.read(&round)?.iter().find_map(|line| {
            let words: Vec<&str> = line.iter().map(|word| word.text.as_str()).collect();
            Round::find(&words.join(" "))
        });
        let mut traits = find_placed(&trait_lines, &self.traits);
        let mut others = find_placed(&small_lines, &self.traits);
        let names = |found: &[(usize, f32)]| -> BTreeSet<usize> {
            found.iter().map(|(name, _)| *name).collect()
        };
        // The large picture costs the most and is read only when in doubt.
        if traits.is_empty() || names(&traits) != names(&others) {
            let large_lines = self.ocr()?.read(&large)?;
            others.extend(find_placed(&large_lines, &self.traits));
        }
        for (name, left) in others {
            if traits.iter().all(|(known, _)| *known != name) {
                traits.push((name, left));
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
            traits: read_panel(
                &traits,
                config.traits,
                (panel.width, panel.height),
            ),
            champions: find_names(&shop, &self.champions),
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
