//! Global hotkeys. The worker sleeps in GetMessageW, so it costs nothing until
//! a key is pressed. RegisterHotKey is used on purpose: no keyboard hooks.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, mpsc::Sender},
    thread,
};

use eframe::egui;
use windows::Win32::{
    System::{
        Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL},
        WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    },
    UI::{
        Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, VK_F7, VK_F8, VK_F9, VK_F10},
        WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY},
    },
};

use crate::{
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

#[derive(Debug, Clone, Default)]
pub struct StateScan {
    pub traits: BTreeSet<usize>,
    pub champions: BTreeSet<usize>,
}

pub enum Event {
    ToggleVisible,
    ToggleClickThrough,
    Augments(Result<[Option<usize>; 3], String>),
    State(Result<StateScan, String>),
    Synced(Box<SyncResult>),
    Icons(Result<Pack, String>),
    Problem(String),
}

/// The part of the settings the worker needs.
#[derive(Debug, Clone, Copy)]
pub struct ScanConfig {
    pub augments: Roi,
    pub traits: Roi,
    pub shop: Roi,
}

struct Worker {
    config: Arc<Mutex<ScanConfig>>,
    /// Created on first use, so the OCR engine takes no memory before that.
    ocr: Option<Ocr>,
    augments: NameIndex,
    traits: NameIndex,
    champions: NameIndex,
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
            if message.message != WM_HOTKEY {
                continue;
            }
            let event = match message.wParam.0 as i32 {
                SHOW_HIDE => Event::ToggleVisible,
                CLICK_THROUGH => Event::ToggleClickThrough,
                AUGMENTS => Event::Augments(self.scan_augments()),
                STATE => Event::State(self.scan_state()),
                _ => continue,
            };
            if sender.send(event).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    }

    fn config(&self) -> ScanConfig {
        *self.config.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn ocr(&mut self) -> Result<&Ocr, String> {
        if self.ocr.is_none() {
            self.ocr = Some(Ocr::new()?);
        }
        self.ocr
            .as_ref()
            .ok_or_else(|| tr("brak OCR", "no OCR").into())
    }

    fn scan_augments(&mut self) -> Result<[Option<usize>; 3], String> {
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
        Ok(StateScan {
            traits: find_names(&traits, &self.traits),
            champions: find_names(&shop, &self.champions),
        })
    }
}
