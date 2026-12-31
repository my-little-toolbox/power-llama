//! Effects that plugins apply to the sound, one after the other, before the equalizer. Their code is given
//! blocks of samples, and changes them: see `plugins::machine`.
//!
//! They run in the audio thread, which must never wait: the thread of the engine starts them and gives them
//! to it. One that fails or is too slow is no longer called, and the sound goes on without it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use serde::Deserialize;

use crate::plugins::machine::{Code, Machine};
use crate::plugins::package::Plugin;

const LAYOUT: &str = "effects.json";
/// The most frames that effects get at once.
const BLOCK: usize = 256;
/// For what is done once, out of the audio thread.
const LONG: Duration = Duration::from_secs(2);
/// For a block. It stops one that never ends, after a hole in the sound.
const SHORT: Duration = Duration::from_millis(100);
/// The part of the time of the sound that an effect may take, over a second.
const LARGEST_PART: f64 = 0.5;
const MOST_PARAMETERS: usize = 32;

/// The effects of a plugin.
#[derive(Debug, Default, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub effects: Vec<Effect>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Effect {
    /// Its name is in the texts of the plugin.
    pub id: String,
    #[serde(default)]
    pub parameters: Vec<Parameter>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Parameter {
    pub id: String,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub default: f32,
    /// Shown after the value.
    #[serde(default)]
    pub unit: String,
}

impl Parameter {
    fn is_right(&self) -> bool {
        self.min < self.max && self.step > 0.0 && (self.min..=self.max).contains(&self.default)
    }

    /// The settings are a file that can be edited, and plugins change.
    pub fn checked(&self, value: Option<f32>) -> f32 {
        let value = value.filter(|value| value.is_finite());
        value.unwrap_or(self.default).clamp(self.min, self.max)
    }
}

impl Layout {
    pub fn read(plugin: &Plugin) -> Self {
        let bytes = plugin.file(LAYOUT).unwrap_or_default();
        let mut layout: Self = serde_json::from_slice(&bytes).unwrap_or_default();
        let is_right = |effect: &Effect| {
            effect.parameters.len() <= MOST_PARAMETERS
                && effect.parameters.iter().all(Parameter::is_right)
        };
        // Their places are their numbers for the plugin: all of them, or none.
        if !layout.effects.iter().all(is_right) {
            layout.effects.clear();
        }
        layout
    }
}

/// An effect to apply.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    pub plugin: Arc<Plugin>,
    /// Its place in `Layout::effects`.
    pub effect: u32,
    /// In the order of its parameters.
    pub values: Vec<f32>,
}

impl Wanted {
    fn is_same(&self, other: &Self) -> bool {
        self.effect == other.effect && self.plugin == other.plugin
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    Failed(String),
    Slow,
}

/// An effect that is no longer applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    /// The identifier of the plugin.
    pub plugin: String,
    pub effect: u32,
    pub trouble: Trouble,
}

/// Rate and channels.
type Format = (u32, u16);

/// Of the parameters, as bits of `f32`: the settings change them while it plays.
type Values = Arc<[AtomicU32]>;

/// An effect that runs, for a format.
struct Unit {
    wanted: Wanted,
    machine: Machine,
    /// Of the samples, in its memory.
    place: usize,
    values: Values,
    /// What it was told.
    told: Vec<Option<u32>>,
    /// To measure how fast it is.
    spent: Duration,
    frames: u64,
    trouble: Option<Trouble>,
}

impl Unit {
    /// `None`: it has nothing to do with this format.
    fn start(code: &Code, wanted: &Wanted, format: Format) -> Result<Option<Self>, String> {
        let mut machine = code.start()?;
        let parameters = (wanted.effect, format.0, u32::from(format.1));
        let place: u32 = machine.call("power_start", parameters, LONG)?;
        if place == 0 {
            return Ok(None);
        }
        let mut unit = Self {
            wanted: wanted.clone(),
            machine,
            place: place as usize,
            values: bits(&wanted.values).map(AtomicU32::new).collect(),
            told: vec![None; wanted.values.len()],
            spent: Duration::ZERO,
            frames: 0,
            trouble: None,
        };
        // What it does only once is done here, and not in the audio thread.
        let mut silence = vec![0.0; BLOCK * usize::from(format.1)];
        unit.apply(&mut silence, format.1)?;
        unit.machine.call::<_, ()>("power_reset", (), LONG)?;
        Ok(Some(unit))
    }

    fn apply(&mut self, samples: &mut [f32], channels: u16) -> Result<(), String> {
        for (i, (value, told)) in self.values.iter().zip(&mut self.told).enumerate() {
            let value = value.load(Relaxed);
            if *told != Some(value) {
                let parameters = (i as u32, f32::from_bits(value));
                self.machine.call::<_, ()>("power_set", parameters, SHORT)?;
                *told = Some(value);
            }
        }
        let frames = samples.len() / usize::from(channels);
        let end = self.place + size_of_val(samples);
        let outside = "samples out of its memory";
        let memory = self.machine.memory().ok_or("no memory")?;
        let place = memory.get_mut(self.place..end).ok_or(outside)?;
        for (bytes, sample) in place.as_chunks_mut().0.iter_mut().zip(&*samples) {
            *bytes = sample.to_le_bytes();
        }
        self.machine
            .call::<_, ()>("power_process", frames as u32, SHORT)?;
        let memory = self.machine.memory().ok_or("no memory")?;
        let place = memory.get(self.place..end).ok_or(outside)?;
        let changed = place.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b));
        // The equalizer would never forget one that is not a number.
        if !changed.clone().all(f32::is_finite) {
            return Err("samples that are not numbers".to_owned());
        }
        for (sample, changed) in samples.iter_mut().zip(changed) {
            *sample = changed;
        }
        Ok(())
    }

    /// In the audio thread.
    fn process(&mut self, samples: &mut [f32], (rate, channels): Format) {
        if self.trouble.is_some() {
            return;
        }
        let start = Instant::now();
        if let Err(error) = self.apply(samples, channels) {
            self.trouble = Some(Trouble::Failed(error));
            return;
        }
        self.spent += start.elapsed();
        self.frames += (samples.len() / usize::from(channels)) as u64;
        if self.frames >= u64::from(rate) {
            let time = self.frames as f64 / f64::from(rate);
            if self.spent.as_secs_f64() > time * LARGEST_PART {
                self.trouble = Some(Trouble::Slow);
            }
            (self.spent, self.frames) = (Duration::ZERO, 0);
        }
    }
}

fn bits(values: &[f32]) -> impl Iterator<Item = u32> {
    values.iter().map(|value| value.to_bits())
}

#[derive(Default)]
struct Units {
    format: Option<Format>,
    list: Vec<Unit>,
}

/// Between the thread of the engine and the audio one, for a sound.
#[derive(Default)]
struct Slot {
    /// The engine only keeps it to exchange what is there: the audio thread does not wait for it.
    units: Mutex<Units>,
    is_used: AtomicBool,
    has_trouble: AtomicBool,
    /// What plays: the rate and the channels, on 16 bits.
    format: AtomicU64,
}

impl Slot {
    fn lock(&self) -> MutexGuard<'_, Units> {
        self.units.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tell(&self, (rate, channels): Format) {
        let format = u64::from(rate) << 16 | u64::from(channels);
        self.format.store(format, Relaxed);
    }

    fn told(&self) -> Format {
        let format = self.format.load(Relaxed);
        ((format >> 16) as u32, format as u16)
    }
}

/// What the engine applies, in its thread.
#[derive(Default)]
pub struct Effects {
    wanted: Vec<Wanted>,
    /// By identifier.
    codes: HashMap<String, (Arc<Plugin>, Code)>,
    stopped: Vec<Stopped>,
    /// Of the sounds that end: what they hold takes time to free, which is not for the audio thread.
    leaving: Vec<Arc<Slot>>,
}

/// The effects of a sound that plays.
pub struct Running {
    slot: Arc<Slot>,
    format: Format,
    /// What `slot` was given, and for which format.
    given: Vec<(Wanted, Values)>,
    given_for: Option<Format>,
}

impl Effects {
    /// `running`: of what plays.
    pub fn change(&mut self, wanted: Vec<Wanted>, running: Option<&mut Running>) {
        let same = self.wanted.len() == wanted.len()
            && self.wanted.iter().zip(&wanted).all(|(a, b)| a.is_same(b));
        self.wanted = wanted;
        let wanted = &self.wanted;
        self.codes
            .retain(|_, (plugin, _)| wanted.iter().any(|wanted| wanted.plugin == *plugin));
        let Some(running) = running else {
            return;
        };
        if !same {
            self.build(running);
            return;
        }
        for (given, values) in &running.given {
            if let Some(wanted) = wanted.iter().find(|wanted| wanted.is_same(given)) {
                give(values, &wanted.values);
            }
        }
    }

    /// Puts the effects after `source`.
    pub fn add_to<S: Source>(&mut self, source: S) -> (Rack<S>, Running) {
        let slot = Arc::new(Slot::default());
        let format = (source.sample_rate().get(), source.channels().get());
        slot.tell(format);
        let mut running = Running {
            slot: slot.clone(),
            format,
            given: Vec::new(),
            given_for: None,
        };
        self.build(&mut running);
        (Rack::new(source, slot), running)
    }

    /// Follows the format of what plays, and looks for the effects that stopped.
    pub fn watch(&mut self, running: &mut Running) {
        if running.slot.has_trouble.swap(false, Relaxed) {
            let mut found = Vec::new();
            for unit in &running.slot.lock().list {
                if let Some(trouble) = &unit.trouble {
                    found.push((unit.wanted.clone(), trouble.clone()));
                }
            }
            for (wanted, trouble) in found {
                self.stop(&wanted, trouble);
            }
            self.build(running);
        }
        if running.slot.told() != running.format {
            running.format = running.slot.told();
            self.build(running);
        }
    }

    /// The sound ends, maybe a little later.
    pub fn leave(&mut self, running: Running) {
        self.leaving.push(running.slot);
    }

    pub fn are_leaving(&self) -> bool {
        !self.leaving.is_empty()
    }

    /// Frees what the sounds that ended held.
    pub fn free(&mut self) {
        self.leaving.retain(|slot| Arc::strong_count(slot) > 1);
    }

    /// Those that stopped since the last call.
    pub fn take_stopped(&mut self) -> Vec<Stopped> {
        std::mem::take(&mut self.stopped)
    }

    fn stop(&mut self, stopped: &Wanted, trouble: Trouble) {
        self.wanted.retain(|wanted| !wanted.is_same(stopped));
        self.stopped.push(Stopped {
            plugin: stopped.plugin.description.id.clone(),
            effect: stopped.effect,
            trouble,
        });
    }

    fn code(&mut self, plugin: &Arc<Plugin>) -> Result<Code, String> {
        let id = &plugin.description.id;
        if let Some((known, code)) = self.codes.get(id)
            && known == plugin
        {
            return Ok(code.clone());
        }
        let code = plugin.code()?;
        let known = (plugin.clone(), code.clone());
        self.codes.insert(id.clone(), known);
        Ok(code)
    }

    /// Starts those that are missing. The others go on: a reverb does not stop because another effect comes.
    fn build(&mut self, running: &mut Running) {
        let format = running.format;
        let there = |wanted: &Wanted| {
            running.given_for == Some(format)
                && running.given.iter().any(|(given, _)| given.is_same(wanted))
        };
        let mut new = Vec::new();
        for wanted in self.wanted.clone() {
            if there(&wanted) {
                continue;
            }
            let started = self.code(&wanted.plugin);
            match started.and_then(|code| Unit::start(&code, &wanted, format)) {
                Ok(unit) => new.extend(unit),
                Err(error) => self.stop(&wanted, Trouble::Failed(error)),
            }
        }
        // All that takes time is done before the lock.
        if running.given_for.replace(format) != Some(format) {
            running.given.clear();
        }
        let started = new
            .iter()
            .map(|unit| (unit.wanted.clone(), unit.values.clone()));
        running.given.extend(started);
        running.given.retain(|(given, values)| {
            let wanted = self.wanted.iter().find(|wanted| wanted.is_same(given));
            wanted
                .inspect(|wanted| give(values, &wanted.values))
                .is_some()
        });
        let mut list = Vec::with_capacity(self.wanted.len());
        let mut units = running.slot.lock();
        let mut old = std::mem::take(&mut units.list);
        if units.format == Some(format) {
            new.append(&mut old);
        }
        for wanted in &self.wanted {
            let found = new.iter().position(|unit| unit.wanted.is_same(wanted));
            list.extend(found.map(|i| new.remove(i)));
        }
        running.slot.is_used.store(!list.is_empty(), Relaxed);
        *units = Units {
            format: Some(format),
            list,
        };
        // Before the effects that are left, which take time to end.
        drop(units);
    }
}

fn give(to: &[AtomicU32], values: &[f32]) {
    for (to, value) in to.iter().zip(bits(values)) {
        to.store(value, Relaxed);
    }
}

/// Applies the effects to a sound, in the audio thread.
pub struct Rack<S> {
    source: S,
    slot: Arc<Slot>,
    /// What the effects changed, from `at` on. Empty without any: the sound goes through.
    block: Vec<Sample>,
    at: usize,
    /// Of `block`, or of the current frame.
    channels: ChannelCount,
    rate: SampleRate,
    /// Of the next sample, when the sound goes through.
    channel: u16,
    /// What they keep of the sound is wrong, since it went elsewhere.
    must_reset: bool,
}

impl<S: Source> Rack<S> {
    fn new(source: S, slot: Arc<Slot>) -> Self {
        Self {
            channels: source.channels(),
            rate: source.sample_rate(),
            source,
            slot,
            block: Vec::with_capacity(BLOCK * 8),
            at: 0,
            channel: 0,
            must_reset: false,
        }
    }

    fn is_empty(&self) -> bool {
        self.at >= self.block.len()
    }

    /// From the start of a frame.
    fn fill(&mut self) {
        self.at = 0;
        self.block.clear();
        (self.channels, self.rate) = (self.source.channels(), self.source.sample_rate());
        let channels = usize::from(self.channels.get());
        while self.block.len() < BLOCK * channels
            && (self.source.channels(), self.source.sample_rate()) == (self.channels, self.rate)
        {
            let before = self.block.len();
            self.block.extend(self.source.by_ref().take(channels));
            if self.block.len() < before + channels {
                self.block.truncate(before);
                break;
            }
        }
        let format = (self.rate.get(), self.channels.get());
        self.slot.tell(format);
        // The engine is changing them: this block goes without.
        let Ok(mut units) = self.slot.units.try_lock() else {
            return;
        };
        if units.format != Some(format) || self.block.is_empty() {
            return;
        }
        let must_reset = std::mem::take(&mut self.must_reset);
        for unit in &mut units.list {
            if must_reset
                && unit.trouble.is_none()
                && let Err(error) = unit.machine.call::<_, ()>("power_reset", (), SHORT)
            {
                unit.trouble = Some(Trouble::Failed(error));
            }
            unit.process(&mut self.block, format);
            if unit.trouble.is_some() {
                self.slot.has_trouble.store(true, Relaxed);
            }
        }
    }
}

impl<S: Source> Iterator for Rack<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.is_empty() {
            if self.channel == 0 && self.slot.is_used.load(Relaxed) {
                self.fill();
            } else {
                if self.channel == 0 {
                    self.channels = self.source.channels();
                    let rate = self.source.sample_rate().get();
                    self.slot.tell((rate, self.channels.get()));
                }
                self.channel = (self.channel + 1) % self.channels;
                return self.source.next();
            }
        }
        let sample = *self.block.get(self.at)?;
        self.at += 1;
        Some(sample)
    }
}

impl<S: Source> Source for Rack<S> {
    fn current_span_len(&self) -> Option<usize> {
        if self.is_empty() {
            self.source.current_span_len()
        } else {
            Some(self.block.len() - self.at)
        }
    }

    fn channels(&self) -> ChannelCount {
        if self.is_empty() {
            self.source.channels()
        } else {
            self.channels
        }
    }

    fn sample_rate(&self) -> SampleRate {
        if self.is_empty() {
            self.source.sample_rate()
        } else {
            self.rate
        }
    }

    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }

    /// The sound stays at the same channel.
    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.source.try_seek(position)?;
        self.must_reset = true;
        if !self.is_empty() {
            let channel = self.at % usize::from(self.channels.get());
            self.block.clear();
            self.at = 0;
            if channel > 0 {
                self.fill();
                self.at = channel.min(self.block.len());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
