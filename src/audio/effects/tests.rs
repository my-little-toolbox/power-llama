use rodio::buffer::SamplesBuffer;
use serde_json::json;

use super::*;
use crate::plugins::Plugins;
use crate::plugins::tests::{folder, pack};

/// Its effects, by number: a gain, one that fails, one that gives what is not a number, one that never ends,
/// one that only takes stereo, and one that adds the number of its blocks since it was reset.
const CODE: &str = r#"(module
    (memory (export "memory") 1)
    (global $effect (mut i32) (i32.const 0))
    (global $channels (mut i32) (i32.const 0))
    (global $value (mut f32) (f32.const 0))
    (global $blocks (mut f32) (f32.const 0))
    (func (export "power_start") (param $effect i32) (param i32) (param $channels i32) (result i32)
        (global.set $effect (local.get $effect))
        (global.set $channels (local.get $channels))
        (if (i32.and (i32.eq (local.get $effect) (i32.const 4)) (i32.ne (local.get $channels) (i32.const 2)))
            (then (return (i32.const 0))))
        (i32.const 1024))
    (func (export "power_set") (param i32 f32) (global.set $value (local.get 1)))
    (func (export "power_reset") (global.set $blocks (f32.const 0)))
    (func (export "power_process") (param $frames i32)
        (local $at i32) (local $end i32) (local $sample f32)
        (global.set $blocks (f32.add (global.get $blocks) (f32.const 1)))
        ;; They are right with silence, which they get first.
        (local.set $sample (f32.load (i32.const 1024)))
        (if (f32.ne (local.get $sample) (f32.const 0)) (then
            (if (i32.eq (global.get $effect) (i32.const 1)) (then unreachable))
            (if (i32.eq (global.get $effect) (i32.const 2)) (then
                (f32.store (i32.const 1024) (f32.const nan)) (return)))
            (if (i32.eq (global.get $effect) (i32.const 3)) (then (loop (br 0))))))
        (local.set $at (i32.const 1024))
        (local.set $end (i32.add (i32.const 1024) (i32.shl
            (i32.mul (local.get $frames) (global.get $channels)) (i32.const 2))))
        (loop $next (if (i32.lt_u (local.get $at) (local.get $end)) (then
            (local.set $sample (f32.load (local.get $at)))
            (f32.store (local.get $at) (if (result f32) (i32.eq (global.get $effect) (i32.const 5))
                (then (f32.add (local.get $sample) (global.get $blocks)))
                (else (f32.mul (local.get $sample) (global.get $value)))))
            (local.set $at (i32.add (local.get $at) (i32.const 4)))
            (br $next))))))"#;

const GAIN: u32 = 0;
const FAILS: u32 = 1;
const NO_NUMBER: u32 = 2;
const NEVER_ENDS: u32 = 3;
const STEREO: u32 = 4;
const COUNTS: u32 = 5;

fn plugin(name: &str) -> Arc<Plugin> {
    let description = json!({
        "id": "test", "kind": "effects", "name": "Test", "description": "", "version": "1.0.0",
        "interface": 4, "license": "MIT",
    });
    let description = description.to_string();
    let files: [(&str, &[u8]); 2] = [
        ("plugin.json", description.as_bytes()),
        ("effects.wasm", CODE.as_bytes()),
    ];
    let plugins = Plugins::new(folder(&format!("effects-{name}")), || {});
    plugins.add(&pack(&files)).unwrap();
    plugins.installed().remove(0)
}

fn wanted(plugin: &Arc<Plugin>, effect: u32, value: f32) -> Wanted {
    Wanted {
        plugin: plugin.clone(),
        effect,
        values: vec![value],
    }
}

fn sound(channels: u16, rate: u32, samples: Vec<f32>) -> SamplesBuffer {
    let channels = ChannelCount::new(channels).unwrap();
    SamplesBuffer::new(channels, SampleRate::new(rate).unwrap(), samples)
}

#[test]
fn applies_effects_in_their_order() {
    let plugin = plugin("order");
    let mut effects = Effects::default();
    // Without any, the sound does not change.
    let samples: Vec<f32> = (1..2001).map(|i| i as f32 / 4000.0).collect();
    let (rack, mut running) = effects.add_to(sound(2, 44100, samples.clone()));
    assert_eq!(rack.collect::<Vec<_>>(), samples);

    let (gain, count) = (wanted(&plugin, GAIN, 0.5), wanted(&plugin, COUNTS, 0.0));
    effects.change(vec![count.clone(), gain.clone()], Some(&mut running));
    let (rack, _) = effects.add_to(sound(2, 44100, samples.clone()));
    let changed: Vec<_> = rack.collect();
    assert_eq!(changed.len(), samples.len());
    assert_eq!(changed[0], (samples[0] + 1.0) * 0.5);
    assert_eq!(changed[512], (samples[512] + 2.0) * 0.5);

    effects.change(vec![gain, count], None);
    let (rack, _) = effects.add_to(sound(2, 44100, samples.clone()));
    assert_eq!(rack.take(1).next(), Some(samples[0] * 0.5 + 1.0));
    assert_eq!(effects.take_stopped(), []);
}

#[test]
fn changes_while_it_plays() {
    let plugin = plugin("live");
    let mut effects = Effects::default();
    let (mut rack, mut running) = effects.add_to(sound(2, 44100, vec![0.5; 44100]));
    // In the middle of a frame: the effects wait for the next one, or the sides would be swapped.
    assert_eq!(rack.by_ref().take(3).collect::<Vec<_>>(), [0.5; 3]);
    let count = wanted(&plugin, COUNTS, 0.0);
    effects.change(vec![count.clone()], Some(&mut running));
    assert_eq!(rack.next(), Some(0.5));
    assert_eq!(rack.by_ref().take(512).last(), Some(1.5));
    // The first one goes on from where it was.
    let gain = |value| wanted(&plugin, GAIN, value);
    effects.change(vec![count.clone(), gain(0.5)], Some(&mut running));
    assert_eq!(rack.by_ref().take(512).last(), Some(1.25));
    effects.change(vec![count.clone(), gain(2.0)], Some(&mut running));
    assert_eq!(rack.by_ref().take(512).last(), Some(7.0));
    // Elsewhere in the sound, what it keeps is wrong.
    rack.next();
    rack.try_seek(Duration::ZERO).unwrap();
    assert_eq!(rack.next(), Some(3.0));
    effects.change(vec![], Some(&mut running));
    assert_eq!(rack.by_ref().take(510).last(), Some(3.0));
    assert_eq!(rack.next(), Some(0.5));
}

/// The audio thread only tries the lock: a block without effects would be heard.
#[test]
fn values_do_not_wait_for_the_sound() {
    let plugin = plugin("values");
    let mut effects = Effects::default();
    effects.change(vec![wanted(&plugin, GAIN, 0.5)], None);
    let (mut rack, mut running) = effects.add_to(sound(1, 44100, vec![0.5; 4410]));
    let slot = running.slot.clone();
    let units = slot.lock();
    effects.change(vec![wanted(&plugin, GAIN, 2.0)], Some(&mut running));
    drop(units);
    assert_eq!(rack.next(), Some(1.0));
}

#[test]
fn keeps_the_effects_until_the_sound_ends() {
    let plugin = plugin("leaves");
    let mut effects = Effects::default();
    effects.change(vec![wanted(&plugin, GAIN, 0.5)], None);
    let (mut rack, running) = effects.add_to(sound(1, 44100, vec![0.5; 4410]));
    effects.leave(running);
    effects.free();
    assert!(effects.are_leaving());
    assert_eq!(rack.next(), Some(0.25));
    drop(rack);
    // Until then, the engine holds them: the audio thread frees nothing.
    assert_eq!(effects.leaving[0].lock().list.len(), 1);
    effects.free();
    assert!(!effects.are_leaving());
}

#[test]
fn goes_on_without_those_that_fail() {
    let plugin = plugin("fails");
    for effect in [FAILS, NO_NUMBER, NEVER_ENDS] {
        let mut effects = Effects::default();
        effects.change(
            vec![wanted(&plugin, effect, 1.0), wanted(&plugin, GAIN, 0.5)],
            None,
        );
        let (mut rack, mut running) = effects.add_to(sound(1, 44100, vec![0.5; 4410]));
        assert_eq!(rack.next(), Some(0.25), "{effect}");
        effects.watch(&mut running);
        let stopped = effects.take_stopped();
        assert_eq!(stopped.len(), 1, "{effect}");
        assert_eq!((stopped[0].effect, &*stopped[0].plugin), (effect, "test"));
        assert!(matches!(stopped[0].trouble, Trouble::Failed(_)));
        assert!(rack.all(|sample| sample == 0.25), "{effect}");
    }
}

#[test]
fn stops_those_that_are_slow() {
    let plugin = plugin("slow");
    let mut effects = Effects::default();
    effects.change(vec![wanted(&plugin, GAIN, 0.5)], None);
    let (mut rack, mut running) = effects.add_to(sound(1, 1000, vec![0.5; 5000]));
    rack.by_ref().take(1000).for_each(drop);
    effects.watch(&mut running);
    assert_eq!(effects.take_stopped(), []);
    running.slot.lock().list[0].spent = Duration::from_secs(1);
    rack.by_ref().take(1100).for_each(drop);
    effects.watch(&mut running);
    let stopped = effects.take_stopped();
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].trouble, Trouble::Slow);
}

/// Two sounds, one after the other.
struct Joined([SamplesBuffer; 2]);

impl Joined {
    fn current(&self) -> &SamplesBuffer {
        let [first, second] = &self.0;
        if first.size_hint().0 > 0 {
            first
        } else {
            second
        }
    }
}

impl Iterator for Joined {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        self.0[0].next().or_else(|| self.0[1].next())
    }
}

impl Source for Joined {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.current().size_hint().0)
    }
    fn channels(&self) -> ChannelCount {
        self.current().channels()
    }
    fn sample_rate(&self) -> SampleRate {
        self.current().sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[test]
fn follows_the_format() {
    let plugin = plugin("format");
    let mut effects = Effects::default();
    effects.change(vec![wanted(&plugin, STEREO, 0.5)], None);
    let sounds = [
        sound(2, 44100, vec![0.5; 1000]),
        sound(1, 48000, vec![0.5; 1000]),
    ];
    let (mut rack, mut running) = effects.add_to(Joined(sounds));
    assert!(rack.by_ref().take(1000).all(|sample| sample == 0.25));
    assert_eq!(rack.channels().get(), 1);
    // Unchanged until the engine sees it, then as this effect has nothing to do with it.
    assert_eq!(rack.next(), Some(0.5));
    assert_eq!(rack.sample_rate().get(), 48000);
    effects.watch(&mut running);
    assert_eq!(rack.count(), 999);
    assert_eq!(effects.take_stopped(), []);
}

#[test]
fn reads_what_plugins_say() {
    let parameter = |min: f32, max: f32, default: f32| Parameter {
        id: "a".to_owned(),
        min,
        max,
        step: 1.0,
        default,
        unit: String::new(),
    };
    assert!(parameter(0.0, 10.0, 5.0).is_right());
    assert!(!parameter(0.0, 10.0, 50.0).is_right());
    assert!(!parameter(10.0, 0.0, 5.0).is_right());
    let known = parameter(0.0, 10.0, 5.0);
    let values = [None, Some(f32::NAN), Some(50.0), Some(-1.0), Some(2.0)];
    let checked = values.map(|value| known.checked(value));
    assert_eq!(checked, [5.0, 5.0, 10.0, 0.0, 2.0]);
}
