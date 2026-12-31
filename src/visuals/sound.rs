//! What the visualizations know of the sound: its wave, its spectrum, and its beats.

use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

/// Samples that are read for each picture.
pub const SIZE: usize = 2048;
/// Points of the wave and of the spectrum.
pub const POINTS: usize = 512;
/// Of the bands: bass, mids and trebles, in hertz.
const EDGES: [f32; 4] = [30.0, 200.0, 2000.0, 12000.0];
/// Shortest time between two beats, in seconds.
const REST: f32 = 0.22;
/// Below, a band is silent.
const SILENCE: f32 = 1e-3;

/// A band next to its own average: a quiet song moves as much as a loud one.
#[derive(Debug, Clone, Copy, Default)]
struct Band {
    /// Over a few seconds.
    average: f32,
    /// Around 1 as long as nothing changes, from 0 to `MOST`.
    level: f32,
}

impl Band {
    const MOST: f32 = 2.5;

    /// Returns how much stronger it is than usual, now.
    fn follow(&mut self, energy: f32, dt: f32) -> f32 {
        if self.average < SILENCE {
            self.average = energy;
        }
        let toward =
            |from: f32, to: f32, time: f32| from + (to - from) * (1.0 - (-dt / time).exp());
        self.average = toward(self.average, energy, 3.0);
        let now = if energy < SILENCE {
            0.0
        } else {
            (energy / self.average).min(Self::MOST)
        };
        let time = if now > self.level { 0.03 } else { 0.18 };
        self.level = toward(self.level, now, time);
        now
    }
}

#[derive(Clone)]
pub struct Sound {
    fft: Arc<dyn Fft<f32>>,
    /// Left, right, and level of the spectrum from the bass to the trebles, from 0 to 1.
    pub points: Vec<[f32; 3]>,
    bands: [Band; 3],
    /// 1 on a beat, then back to 0.
    pub pulse: f32,
    /// This picture starts a beat.
    pub beat: bool,
    since_beat: f32,
    /// Time in seconds, faster when the music is stronger.
    pub travel: f32,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            fft: FftPlanner::new().plan_fft_forward(SIZE),
            points: vec![[0.0; 3]; POINTS],
            bands: Default::default(),
            pulse: 0.0,
            beat: false,
            since_beat: 0.0,
            travel: 0.0,
        }
    }
}

impl Sound {
    /// Bass, mids and trebles: around 1 each, more when they are stronger than usual.
    pub fn levels(&self) -> [f32; 3] {
        self.bands.map(|band| band.level)
    }

    /// `dt`: seconds since the last picture.
    pub fn update(&mut self, samples: &[[f32; 2]; SIZE], rate: u32, dt: f32) {
        let bins = self.measure(samples);
        let bin = |hertz: f32| hertz * SIZE as f32 / rate.max(1) as f32;

        self.update_wave(samples);
        for (i, point) in self.points.iter_mut().enumerate() {
            // At regular musical intervals.
            let at = i as f32 / POINTS as f32;
            let hertz = 40.0 * (14000.0_f32 / 40.0).powf(at);
            let place = bin(hertz).clamp(1.0, (SIZE / 2 - 2) as f32);
            let first = place as usize;
            let level = bins[first] + (bins[first + 1] - bins[first]) * place.fract();
            // Trebles are weaker in music: raise them.
            let decibels = 20.0 * level.max(1e-6).log10() + at * 18.0;
            let height = ((decibels + 54.0) / 50.0).clamp(0.0, 1.0);
            // Falls slowly.
            point[2] = height.max(point[2] - 1.6 * dt);
        }

        let mut bass = 0.0;
        for (i, band) in self.bands.iter_mut().enumerate() {
            let first = (bin(EDGES[i]) as usize).clamp(1, SIZE / 2 - 1);
            let last = (bin(EDGES[i + 1]) as usize).clamp(first + 1, SIZE / 2);
            let squares = bins[first..last].iter().map(|level| level * level);
            let now = band.follow(squares.sum::<f32>().sqrt(), dt);
            if i == 0 {
                bass = now;
            }
        }
        self.since_beat += dt;
        self.beat = bass > 1.3 && bass > self.bands[0].level && self.since_beat > REST;
        self.pulse *= (-dt / 0.15).exp();
        if self.beat {
            self.pulse = 1.0;
            self.since_beat = 0.0;
        }
        let [bass, mids, _] = self.levels();
        // Around 1 with music, and slower without.
        self.travel += dt * (0.25 + 0.5 * bass + 0.25 * mids);
    }

    /// Level of each frequency: 1 for a sine wave at full volume.
    fn measure(&self, samples: &[[f32; 2]; SIZE]) -> Vec<f32> {
        let turn = std::f32::consts::TAU / (SIZE - 1) as f32;
        let mut bins: Vec<_> = samples
            .iter()
            .enumerate()
            .map(|(i, [left, right])| {
                let window = 0.5 - 0.5 * (turn * i as f32).cos();
                Complex::new((left + right) / 2.0 * window, 0.0)
            })
            .collect();
        self.fft.process(&mut bins);
        let half = bins[..SIZE / 2].iter();
        half.map(|bin| bin.norm() / (SIZE as f32 / 4.0)).collect()
    }

    /// Starts where the wave goes up, so that it stays in place from one picture to the next.
    fn update_wave(&mut self, samples: &[[f32; 2]; SIZE]) {
        let mixed = |i: usize| samples[i][0] + samples[i][1];
        let mut starts = 1..SIZE - 2 * POINTS;
        let start = starts.find(|&i| mixed(i - 1) < 0.0 && mixed(i) >= 0.0);
        let start = start.unwrap_or(0);
        for (i, point) in self.points.iter_mut().enumerate() {
            let at = start + 2 * i;
            for side in 0..2 {
                point[side] = (samples[at][side] + samples[at + 1][side]) / 2.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44100;
    const DT: f32 = 1.0 / 60.0;

    fn sine(hertz: f32, volume: f32) -> [[f32; 2]; SIZE] {
        std::array::from_fn(|i| {
            let turn = std::f32::consts::TAU * hertz * i as f32 / RATE as f32;
            [volume * (turn + 1.0).sin(); 2]
        })
    }

    #[test]
    fn silence_is_calm() {
        let mut sound = Sound::default();
        for _ in 0..60 {
            sound.update(&[[0.0; 2]; SIZE], RATE, DT);
            assert!(!sound.beat);
        }
        assert_eq!(sound.levels(), [0.0; 3]);
        assert!(sound.points.iter().all(|point| *point == [0.0; 3]));
    }

    #[test]
    fn louder_bass_is_a_beat() {
        let mut sound = Sound::default();
        for _ in 0..120 {
            sound.update(&sine(80.0, 0.1), RATE, DT);
        }
        assert!(!sound.beat);
        assert!((sound.levels()[0] - 1.0).abs() < 0.1);
        sound.update(&sine(80.0, 0.5), RATE, DT);
        assert!(sound.beat);
        assert_eq!(sound.pulse, 1.0);
        // The same one, not another.
        sound.update(&sine(80.0, 0.5), RATE, DT);
        assert!(!sound.beat);
    }

    #[test]
    fn a_quiet_song_moves_as_much() {
        let level = |volume| {
            let mut sound = Sound::default();
            for _ in 0..60 {
                sound.update(&sine(500.0, volume), RATE, DT);
            }
            sound.levels()[1]
        };
        assert!((level(0.05) - level(0.8)).abs() < 0.01);
    }

    #[test]
    fn the_spectrum_shows_the_note() {
        let mut sound = Sound::default();
        sound.update(&sine(1000.0, 0.5), RATE, DT);
        let points = sound.points.iter().enumerate();
        let (highest, _) = points.max_by(|a, b| a.1[2].total_cmp(&b.1[2])).unwrap();
        let hertz = 40.0 * 350.0_f32.powf(highest as f32 / POINTS as f32);
        assert!((hertz - 1000.0).abs() < 40.0, "{hertz}");
    }

    #[test]
    fn the_wave_starts_upwards() {
        let mut sound = Sound::default();
        sound.update(&sine(440.0, 0.5), RATE, DT);
        assert!(sound.points[0][0].abs() < 0.1);
        assert!(sound.points[4][0] > sound.points[0][0]);
    }
}
