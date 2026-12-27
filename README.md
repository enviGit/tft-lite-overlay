# TFT Lite Overlay

A lightweight native overlay for Teamfight Tactics, written in Rust with egui. No Overwolf, no WebView, no background work: 0% CPU when idle.

- **Start** - click the components and units from the first rounds to see which comps fit
- **Augments** - tiers from TFTAcademy and MetaTFT, side by side or averaged, plus your own ratings
- **Board** - positioning, carousel priority, first items, best in slot, 3-star targets, swaps
- **Tempo** - when to level and when to roll
- Ranked and Double Up results per comp, Polish and English interface

![Board tab](docs/board.png)

## Usage

Download the zip from [Releases](https://github.com/enviGit/tft-lite-overlay/releases), unpack it, run `tft-lite-overlay.exe` and set the game to **Borderless**. Tier lists are refreshed on start when older than 12 hours, small icons once per patch.

| Key | Action |
|---|---|
| F7 | Show / hide |
| F8 | Toggle click-through |
| F9 | Read the three offered augments and follow rerolls until you pick |
| F10 | Read traits and shop, suggest comps |

If F9 or F10 misses, adjust the screen regions in the last tab. Settings live in `%APPDATA%\tft-lite-overlay`.

## Development

Requires Rust and the MSVC build tools.

```sh
cargo build --release
cargo test
python tools/update_data.py   # refresh names after a patch
```

Not affiliated with Riot Games or the sites above.
