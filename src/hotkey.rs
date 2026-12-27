//! Global hotkeys. The worker sleeps in GetMessageW, so it costs nothing until
//! a key is pressed. RegisterHotKey is used on purpose: no keyboard hooks.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, mpsc::Sender},
    thread,
    time::{Duration, Instant},
};

use eframe::egui;
use windows::Win32::{
    System::{
        Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL},
        WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    },
    UI::{
        Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, VK_F7, VK_F8, VK_F9, VK_F10},
        WindowsAndMessaging::{GetMessageW, KillTimer, MSG, SetTimer, WM_HOTKEY, WM_TIMER},
    },
};

use crate::{
    bench::{self, Component},
    capture::capture,
    icons::Pack,
    lang::tr,
    model::{DataSet, Roi},
    ocr::{Ocr, find_augments, find_names},
    sources::SyncResult,
    store::NameIndex,
};

const SHOW_HIDE: i32 = 1;
const CLICK_THROUGH: i32 = 2;
const AUGMENTS: i32 = 3;
const STATE: i32 = 4;

/// After F9 the choice is read again, so that rerolls show up on their own.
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
    pub traits: BTreeSet<usize>,
    pub champions: BTreeSet<usize>,
    /// Component name to the number on the item bench.
    pub components: BTreeMap<String, u8>,
}

pub enum Event {
    ToggleVisible,
    ToggleClickThrough,
    Augments(Result<Cards, String>),
    /// Cards that changed after F9; `live` is false once following ends.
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

pub fn spawn(
    ctx: egui::Context,
    data: &DataSet,
    config: Arc<Mutex<ScanConfig>>,
    sender: Sender<Event>,
) {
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
        .spawn(move || worker.run(&ctx, &thread_sender));
    if let Err(e) = spawned {
        let _ = sender.send(Event::Problem(format!(
            "{}: {e}",
            tr("skróty nie działają", "hotkeys do not work")
        )));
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
        for (id, key, name) in [
            (SHOW_HIDE, VK_F7, "F7"),
            (CLICK_THROUGH, VK_F8, "F8"),
            (AUGMENTS, VK_F9, "F9"),
            (STATE, VK_F10, "F10"),
        ] {
            // SAFETY: no window handle; the hotkey posts to this thread's queue.
            if unsafe { RegisterHotKey(None, id, MOD_NOREPEAT, key.0.into()) }.is_err() {
                let _ = sender.send(Event::Problem(format!(
                    "{name}: {}",
                    tr("skrót zajął inny program", "taken by another program")
                )));
                ctx.request_repaint();
            }
        }

        let mut message = MSG::default();
        // SAFETY: `message` is a valid, writable MSG. -1 means error, 0 WM_QUIT.
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            let event = match (message.message, message.wParam.0 as i32) {
                (WM_TIMER, _) => match self.follow_up() {
                    Some(event) => event,
                    None => continue,
                },
                (WM_HOTKEY, SHOW_HIDE) => Event::ToggleVisible,
                (WM_HOTKEY, CLICK_THROUGH) => Event::ToggleClickThrough,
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
        let lines = ocr.read(&capture(roi, 2, ocr.max_side)?)?;
        Ok(find_augments(&lines, &self.augments))
    }

    fn scan_state(&mut self) -> Result<StateScan, String> {
        let config = self.config();
        let ocr = self.ocr()?;
        let traits = ocr.read(&capture(config.traits, 2, ocr.max_side)?)?;
        let shop = ocr.read(&capture(config.shop, 2, ocr.max_side)?)?;
        let components = match config.items {
            Some(roi) if !config.components.is_empty() => {
                bench::count(&capture(roi, 1, ITEMS_MAX_SIDE)?, &config.components)
            }
            _ => BTreeMap::new(),
        };
        Ok(StateScan {
            components,
            traits: find_names(&traits, &self.traits),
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
