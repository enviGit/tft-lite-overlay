//! Two-language interface. Both texts sit next to each other in the code.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

static ENGLISH: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    Pl,
    #[default]
    En,
}

impl Lang {
    pub fn activate(self) {
        ENGLISH.store(self == Lang::En, Ordering::Relaxed);
    }
}

pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn tr(pl: &'static str, en: &'static str) -> &'static str {
    if is_english() { en } else { pl }
}

/// Text from the data file. Downloaded guides exist in English only.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Text {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pl: Option<String>,
    en: String,
}

impl Text {
    pub fn english(en: String) -> Self {
        Self { pl: None, en }
    }

    pub fn get(&self) -> &str {
        match &self.pl {
            Some(pl) if !is_english() => pl,
            _ => &self.en,
        }
    }
}
