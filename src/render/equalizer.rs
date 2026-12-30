use super::layout::{self, Widget};
use super::{offset, window};
use crate::audio::equalizer::{BANDS, MAX_GAIN};
use crate::skin::Skin;
use crate::skin::canvas::{Canvas, Rect};
use crate::skin::sprites::equalizer as sprites;

#[derive(Debug, Clone, Default)]
pub struct EqualizerView {
    pub shade: bool,
    pub focused: bool,
    pub pressed: Option<Widget>,
    pub on: bool,
    pub auto: bool,
    /// In decibels.
    pub preamp: f32,
    pub bands: [f32; BANDS],
    pub volume: f32,
    pub balance: f32,
}

/// Place of a gain in decibels on its slider, from 0 (bottom) to 1 (top).
pub fn gain_to_slider(gain: f32) -> f32 {
    (gain / MAX_GAIN + 1.0) / 2.0
}

pub fn slider_to_gain(value: f32) -> f32 {
    (value.clamp(0.0, 1.0) * 2.0 - 1.0) * MAX_GAIN
}

/// The sliders have 64 steps, from 0 (top) to `STEPS`. The rounding of what follows was measured on
/// screenshots of classic skins: at 0 dB, the thumb is 25 pixels from the top of its 51.
const STEPS: i32 = 63;

fn step(gain: f32) -> i32 {
    let down = 1.0 - gain_to_slider(gain).clamp(0.0, 1.0);
    // The margin keeps the errors of floats from adding a step.
    (down * STEPS as f32 - 0.001).ceil() as i32
}

/// Pixels between the top of a slider and its thumb.
fn thumb_offset(step: i32) -> i32 {
    step * layout::EQ_TRAVEL / STEPS
}

/// Level of the background of a slider, from 0 (bottom) to 27.
fn slider_level(step: i32) -> i32 {
    (((64 - step) * 28 + 24) / 64).min(27)
}

pub fn draw(skin: &Skin, view: &EqualizerView) -> Canvas {
    let is_pressed = |widget| view.pressed == Some(widget);
    if view.shade {
        let mut canvas = window(layout::WIDTH, layout::SHADE_HEIGHT);
        skin.draw(&mut canvas, sprites::SHADE_TITLE.get(view.focused), 0, 0);
        let volume = (view.volume, layout::EQ_SHADE_VOLUME, sprites::SHADE_VOLUME);
        let balance = (
            (view.balance + 1.0) / 2.0,
            layout::EQ_SHADE_BALANCE,
            sprites::SHADE_BALANCE,
        );
        for (value, place, looks) in [volume, balance] {
            let look = looks[((value * 3.0) as usize).min(2)];
            skin.draw(
                &mut canvas,
                look,
                place.x + offset(value, place.w - 3),
                place.y,
            );
        }
        if is_pressed(Widget::Shade) {
            skin.draw(&mut canvas, sprites::UNSHADE_PRESSED, 254, 3);
        }
        let close = sprites::SHADE_CLOSE.get(is_pressed(Widget::Close));
        skin.draw(&mut canvas, close, 264, 3);
        skin.regions.equalizer_shade.apply(&mut canvas);
        return canvas;
    }

    let mut canvas = window(layout::WIDTH, layout::HEIGHT);
    skin.draw(&mut canvas, sprites::BACKGROUND, 0, 0);
    skin.draw(&mut canvas, sprites::TITLE.get(view.focused), 0, 0);
    if is_pressed(Widget::Close) {
        skin.draw(&mut canvas, sprites::CLOSE.pressed, 264, 3);
    }
    if is_pressed(Widget::Shade) {
        skin.draw(&mut canvas, sprites::SHADE_PRESSED, 254, 3);
    }
    let on = sprites::ON.get(view.on, is_pressed(Widget::EqOn));
    skin.draw(&mut canvas, on, 14, 18);
    let auto = sprites::AUTO.get(view.auto, is_pressed(Widget::EqAuto));
    skin.draw(&mut canvas, auto, 40, 18);
    let presets = sprites::PRESETS.get(is_pressed(Widget::EqPresets));
    skin.draw(&mut canvas, presets, 217, 18);

    let gains = std::iter::once(view.preamp).chain(view.bands);
    for (slider, gain) in gains.enumerate() {
        let step = step(gain);
        let x = layout::eq_slider_x(slider);
        skin.draw(
            &mut canvas,
            sprites::slider(slider_level(step)),
            x,
            layout::EQ_TOP,
        );
        let thumb = sprites::THUMB.get(is_pressed(Widget::EqSlider(slider)));
        let y = layout::EQ_TOP + thumb_offset(step);
        skin.draw(&mut canvas, thumb, x + 1, y);
    }
    draw_graph(&mut canvas, skin, view);
    skin.regions.equalizer.apply(&mut canvas);
    canvas
}

fn draw_graph(canvas: &mut Canvas, skin: &Skin, view: &EqualizerView) {
    let place = layout::EQ_GRAPH;
    skin.draw(canvas, sprites::GRAPH, place.x, place.y);
    let bottom = place.h - 1;
    let y = place.y + preamp_line(step(view.preamp));
    skin.draw(canvas, sprites::PREAMP_LINE, place.x, y);

    let scale = bottom as f32 / STEPS as f32;
    let points = view.bands.map(|gain| step(gain) as f32 * scale);
    let columns = place.w - 4;
    let line = |dx: i32| {
        let at = (dx * (BANDS - 1) as i32) as f32 / columns as f32;
        (curve(&points, at) as i32).clamp(0, bottom)
    };
    let mut previous = line(0);
    for dx in 0..columns {
        let y = line(dx);
        for line in y.min(previous)..=y.max(previous) {
            let pixel = Rect::new(place.x + 2 + dx, place.y + line, 1, 1);
            if let Some(color) = skin.graph_color(line) {
                canvas.fill(pixel, color);
            }
        }
        previous = y;
    }
}

/// Line of the preamp in the graph. Upside down, as skins expect: a higher preamp lowers the line.
fn preamp_line(step: i32) -> i32 {
    let bottom = layout::EQ_GRAPH.h - 1;
    bottom - step * bottom / STEPS
}

/// Catmull-Rom spline through the points: the closest to the screenshots of classic skins.
fn curve(points: &[f32; BANDS], at: f32) -> f32 {
    let i = (at as usize).min(BANDS - 2);
    let t = at - i as f32;
    let (from, to) = (points[i], points[i + 1]);
    let before = points[i.saturating_sub(1)];
    let after = points[(i + 2).min(BANDS - 1)];
    let (leaving, arriving) = ((to - before) / 2.0, (after - from) / 2.0);
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * from
        + (t3 - 2.0 * t2 + t) * leaving
        + (3.0 * t2 - 2.0 * t3) * to
        + (t3 - t2) * arriving
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_gains() {
        assert_eq!(gain_to_slider(0.0), 0.5);
        assert_eq!(gain_to_slider(12.0), 1.0);
        assert_eq!(slider_to_gain(0.0), -12.0);
    }

    /// Thumb and background seen together on screenshots of classic skins.
    #[test]
    fn sliders_are_where_skins_expect_them() {
        let seen: Vec<_> = (0..=STEPS)
            .map(|step| (thumb_offset(step), slider_level(step)))
            .collect();
        for pair in [
            (0, 27),
            (7, 24),
            (13, 20),
            (17, 19),
            (18, 18),
            (25, 14),
            (31, 11),
            (34, 10),
            (39, 6),
            (48, 2),
            (51, 0),
        ] {
            assert!(seen.contains(&pair), "{pair:?}");
        }
        assert_eq!(thumb_offset(step(0.0)), 25);
        assert_eq!(slider_level(step(0.0)), 14);
        for (thumb, line) in [(14, 13), (25, 9), (29, 8)] {
            let found = |step| thumb_offset(step) == thumb && preamp_line(step) == line;
            assert!((0..=STEPS).any(found), "{thumb} {line}");
        }
        assert_eq!(preamp_line(step(0.0)), 9);
    }

    #[test]
    fn a_dragged_thumb_stays_under_the_pointer() {
        for y in 0..=layout::EQ_TRAVEL {
            let gain = slider_to_gain(1.0 - y as f32 / layout::EQ_TRAVEL as f32);
            assert_eq!(thumb_offset(step(gain)), y);
        }
    }

    #[test]
    fn curve_goes_through_the_bands() {
        let mut points = [9.0; BANDS];
        points[3] = 2.0;
        assert_eq!(curve(&points, 3.0), 2.0);
        assert_eq!(curve(&points, 9.0), 9.0);
        assert!(curve(&points, 2.5) < 9.0);
    }
}
