# <img src="assets/icon.png" width="40" align="top" alt=""> TFT Lite Overlay

A small, fast overlay for Teamfight Tactics. One native `.exe` written in Rust: no Overwolf, no browser engine, and 0% CPU while it sits idle.

<p>
  <img src="docs/start.png" width="49%" alt="Comp suggestions from the first drops">
  <img src="docs/board.png" width="49%" alt="Board with positioning and items">
</p>
<p>
  <img src="docs/calculator.png" width="49%" alt="Roll calculator">
  <img src="docs/extras.png" width="49%" alt="What loot orbs drop and how likely">
</p>
<p>
  <img src="docs/bar.png" width="49%" alt="Small bar with a pinned comp">
  <img src="docs/hints.png" width="49%" alt="Hints after a scan">
</p>

## Features

- **Start** - click what the first rounds dropped and see which comps fit and why: items to craft, artifacts, radiants, emblems, duplicators
- **Augments** - press one key to see one overall grade (S to D, with plus and minus) for the three offered augments and the best pick for your comp; rerolls update on their own
- **Board** - positioning, the plan for stage 2: who to play, collect and swap in, carousel priority, first items, best in slot, good emblems, 3-star targets and late game swaps
- **Encounters** - pick the one your game opened with and comps that suit it move up
- **Hints** - after a scan: a paying Twisted Fate hand in your shop, or one champion missing to unlock another
- **Patch arrows** - what got better or worse since the last patch
- **Bar** - pin a comp and the window shrinks to a small bar: who to buy, what to build, when to level
- **Team Planner** - copy a comp as a code and paste it in the game's own Team Planner
- **Roll calculator** - the chance to hit your champion with the gold you have, and whether to level first; level and gold are read from the screen and can be overridden
- **Variants** - two guides to the same comp share one place on the list, with a switch between them
- **Plan B** - other comps that keep most of your items and units
- **Tempo** - when to level and when to roll
- **Extras** - how to unlock champions, what payouts, loot orbs and the Golden Egg give and how likely, champion pool and shop odds, hidden tricks
- English and Polish

## Getting started

1. Download the zip from [Releases](https://github.com/enviGit/tft-lite-overlay/releases) and unpack it.
2. Set the game to **Borderless**.
3. Run `tft-lite-overlay.exe`.

Later versions are one click away in Options (the gear). Needs 64-bit Windows 10 or 11. Data and icons are downloaded on the first start.

| Key | Action |
|---|---|
| F8 | Show / hide the overlay |
| F9 | Read the offered augments and follow rerolls |
| F10 | Read traits, shop, round and items (on the bench and on your champions), work out the board from the traits, suggest comps and say why |

The keys can be changed in Options. The overlay always stays above the game; drag it by its top edge.

It can lie over anything, or on another monitor: scans read the monitor the game is on, and the game behind the overlay. Reading behind it needs Windows 10 version 2004 or newer; on older ones keep it off the augment names and the item bench. If a scan still misses, adjust its region in Options: **Show on screen** draws the regions over the game and **Adjust** changes them. Reading items can be switched off there too.

## Building

Requires Rust and the MSVC build tools.

```sh
cargo build --release
cargo test
```

## Disclaimer

This is an unofficial fan project. It is not affiliated with, endorsed by or sponsored by Riot Games or any of the companies behind the data it uses.
