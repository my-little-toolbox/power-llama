//! Reads Windows bitmaps as Windows does: only what is needed to draw them matters. A wrong size in
//! the header is ignored, and what is missing at the end of a damaged file is black.

use super::LARGEST_SHEET;
use super::canvas::{Canvas, Rect, rgb};

/// Far beyond any skin, and safe with a hostile file.
const MAX_SIDE: u32 = 4096;
const FILE_HEADER: usize = 14;

/// Reads a .bmp file. The result is opaque: some 32-bit bitmaps leave garbage in the fourth byte.
pub fn read(bytes: &[u8]) -> Option<Canvas> {
    let info = bytes.strip_prefix(b"BM").and(bytes.get(FILE_HEADER..))?;
    let start = u32_at(bytes, 10)? as usize;
    let dib = Dib::read(info, start.checked_sub(FILE_HEADER))?;
    Some(dib.pixels(dib.height, LARGEST_SHEET).opaque())
}

/// Reads the picture of a cursor: a bitmap without file header, then a mask of one bit a pixel. Its
/// height counts both.
pub fn read_with_mask(bytes: &[u8], largest: i32) -> Option<Canvas> {
    let mut dib = Dib::read(bytes, None)?;
    dib.height /= 2;
    if dib.width > largest || dib.height > largest {
        return None;
    }
    let mut canvas = dib.pixels(dib.height, largest);
    let mask_start = dib.start + dib.stride() * dib.height as usize;
    // Without its mask, it would be a black square.
    bytes.get(mask_start..).filter(|mask| !mask.is_empty())?;
    let mask = Dib {
        bits: 1,
        compression: 0,
        palette: vec![[0; 4], [255; 4]],
        start: mask_start,
        ..dib.clone()
    }
    .pixels(dib.height, largest);
    // Only 32-bit cursors have an alpha channel, and not all of them fill it.
    let all = Rect::new(0, 0, canvas.width, canvas.height);
    let points = move || (all.y..all.h).flat_map(move |y| (all.x..all.w).map(move |x| (x, y)));
    let has_alpha =
        dib.bits == 32 && points().any(|(x, y)| canvas.get(x, y).is_some_and(|c| c[3] > 0));
    for (x, y) in points() {
        let [r, g, b, a] = canvas.get(x, y).unwrap_or_default();
        let masked = mask.get(x, y).is_some_and(|c| c[0] > 0);
        // Masked but not black, Windows inverts the screen. No other system does: drawn as it is.
        let hidden = masked && [r, g, b] == [0; 3];
        let alpha = match (has_alpha, hidden) {
            (true, _) => a,
            (false, true) => 0,
            (false, false) => 255,
        };
        canvas.set(x, y, [r, g, b, alpha]);
    }
    Some(canvas)
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let part = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(part.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let part = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(part.try_into().ok()?))
}

/// A bitmap without the header of its file.
#[derive(Clone)]
struct Dib<'a> {
    bytes: &'a [u8],
    width: i32,
    height: i32,
    /// The first line is that of the bottom, unless the height is negative.
    top_down: bool,
    bits: u32,
    compression: u32,
    /// Red, green, blue and alpha, for 16 and 32 bits.
    masks: [u32; 4],
    palette: Vec<[u8; 4]>,
    /// Where the pixels start.
    start: usize,
}

const RLE8: u32 = 1;
const RLE4: u32 = 2;
const BIT_FIELDS: u32 = 3;
const ALPHA_BIT_FIELDS: u32 = 6;

impl<'a> Dib<'a> {
    /// `start`: where the file says that the pixels are, if it does.
    fn read(bytes: &'a [u8], start: Option<usize>) -> Option<Self> {
        let header = u32_at(bytes, 0)? as usize;
        // Bitmaps of OS/2 have a shorter header, and colors of 3 bytes.
        let old = header == 12;
        let (width, height, bits, compression, used) = if old {
            let side = |at| u16_at(bytes, at).map(i32::from);
            (side(4)?, side(6)?, u16_at(bytes, 10)?, 0, 0)
        } else if header >= 40 {
            let side = |at| u32_at(bytes, at).map(|n| n as i32);
            let used = u32_at(bytes, 32)? as usize;
            let compression = u32_at(bytes, 16)?;
            (side(4)?, side(8)?, u16_at(bytes, 14)?, compression, used)
        } else {
            return None;
        };
        let sides = [width.unsigned_abs(), height.unsigned_abs()];
        if width <= 0 || sides.iter().any(|side| !(1..=MAX_SIDE).contains(side)) {
            return None;
        }
        let bits = u32::from(bits);
        let supported = match compression {
            0 => matches!(bits, 1 | 4 | 8 | 16 | 24 | 32),
            RLE8 => bits == 8,
            RLE4 => bits == 4,
            BIT_FIELDS | ALPHA_BIT_FIELDS => matches!(bits, 16 | 32),
            _ => false,
        };
        if !supported {
            return None;
        }

        let mut masks = if bits == 16 {
            [0x7c00, 0x03e0, 0x001f, 0]
        } else {
            [0xff_0000, 0xff00, 0xff, 0xff00_0000]
        };
        let mut colors_at = header;
        if matches!(compression, BIT_FIELDS | ALPHA_BIT_FIELDS) {
            for (i, mask) in masks.iter_mut().take(3).enumerate() {
                *mask = u32_at(bytes, 40 + i * 4)?;
            }
            if header == 40 {
                colors_at += if compression == BIT_FIELDS { 12 } else { 16 };
            }
        }
        let count = match (bits, used) {
            (16.., _) => used,
            (_, 0) => 1 << bits,
            (_, used) => used,
        };
        let size = if old { 3 } else { 4 };
        let colors_end = colors_at.checked_add(count.checked_mul(size)?)?;
        let start = start
            .filter(|&start| start >= colors_at && start < bytes.len())
            .unwrap_or(colors_end);
        // The pixels may start before the end of the colors that the header promises.
        let colors = bytes.get(colors_at..start.min(bytes.len()));
        let palette = colors
            .unwrap_or_default()
            .chunks_exact(size)
            .take(count.min(256))
            .map(|c| rgb(c[2], c[1], c[0]))
            .collect();
        Some(Self {
            bytes,
            width,
            height: height.abs(),
            top_down: height < 0,
            bits,
            compression,
            masks,
            palette,
            start,
        })
    }

    /// Bytes of a line: a multiple of 4.
    fn stride(&self) -> usize {
        (self.width as usize * self.bits as usize).div_ceil(32) * 4
    }

    fn color(&self, index: u8) -> [u8; 4] {
        let color = self.palette.get(usize::from(index)).copied();
        color.unwrap_or(rgb(0, 0, 0))
    }

    /// `largest`: the sides that are kept, from the top left.
    fn pixels(&self, height: i32, largest: i32) -> Canvas {
        let mut canvas = Canvas::new(self.width.min(largest), height.min(largest));
        let all = Rect::new(0, 0, canvas.width, canvas.height);
        let data = self.bytes.get(self.start..).unwrap_or_default();
        if matches!(self.compression, RLE8 | RLE4) {
            canvas.fill(all, self.color(0));
            self.unpack(data, height, &mut canvas);
            return canvas;
        }
        canvas.fill(all, rgb(0, 0, 0));
        for (row, line) in data.chunks(self.stride()).take(height as usize).enumerate() {
            let y = self.line(row as i32, height);
            if y >= canvas.height {
                continue;
            }
            for x in 0..canvas.width {
                let Some(color) = self.pixel(line, x as usize) else {
                    break;
                };
                canvas.set(x, y, color);
            }
        }
        canvas
    }

    fn line(&self, row: i32, height: i32) -> i32 {
        if self.top_down { row } else { height - 1 - row }
    }

    fn pixel(&self, line: &[u8], x: usize) -> Option<[u8; 4]> {
        Some(match self.bits {
            24 => {
                let c = line.get(x * 3..x * 3 + 3)?;
                rgb(c[2], c[1], c[0])
            }
            16 | 32 => {
                let value = if self.bits == 16 {
                    u32::from(u16_at(line, x * 2)?)
                } else {
                    u32_at(line, x * 4)?
                };
                self.masks.map(|mask| channel(value, mask))
            }
            bits => {
                let bit = x * bits as usize;
                let shift = 8 - bits - bit as u32 % 8;
                let index = line.get(bit / 8)? >> shift & (0xff >> (8 - bits)) as u8;
                self.color(index)
            }
        })
    }

    /// Run-length encoding: pairs of a length and a color, or 0 and something special.
    fn unpack(&self, data: &[u8], height: i32, canvas: &mut Canvas) {
        let mut bytes = data.iter().copied();
        let (mut x, mut row) = (0, 0);
        while let Some((count, value)) = bytes.next().zip(bytes.next()) {
            // With 4 bits, two colors in turn.
            let color = |byte: u8, i: i32| match (self.compression, i % 2) {
                (RLE4, 0) => self.color(byte >> 4),
                (RLE4, _) => self.color(byte & 15),
                _ => self.color(byte),
            };
            match (count, value) {
                (0, 0) => (x, row) = (0, row + 1),
                (0, 1) => return,
                (0, 2) => {
                    let Some((dx, dy)) = bytes.next().zip(bytes.next()) else {
                        return;
                    };
                    (x, row) = (x + i32::from(dx), row + i32::from(dy));
                }
                (0, count) => {
                    let per_byte = if self.compression == RLE4 { 2 } else { 1 };
                    let length = usize::from(count).div_ceil(per_byte);
                    // An even number of bytes.
                    let run: Vec<u8> = bytes.by_ref().take(length.next_multiple_of(2)).collect();
                    for i in 0..i32::from(count) {
                        let Some(&byte) = run.get(i as usize / per_byte) else {
                            return;
                        };
                        canvas.set(x + i, self.line(row, height), color(byte, i));
                    }
                    x += i32::from(count);
                }
                (count, value) => {
                    for i in 0..i32::from(count) {
                        canvas.set(x + i, self.line(row, height), color(value, i));
                    }
                    x += i32::from(count);
                }
            }
            if row >= height {
                return;
            }
        }
    }
}

/// The bits of `mask` in `value`, from 0 to 255.
fn channel(value: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 255;
    }
    let shift = mask.trailing_zeros();
    let (value, max) = (u64::from((value & mask) >> shift), u64::from(mask >> shift));
    (value * 255 / max) as u8
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The part of a .bmp file after its first 14 bytes.
    pub fn dib(
        size: (i32, i32),
        bits: u16,
        compression: u32,
        colors: &[u32],
        data: &[u8],
    ) -> Vec<u8> {
        let mut b = Vec::new();
        for n in [40, size.0, size.1] {
            b.extend(n.to_le_bytes());
        }
        b.extend(1u16.to_le_bytes());
        b.extend(bits.to_le_bytes());
        let used = if bits <= 8 { colors.len() as u32 } else { 0 };
        for n in [compression, 0, 0, 0, used, 0] {
            b.extend(n.to_le_bytes());
        }
        for color in colors {
            b.extend(color.to_le_bytes());
        }
        b.extend(data);
        b
    }

    fn bmp(dib: &[u8], colors: usize) -> Vec<u8> {
        let mut b = b"BM".to_vec();
        // A size that is wrong, as in many skins.
        b.extend(7u32.to_le_bytes());
        b.extend([0; 4]);
        b.extend((54 + colors as u32 * 4).to_le_bytes());
        b.extend(dib);
        b
    }

    const RED: [u8; 4] = rgb(255, 0, 0);
    const BLUE: [u8; 4] = rgb(0, 0, 255);
    const BLACK: [u8; 4] = rgb(0, 0, 0);

    fn row(canvas: &Canvas, y: i32) -> Vec<[u8; 4]> {
        (0..canvas.width).filter_map(|x| canvas.get(x, y)).collect()
    }

    #[test]
    fn reads_16_bits() {
        let data = [0x00, 0x7c, 0x1f, 0x00];
        let canvas = read(&bmp(&dib((2, 1), 16, 0, &[], &data), 0)).unwrap();
        assert_eq!(row(&canvas, 0), [RED, BLUE]);
        // 5, 6 and 5 bits.
        let data = [0x00, 0xf8, 0x1f, 0x00];
        let masks = [0xf800, 0x07e0, 0x001f];
        let canvas = read(&bmp(&dib((2, 1), 16, 3, &masks, &data), 3)).unwrap();
        assert_eq!(row(&canvas, 0), [RED, BLUE]);
    }

    #[test]
    fn unpacks_run_lengths() {
        let colors = [0, 0xff_0000, 0x0000ff];
        // Three red, end of line, a blue one after two skipped, end.
        let data = [3, 1, 0, 0, 0, 2, 2, 0, 1, 2, 0, 1];
        let canvas = read(&bmp(&dib((3, 2), 8, 1, &colors, &data), 3)).unwrap();
        assert_eq!(row(&canvas, 1), [RED; 3]);
        assert_eq!(row(&canvas, 0), [BLACK, BLACK, BLUE]);
        // Red and blue in turn, then three colors as they are.
        let data = [3, 0x12, 0, 0, 0, 3, 0x21, 0x20, 0, 1];
        let canvas = read(&bmp(&dib((3, 2), 4, 2, &colors, &data), 3)).unwrap();
        assert_eq!(row(&canvas, 1), [RED, BLUE, RED]);
        assert_eq!(row(&canvas, 0), [BLUE, RED, BLUE]);
    }

    #[test]
    fn what_a_damaged_file_lacks_is_black() {
        let data = [0, 0, 255, 0, 0, 255, 0, 0, 255];
        let canvas = read(&bmp(&dib((2, 2), 24, 0, &[], &data), 0)).unwrap();
        // Lines are stored from the bottom, on 8 bytes.
        assert_eq!(row(&canvas, 1), [RED; 2]);
        assert_eq!(row(&canvas, 0), [BLACK; 2]);
        // From the top, with a negative height.
        let canvas = read(&bmp(&dib((2, -2), 24, 0, &[], &data), 0)).unwrap();
        assert_eq!(row(&canvas, 0), [RED; 2]);
    }

    #[test]
    fn keeps_the_top_left_of_large_bitmaps() {
        let picture = image::RgbImage::from_fn(700, 600, |x, y| {
            image::Rgb([x as u8, y as u8, (x / 256) as u8])
        });
        let mut file = std::io::Cursor::new(Vec::new());
        picture
            .write_to(&mut file, image::ImageFormat::Bmp)
            .unwrap();
        let canvas = read(file.get_ref()).unwrap();
        assert_eq!(
            (canvas.width, canvas.height),
            (LARGEST_SHEET, LARGEST_SHEET)
        );
        for (x, y) in [(0, 0), (511, 0), (0, 511), (300, 200)] {
            let [r, g, b] = picture.get_pixel(x, y).0;
            assert_eq!(canvas.get(x as i32, y as i32), Some(rgb(r, g, b)));
        }
        // Packed: the first line is that of the bottom.
        let data = [255, 1, 255, 1, 255, 1, 0, 0].repeat(600);
        let mut data = [data, vec![0, 1]].concat();
        data[599 * 8 + 1] = 2;
        let packed = bmp(&dib((765, 600), 8, 1, &[0, 0xff_0000, 0x0000ff], &data), 3);
        let canvas = read(&packed).unwrap();
        assert_eq!(canvas.get(0, 0), Some(BLUE));
        assert_eq!(canvas.get(511, 511), Some(RED));
    }

    #[test]
    fn refuses_impossible_files() {
        assert!(read(b"BM broken").is_none());
        for size in [(0, 5), (5, 0), (-3, 5), (100_000, 5), (5, i32::MIN)] {
            assert!(read(&bmp(&dib(size, 24, 0, &[], &[]), 0)).is_none());
        }
        assert!(read(&bmp(&dib((1, 1), 7, 0, &[], &[]), 0)).is_none());
        // Many more colors than there can be.
        let mut huge = dib((1, 1), 8, 0, &[0xff_0000], &[0; 4]);
        huge[32..36].fill(0xff);
        assert!(read(&bmp(&huge, 1)).is_some());
    }

    #[test]
    fn agrees_with_another_reader() {
        let picture = image::RgbImage::from_fn(13, 7, |x, y| {
            image::Rgb([x as u8 * 19, y as u8 * 30, (x * y) as u8])
        });
        let mut file = std::io::Cursor::new(Vec::new());
        let format = image::ImageFormat::Bmp;
        picture.write_to(&mut file, format).unwrap();
        let canvas = read(file.get_ref()).unwrap();
        for (x, y, pixel) in picture.enumerate_pixels() {
            let [r, g, b] = pixel.0;
            assert_eq!(canvas.get(x as i32, y as i32), Some(rgb(r, g, b)));
        }
    }
}
