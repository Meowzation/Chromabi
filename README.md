# Chromabi

A dye helper for Mabinogi (PC). Tell it the color you want; it rolls the dye
minigame until the cursors land on it, locks the colors, and stops so you can
press **Start**. Inspired by [madye](https://madyedev.github.io/), with a few extras:

- **Accepted colors:** several colors can count as one target.
- **ΔE tolerance:** match by how different colors *look*, not only by RGB error.
- **English UI**, a practice demo form, and **madye favorites import**.
- **HDR-safe:** with Windows HDR on, it aims with some slack and confirms using
  the color codes the game prints.

Status: **test build**. See-through game windows aren't fully supported yet: a
code over a busy background can be unreadable, which stops the search.

## Download

Builds will be on the [Releases](https://github.com/Meowzation/Chromabi/releases)
page as a single `Chromabi.exe`. The exe isn't code-signed, so Windows
SmartScreen may warn about an unknown publisher. Compare its SHA-256 with
`SHA256SUMS.txt` to check your download.

## Use

1. Run `Chromabi.exe`. If it asks, click **Restart as administrator**:
   Mabinogi runs as administrator, so Windows only accepts clicks from programs
   that do too.
2. Set your target on the **Dye** tab: colors, how many of the 5 slots must
   match, optional required slots, and tolerance.
3. In the game, open the Dyeing Form and select the part to dye.
4. Press **Ctrl+Shift+S** in the game or in Chromabi (or click **Start**).
   The hotkey does nothing while another app is in front.
5. Chromabi stops with the colors locked. Check them and press **Start** in the
   game to dye.

To stop a search: press Ctrl+Shift+S again, press Esc, or switch away from the
game. Your mouse is ignored while it searches; you can turn that off in
Settings, and then moving the mouse stops the search too.

**Settings → Try it without the game** opens a practice Dyeing Form. While it's
open, Start searches there instead of in Mabinogi.

**Favorites → Import from madye…** reads madye's `personal` folder: favorites
from `favorites.ini` (names, colors, match counts, error values) and past finds
from `history.db`. Pick or drop either file. madye's files are only read, never
changed, and importing twice doesn't duplicate anything.

## Saved data

There's nothing to install. Settings, favorites and history are saved in
`%APPDATA%\Chromabi`, so you can keep the exe anywhere and replace it to update.

To back up or move your data, copy `chromabi.json` from that folder.

To remove Chromabi completely:

1. Close Chromabi and delete the exe.
2. Press **Win+R**, type `%APPDATA%` and press Enter.
3. Delete the `Chromabi` folder. This erases your settings, favorites and
   history for good.

**Settings → Saved data** also has a button that opens the folder.

## How it works

- Finds the Dyeing Form by its palette border; reads the five preview codes
  from the game's own text (`#RRGGBB`, R/G/B), which HDR doesn't change.
- In Ready, it reads the palette, presses **Pick Color**, then reads where the
  five eyedroppers sit. Their X layout is random per attempt but fixed while
  picking, and follows the mouse.
- Searches every mouse position for one where enough eyedroppers land on
  accepted colors, hovers there, and checks the printed preview codes.
- If they match, it clicks to lock. Otherwise it locks anywhere and presses
  **Cancel** for a new palette, like madye.
- It never presses the left button unless the form is in Ready, so it can't
  press Start by mistake.

Chromabi works only from screenshots and normal mouse input; it doesn't read or
change the game's memory or files. It does click for you, though, and the game's
rules may not allow that. It isn't affiliated with Nexon. Use at your own risk.

## Build

```sh
cargo test
cargo run --release -- --capture /tmp/shots       # screenshots of each tab
cargo run --release -- --e2e-demo /tmp/e2e.json   # demo form, end to end
cargo run --release --example sim_stats           # 400 simulated searches
cargo run --bin chromabi-cli -- analyze tests/fixtures/sdr_after_pick_01.png
```

Windows builds come from GitHub Actions (`.github/workflows/windows.yml`):
lint, tests, an end-to-end demo run with real capture and clicks, then the
exe with a SHA-256 checksum.

## Notes from the reference captures

- The palette is 254×254 inside a 1px black border. It is fixed for an attempt:
  the palette shown before Pick Color is pixel-identical to the one the result
  is drawn from. Cancel rolls a new one.
- With HDR on, captured palette pixels are shifted a few units per channel; the
  printed result codes still read correctly.
- Pick Color: five eyedroppers in a random X layout (slot 1 middle, 2/3 upper
  left/right, 4/5 lower left/right). It follows the mouse 1:1 and wraps around
  the palette (period 256). Preview codes update live; clicking locks them and
  the left button becomes Start.
- Mabinogi ignores instant clicks: press, hold, release.
- Result text glyphs come from labelled screenshots via
  `tools/extract_glyphs.py` → `src/glyphs.txt`.

## License

MIT (see `LICENSE`). The bundled Inter font is under the SIL Open Font License
1.1 (`assets/Inter-OFL.txt`). Mabinogi and its artwork, including the game
screenshots in `tests/fixtures` and the dye ampoule the icon is based on, belong
to Nexon and aren't covered by the MIT license.