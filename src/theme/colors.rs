//! Colors, and those that a theme leaves out: computed from the others, so that texts can always be read.

use std::collections::{BTreeMap, HashMap};

use image::RgbaImage;

/// Red, green, blue, and how much it hides what is behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub [u8; 4]);

pub const NONE: Color = Color([0; 4]);
const WHITE: Color = Color([255; 4]);
const BLACK: Color = Color([0, 0, 0, 255]);

/// Between a text and what is behind: that of the accessibility guidelines of the web.
const READABLE: f32 = 4.5;

/// By name.
pub type Palette = BTreeMap<String, Color>;

impl Color {
    /// `#rrggbb`, or `#rrggbbaa`.
    pub fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;
        if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let number = u32::from_str_radix(digits, 16).ok()?;
        match digits.len() {
            6 => Some(Self((number << 8 | 0xff).to_be_bytes())),
            8 => Some(Self(number.to_be_bytes())),
            _ => None,
        }
    }

    pub fn text(self) -> String {
        let [r, g, b, a] = self.0;
        if a == 255 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
        }
    }

    pub fn with_opacity(self, opacity: f32) -> Self {
        let [r, g, b, a] = self.0;
        Self([r, g, b, (f32::from(a) * opacity).round() as u8])
    }

    /// Part of the way to another color, from 0 to 1.
    pub fn mix(self, other: Self, part: f32) -> Self {
        let mut mixed = self.0;
        for (value, other) in mixed.iter_mut().zip(other.0) {
            let way = f32::from(other) - f32::from(*value);
            *value = (f32::from(*value) + way * part).round() as u8;
        }
        Self(mixed)
    }

    fn luminance(self) -> f32 {
        let [r, g, b, _] = self.0.map(|value| {
            let value = f32::from(value) / 255.0;
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    fn contrast(self, other: Self) -> f32 {
        let (one, other) = (self.luminance(), other.luminance());
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }

    fn solid(self) -> Self {
        let [r, g, b, _] = self.0;
        Self([r, g, b, 255])
    }

    /// Hue, saturation and lightness, from 0 to 1.
    fn hsl(self) -> [f32; 3] {
        let [r, g, b, _] = self.0.map(|value| f32::from(value) / 255.0);
        let (high, low) = (r.max(g).max(b), r.min(g).min(b));
        let (lightness, range) = ((high + low) / 2.0, high - low);
        if range == 0.0 {
            return [0.0, 0.0, lightness];
        }
        let hue = if high == r {
            (g - b) / range
        } else if high == g {
            (b - r) / range + 2.0
        } else {
            (r - g) / range + 4.0
        };
        let saturation = range / (1.0 - (2.0 * lightness - 1.0).abs());
        [(hue / 6.0).rem_euclid(1.0), saturation, lightness]
    }

    fn from_hsl([hue, saturation, lightness]: [f32; 3]) -> Self {
        let reach = saturation * lightness.min(1.0 - lightness);
        let value = |shift: f32| {
            let at = (shift + hue * 12.0) % 12.0;
            let value = lightness - reach * (at - 3.0).min(9.0 - at).clamp(-1.0, 1.0);
            (value * 255.0).round() as u8
        };
        Self([value(0.0), value(8.0), value(4.0), 255])
    }
}

/// The color of a text on another one: white, or the same but very dark.
fn readable(on: Color) -> Color {
    let dark = on.mix(BLACK, 0.85);
    let best = |one: Color, other: Color| {
        if one.contrast(on) >= other.contrast(on) {
            one
        } else {
            other
        }
    };
    let chosen = best(WHITE, dark);
    if chosen.contrast(on) >= READABLE {
        chosen
    } else {
        best(WHITE, BLACK)
    }
}

/// The colors that a theme does not give, from its two main ones.
pub fn complete(given: &Palette, background: Color, accent: Color) -> Palette {
    let (back, accent_on) = (background.solid(), accent.solid());
    let text = given.get("text").copied().unwrap_or_else(|| {
        let pure = readable(back);
        let soft = pure.mix(back, 0.05);
        if soft.contrast(back) >= READABLE + 1.0 {
            soft
        } else {
            pure
        }
    });
    // What is on the window goes toward the text, unless it could no longer be read.
    let away = if text.luminance() > back.luminance() {
        BLACK
    } else {
        WHITE
    };
    let near = |part: f32| {
        let toward = back.mix(text, part);
        if toward.contrast(text) >= READABLE + 1.0 {
            toward
        } else {
            back.mix(away, part)
        }
    };
    let (surface, raised, field) = (near(0.06), near(0.06), near(0.13));
    let mut soft = text;
    for step in 68..100 {
        let candidate = back.mix(text, step as f32 / 100.0);
        let behind = [back, surface, raised, field];
        if behind.iter().all(|on| candidate.contrast(*on) >= READABLE) {
            soft = candidate;
            break;
        }
    }
    let chosen = given
        .get("chosen")
        .copied()
        .unwrap_or_else(|| back.mix(accent_on, 0.3));
    let computed = [
        ("background", background),
        ("accent", accent),
        ("text", text),
        ("surface", surface),
        ("raised", raised),
        ("field", field),
        ("line", back.mix(text, 0.18)),
        ("rail", back.mix(text, 0.24)),
        ("soft", soft),
        ("chosen", chosen),
        ("on_chosen", readable(chosen.solid())),
        ("on_accent", readable(accent_on)),
        ("handle", text),
    ];
    let mut all: Palette = computed
        .into_iter()
        .map(|(name, color)| (name.to_owned(), color))
        .collect();
    all.extend(given.iter().map(|(name, color)| (name.clone(), *color)));
    all
}

/// What a theme made from a picture takes from it.
#[derive(Debug, Clone)]
pub struct Sample {
    pub background: Color,
    pub accent: Color,
    lightest: Color,
    darkest: Color,
}

impl Sample {
    pub fn of(picture: &RgbaImage) -> Self {
        let small = image::imageops::thumbnail(picture, 96, 54);
        let mut groups: HashMap<[u8; 3], (u32, [u32; 3])> = HashMap::new();
        let (mut lightest, mut darkest) = (BLACK, WHITE);
        for pixel in small.pixels() {
            let [r, g, b, _] = pixel.0;
            let color = Color([r, g, b, 255]);
            if color.luminance() > lightest.luminance() {
                lightest = color;
            }
            if color.luminance() < darkest.luminance() {
                darkest = color;
            }
            let (count, sum) = groups.entry([r >> 5, g >> 5, b >> 5]).or_default();
            *count += 1;
            for (sum, value) in sum.iter_mut().zip([r, g, b]) {
                *sum += u32::from(value);
            }
        }
        let mut found: Vec<(f32, Color)> = groups
            .into_values()
            .map(|(count, sum)| {
                let [r, g, b] = sum.map(|sum| (sum / count) as u8);
                (count as f32, Color([r, g, b, 255]))
            })
            .collect();
        // The same each time: a map has no order.
        found.sort_by_key(|(_, color)| color.0);
        let best = |value: &dyn Fn(f32, [f32; 3]) -> f32| {
            let groups = found.iter().map(|(count, color)| (*count, color.hsl()));
            groups
                .max_by(|one, other| value(one.0, one.1).total_cmp(&value(other.0, other.1)))
                .map_or([0.0; 3], |(_, color)| color)
        };
        // The hue that one sees the most, behind, and the most vivid of the others in front.
        let [hue, saturation, _] = best(&|count, [_, s, _]| count * (0.2 + s));
        let front = best(&|count, [h, s, l]| {
            let away = (h - hue).abs();
            let away = away.min(1.0 - away) * 2.0;
            s * (0.3 + away) * (1.0 - (l - 0.55).abs()) * (count / 40.0).min(1.0)
        });
        // A gray picture has no hue.
        let vivid = if front[1] < 0.08 {
            front[1]
        } else {
            front[1].max(0.7)
        };
        Self {
            background: Color::from_hsl([hue, saturation.min(0.5), 0.11]),
            accent: Color::from_hsl([front[0], vivid, front[2].max(0.62)]),
            lightest,
            darkest,
        }
    }

    /// What goes over the picture, for texts to be read on any part of it.
    pub fn shade(&self, colors: &Palette) -> Color {
        let (back, soft) = (colors["background"].solid(), colors["soft"]);
        let mut opacity = 0.6;
        while opacity < 0.95 {
            let behind = [self.lightest, self.darkest].map(|color| color.mix(back, opacity));
            if behind.iter().all(|on| soft.contrast(*on) >= READABLE) {
                break;
            }
            opacity += 0.02;
        }
        back.with_opacity(opacity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quick(background: Color, accent: Color) -> Palette {
        complete(&Palette::new(), background, accent)
    }

    #[test]
    fn colors_are_read_and_written() {
        for text in ["#4fd1c5", "#4fd1c580"] {
            assert_eq!(Color::parse(text).unwrap().text(), text);
        }
        for wrong in ["#12345", "#+12345", "123456", ""] {
            assert_eq!(Color::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn hues_come_back() {
        for text in ["#e0461c", "#1ce046", "#461ce0", "#808080", "#0b2733"] {
            let color = Color::parse(text).unwrap();
            let back = Color::from_hsl(color.hsl());
            let far = back.0.iter().zip(color.0).any(|(a, b)| a.abs_diff(b) > 1);
            assert!(!far, "{text} {}", back.text());
        }
    }

    #[test]
    fn texts_can_be_read_on_any_color() {
        let values = [0, 51, 102, 119, 140, 153, 204, 255];
        for r in values {
            for g in values {
                for b in values {
                    let color = Color([r, g, b, 255]);
                    let colors = quick(color, Color([b, r, g, 255]));
                    for (text, on) in [
                        ("text", "background"),
                        ("text", "surface"),
                        ("text", "raised"),
                        ("text", "field"),
                        ("soft", "background"),
                        ("soft", "surface"),
                        ("soft", "raised"),
                        ("on_chosen", "chosen"),
                        ("on_accent", "accent"),
                    ] {
                        let contrast = colors[text].contrast(colors[on]);
                        assert!(
                            contrast >= 4.45,
                            "{text} on {on}, {}: {contrast}",
                            color.text()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn given_colors_are_kept() {
        let text = Color([1, 2, 3, 255]);
        let given = Palette::from([("text".to_owned(), text), ("wool".to_owned(), WHITE)]);
        let all = complete(&given, WHITE, BLACK);
        assert_eq!((all["text"], all["wool"]), (text, WHITE));
    }

    #[test]
    fn a_picture_gives_its_colors() {
        // Blue, with an orange corner.
        let picture = RgbaImage::from_fn(400, 300, |x, y| {
            image::Rgba(if x < 100 && y < 100 {
                [240, 130, 20, 255]
            } else {
                [20, 60, 140, 255]
            })
        });
        let sample = Sample::of(&picture);
        let [r, _, b, _] = sample.background.0;
        assert!(b > r, "{}", sample.background.text());
        let [r, _, b, _] = sample.accent.0;
        assert!(r > b, "{}", sample.accent.text());
    }

    #[test]
    fn texts_can_be_read_on_a_picture() {
        let picture = RgbaImage::from_fn(96, 54, |x, _| {
            image::Rgba(if x % 2 == 0 { [255; 4] } else { [0, 0, 0, 255] })
        });
        let sample = Sample::of(&picture);
        let colors = quick(sample.background, sample.accent);
        let shade = sample.shade(&colors);
        let opacity = f32::from(shade.0[3]) / 255.0;
        for under in [WHITE, BLACK] {
            let on = under.mix(shade.solid(), opacity);
            assert!(colors["soft"].contrast(on) >= 4.4);
        }
    }
}
