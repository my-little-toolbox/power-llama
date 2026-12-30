//! The 10-band equalizer: its settings and its filters.

use std::f32::consts::PI;

pub const BANDS: usize = 10;
pub const FREQUENCIES: [f32; BANDS] = [
    60.0, 170.0, 310.0, 600.0, 1000.0, 3000.0, 6000.0, 12000.0, 14000.0, 16000.0,
];
/// Widths suited to the space between the bands: the last three are close together.
const Q: [f32; BANDS] = [1.0, 1.2, 1.4, 1.4, 1.2, 1.2, 1.4, 2.5, 4.0, 4.0];
/// In decibels, both ways.
pub const MAX_GAIN: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Settings {
    pub on: bool,
    /// Gains in decibels.
    pub preamp: f32,
    pub bands: [f32; BANDS],
}

pub fn decibels(gain: f32) -> f32 {
    10_f32.powf(gain / 20.0)
}

/// A second-order filter (peaking equalizer of the Audio EQ Cookbook).
#[derive(Debug, Clone, Copy)]
struct Filter {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Filter {
    fn new(band: usize, gain: f32, rate: f32) -> Option<Self> {
        let frequency = FREQUENCIES[band];
        if gain.abs() < 0.05 || frequency >= rate * 0.49 {
            return None;
        }
        let a = 10_f32.powf(gain / 40.0);
        let w = 2.0 * PI * frequency / rate;
        let alpha = w.sin() / (2.0 * Q[band]);
        let a0 = 1.0 + alpha / a;
        Some(Self {
            b0: (1.0 + alpha * a) / a0,
            b1: -2.0 * w.cos() / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: -2.0 * w.cos() / a0,
            a2: (1.0 - alpha / a) / a0,
        })
    }
}

/// Applies the settings to interleaved samples.
#[derive(Debug, Default)]
pub struct Equalizer {
    on: bool,
    preamp: f32,
    filters: [Option<Filter>; BANDS],
    /// Memory of each filter, for each channel.
    memory: Vec<[[f32; 2]; BANDS]>,
}

impl Equalizer {
    pub fn configure(&mut self, settings: &Settings, rate: u32, channels: usize) {
        self.on = settings.on;
        self.preamp = decibels(settings.preamp);
        for (band, filter) in self.filters.iter_mut().enumerate() {
            *filter = Filter::new(band, settings.bands[band], rate as f32);
        }
        self.memory.resize(channels, Default::default());
    }

    pub fn process(&mut self, sample: f32, channel: usize) -> f32 {
        if !self.on {
            return sample;
        }
        let mut x = sample * self.preamp;
        for (filter, z) in self.filters.iter().zip(&mut self.memory[channel]) {
            if let Some(f) = filter {
                let y = f.b0 * x + z[0];
                z[0] = f.b1 * x - f.a1 * y + z[1];
                z[1] = f.b2 * x - f.a2 * y;
                x = y;
            }
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gain in decibels measured on a sine wave.
    fn measure(settings: &Settings, frequency: f32) -> f32 {
        let mut equalizer = Equalizer::default();
        equalizer.configure(settings, 44100, 1);
        let mut peak = 0.0_f32;
        for i in 0..44100 {
            let x = (2.0 * PI * frequency * i as f32 / 44100.0).sin() * 0.1;
            let y = equalizer.process(x, 0);
            if i > 22050 {
                peak = peak.max(y.abs());
            }
        }
        20.0 * (peak / 0.1).log10()
    }

    #[test]
    fn a_band_changes_its_frequency() {
        let mut settings = Settings {
            on: true,
            ..Settings::default()
        };
        settings.bands[4] = 12.0;
        assert!((measure(&settings, 1000.0) - 12.0).abs() < 0.2);
        assert!(measure(&settings, 60.0).abs() < 0.5);
        settings.on = false;
        assert!(measure(&settings, 1000.0).abs() < 0.1);
    }

    #[test]
    fn preamp_changes_everything() {
        let settings = Settings {
            on: true,
            preamp: -6.0,
            ..Settings::default()
        };
        assert!((measure(&settings, 440.0) + 6.0).abs() < 0.1);
    }
}
