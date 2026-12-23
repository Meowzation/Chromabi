# Changelog

## Unreleased

- A small overlay beside the Dyeing Form says "Press Ctrl+Shift+S again to
  stop" while searching. Clicks go through it and it never covers the form.
- Esc no longer stops a search; Ctrl+Shift+S does.
- The eyedropper shows a magnifier above the mouse, with the pixel you'd take
  outlined.
- Favorites: **Add** puts a favorite's colors into the current target next to
  the ones already there. **Use** still replaces the target.
- Renamed from MabiDye to Chromabi.
- Settings, favorites, history and the last-run files are saved in
  `%APPDATA%\Chromabi`, so the exe can be kept anywhere. Data from earlier test
  builds (`mabidye.json` or `chromabi.json` next to the exe, or
  `%APPDATA%\MabiDye`) is copied there on the first start; the old files are
  left alone.
- Settings → Saved data shows the folder, opens it, and says how to delete it.
- Fixed: Ctrl+Shift+S pressed in another app no longer jumps to Mabinogi. It
  starts a search only when Mabinogi or Chromabi is in front.
- Favorites: drag the dots on the left of a row to reorder; the order is
  saved. The scroll bar has its own lane and no longer covers Delete.
- Favorites show each color's hex and RGB codes, named or not.
- Favorites and History cards fit the window and scroll their own list, so
  there's only one scroll bar.
- New app icon: the game's dye ampoule, same pixel shape, in rainbow colors.

- Works with any UI color: the dye window is found from the palette side of
  its border, and the codes are read as dark-on-light or light-on-dark text.
  Tested on recolored real screenshots (dark, black, blue, green). See-through
  forms: the window is found, but codes over a busy background can be
  unreadable (never misread); waiting on real screenshots.
- Ctrl+Shift+S works from Chromabi's own window too: it brings Mabinogi to the
  front and starts (after you let go of the keys).
- New setting, on by default: lock the mouse while searching. Your mouse is
  ignored until the search ends; Ctrl+Shift+S stops it.
- Favorites tab: the import note wraps instead of pushing the card past the
  window edge.
- Korean favorite names from madye use the system's Korean font.

- Fixed: one Ctrl+Shift+S now keeps going (Pick Color, aim, lock, Cancel,
  retry) until found, stopped or out of tries. In the game the run stopped with
  "Dye window not found" because the dye window briefly can't be seen while
  the game redraws it; Chromabi now waits up to 3 seconds for it to come back.
- If the game lags and drops the Pick Color click, Chromabi presses it again
  (up to 3 times per try), but only while the form still plainly shows Pick
  Color: no eyedroppers and no codes. Before, the run stopped with "Pick Color
  didn't start".
- Aiming waits for the game to catch up: the eyedroppers trail the mouse and
  the preview codes trail the eyedroppers, so the codes are only trusted once
  the eyedroppers are where Chromabi aimed and the codes have held still.
- A single jump of the cursor (the game can move it) no longer stops the run;
  only a cursor that keeps moving counts as you taking the mouse.
- Each run writes `last-run.log` (and `last-run.png` when it
  stops without a find) to help diagnose problems.

- Windows app (0.1.0-test.1): English UI with Dye, Favorites, History and
  Settings tabs; Ctrl+Shift+S start/stop from the game; press-hold-release
  clicks; stops when you move the mouse or leave the game; screen
  eyedropper; madye favorites import (file picker or drag and drop); HDR
  setting; restart-as-administrator prompt; practice demo form.
- Starting from Chromabi's Start button brings the game to the front; if
  Windows refuses, Chromabi taps Alt once and retries.
- madye import now brings in history too: pick or drop any file from madye's
  `personal` folder and Chromabi reads `favorites.ini` and `history.db`
  (read-only). Imported finds show their date and "from madye"; entries
  already imported are skipped.
- MIT license.
- Safety: the loop only presses the left button when the form shows Pick
  Color, and cancels from the locked state, so it can't press Start. On a
  find it stops with the colors locked for you to press Start.
- Engine: Dyeing Form detection, result-code reader (HDR-safe, refuses rather
  than misreads blurry text), madye-compatible target matching with accepted
  color lists and ΔE tolerance, palette search, madye favorites import, and a
  developer CLI.
- Auto-find loop: eyedropper detection, layout reading, mouse-position
  planning (with HDR capture slack), hover-and-confirm before clicking, Cancel
  and retry. Palette detection tolerates eyedroppers over the border.