# TFT Lite Overlay

Native TFT reference overlay in Rust. The point is to be light: target PC is Windows 10 x64, i5-4460.

## Rules

- No game memory access, injection, input simulation, keyboard hooks or LCU / Live Client polling.
- No continuous work: repaint only on input, capture only on a hotkey. Never add timers or loops.
- Do not hide the window from capture (`SetWindowDisplayAffinity`). It looks like cheat evasion.
- Never track opponents, and never tell the player what to pick. Show static data in a fixed order.
- F10 (live state) stays opt-in.
- Do not invent ratings, positions or timings. Each needs a source in `data/set19.json`.
- Do not copy whole tier lists from other sites. PivotTFT's terms allow only short quotes with a link.

## Build

- Target is always `x86_64-pc-windows-msvc` (`.cargo/config.toml`). `cargo test` from an ARM64 host runs x64 tests under emulation.
- Smart App Control on the dev laptop blocks unsigned build scripts (os error 4551), so nothing compiles there. CI is the compiler. Do not try to work around it.
- CI must pass: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `tools/smoke.ps1`.
- Prefer pure Rust dependencies. No C/C++ builds.

## Data

- `python tools/update_data.py` refreshes names from Data Dragon and keeps ratings and comps.
- `patch`, `updated`, ratings, comps and tempo are edited by hand.
- Row 0 is the front line. Names are English; `name_pl` is used for search and OCR.
