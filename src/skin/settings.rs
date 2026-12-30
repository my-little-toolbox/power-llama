//! Text files of skins: viscolor.txt, pledit.txt and region.txt.

use super::canvas::{Canvas, Color, Rect, rgb};

/// Background, dots, 16 lines of the analyzer from top to bottom, 5 of the oscilloscope, peaks.
pub type VisColors = [Color; 24];

/// Reads viscolor.txt: a line `r,g,b` for each color, then maybe a comment.
pub fn vis_colors(text: &str, default: &VisColors) -> VisColors {
    let mut colors = *default;
    let lines = text.lines().filter_map(|line| {
        let mut numbers = line
            .split(|c: char| !c.is_ascii_digit())
            .filter(|part| !part.is_empty())
            .map(|part| part.parse::<u32>().map_or(255, |n| n.min(255) as u8));
        Some(rgb(numbers.next()?, numbers.next()?, numbers.next()?))
    });
    for (color, read) in colors.iter_mut().zip(lines) {
        *color = read;
    }
    colors
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaylistColors {
    pub normal: Color,
    pub current: Color,
    pub normal_bg: Color,
    pub selected_bg: Color,
}

/// Key and value of the lines of an .ini file, with their section, in lower case.
fn ini(text: &str) -> impl Iterator<Item = (String, String, String)> + '_ {
    let mut section = String::new();
    text.lines().filter_map(move |line| {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[') {
            section = name.trim_end_matches(']').trim().to_lowercase();
            return None;
        }
        let (key, value) = line.split_once('=')?;
        let key = key.trim().to_lowercase();
        Some((section.clone(), key, value.trim().to_owned()))
    })
}

pub fn playlist_colors(text: &str, default: &PlaylistColors) -> PlaylistColors {
    let mut colors = *default;
    for (_, key, value) in ini(text) {
        let target = match key.as_str() {
            "normal" => &mut colors.normal,
            "current" => &mut colors.current,
            "normalbg" => &mut colors.normal_bg,
            "selectedbg" => &mut colors.selected_bg,
            _ => continue,
        };
        let hex: String = value
            .trim_start_matches(['#', '"'])
            .chars()
            .take_while(char::is_ascii_hexdigit)
            .collect();
        // Some skins have more than six digits: the last ones count.
        let hex = &hex[hex.len().saturating_sub(6)..];
        if let Ok(n) = u32::from_str_radix(hex, 16) {
            *target = rgb((n >> 16) as u8, (n >> 8) as u8, n as u8);
        }
    }
    colors
}

/// Name of the font of the playlist.
pub fn playlist_font(text: &str) -> Option<String> {
    let (.., name) = ini(text).find(|(_, key, _)| key == "font")?;
    let name = name.trim_matches(|c: char| c == '"' || c.is_whitespace());
    (!name.is_empty()).then(|| name.to_owned())
}

type Polygon = Vec<(f32, f32)>;

/// Shape of a window: what lies outside of its polygons is transparent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Region(Vec<Polygon>);

impl Region {
    fn contains(&self, x: f32, y: f32) -> bool {
        self.0.iter().any(|polygon| {
            let mut inside = false;
            let mut previous = polygon[polygon.len() - 1];
            for &point in polygon {
                let ((x1, y1), (x2, y2)) = (previous, point);
                if (y1 > y) != (y2 > y) && x < (x2 - x1) * (y - y1) / (y2 - y1) + x1 {
                    inside = !inside;
                }
                previous = point;
            }
            inside
        })
    }

    /// The visible part of a window of this size.
    pub fn rects(&self, width: i32, height: i32) -> Vec<Rect> {
        if self.0.is_empty() {
            return vec![Rect::new(0, 0, width, height)];
        }
        let mut rects: Vec<Rect> = Vec::new();
        // Those of the line above, which grow as long as the lines are alike.
        let mut above = 0..0;
        for y in 0..height {
            let mut line = Vec::new();
            let mut start = None;
            for x in 0..=width {
                let inside = x < width && self.contains(x as f32 + 0.5, y as f32 + 0.5);
                match start {
                    None if inside => start = Some(x),
                    Some(from) if !inside => {
                        line.push(Rect::new(from, y, x - from, 1));
                        start = None;
                    }
                    _ => {}
                }
            }
            let same = line.len() == above.len()
                && line
                    .iter()
                    .zip(&rects[above.clone()])
                    .all(|(a, b)| (a.x, a.w) == (b.x, b.w));
            if same {
                rects[above.clone()].iter_mut().for_each(|rect| rect.h += 1);
            } else {
                above = rects.len()..rects.len() + line.len();
                rects.extend(line);
            }
        }
        rects
    }

    pub fn apply(&self, canvas: &mut Canvas) {
        if self.0.is_empty() {
            return;
        }
        for y in 0..canvas.height {
            for x in 0..canvas.width {
                if !self.contains(x as f32 + 0.5, y as f32 + 0.5) {
                    canvas.set(x, y, [0; 4]);
                }
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Regions {
    pub main: Region,
    pub main_shade: Region,
    pub equalizer: Region,
    pub equalizer_shade: Region,
}

pub fn regions(text: &str) -> Regions {
    let mut regions = Regions::default();
    for name in ["normal", "windowshade", "equalizer", "equalizerws"] {
        let numbers = |wanted: &str| -> Vec<i32> {
            ini(text)
                .find(|(section, key, _)| section == name && key == wanted)
                .map(|(_, _, value)| {
                    value
                        .split(|c: char| !c.is_ascii_digit() && c != '-')
                        .filter_map(|part| part.parse().ok())
                        .collect()
                })
                .unwrap_or_default()
        };
        let list = numbers("pointlist");
        let mut points = list
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[x, y]| (*x as f32, *y as f32));
        let mut polygons = Vec::new();
        for count in numbers("numpoints") {
            let polygon: Polygon = points.by_ref().take(count.max(0) as usize).collect();
            if polygon.len() >= 3 {
                polygons.push(polygon);
            }
        }
        let target = match name {
            "normal" => &mut regions.main,
            "windowshade" => &mut regions.main_shade,
            "equalizer" => &mut regions.equalizer,
            _ => &mut regions.equalizer_shade,
        };
        *target = Region(polygons);
    }
    regions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_vis_colors() {
        let default = [rgb(9, 9, 9); 24];
        let colors = vis_colors(
            "24,33,41, // color 0\r\n\r\n 1 , 2 , 300\nnothing",
            &default,
        );
        assert_eq!(colors[0], rgb(24, 33, 41));
        assert_eq!(colors[1], rgb(1, 2, 255));
        assert_eq!(colors[2], default[2]);
    }

    #[test]
    fn reads_playlist_colors() {
        let black = rgb(0, 0, 0);
        let default = PlaylistColors {
            normal: black,
            current: black,
            normal_bg: black,
            selected_bg: rgb(1, 1, 1),
        };
        let colors = playlist_colors(
            "[Text]\nNormal=#00FF00\ncurrent = FFFFFF\nNormalBG=#é\nFont=Arial",
            &default,
        );
        assert_eq!(colors.normal, rgb(0, 255, 0));
        assert_eq!(colors.current, rgb(255, 255, 255));
        assert_eq!(colors.selected_bg, rgb(1, 1, 1));
        let font = |text| playlist_font(text);
        assert_eq!(
            font("[Text]\nfont = \"Comic Sans MS\"").unwrap(),
            "Comic Sans MS"
        );
        assert_eq!(font("[Text]\nFont=\nNormal=#1"), None);
    }

    #[test]
    fn cuts_the_window() {
        let text = "[Normal]\nNumPoints=4, 4\nPointList=0,0 2,0 2,2 0,2, 3,3, 4,3, 4,4, 3,4\n";
        let regions = regions(text);
        let mut canvas = Canvas::new(4, 4);
        canvas.fill(Rect::new(0, 0, 4, 4), rgb(5, 5, 5));
        regions.main.apply(&mut canvas);
        assert_eq!(canvas.get(1, 1), Some(rgb(5, 5, 5)));
        assert_eq!(canvas.get(2, 1), Some([0; 4]));
        assert_eq!(canvas.get(3, 3), Some(rgb(5, 5, 5)));
        let rects = [Rect::new(0, 0, 2, 2), Rect::new(3, 3, 1, 1)];
        assert_eq!(regions.main.rects(4, 4), rects);
        let whole = [Rect::new(0, 0, 4, 4)];
        assert_eq!(regions.equalizer.rects(4, 4), whole);
        // No region: nothing is cut.
        canvas.fill(Rect::new(0, 0, 4, 4), rgb(5, 5, 5));
        regions.equalizer.apply(&mut canvas);
        assert_eq!(canvas.get(2, 1), Some(rgb(5, 5, 5)));
    }
}
