use super::layout::{self, Widget};
use super::{level, minutes_seconds, offset, window};
use crate::skin::Skin;
use crate::skin::canvas::Canvas;
use crate::skin::sprites::{Sheet, main as sprites};
use crate::skin::text::{self, CHAR_WIDTH, Glyph};
use crate::visualizer::Visualizer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Playback {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// Everything the main window shows.
#[derive(Debug, Clone, Default)]
pub struct MainView {
    pub shade: bool,
    pub focused: bool,
    /// Element held down, shown pressed while the pointer is on it.
    pub pressed: Option<Widget>,
    pub playback: Playback,
    /// Shown time in seconds, and whether it is what remains. `None`: blank.
    pub time: Option<(u64, bool)>,
    pub title: String,
    pub title_offset: usize,
    pub kbps: Option<u32>,
    pub khz: Option<u32>,
    pub channels: Option<u8>,
    /// From 0 to 1. `None` when nothing is loaded.
    pub position: Option<f32>,
    pub volume: f32,
    /// From -1 (left) to 1 (right).
    pub balance: f32,
    pub shuffle: bool,
    pub repeat: bool,
    pub equalizer: bool,
    pub playlist: bool,
    pub on_top: bool,
    pub double_size: bool,
}

impl MainView {
    fn is_pressed(&self, widget: Widget) -> bool {
        self.pressed == Some(widget)
    }
}

pub fn draw(skin: &Skin, view: &MainView, visualizer: &Visualizer) -> Canvas {
    let height = if view.shade {
        layout::SHADE_HEIGHT
    } else {
        layout::HEIGHT
    };
    let mut canvas = window(layout::WIDTH, height);
    if view.shade {
        draw_shade(&mut canvas, skin, view, visualizer);
        skin.regions.main_shade.apply(&mut canvas);
    } else {
        draw_full(&mut canvas, skin, view, visualizer);
        skin.regions.main.apply(&mut canvas);
    }
    canvas
}

fn draw_title_buttons(canvas: &mut Canvas, skin: &Skin, view: &MainView) {
    let shade = if view.shade {
        sprites::UNSHADE
    } else {
        sprites::SHADE
    };
    for (widget, button, x) in [
        (Widget::Options, sprites::OPTIONS, 6),
        (Widget::Minimize, sprites::MINIMIZE, 244),
        (Widget::Shade, shade, 254),
        (Widget::Close, sprites::CLOSE, 264),
    ] {
        // At rest, they are part of the title bar: skins do not always draw them twice alike.
        if view.is_pressed(widget) {
            skin.draw(canvas, button.pressed, x, 3);
        }
    }
}

fn draw_full(canvas: &mut Canvas, skin: &Skin, view: &MainView, visualizer: &Visualizer) {
    skin.draw(canvas, sprites::BACKGROUND, 0, 0);
    skin.draw(canvas, sprites::TITLE.get(view.focused), 0, 0);
    draw_title_buttons(canvas, skin, view);
    draw_clutter(canvas, skin, view);

    let (state, light) = match view.playback {
        Playback::Playing => (sprites::PLAYING, Some(sprites::PLAYING_LIGHT)),
        Playback::Paused => (sprites::PAUSED, None),
        Playback::Stopped => (sprites::STOPPED, None),
    };
    skin.draw(canvas, state, 26, 28);
    if let Some(light) = light {
        skin.draw(canvas, light, 24, 28);
    }
    draw_time(canvas, skin, view);
    visualizer.draw(canvas, skin, layout::VISUALIZER);

    draw_title_text(canvas, skin, view);
    let right_aligned = |canvas: &mut Canvas, value: Option<u32>, width: usize, x| {
        if let Some(value) = value {
            // Beyond the room of the display: "14H" for 1411 kbps. The 192 of kHz starts more to the left.
            let text = if value >= 1000 && width == 3 {
                format!("{}H", value / 100)
            } else {
                value.to_string()
            };
            let more = text.len().saturating_sub(width) as i32;
            let text = format!("{text:>width$}");
            skin.draw_text(canvas, &text, x - more * CHAR_WIDTH, 43);
        }
    };
    right_aligned(canvas, view.kbps, 3, 111);
    right_aligned(canvas, view.khz, 2, 156);
    let playing = view.channels.unwrap_or(0);
    skin.draw(canvas, sprites::MONO.get(playing == 1), 212, 41);
    skin.draw(canvas, sprites::STEREO.get(playing >= 2), 239, 41);

    let (x, y) = (layout::VOLUME.x, layout::VOLUME.y);
    skin.draw(canvas, sprites::volume(level(view.volume)), x, y);
    let thumb = sprites::VOLUME_THUMB.get(view.is_pressed(Widget::Volume));
    let dx = offset(view.volume, layout::VOLUME_TRAVEL);
    skin.draw(canvas, thumb, x + dx, y + 1);

    let (x, y) = (layout::BALANCE.x, layout::BALANCE.y);
    skin.draw(canvas, sprites::balance(level(view.balance.abs())), x, y);
    let thumb = sprites::BALANCE_THUMB.get(view.is_pressed(Widget::Balance));
    let dx = offset((view.balance + 1.0) / 2.0, layout::BALANCE_TRAVEL);
    skin.draw(canvas, thumb, x + dx, y + 1);

    for (widget, toggle, on, x, y) in [
        (
            Widget::EqualizerButton,
            sprites::EQUALIZER,
            view.equalizer,
            219,
            58,
        ),
        (
            Widget::PlaylistButton,
            sprites::PLAYLIST,
            view.playlist,
            242,
            58,
        ),
        (Widget::Shuffle, sprites::SHUFFLE, view.shuffle, 164, 89),
        (Widget::Repeat, sprites::REPEAT, view.repeat, 210, 89),
    ] {
        skin.draw(canvas, toggle.get(on, view.is_pressed(widget)), x, y);
    }

    let (x, y) = (layout::POSITION.x, layout::POSITION.y);
    skin.draw(canvas, sprites::POSITION, x, y);
    if let Some(position) = view.position {
        let thumb = sprites::POSITION_THUMB.get(view.is_pressed(Widget::Position));
        skin.draw(
            canvas,
            thumb,
            x + offset(position, layout::POSITION_TRAVEL),
            y,
        );
    }

    for (widget, button, x, y) in [
        (Widget::Previous, sprites::PREVIOUS, 16, 88),
        (Widget::Play, sprites::PLAY, 39, 88),
        (Widget::Pause, sprites::PAUSE, 62, 88),
        (Widget::Stop, sprites::STOP, 85, 88),
        (Widget::Next, sprites::NEXT, 108, 88),
        (Widget::Eject, sprites::EJECT, 136, 89),
    ] {
        skin.draw(canvas, button.get(view.is_pressed(widget)), x, y);
    }
}

fn draw_clutter(canvas: &mut Canvas, skin: &Skin, view: &MainView) {
    skin.draw(canvas, sprites::CLUTTER, 10, 22);
    for (lit, sprite, y) in [
        (view.is_pressed(Widget::ClutterO), sprites::CLUTTER_O, 25),
        (
            view.on_top || view.is_pressed(Widget::ClutterA),
            sprites::CLUTTER_A,
            33,
        ),
        (view.is_pressed(Widget::ClutterI), sprites::CLUTTER_I, 40),
        (
            view.double_size || view.is_pressed(Widget::ClutterD),
            sprites::CLUTTER_D,
            47,
        ),
        (view.is_pressed(Widget::ClutterV), sprites::CLUTTER_V, 55),
    ] {
        if lit {
            skin.draw(canvas, sprite, 10, y);
        }
    }
}

fn draw_time(canvas: &mut Canvas, skin: &Skin, view: &MainView) {
    let Some((seconds, remaining)) = view.time else {
        return;
    };
    let (minutes, seconds) = minutes_seconds(seconds);
    match (skin.extended_numbers, remaining) {
        (true, true) => skin.draw(canvas, sprites::MINUS_EX, 36, 26),
        // Skins expect the blank digit where the minus sign would be.
        (true, false) => skin.draw(canvas, sprites::digit(10), 36, 26),
        (false, true) => skin.draw(canvas, sprites::MINUS, 40, 32),
        (false, false) => {}
    }
    let digits = [minutes / 10, minutes % 10, seconds / 10, seconds % 10];
    for (digit, x) in digits.into_iter().zip([48, 60, 78, 90]) {
        skin.draw(canvas, sprites::digit(digit as i32), x, 26);
    }
}

/// The cells of the title that are on the display.
fn title_columns(view: &MainView) -> Vec<(char, usize)> {
    let place = layout::TITLE_TEXT;
    // The last character is cut.
    let room = (place.w as usize).div_ceil(CHAR_WIDTH as usize);
    let mut title = text::columns(&view.title);
    if title.len() as i32 * CHAR_WIDTH <= place.w {
        title.resize(room, (' ', 0));
        return title;
    }
    title.extend(text::columns("  ***  "));
    let start = view.title_offset % title.len();
    title.into_iter().cycle().skip(start).take(room).collect()
}

fn draw_title_text(canvas: &mut Canvas, skin: &Skin, view: &MainView) {
    let place = layout::TITLE_TEXT;
    for (i, (c, _)) in title_columns(view).into_iter().enumerate() {
        let x = i as i32 * CHAR_WIDTH;
        let mut cell = text::cell(c);
        cell.w = cell.w.min(place.w - x);
        canvas.blit(skin.sheet(Sheet::Text), cell, place.x + x, place.y);
    }
}

/// What the font of the skin lacks in the title. The interface draws it, in `layout::TITLE_GLYPHS`.
pub fn title_glyphs(view: &MainView) -> Vec<Glyph> {
    if view.shade {
        return Vec::new();
    }
    let place = layout::TITLE_TEXT;
    text::missing(&title_columns(view), place.x, place.y)
}

fn draw_shade(canvas: &mut Canvas, skin: &Skin, view: &MainView, visualizer: &Visualizer) {
    skin.draw(canvas, sprites::SHADE_TITLE.get(view.focused), 0, 0);
    draw_title_buttons(canvas, skin, view);
    visualizer.draw_shade(canvas, skin, layout::SHADE_VISUALIZER);
    draw_small_time(canvas, skin, view.time, layout::SHADE_TIME.x, 4);
    let place = layout::SHADE_POSITION;
    skin.draw(canvas, sprites::SHADE_POSITION, place.x, place.y);
    if let Some(position) = view.position {
        let thumb = if position < 1.0 / 3.0 {
            sprites::SHADE_THUMB_LEFT
        } else if position < 2.0 / 3.0 {
            sprites::SHADE_THUMB
        } else {
            sprites::SHADE_THUMB_RIGHT
        };
        let dx = offset(position, layout::SHADE_POSITION_TRAVEL);
        skin.draw(canvas, thumb, place.x + dx, place.y);
    }
}

/// `-12 34`: the colon belongs to the background. Without a time, blanks: they have a look in some
/// skins.
pub fn draw_small_time(
    canvas: &mut Canvas,
    skin: &Skin,
    time: Option<(u64, bool)>,
    x: i32,
    y: i32,
) {
    let (sign, minutes, seconds) = match time {
        Some((seconds, remaining)) => {
            let (minutes, seconds) = minutes_seconds(seconds);
            let sign = if remaining { "-" } else { " " };
            (sign, format!("{minutes:02}"), format!("{seconds:02}"))
        }
        None => (" ", "  ".to_owned(), "  ".to_owned()),
    };
    skin.draw_text(canvas, sign, x - 1, y);
    skin.draw_text(canvas, &minutes, x + 5, y);
    skin.draw_text(canvas, &seconds, x + 18, y);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::canvas::Rect;

    fn part(canvas: &Canvas, rect: Rect) -> Canvas {
        let mut part = Canvas::new(rect.w, rect.h);
        part.blit(canvas, rect, 0, 0);
        part
    }

    #[test]
    fn shows_the_digits_of_the_skin() {
        let skin = Skin::builtin();
        let view = MainView {
            time: Some((754, false)),
            ..MainView::default()
        };
        let canvas = draw(&skin, &view, &Visualizer::default());
        let mut expected = Canvas::new(9, 13);
        skin.draw(&mut expected, sprites::digit(4), 0, 0);
        assert_eq!(part(&canvas, Rect::new(90, 26, 9, 13)), expected);
    }

    #[test]
    fn high_rates_stay_in_their_place() {
        let skin = Skin::builtin();
        let shot = |khz| {
            let view = MainView {
                khz,
                ..MainView::default()
            };
            draw(&skin, &view, &Visualizer::default())
        };
        let after = Rect::new(166, 40, 40, 12);
        assert_eq!(part(&shot(Some(192)), after), part(&shot(None), after));
        assert_ne!(shot(Some(192)), shot(Some(92)));
    }

    #[test]
    fn title_scrolls_only_when_too_long() {
        let skin = Skin::builtin();
        let shot = |title: &str, title_offset| {
            let view = MainView {
                title: title.to_owned(),
                title_offset,
                ..MainView::default()
            };
            draw(&skin, &view, &Visualizer::default())
        };
        assert_eq!(shot("short", 0), shot("short", 3));
        let long = "a title that is far too long for the display";
        assert_ne!(shot(long, 0), shot(long, 3));
    }

    #[test]
    fn gives_the_characters_that_the_skin_lacks() {
        let glyphs = |title: &str, title_offset, shade| {
            title_glyphs(&MainView {
                title: title.to_owned(),
                title_offset,
                shade,
                ..MainView::default()
            })
        };
        assert_eq!(glyphs("1. Title", 0, false), []);
        let found = glyphs("1. 音楽", 3, false);
        let places: Vec<_> = found.iter().map(|glyph| (glyph.c, glyph.place.x)).collect();
        assert_eq!(places, [('音', 126), ('楽', 136)]);
        assert_eq!(glyphs("1. 音楽", 0, true), []);
        // Too long: it scrolls by half a character.
        let long = "音".repeat(20);
        assert_eq!(glyphs(&long, 1, false)[0].place.x, 106);
    }
}
