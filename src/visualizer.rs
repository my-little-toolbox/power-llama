//! The spectrum analyzer and the oscilloscope of the main window, and of the playlist.

use std::fmt;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use serde::{Deserialize, Serialize};

use crate::skin::Skin;
use crate::skin::canvas::{Canvas, Rect};

const SIZE: usize = 1024;
const BARS: usize = 19;
/// Of the full display, in lines.
const LINES: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Spectrum,
    Oscilloscope,
    Off,
}

impl Mode {
    pub fn next(self) -> Self {
        match self {
            Self::Spectrum => Self::Oscilloscope,
            Self::Oscilloscope => Self::Off,
            Self::Off => Self::Spectrum,
        }
    }
}

#[derive(Clone)]
pub struct Visualizer {
    pub mode: Mode,
    fft: Arc<dyn Fft<f32>>,
    samples: Vec<f32>,
    /// Heights in lines.
    bars: [f32; BARS],
    peaks: [f32; BARS],
    fall: [f32; BARS],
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
            fft: FftPlanner::new().plan_fft_forward(SIZE),
            samples: vec![0.0; SIZE],
            bars: [0.0; BARS],
            peaks: [0.0; BARS],
            fall: [0.0; BARS],
            active: false,
        }
    }
}

impl Visualizer {
    pub fn clear(&mut self) {
        self.samples.fill(0.0);
        self.bars = [0.0; BARS];
        self.peaks = [0.0; BARS];
        self.active = false;
    }

    /// Reads the samples being played, then moves the bars by `dt` seconds.
    pub fn update(&mut self, read: impl FnOnce(&mut [f32]), rate: u32, dt: f32) {
        self.active = true;
        read(&mut self.samples);
        if self.mode != Mode::Spectrum {
            return;
        }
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
        let edge = |bar: usize| 50.0 * (16000.0_f32 / 50.0).powf(bar as f32 / BARS as f32);
        let bin = |frequency: f32| frequency * SIZE as f32 / rate.max(1) as f32;
        let dt = dt.clamp(0.0, 0.1);
        for bar in 0..BARS {
            let first = (bin(edge(bar)) as usize).clamp(1, SIZE / 2 - 1);
            let last = (bin(edge(bar + 1)) as usize).clamp(first + 1, SIZE / 2);
            let loudest = bins[first..last]
                .iter()
                .fold(0.0_f32, |m, c| m.max(c.norm()));
            // 1 for a sine wave at full volume. Trebles are weaker in music: raise them.
            let level = loudest / (SIZE as f32 / 4.0);
            let decibels = 20.0 * level.max(1e-6).log10() + bar as f32 * 0.9;
            let height = ((decibels + 54.0) / 50.0 * LINES).clamp(0.0, LINES);

            self.bars[bar] = height.max(self.bars[bar] - 45.0 * dt);
            if self.bars[bar] >= self.peaks[bar] {
                self.peaks[bar] = self.bars[bar];
                self.fall[bar] = 0.0;
            } else {
                self.fall[bar] += 28.0 * dt;
                self.peaks[bar] = (self.peaks[bar] - self.fall[bar] * dt).max(self.bars[bar]);
            }
        }
    }

    pub fn draw(&self, canvas: &mut Canvas, skin: &Skin, place: Rect) {
        if self.mode == Mode::Off {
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
        match self.mode {
            Mode::Spectrum => self.draw_bars(canvas, skin, place, small),
            _ => self.draw_wave(canvas, skin, place),
        }
    }

    fn draw_bars(&self, canvas: &mut Canvas, skin: &Skin, place: Rect, small: bool) {
        // 3 pixels and a space, half of it in the windowshade mode.
        let (step, width) = if small { (2, 1) } else { (4, 3) };
        let scale = place.h as f32 / LINES;
        // The playlist has no room for the last one.
        let count = (BARS as i32).min((place.w + step - width) / step);
        for bar in 0..count {
            let x = place.x + bar * step;
            let height = (self.bars[bar as usize] * scale).round() as i32;
            for line in 0..height {
                let y = place.h - 1 - line;
                let color = (y as f32 / scale) as usize;
                let pixel = Rect::new(x, place.y + y, width, 1);
                canvas.fill(pixel, skin.vis_colors[2 + color.min(15)]);
            }
            let peak = (self.peaks[bar as usize] * scale).round() as i32;
            if peak > 0 && !small {
                let pixel = Rect::new(x, place.y + place.h - peak, width, 1);
                canvas.fill(pixel, skin.vis_colors[23]);
            }
        }
    }

    fn draw_wave(&self, canvas: &mut Canvas, skin: &Skin, place: Rect) {
        let middle = (place.h - 1) as f32 / 2.0;
        // About 13 ms across the display.
        let wave = &self.samples[SIZE - 576..];
        let line = |x: i32| {
            let sample = wave[x as usize * wave.len() / place.w as usize];
            ((1.0 - sample.clamp(-1.0, 1.0)) * middle).round() as i32
        };
        let mut previous = line(0);
        for x in 0..place.w {
            let y = line(x);
            for y in y.min(previous)..=y.max(previous) {
                let distance = ((y as f32 - middle).abs() / middle * 4.0) as usize;
                canvas.set(
                    place.x + x,
                    place.y + y,
                    skin.vis_colors[18 + distance.min(4)],
                );
            }
            previous = y;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(frequency: f32) -> Visualizer {
        let mut visualizer = Visualizer::default();
        let read = |samples: &mut [f32]| {
            for (i, sample) in samples.iter_mut().enumerate() {
                *sample = (std::f32::consts::TAU * frequency * i as f32 / 44100.0).sin();
            }
        };
        visualizer.update(read, 44100, 0.03);
        visualizer
    }

    fn highest(visualizer: &Visualizer) -> usize {
        let bars = visualizer.bars.iter().enumerate();
        bars.max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0
    }

    #[test]
    fn bars_follow_the_frequency() {
        assert!(highest(&sine(200.0)) < highest(&sine(2000.0)));
        assert!(highest(&sine(2000.0)) < highest(&sine(9000.0)));
    }

    #[test]
    fn stays_in_its_place() {
        let mut visualizer = sine(1000.0);
        visualizer.bars = [LINES; BARS];
        visualizer.peaks = visualizer.bars;
        let skin = Skin::builtin();
        for mode in [Mode::Spectrum, Mode::Oscilloscope] {
            visualizer.mode = mode;
            for (w, h) in [(76, 16), (72, 16), (38, 5)] {
                let place = Rect::new(3, 2, w, h);
                let mut canvas = Canvas::new(100, 30);
                visualizer.draw(&mut canvas, &skin, place);
                let mut inside = Canvas::new(100, 30);
                inside.blit(&canvas, place, place.x, place.y);
                assert_eq!(canvas, inside, "{mode:?} {w} x {h}");
            }
        }
    }

    #[test]
    fn bars_fall_after_the_sound() {
        let mut visualizer = sine(1000.0);
        let bar = highest(&visualizer);
        for _ in 0..200 {
            visualizer.update(|samples| samples.fill(0.0), 44100, 0.03);
        }
        assert_eq!(visualizer.bars[bar], 0.0);
        assert_eq!(visualizer.peaks[bar], 0.0);
    }
}
