//! A small software picture: skins are drawn pixel by pixel.

pub type Color = [u8; 4];

pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    [r, g, b, 255]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    pub width: i32,
    pub height: i32,
    pixels: Vec<Color>,
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Self {
        let (width, height) = (width.max(0), height.max(0));
        Self {
            width,
            height,
            pixels: vec![[0; 4]; (width * height) as usize],
        }
    }

    pub fn from_rgba(width: u32, height: u32, bytes: &[u8]) -> Self {
        let mut canvas = Self::new(width as i32, height as i32);
        for (pixel, chunk) in canvas.pixels.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *pixel = *chunk;
        }
        canvas
    }

    /// Classic skins have no transparency in their pictures.
    pub fn opaque(mut self) -> Self {
        for pixel in &mut self.pixels {
            pixel[3] = 255;
        }
        self
    }

    /// Without what is beyond these sides.
    pub fn cropped(self, largest: i32) -> Self {
        if self.width <= largest && self.height <= largest {
            return self;
        }
        let mut canvas = Self::new(self.width.min(largest), self.height.min(largest));
        let all = Rect::new(0, 0, canvas.width, canvas.height);
        canvas.blit(&self, all, 0, 0);
        canvas
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.pixels.as_flattened()
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && x < self.width && y < self.height)
            .then(|| (y * self.width + x) as usize)
    }

    pub fn get(&self, x: i32, y: i32) -> Option<Color> {
        self.index(x, y).map(|i| self.pixels[i])
    }

    pub fn set(&mut self, x: i32, y: i32, color: Color) {
        if let Some(i) = self.index(x, y) {
            self.pixels[i] = color;
        }
    }

    pub fn fill(&mut self, rect: Rect, color: Color) {
        for y in rect.y..rect.y + rect.h {
            for x in rect.x..rect.x + rect.w {
                self.set(x, y, color);
            }
        }
    }

    /// Copies `from` (a part of `source`) to `x`, `y`. What lies outside of either picture is
    /// skipped: many skins have bitmaps smaller than the format plans.
    pub fn blit(&mut self, source: &Canvas, from: Rect, x: i32, y: i32) {
        for dy in 0..from.h {
            for dx in 0..from.w {
                if let Some(color) = source.get(from.x + dx, from.y + dy) {
                    self.set(x + dx, y + dy, color);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blit_ignores_what_is_outside() {
        let mut source = Canvas::new(2, 2);
        source.fill(Rect::new(0, 0, 2, 2), rgb(1, 2, 3));
        let mut target = Canvas::new(3, 3);
        target.blit(&source, Rect::new(1, 1, 5, 5), 2, 2);
        target.blit(&source, Rect::new(0, 0, 2, 2), -1, -1);
        assert_eq!(target.get(2, 2), Some(rgb(1, 2, 3)));
        assert_eq!(target.get(0, 0), Some(rgb(1, 2, 3)));
        assert_eq!(target.get(1, 1), Some([0; 4]));
        assert_eq!(target.get(3, 0), None);
    }
}
