//! The spectrum analyzer and the oscilloscope of the main window, and of the playlist. The windowshade
//! mode also has a VU meter.

use std::fmt;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use serde::{Deserialize, Serialize};

use crate::skin::Skin;
use crate::skin::canvas::{Canvas, Rect};

const SIZE: usize = 1024;
const BARS: usize = 19;
/// One for each column.
const THIN_BARS: usize = 76;
/// Of the full display, in lines.
const LINES: f32 = 16.0;
/// Range of the VU meter, in decibels.
const METER: f32 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Spectrum,
    Oscilloscope,
    /// Only in the windowshade mode.
    Meter,
    Off,
}

impl Mode {
    pub fn next(self) -> Self {
        match self {
            Self::Spectrum => Self::Oscilloscope,
            Self::Oscilloscope | Self::Meter => Self::Off,
            Self::Off => Self::Spectrum,
        }
    }

    /// In the windowshade mode.
    pub fn next_shade(self) -> Self {
        match self {
            Self::Oscilloscope => Self::Meter,
            _ => self.next(),
        }
    }
}

/// Colors of the bars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    /// Each line has its own.
    #[default]
    Normal,
    /// They go down from the top of each bar.
    Fire,
    /// A bar has that of its top.
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Wave {
    Dots,
    #[default]
    Lines,
    /// Filled from the middle.
    Solid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    Slowest,
    Slow,
    #[default]
    Medium,
    Fast,
    Fastest,
}

impl Speed {
    pub const ALL: [Self; 5] = [
        Self::Slowest,
        Self::Slow,
        Self::Medium,
        Self::Fast,
        Self::Fastest,
    ];

    /// Times the usual one.
    fn factor(self) -> f32 {
        [0.25, 0.5, 1.0, 2.0, 4.0][self as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub style: Style,
    /// Bars of one pixel, without a space.
    pub thin: bool,
    pub peaks: bool,
    pub bar_fall: Speed,
    pub peak_fall: Speed,
    pub wave: Wave,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            style: Style::default(),
            thin: false,
            peaks: true,
            bar_fall: Speed::default(),
            peak_fall: Speed::default(),
            wave: Wave::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Bar {
    /// In lines.
    height: f32,
    peak: f32,
    /// Speed of the peak, in lines for each second.
    fall: f32,
}

impl Bar {
    /// Goes up at once, and down at the speeds of the options.
    fn follow(&mut self, height: f32, options: &Options, dt: f32) {
        self.height = height.max(self.height - 45.0 * options.bar_fall.factor() * dt);
        if self.height >= self.peak {
            self.peak = self.height;
            self.fall = 0.0;
        } else {
            self.fall += 28.0 * options.peak_fall.factor() * dt;
            self.peak = (self.peak - self.fall * dt).max(self.height);
        }
    }
}

#[derive(Clone)]
pub struct Visualizer {
    pub mode: Mode,
    /// That of the windowshade mode.
    pub shade_mode: Mode,
    pub options: Options,
    fft: Arc<dyn Fft<f32>>,
    /// Of the left and right channels.
    sides: Vec<[f32; 2]>,
    /// Both of them, mixed.
    samples: Vec<f32>,
    /// `BARS` or `THIN_BARS`.
    bars: Vec<Bar>,
    /// Levels of the left and right channels.
    meters: [Bar; 2],
    active: bool,
}

impl fmt::Debug for Visualizer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Visualizer({:?})", self.mode)
    }
}

impl Default for Visualizer {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            shade_mode: Mode::default(),
            options: Options::default(),
            fft: FftPlanner::new().plan_fft_forward(SIZE),
            sides: vec![[0.0; 2]; SIZE],
            samples: vec![0.0; SIZE],
            bars: Vec::new(),
            meters: Default::default(),
            active: false,
        }
    }
}

impl Visualizer {
    pub fn clear(&mut self) {
        self.samples.fill(0.0);
        self.bars.clear();
        self.meters = Default::default();
        self.active = false;
    }

    /// Reads the samples being played, then moves the bars by `dt` seconds.
    pub fn update(&mut self, read: impl FnOnce(&mut [[f32; 2]]), rate: u32, dt: f32) {
        self.active = true;
        read(&mut self.sides);
        for (sample, [left, right]) in self.samples.iter_mut().zip(&self.sides) {
            *sample = (left + right) / 2.0;
        }
        let dt = dt.clamp(0.0, 0.1);
        self.update_meters(dt);
        if self.mode == Mode::Spectrum || self.shade_mode == Mode::Spectrum {
            self.update_bars(rate, dt);
        }
    }

    fn update_meters(&mut self, dt: f32) {
        for (side, meter) in self.meters.iter_mut().enumerate() {
            let squares = self.sides.iter().map(|sides| sides[side] * sides[side]);
            // 1 for a sine wave at full volume.
            let level = (2.0 * squares.sum::<f32>() / SIZE as f32).sqrt();
            let decibels = 20.0 * level.max(1e-6).log10();
            let height = ((decibels + METER) / METER * LINES).clamp(0.0, LINES);
            meter.follow(height, &self.options, dt);
        }
    }

    fn update_bars(&mut self, rate: u32, dt: f32) {
        let window =
            |i: usize| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (SIZE - 1) as f32).cos();
        let mut bins: Vec<Complex<f32>> = self
            .samples
            .iter()
            .enumerate()
            .map(|(i, sample)| Complex::new(sample * window(i), 0.0))
            .collect();
        self.fft.process(&mut bins);

        // Bars at regular musical intervals.
        let count = if self.options.thin { THIN_BARS } else { BARS };
        self.bars.resize(count, Bar::default());
        let edge = |bar: f32| 50.0 * (16000.0_f32 / 50.0).powf(bar / count as f32);
        let bin = |bar: f32| edge(bar) * SIZE as f32 / rate.max(1) as f32;
        for (i, bar) in self.bars.iter_mut().enumerate() {
            let at = i as f32;
            let loudest = if self.options.thin && bin(at + 1.0) - bin(at) < 1.0 {
                // Several bars for a single measure: a slope rather than stairs.
                let middle = bin(at + 0.5).clamp(1.0, (SIZE / 2 - 1) as f32);
                let first = middle as usize;
                let (from, to) = (bins[first].norm(), bins[first + 1].norm());
                from + (to - from) * middle.fract()
            } else {
                let first = (bin(at) as usize).clamp(1, SIZE / 2 - 1);
                let last = (bin(at + 1.0) as usize).clamp(first + 1, SIZE / 2);
                let bins = bins[first..last].iter();
                bins.fold(0.0_f32, |m, c| m.max(c.norm()))
            };
            // 1 for a sine wave at full volume. Trebles are weaker in music: raise them.
            let level = loudest / (SIZE as f32 / 4.0);
            let raised = at / count as f32 * BARS as f32 * 0.9;
            let decibels = 20.0 * level.max(1e-6).log10() + raised;
            let height = ((decibels + 54.0) / 50.0 * LINES).clamp(0.0, LINES);

            bar.follow(height, &self.options, dt);
        }
    }

    /// The bars and their peaks, from 0 to 1, for a display that has `count` of them.
    pub(crate) fn levels(&self, count: usize) -> Vec<(f32, f32)> {
        let last = self.bars.len().saturating_sub(1);
        let at = |index: usize| {
            let place = index as f32 / count.saturating_sub(1).max(1) as f32 * last as f32;
            let (first, part) = (place as usize, place.fract());
            let (Some(from), Some(to)) =
                (self.bars.get(first), self.bars.get((first + 1).min(last)))
            else {
                return (0.0, 0.0);
            };
            let between = |from: f32, to: f32| (from + (to - from) * part) / LINES;
            (between(from.height, to.height), between(from.peak, to.peak))
        };
        (0..count).map(at).collect()
    }

    /// About 13 ms of sound, from -1 to 1.
    pub(crate) fn wave(&self) -> &[f32] {
        &self.samples[SIZE - 576..]
    }

    pub fn draw(&self, canvas: &mut Canvas, skin: &Skin, place: Rect) {
        self.draw_mode(canvas, skin, place, self.mode);
    }

    pub fn draw_shade(&self, canvas: &mut Canvas, skin: &Skin, place: Rect) {
        self.draw_mode(canvas, skin, place, self.shade_mode);
    }

    fn draw_mode(&self, canvas: &mut Canvas, skin: &Skin, place: Rect, mode: Mode) {
        if mode == Mode::Off {
            return;
        }
        let small = place.h < LINES as i32;
        let colors = &skin.vis_colors;
        canvas.fill(place, colors[0]);
        if !small {
            for y in (1..place.h).step_by(2) {
                for x in (0..place.w).step_by(2) {
                    canvas.set(place.x + x, place.y + y, colors[1]);
                }
            }
        }
        if !self.active {
            return;
        }
        match mode {
            Mode::Spectrum => self.draw_bars(canvas, skin, place, small),
            Mode::Meter => self.draw_meters(canvas, skin, place),
            _ => self.draw_wave(canvas, skin, place),
        }
    }

    /// The left channel above the right one, with a line between them.
    fn draw_meters(&self, canvas: &mut Canvas, skin: &Skin, place: Rect) {
        let height = (place.h - 1) / 2;
        for (meter, y) in self
            .meters
            .iter()
            .zip([place.y, place.y + place.h - height])
        {
            let length = (meter.height / LINES * place.w as f32).round() as i32;
            for x in 0..length {
                // Those of the bars, from the lowest line to the highest.
                let color = skin.vis_colors[17 - (x * 16 / place.w) as usize];
                canvas.fill(Rect::new(place.x + x, y, 1, height), color);
            }
        }
    }

    fn draw_bars(&self, canvas: &mut Canvas, skin: &Skin, place: Rect, small: bool) {
        // 3 pixels and a space, half of it in the windowshade mode.
        // Thin bars are joined by two there.
        // What was measured: while paused, the options may have changed since.
        let thin = self.bars.len() == THIN_BARS;
        let (step, width) = match (small, thin) {
            (true, false) => (2, 1),
            (_, true) => (1, 1),
            (false, false) => (4, 3),
        };
        let scale = place.h as f32 / LINES;
        // The playlist has no room for the last one.
        let group = if small && thin { 2 } else { 1 };
        let bars = self.bars.chunks(group);
        for (i, bars) in bars.enumerate() {
            let x = i as i32 * step;
            if x + width > place.w {
                break;
            }
            let highest = |value: fn(&Bar) -> f32| {
                let highest = bars.iter().map(value).fold(0.0, f32::max);
                (highest * scale).round() as i32
            };
            let height = highest(|bar| bar.height);
            let top = place.h - height;
            for y in top..place.h {
                let line = match self.options.style {
                    Style::Normal => y,
                    Style::Fire => y - top,
                    Style::Line => top,
                };
                let color = (line as f32 / scale) as usize;
                let pixel = Rect::new(place.x + x, place.y + y, width, 1);
                canvas.fill(pixel, skin.vis_colors[2 + color.min(15)]);
            }
            let peak = highest(|bar| bar.peak);
            if peak > 0 && !small && self.options.peaks {
                let pixel = Rect::new(place.x + x, place.y + place.h - peak, width, 1);
                canvas.fill(pixel, skin.vis_colors[23]);
            }
        }
    }

    fn draw_wave(&self, canvas: &mut Canvas, skin: &Skin, place: Rect) {
        let middle = (place.h - 1) as f32 / 2.0;
        let wave = self.wave();
        let line = |x: i32| {
            let sample = wave[x as usize * wave.len() / place.w as usize];
            ((1.0 - sample.clamp(-1.0, 1.0)) * middle).round() as i32
        };
        let color = |y: i32| {
            let distance = ((y as f32 - middle).abs() / middle * 4.0) as usize;
            skin.vis_colors[18 + distance.min(4)]
        };
        let mut previous = line(0);
        for x in 0..place.w {
            let y = line(x);
            let from = match self.options.wave {
                Wave::Dots => y,
                Wave::Lines => previous,
                Wave::Solid => middle.round() as i32,
            };
            for line in y.min(from)..=y.max(from) {
                let color = match self.options.wave {
                    // As with the bars of the `Line` style.
                    Wave::Solid => color(y),
                    _ => color(line),
                };
                canvas.set(place.x + x, place.y + line, color);
            }
            previous = y;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_with(options: Options, frequency: f32) -> Visualizer {
        let mut visualizer = Visualizer {
            options,
            ..Visualizer::default()
        };
        let read = |samples: &mut [[f32; 2]]| {
            for (i, sample) in samples.iter_mut().enumerate() {
                *sample = [(std::f32::consts::TAU * frequency * i as f32 / 44100.0).sin(); 2];
            }
        };
        visualizer.update(read, 44100, 0.03);
        visualizer
    }

    fn sine(frequency: f32) -> Visualizer {
        sine_with(Options::default(), frequency)
    }

    fn thin() -> Options {
        Options {
            thin: true,
            ..Options::default()
        }
    }

    #[test]
    fn levels_keep_their_shape_with_more_bars() {
        let visualizer = sine(1000.0);
        let highest = highest(&visualizer) as f32 / (BARS - 1) as f32;
        let levels = visualizer.levels(40);
        assert_eq!(levels.len(), 40);
        assert!(
            levels
                .iter()
                .all(|(level, peak)| *level <= *peak && *peak <= 1.0)
        );
        let bars = levels.iter().enumerate();
        let loudest = bars.max_by(|a, b| a.1.0.total_cmp(&b.1.0)).unwrap().0;
        assert!((loudest as f32 / 39.0 - highest).abs() < 0.03, "{loudest}");
    }

    #[test]
    fn levels_are_null_before_any_sound() {
        assert_eq!(Visualizer::default().levels(3), [(0.0, 0.0); 3]);
    }

    fn highest(visualizer: &Visualizer) -> usize {
        let bars = visualizer.bars.iter().enumerate();
        bars.max_by(|a, b| a.1.height.total_cmp(&b.1.height))
            .unwrap()
            .0
    }

    /// The colors of a column of the full display, from its top.
    fn column(visualizer: &Visualizer, skin: &Skin, x: i32) -> Vec<crate::skin::canvas::Color> {
        let mut canvas = Canvas::new(76, 16);
        visualizer.draw(&mut canvas, skin, Rect::new(0, 0, 76, 16));
        let at = |y: i32| ((y * canvas.width + x) * 4) as usize;
        let bytes = canvas.as_bytes();
        (0..16)
            .map(|y| bytes[at(y)..at(y) + 4].try_into().unwrap())
            .collect()
    }

    #[test]
    fn bars_follow_the_frequency() {
        assert!(highest(&sine(200.0)) < highest(&sine(2000.0)));
        assert!(highest(&sine(2000.0)) < highest(&sine(9000.0)));
        for frequency in [200.0, 2000.0, 9000.0] {
            let wide = highest(&sine(frequency)) * THIN_BARS / BARS;
            let thin = highest(&sine_with(thin(), frequency));
            assert!(thin.abs_diff(wide) <= 5, "{frequency} {thin} {wide}");
        }
    }

    #[test]
    fn stays_in_its_place() {
        let skin = Skin::builtin();
        let waves = [Wave::Dots, Wave::Lines, Wave::Solid];
        let options = [Options::default(), thin()]
            .into_iter()
            .flat_map(|options| waves.map(|wave| Options { wave, ..options }));
        for options in options {
            let mut visualizer = sine_with(options, 1000.0);
            for bar in &mut visualizer.bars {
                (bar.height, bar.peak) = (LINES, LINES);
            }
            for mode in [Mode::Spectrum, Mode::Oscilloscope, Mode::Meter] {
                visualizer.mode = mode;
                for (w, h) in [(76, 16), (72, 16), (38, 5)] {
                    let place = Rect::new(3, 2, w, h);
                    let mut canvas = Canvas::new(100, 30);
                    visualizer.draw(&mut canvas, &skin, place);
                    let mut inside = Canvas::new(100, 30);
                    inside.blit(&canvas, place, place.x, place.y);
                    assert_eq!(canvas, inside, "{mode:?} {w} x {h} {options:?}");
                }
            }
        }
    }

    #[test]
    fn options_change_while_nothing_is_measured() {
        let skin = Skin::builtin();
        let mut visualizer = Visualizer {
            mode: Mode::Oscilloscope,
            ..Visualizer::default()
        };
        visualizer.update(|samples| samples.fill([0.5; 2]), 44100, 0.03);
        visualizer.mode = Mode::Spectrum;
        visualizer.options = thin();
        for place in [Rect::new(0, 0, 76, 16), Rect::new(0, 0, 38, 5)] {
            visualizer.draw(&mut Canvas::new(76, 16), &skin, place);
        }
    }

    #[test]
    fn the_meter_has_a_line_for_each_side() {
        let skin = Skin::builtin();
        let mut visualizer = Visualizer {
            shade_mode: Mode::Meter,
            ..Visualizer::default()
        };
        // At -20 dB on the left: half of the range.
        let level = 0.1 / 2_f32.sqrt();
        visualizer.update(|samples| samples.fill([level, 0.0]), 44100, 0.03);
        let (w, h) = (38, 5);
        let mut canvas = Canvas::new(w, h);
        visualizer.draw_shade(&mut canvas, &skin, Rect::new(0, 0, w, h));
        let background = skin.vis_colors[0];
        let lit = |y: i32| {
            let line = &canvas.as_bytes()[(y * w * 4) as usize..][..(w * 4) as usize];
            line.chunks(4).filter(|pixel| **pixel != background).count()
        };
        assert_eq!([0, 1, 2, 3, 4].map(lit), [19, 19, 0, 0, 0]);
    }

    #[test]
    fn each_display_has_its_modes() {
        let cycle = |next: fn(Mode) -> Mode| {
            let mut mode = Mode::Spectrum;
            let mut modes = vec![mode];
            while next(mode) != Mode::Spectrum {
                mode = next(mode);
                modes.push(mode);
            }
            modes
        };
        assert!(!cycle(Mode::next).contains(&Mode::Meter));
        assert_eq!(cycle(Mode::next_shade).len(), 4);
    }

    #[test]
    fn styles_choose_the_colors() {
        let mut skin = Skin::builtin();
        for (i, color) in skin.vis_colors.iter_mut().enumerate() {
            *color = [i as u8, 0, 0, 255];
        }
        let shades = |style: Style, peaks: bool| {
            let options = Options {
                style,
                peaks,
                ..Options::default()
            };
            let mut visualizer = sine_with(options, 1000.0);
            visualizer.bars[0] = Bar {
                height: 3.0,
                peak: 6.0,
                fall: 0.0,
            };
            let column = column(&visualizer, &skin, 0);
            [column[10], column[13], column[14], column[15]].map(|color| color[0])
        };
        assert_eq!(shades(Style::Normal, true), [23, 15, 16, 17]);
        assert_eq!(shades(Style::Fire, true), [23, 2, 3, 4]);
        assert_eq!(shades(Style::Line, false)[1..], [15, 15, 15]);
        assert_ne!(shades(Style::Line, false)[0], 23);
    }

    #[test]
    fn waves_are_dots_lines_or_solid() {
        let skin = Skin::builtin();
        let lit = |wave: Wave| {
            let options = Options {
                wave,
                ..Options::default()
            };
            let mut visualizer = sine_with(options, 100.0);
            visualizer.mode = Mode::Oscilloscope;
            let mut silent = visualizer.clone();
            silent.active = false;
            let columns = (0..76).map(|x| {
                let pair = column(&visualizer, &skin, x);
                let empty = column(&silent, &skin, x);
                pair.iter().zip(&empty).filter(|(a, b)| a != b).count()
            });
            columns.collect::<Vec<_>>()
        };
        assert!(lit(Wave::Dots).iter().all(|count| *count <= 1));
        assert!(lit(Wave::Lines).iter().any(|count| *count > 1));
        let total = |wave| lit(wave).iter().sum::<usize>();
        assert!(total(Wave::Solid) > total(Wave::Lines));
    }

    #[test]
    fn bars_fall_after_the_sound() {
        let falls = |speed: Speed| {
            let options = Options {
                bar_fall: speed,
                peak_fall: speed,
                ..Options::default()
            };
            let mut visualizer = sine_with(options, 1000.0);
            let bar = highest(&visualizer);
            let frames = (0..2000).position(|_| {
                visualizer.update(|samples| samples.fill([0.0; 2]), 44100, 0.03);
                visualizer.bars[bar].height == 0.0 && visualizer.bars[bar].peak == 0.0
            });
            frames.unwrap()
        };
        let frames = Speed::ALL.map(falls);
        assert!(frames.is_sorted_by(|a, b| a > b), "{frames:?}");
        assert!(falls(Speed::Medium) < 200);
    }
}
