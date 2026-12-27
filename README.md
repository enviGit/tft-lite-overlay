# TFT Lite Overlay

A lightweight native overlay for Teamfight Tactics, written in Rust with egui. No Overwolf, no WebView, no background work: 0% CPU when idle.

- **Augments** - tiers from TFTAcademy and MetaTFT, side by side or averaged, plus your own ratings per mode
- **Board** - 4x7 positioning, items and substitutes from TFTAcademy and BunnyMuffins
- **Tempo** - when to level and when to roll

![Board tab](docs/board.png)

## Usage

Download the zip from [Releases](https://github.com/enviGit/tft-lite-overlay/releases), unpack it, run `tft-lite-overlay.exe` and set the game to **Borderless**. Tier lists are downloaded on start when the local copy is older than 12 hours.

| Key | Action |
|---|---|
| F7 | Show / hide |
| F8 | Toggle click-through |
| F9 | Read the three offered augments |
| F10 | Read traits and shop, list the closest comps |

If F9 or F10 misses, adjust the screen regions in the last tab. Settings live in `%APPDATA%\tft-lite-overlay`.

## Development

Requires Rust and the MSVC build tools.

```sh
cargo build --release
cargo test
python tools/update_data.py   # refresh names after a patch
```

Not affiliated with Riot Games or the sites above.
