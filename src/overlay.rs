//! Pictures that float on screen, and where they go. The windows showing them
//! are in `win.rs`.
//!
//! - "Press Esc or Ctrl+Shift+S to stop" (just Esc with another hotkey), beside
//!   the Dyeing Form during a search. `tools/make_overlay.py` draws them ahead
//!   of time.
//! - The eyedropper's magnifier, above the mouse.

use crate::frame::Frame;
use image::{Rgba, RgbaImage};

/// Form edges relative to the palette's inner top-left corner.
const FORM_LEFT: i32 = -136;
const FORM_TOP: i32 = -81;
const FORM_RIGHT: i32 = 294;
const FORM_BOTTOM: i32 = 525;
const GAP: i32 = 8;

/// The picture for a display scale (96 dpi = 100%).
pub fn image(dpi: u32, default_hotkey: bool) -> RgbaImage {
    let png: &[u8] = match (dpi, default_hotkey) {
        (0..=119, true) => include_bytes!("../assets/overlay-100.png"),
        (120..=167, true) => include_bytes!("../assets/overlay-150.png"),
        (_, true) => include_bytes!("../assets/overlay-200.png"),
        (0..=119, false) => include_bytes!("../assets/overlay-esc-100.png"),
        (120..=167, false) => include_bytes!("../assets/overlay-esc-150.png"),
        (_, false) => include_bytes!("../assets/overlay-esc-200.png"),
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

/// Screen pixels across the magnifier (odd, so one is in the middle).
pub const PIXELS: u32 = 15;
/// Size of one enlarged pixel at 100% display scale.
pub const ZOOM: u32 = 9;
/// Distance from the mouse. Must clear the pixels being enlarged, or the
/// magnifier would see itself.
const MOUSE_GAP: i32 = 20;

/// Enlarges a small capture, with the middle pixel outlined, in the same dark
/// rounded frame as the other overlay.
pub fn magnified(f: &Frame, zoom: u32) -> RgbaImage {
    let pad = (zoom / 2).max(2);
    let (w, h) = (f.width * zoom + 2 * pad, f.height * zoom + 2 * pad);
    let radius = zoom as f32 * 1.2;
    // Outline of the middle pixel: white with black around it, so it shows on
    // any color. Drawn outside the pixel, which stays fully visible.
    let line = (zoom / 6).max(1) as i32;
    let (mx, my) = (
        (pad + f.width / 2 * zoom) as i32,
        (pad + f.height / 2 * zoom) as i32,
    );
    RgbaImage::from_fn(w, h, |x, y| {
        // How far outside (+) or inside (-) the pixel is from its own square.
        let away = |p: i32, start: i32| (start - p).max(p - (start + zoom as i32 - 1));
        let d = away(x as i32, mx).max(away(y as i32, my));
        let inner = x >= pad && y >= pad && x < w - pad && y < h - pad;
        let color = if (1..=line).contains(&d) {
            [255; 3]
        } else if (line + 1..=2 * line).contains(&d) {
            [0; 3]
        } else if inner {
            let c = f.get((x - pad) / zoom, (y - pad) / zoom);
            [c.r, c.g, c.b]
        } else {
            [18; 3]
        };
        // Rounded corners with a soft edge.
        let corner = |p: u32, size: u32| {
            let p = p as f32 + 0.5;
            (radius - p).max(p - (size as f32 - radius)).max(0.)
        };
        let out = corner(x, w).hypot(corner(y, h)) - radius;
        let alpha = ((0.5 - out).clamp(0., 1.) * 255.).round() as u8;
        Rgba([color[0], color[1], color[2], alpha])
    })
}

/// Centered above the mouse, or below it near the top of the monitor; always
/// fully on the monitor sideways.
pub fn place_magnifier(
    mouse: (i32, i32),
    (w, h): (i32, i32),
    monitor: (i32, i32, i32, i32),
) -> (i32, i32) {
    let x = (mouse.0 - w / 2).min(monitor.2 - w).max(monitor.0);
    let above = mouse.1 - MOUSE_GAP - h;
    let y = if above >= monitor.1 {
        above
    } else {
        mouse.1 + MOUSE_GAP
    };
    (x, y)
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
        for default_hotkey in [true, false] {
            let [a, b, c] = [96, 144, 192].map(|dpi| image(dpi, default_hotkey).dimensions());
            assert!(a.0 < b.0 && b.0 < c.0 && a.1 < b.1 && b.1 < c.1);
            // Rounded corners are see-through, the middle isn't.
            let i = image(96, default_hotkey);
            assert_eq!(i.get_pixel(0, 0)[3], 0);
            assert!(i.get_pixel(a.0 / 2, a.1 / 2)[3] > 220);
        }
    }

    #[test]
    fn magnifier_shows_the_pixel_under_the_mouse() {
        use crate::color::Rgb;
        let mut f = Frame::new(
            PIXELS,
            PIXELS,
            vec![Rgb::new(10, 20, 30); (PIXELS * PIXELS) as usize],
        );
        f.set(PIXELS / 2, PIXELS / 2, Rgb::new(251, 177, 173));
        for zoom in [ZOOM, ZOOM * 3 / 2, ZOOM * 2] {
            let m = magnified(&f, zoom);
            let mid = m.width() / 2;
            // The whole middle square is the picked color, ringed in white.
            let half = zoom / 2;
            for d in 0..half {
                assert_eq!(m.get_pixel(mid + d, mid - d).0, [251, 177, 173, 255]);
            }
            assert_eq!(m.get_pixel(mid + half + 1, mid).0, [255; 4]);
            assert_eq!(m.get_pixel(mid + 3 * zoom, mid).0, [10, 20, 30, 255]);
            assert_eq!(m.get_pixel(0, 0)[3], 0, "rounded corner");
        }
    }

    #[test]
    fn magnifier_stays_on_the_monitor_and_out_of_its_own_view() {
        let (size, monitor) = ((143, 143), (0, 0, 1920, 1080));
        let at = |x, y| place_magnifier((x, y), size, monitor);
        assert_eq!(at(900, 600), (829, 437));
        assert_eq!(at(3, 600).0, 0);
        assert_eq!(at(1919, 600).0, 1920 - 143);
        assert_eq!(at(900, 50), (829, 70)); // below near the top
        const { assert!(MOUSE_GAP > PIXELS as i32 / 2) };
    }
}
