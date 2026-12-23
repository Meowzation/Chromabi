//! A captured RGB frame (screenshot or live capture) in screen pixels.

use crate::color::Rgb;

#[derive(Clone, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pixels: Vec<Rgb>,
}

impl Frame {
    pub fn new(width: u32, height: u32, pixels: Vec<Rgb>) -> Self {
        assert_eq!(pixels.len(), (width * height) as usize, "pixel count");
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Builds a frame from tightly packed 8-bit RGB bytes.
    pub fn from_rgb_bytes(width: u32, height: u32, bytes: &[u8]) -> Self {
        let pixels = bytes
            .chunks_exact(3)
            .map(|c| Rgb::new(c[0], c[1], c[2]))
            .collect();
        Self::new(width, height, pixels)
    }

    /// Builds a frame from 8-bit BGRA bytes (Windows capture layout).
    pub fn from_bgra_bytes(width: u32, height: u32, bytes: &[u8]) -> Self {
        let pixels = bytes
            .chunks_exact(4)
            .map(|c| Rgb::new(c[2], c[1], c[0]))
            .collect();
        Self::new(width, height, pixels)
    }

    /// Tightly packed 8-bit RGB bytes.
    pub fn to_rgb_bytes(&self) -> Vec<u8> {
        self.pixels.iter().flat_map(|c| [c.r, c.g, c.b]).collect()
    }

    pub fn load_png(path: &std::path::Path) -> Result<Self, String> {
        let img = image::open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .to_rgb8();
        let (w, h) = img.dimensions();
        Ok(Self::from_rgb_bytes(w, h, img.as_raw()))
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> Rgb {
        self.pixels[(y * self.width + x) as usize]
    }

    #[inline]
    pub fn set(&mut self, x: u32, y: u32, c: Rgb) {
        let w = self.width;
        self.pixels[(y * w + x) as usize] = c;
    }

    #[inline]
    pub fn get_i(&self, x: i64, y: i64) -> Option<Rgb> {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            None
        } else {
            Some(self.get(x as u32, y as u32))
        }
    }
}
