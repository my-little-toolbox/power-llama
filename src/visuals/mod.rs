//! Full screen visualizations. Each picture starts from the one before, moved and darkened a little,
//! and the sound is drawn over it.

pub mod renderer;
pub mod sound;

use serde::{Deserialize, Serialize};

/// How long a scene stays, in seconds, when they change by themselves.
const STAY: f32 = 25.0;
/// Between two scenes, in seconds.
const FADE: f32 = 2.5;

/// An effect: how the picture moves, and what is drawn over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scene {
    #[default]
    Tunnel,
    Kaleidoscope,
    Plasma,
    Spiral,
    Flames,
    Stars,
    Ripples,
    Sun,
}

impl Scene {
    pub const ALL: [Self; 8] = [
        Self::Tunnel,
        Self::Kaleidoscope,
        Self::Plasma,
        Self::Spiral,
        Self::Flames,
        Self::Stars,
        Self::Ripples,
        Self::Sun,
    ];

    fn shader(self) -> &'static str {
        match self {
            Self::Tunnel => include_str!("shaders/tunnel.glsl"),
            Self::Kaleidoscope => include_str!("shaders/kaleidoscope.glsl"),
            Self::Plasma => include_str!("shaders/plasma.glsl"),
            Self::Spiral => include_str!("shaders/spiral.glsl"),
            Self::Flames => include_str!("shaders/flames.glsl"),
            Self::Stars => include_str!("shaders/stars.glsl"),
            Self::Ripples => include_str!("shaders/ripples.glsl"),
            Self::Sun => include_str!("shaders/sun.glsl"),
        }
    }

    /// Of its name, in the translations.
    pub fn key(self) -> &'static str {
        match self {
            Self::Tunnel => "scene-tunnel",
            Self::Kaleidoscope => "scene-kaleidoscope",
            Self::Plasma => "scene-plasma",
            Self::Spiral => "scene-spiral",
            Self::Flames => "scene-flames",
            Self::Stars => "scene-stars",
            Self::Ripples => "scene-ripples",
            Self::Sun => "scene-sun",
        }
    }

    /// `by` scenes further, around the list.
    pub fn step(self, by: isize) -> Self {
        let count = Self::ALL.len() as isize;
        Self::ALL[(self as isize + by).rem_euclid(count) as usize]
    }
}

/// Chooses the scene to show, and fades it into the next one.
#[derive(Debug, Clone, Default)]
pub struct Director {
    scene: Scene,
    /// It fades out.
    before: Option<Scene>,
    /// In seconds, since the scene started.
    shown: f32,
}

impl Director {
    pub fn new(scene: Scene) -> Self {
        Self {
            scene,
            ..Self::default()
        }
    }

    pub fn scene(&self) -> Scene {
        self.scene
    }

    pub fn show(&mut self, scene: Scene) {
        if scene != self.scene {
            self.before = Some(self.scene);
            self.scene = scene;
            self.shown = 0.0;
        }
    }

    /// `auto`: goes to the next scene after a while, on a beat when there is one.
    pub fn advance(&mut self, dt: f32, auto: bool, beat: bool) {
        self.shown += dt;
        if self.shown >= FADE {
            self.before = None;
        }
        if auto && (self.shown >= STAY && beat || self.shown >= STAY + 5.0) {
            self.show(self.scene.step(1));
        }
    }

    /// The scenes to draw one over the other, with their opacities.
    pub fn layers(&self) -> impl Iterator<Item = (Scene, f32)> {
        let before = self.before.map(|scene| (scene, 1.0));
        let opacity = match before {
            Some(_) => (self.shown / FADE).clamp(0.0, 1.0),
            None => 1.0,
        };
        before.into_iter().chain([(self.scene, opacity)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_go_around() {
        assert_eq!(Scene::Sun.step(1), Scene::Tunnel);
        assert_eq!(Scene::Tunnel.step(-1), Scene::Sun);
        for (i, scene) in Scene::ALL.into_iter().enumerate() {
            assert_eq!(scene as usize, i);
        }
    }

    #[test]
    fn scenes_fade_into_one_another() {
        let mut director = Director::new(Scene::Tunnel);
        assert!(director.layers().eq([(Scene::Tunnel, 1.0)]));
        director.show(Scene::Sun);
        director.advance(FADE / 2.0, false, false);
        let layers = [(Scene::Tunnel, 1.0), (Scene::Sun, 0.5)];
        assert!(director.layers().eq(layers));
        director.advance(FADE, false, false);
        assert!(director.layers().eq([(Scene::Sun, 1.0)]));
    }

    #[test]
    fn scenes_change_by_themselves_on_a_beat() {
        let mut director = Director::new(Scene::Tunnel);
        director.advance(STAY, true, false);
        assert_eq!(director.scene(), Scene::Tunnel);
        director.advance(0.1, true, true);
        assert_eq!(director.scene(), Scene::Kaleidoscope);
        // Without a beat, a little later.
        director.advance(STAY + 5.0, true, false);
        assert_eq!(director.scene(), Scene::Plasma);
        director.advance(STAY * 10.0, false, true);
        assert_eq!(director.scene(), Scene::Plasma);
    }
}
