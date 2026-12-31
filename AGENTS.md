# TFT Lite Overlay

Native Windows overlay, meant to stay light on older PCs with Windows 10 x64.

- Repaint only on input, capture only on a hotkey. Effects (`theme::progress`) last about a second and stop repainting. The one exception for capturing is following augment rerolls after an augment scan, which ends by itself. The region preview (`src/preview.rs`) lives for 6 seconds. The roll-down trainer redraws five times a second, but only while its clock runs. No other timers, no keyboard hooks or game memory access.
- `src/marks.rs` draws on the game: a layered window that lets clicks through, painted once in software and destroyed when it is not needed. The board goes away after 30 seconds. Only things known before the game belong there (positions, items, grades), never anything that reacts to the fight. It is removed before every scan.
- Splash art (`src/art.rs`) is downloaded when a champion is first shown, cached per patch, and only the last 40 pictures stay in memory.
- Target is always `x86_64-pc-windows-msvc`. Prefer pure Rust or `windows` crate APIs over C/C++ dependencies.
- `data/set19.json` holds names and the built-in comps. `tools/update_data.py` refreshes names and keeps comps and tempo; `.github/workflows/data.yml` runs it daily and the app downloads the result from `main`. A newer `updated` date is what makes the app take it. What an encounter favours is judged by hand in `FAVOURS` there.
- Tier lists are downloaded by the app (`src/sources.rs`). Do not commit copies of them. The second source is switched off (`SECOND_SOURCE`) until its owner allows the use.
- CI runs fmt, clippy, tests and `tools/smoke.ps1`, which starts the real `.exe` and saves screenshots. Its three parts run at the same time.
- The icon is drawn in `assets/icon.svg` (`icon-small.svg` up to 32 px). `tools/make_icon.py` renders the rest.
