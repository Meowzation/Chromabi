//! The small "Press Esc or Ctrl+Shift+S to stop" overlay shown beside the
//! Dyeing Form during a search. Its picture never changes, so it's drawn ahead
//! of time by `tools/make_overlay.py`; the window itself is in `win.rs`.

/// Form edges relative to the palette's inner top-left corner.
const FORM_LEFT: i32 = -136;
const FORM_TOP: i32 = -81;
const FORM_RIGHT: i32 = 294;
const FORM_BOTTOM: i32 = 525;
const GAP: i32 = 8;

/// The picture for a display scale (96 dpi = 100%).
pub fn image(dpi: u32) -> image::RgbaImage {
    let png: &[u8] = match dpi {
        0..=119 => include_bytes!("../assets/overlay-100.png"),
        120..=167 => include_bytes!("../assets/overlay-150.png"),
        _ => include_bytes!("../assets/overlay-200.png"),
    };
    image::load_from_memory(png)
        .expect("bundled overlay picture")
        .into_rgba8()
}

/// Where to put an overlay of `size` on screen: right of the form, else left,
/// above or below. It never covers the form, because the search reads that
/// part of the screen. `None` if it fits nowhere on the monitor
/// (left, top, right, bottom).
pub fn place(
    palette: (i32, i32),
    (w, h): (i32, i32),
    monitor: (i32, i32, i32, i32),
) -> Option<(i32, i32)> {
    let (left, top) = (palette.0 + FORM_LEFT, palette.1 + FORM_TOP);
    let (right, bottom) = (palette.0 + FORM_RIGHT, palette.1 + FORM_BOTTOM);
    [
        (right + GAP, top),
        (left - GAP - w, top),
        (left, top - GAP - h),
        (left, bottom + GAP),
    ]
    .into_iter()
    .find(|&(x, y)| x >= monitor.0 && y >= monitor.1 && x + w <= monitor.2 && y + h <= monitor.3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beside_the_form_and_never_over_it() {
        let size = (240, 32);
        let wide = (0, 0, 5120, 1440);
        // Kiv's in-game position: right of the form, level with its top.
        assert_eq!(place((161, 407), size, wide), Some((463, 326)));
        // No room on the right: left. Neither: above, then below.
        assert_eq!(place((4800, 407), size, wide), Some((4416, 326)));
        let narrow = (0, 0, 480, 1000);
        assert_eq!(place((161, 407), size, narrow), Some((25, 286)));
        assert_eq!(place((161, 85), size, narrow), Some((25, 618)));
        assert_eq!(place((161, 85), size, (0, 0, 480, 620)), None);
        // A second monitor left of the main one has negative coordinates.
        let second = (-1920, 0, 0, 1080);
        assert_eq!(place((-1700, 407), size, second), Some((-1398, 326)));
    }

    #[test]
    fn pictures_load_at_each_scale() {
        let [a, b, c] = [96, 144, 192].map(|dpi| image(dpi).dimensions());
        assert!(a.0 < b.0 && b.0 < c.0 && a.1 < b.1 && b.1 < c.1);
        // Rounded corners are see-through, the middle isn't.
        let i = image(96);
        assert_eq!(i.get_pixel(0, 0)[3], 0);
        assert!(i.get_pixel(a.0 / 2, a.1 / 2)[3] > 220);
    }
}
