//! The 10-band equalizer: its settings and its filters.

use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

pub const BANDS: usize = 10;
/// In decibels, both ways.
pub const MAX_GAIN: f32 = 12.0;

/// Those of the bands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Frequencies {
    /// Those written on skins.
    #[default]
    Classic,
    /// One for each octave (ISO 266).
    Iso,
}

impl Frequencies {
    pub fn hertz(self) -> [f32; BANDS] {
        match self {
            Self::Classic => [
                60.0, 170.0, 310.0, 600.0, 1000.0, 3000.0, 6000.0, 12000.0, 14000.0, 16000.0,
            ],
            Self::Iso => [
                31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
            ],
        }
    }

    /// Widths suited to the space between the bands: the last three classic ones are close together.
    fn q(self) -> [f64; BANDS] {
        match self {
            Self::Classic => [1.0, 1.2, 1.4, 1.4, 1.2, 1.2, 1.4, 2.5, 4.0, 4.0],
            Self::Iso => [1.41; BANDS],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Settings {
    pub on: bool,
    pub frequencies: Frequencies,
    /// Gains in decibels.
    pub preamp: f32,
    pub bands: [f32; BANDS],
}

/// The factor of a gain.
pub fn decibels(gain: f32) -> f32 {
    10_f32.powf(gain / 20.0)
}

/// A second-order filter (peaking equalizer of the Audio EQ Cookbook). With the precision of `f32`,
/// the lowest bands would be wrong at high sample rates.
#[derive(Debug, Clone, Copy)]
struct Filter {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Filter {
    /// `w`: its frequency, in radians for each sample.
    fn new(w: f64, q: f64, gain: f64) -> Self {
        let a = 10_f64.powf(gain / 40.0);
        let alpha = w.sin() / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: -2.0 * w.cos() / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: -2.0 * w.cos() / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }

    /// Its gain in decibels at a frequency given by its cosine.
    fn response(&self, cos: f64) -> f64 {
        let power = |c0: f64, c1: f64, c2: f64| {
            let double = 2.0 * cos * cos - 1.0;
            c0 * c0 + c1 * c1 + c2 * c2 + 2.0 * (c0 + c2) * c1 * cos + 2.0 * c0 * c2 * double
        };
        10.0 * (power(self.b0, self.b1, self.b2) / power(1.0, self.a1, self.a2)).log10()
    }
}

/// Filters add up: with a gain of 12 dB each, the total would reach 21 dB. Finds those whose total is
/// the wanted gain at the frequency of each band.
fn design(settings: &Settings, rate: u32) -> [Option<Filter>; BANDS] {
    /// Enough for an error under 0.1 dB, but for gains that go up and down as much as they can.
    const ROUNDS: usize = 12;
    const STEP: f64 = 0.7;
    const LIMIT: f64 = 24.0;

    let rate = f64::from(rate.max(1));
    let hertz = settings.frequencies.hertz().map(f64::from);
    let q = settings.frequencies.q();
    let w = hertz.map(|hertz| TAU * hertz / rate);
    let cos = w.map(f64::cos);
    let wanted = settings.bands.map(f64::from);
    // The sound has nothing above half of its rate.
    let exists = |band: usize| hertz[band] < rate * 0.49;
    let filters = |gains: &[f64; BANDS]| -> [Option<Filter>; BANDS] {
        std::array::from_fn(|band| {
            let useful = exists(band) && gains[band].abs() >= 0.01;
            useful.then(|| Filter::new(w[band], q[band], gains[band]))
        })
    };
    let mut gains = wanted;
    for _ in 0..ROUNDS {
        let filters = filters(&gains);
        for band in (0..BANDS).filter(|&band| exists(band)) {
            let responses = filters.iter().flatten().map(|f| f.response(cos[band]));
            let error = wanted[band] - responses.sum::<f64>();
            gains[band] = (gains[band] + STEP * error).clamp(-LIMIT, LIMIT);
        }
    }
    filters(&gains)
}

/// Applies the settings to interleaved samples.
#[derive(Debug, Default)]
pub struct Equalizer {
    on: bool,
    preamp: f32,
    filters: [Option<Filter>; BANDS],
    /// Memory of each filter, for each channel.
    memory: Vec<[[f64; 2]; BANDS]>,
}

impl Equalizer {
    pub fn configure(&mut self, settings: &Settings, rate: u32, channels: usize) {
        self.on = settings.on;
        self.preamp = decibels(settings.preamp);
        self.filters = design(settings, rate);
        self.memory.resize(channels, Default::default());
    }

    pub fn process(&mut self, sample: f32, channel: usize) -> f32 {
        if !self.on {
            return sample;
        }
        let mut x = f64::from(sample * self.preamp);
        for (filter, z) in self.filters.iter().zip(&mut self.memory[channel]) {
            if let Some(f) = filter {
                let y = f.b0 * x + z[0];
                z[0] = f.b1 * x - f.a1 * y + z[1];
                z[1] = f.b2 * x - f.a2 * y;
                x = y;
            }
        }
        x as f32
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::audio::presets;

    const RATE: u32 = 44100;

    /// Gain in decibels measured on a sine wave.
    fn measure(settings: &Settings, frequency: f32) -> f32 {
        let mut equalizer = Equalizer::default();
        equalizer.configure(settings, RATE, 1);
        let mut peak = 0.0_f32;
        for i in 0..44100 {
            let x = (2.0 * PI * frequency * (i as f32 / RATE as f32)).sin() * 0.1;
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

    fn total(settings: &Settings, rate: u32, hertz: f32) -> f32 {
        let cos = (TAU * f64::from(hertz) / f64::from(rate)).cos();
        let filters = design(settings, rate);
        filters
            .iter()
            .flatten()
            .map(|f| f.response(cos))
            .sum::<f64>() as f32
    }

    /// Loud and quiet bands, each preset of the program, for both sets of frequencies.
    fn all_settings() -> Vec<Settings> {
        let mut curves = vec![[12.0; BANDS], [-12.0; BANDS]];
        curves.extend(presets::builtin().map(|preset| preset.bands));
        let settings = |bands, frequencies| Settings {
            on: true,
            frequencies,
            preamp: 0.0,
            bands,
        };
        let both = [Frequencies::Classic, Frequencies::Iso];
        let all = curves
            .iter()
            .flat_map(|&bands| both.map(|f| settings(bands, f)));
        all.collect()
    }

    #[test]
    fn each_band_has_the_gain_of_its_slider() {
        for rate in [8000, 22050, 44100, 48000, 96000, 192_000] {
            for settings in all_settings() {
                for (hertz, gain) in settings.frequencies.hertz().into_iter().zip(settings.bands) {
                    if hertz < rate as f32 * 0.49 {
                        let error = (total(&settings, rate, hertz) - gain).abs();
                        assert!(error < 0.1, "{rate} {hertz} {error} {settings:?}");
                    }
                }
            }
        }
    }

    /// Between the bands, the curve does not go far beyond them.
    #[test]
    fn nothing_is_louder_than_the_sliders() {
        for settings in all_settings() {
            let highest = settings.bands.into_iter().fold(0.0, f32::max);
            let lowest = settings.bands.into_iter().fold(0.0, f32::min);
            for step in 0..200 {
                let hertz = 20.0 * 1000_f32.powf(step as f32 / 200.0);
                let gain = total(&settings, RATE, hertz);
                assert!(gain < highest + 1.0, "{hertz} {gain} {settings:?}");
                assert!(gain > lowest - 1.0, "{hertz} {gain} {settings:?}");
            }
        }
    }

    #[test]
    fn the_sound_has_the_computed_response() {
        for settings in [all_settings()[0], all_settings()[1]] {
            for hertz in settings.frequencies.hertz() {
                let measured = measure(&settings, hertz);
                assert!((measured - 12.0).abs() < 0.3, "{hertz} {measured}");
            }
        }
    }

    #[test]
    fn flat_gains_change_nothing() {
        let mut equalizer = Equalizer::default();
        let settings = Settings {
            on: true,
            ..Settings::default()
        };
        equalizer.configure(&settings, RATE, 1);
        assert_eq!(equalizer.process(0.123, 0), 0.123);
    }
}
