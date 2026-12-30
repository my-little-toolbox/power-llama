use super::layout::{self, Widget};
use super::{level, offset};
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

pub fn draw(skin: &Skin, view: &EqualizerView) -> Canvas {
    let is_pressed = |widget| view.pressed == Some(widget);
    if view.shade {
        let mut canvas = Canvas::new(layout::WIDTH, layout::SHADE_HEIGHT);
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

    let mut canvas = Canvas::new(layout::WIDTH, layout::HEIGHT);
    skin.draw(&mut canvas, sprites::BACKGROUND, 0, 0);
    skin.draw(&mut canvas, sprites::TITLE.get(view.focused), 0, 0);
    let close = sprites::CLOSE.get(is_pressed(Widget::Close));
    skin.draw(&mut canvas, close, 264, 3);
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
        let value = gain_to_slider(gain);
        let x = layout::eq_slider_x(slider);
        skin.draw(
            &mut canvas,
            sprites::slider(level(value)),
            x,
            layout::EQ_TOP,
        );
        let thumb = sprites::THUMB.get(is_pressed(Widget::EqSlider(slider)));
        let y = layout::EQ_TOP + offset(1.0 - value, layout::EQ_TRAVEL);
        skin.draw(&mut canvas, thumb, x + 1, y);
    }
    draw_graph(&mut canvas, skin, view);
    skin.regions.equalizer.apply(&mut canvas);
    canvas
}

fn draw_graph(canvas: &mut Canvas, skin: &Skin, view: &EqualizerView) {
    let place = layout::EQ_GRAPH;
    skin.draw(canvas, sprites::GRAPH, place.x, place.y);
    let line = |gain: f32| offset(1.0 - gain_to_slider(gain), place.h - 1);
    let y = place.y + line(view.preamp);
    skin.draw(canvas, sprites::PREAMP_LINE, place.x, y);

    let step = (place.w - 5) as f32 / (BANDS - 1) as f32;
    let mut previous = line(view.bands[0]);
    for dx in 0..place.w - 4 {
        let y = line(curve(&view.bands, dx as f32 / step));
        let (top, bottom) = (y.min(previous), y.max(previous));
        for line in top..=bottom {
            let pixel = Rect::new(place.x + 2 + dx, place.y + line, 1, 1);
            canvas.fill(pixel, skin.graph_color(line));
        }
        previous = y;
    }
}

/// Smooth curve through the bands (Catmull-Rom).
fn curve(bands: &[f32; BANDS], at: f32) -> f32 {
    let i = (at as usize).min(BANDS - 2);
    let t = at - i as f32;
    let point = |i: isize| bands[i.clamp(0, BANDS as isize - 1) as usize];
    let i = i as isize;
    let (a, b, c, d) = (point(i - 1), point(i), point(i + 1), point(i + 2));
    let value =
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)));
    value.clamp(-MAX_GAIN, MAX_GAIN)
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

    #[test]
    fn curve_goes_through_the_bands() {
        let mut bands = [0.0; BANDS];
        bands[3] = 6.0;
        assert_eq!(curve(&bands, 3.0), 6.0);
        assert_eq!(curve(&bands, 9.0), 0.0);
        assert!(curve(&bands, 2.5) > 0.0);
    }
}
