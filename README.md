# <img src="assets/icon.png" width="40" align="top" alt=""> TFT Lite Overlay

A small, fast coach for Teamfight Tactics. One native `.exe` written in Rust: no Overwolf, no browser engine, and 0% CPU while it sits idle.

<p align="center">
  <img src="docs/on-board.png" width="98%" alt="The plan as it is drawn on the board of the game">
</p>
<p align="center">
  <img src="docs/plan.png" width="49%" alt="What to do right now, with the comp of the game">
  <img src="docs/choose.png" width="49%" alt="Comps that fit the first drops">
</p>
<p align="center">
  <img src="docs/practice.png" width="49%" alt="The roll-down trainer">
  <img src="docs/guide.png" width="49%" alt="The guide to a comp">
</p>

## What it does

- **One screen during the game.** The first thing to do is large enough to read at a glance: buy, build, level, roll or save. Below it are your champions, the next items and a plan B.
- **The plan on the board of the game.** One key draws where each champion stands and which items it holds, right on the hexes. Clicks go through, and it goes away on its own.
- **Grades on the augment cards.** Press the scan key during the choice: each card gets its grade and the best one for your comp a gold frame. Rerolls update on their own.
- **A roll-down trainer.** Shops with the real odds and pool, 30 seconds, two keys. Afterwards you see what you rolled past and how likely the hit was.
- **Comps from the first drops.** Click or scan what fell and see which comps fit and why: items, artifacts, radiants, emblems, duplicators, encounters.
- **Guides.** Positioning, stage 2 boards, carousel, best in slot, levels and rolls, and a calculator for the chance to hit.
- **Library.** All augments with grades, unlock conditions, payouts and loot odds, champion pool, hidden tricks.
- Ranked and Double Up, English and Polish.

## Getting started

1. Download the zip from [Releases](https://github.com/enviGit/tft-lite-overlay/releases) and unpack it.
2. Set the game to **Borderless**.
3. Run `tft-lite-overlay.exe`.

Needs 64-bit Windows 10 or 11. Data and pictures are downloaded on the first start, new versions are one click away in Options (the gear).

| Key | Action |
|---|---|
| F8 | Show / hide everything |
| F9 | Read the offered augments only |
| F10 | Read the game: board, shop, items, level and gold, or the augments when they are on offer |
| F11 | Draw the plan on the board of the game, or remove it |

All keys can be changed in Options. The overlay always stays above the game; drag it by its top edge.

Scans read the game behind the overlay, so it can lie over anything. That needs Windows 10 version 2004 or newer; on older ones keep it off the augment names and the item bench. If a scan misses, adjust its region in Options.

## Building

Requires Rust and the MSVC build tools.

```sh
cargo build --release
cargo test
```

## Disclaimer

This is an unofficial fan project. It is not affiliated with, endorsed by or sponsored by Riot Games or any of the companies behind the data it uses.
