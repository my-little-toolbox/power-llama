//! Full screen visualizations. Each picture starts from the one before, moved and darkened a little,
//! and the sound is drawn over it.

pub mod effects;
pub mod renderer;
pub mod sound;

use effects::Scene;

/// How long a scene stays, in seconds, when they change by themselves.
const STAY: f32 = 25.0;
/// Between two scenes, in seconds.
const FADE: f32 = 2.5;

/// The scene `by` places further, around the list. `None`: the list is empty.
pub fn step(scenes: &[Scene], from: &Scene, by: isize) -> Option<Scene> {
    let at = scenes.iter().position(|scene| scene == from).unwrap_or(0);
    let count = scenes.len() as isize;
    let next = (at as isize + by).checked_rem_euclid(count)?;
    Some(scenes[next as usize].clone())
}

/// Chooses the scene to show, and fades it into the next one.
#[derive(Debug, Clone)]
pub struct Director {
    /// Never empty.
    scenes: Vec<Scene>,
    scene: Scene,
    /// It fades out.
    before: Option<Scene>,
    /// In seconds, since the scene started.
    shown: f32,
}

impl Director {
    /// `None` without any scene.
    pub fn new(scenes: Vec<Scene>, first: &Scene) -> Option<Self> {
        Some(Self {
            scene: step(&scenes, first, 0)?,
            scenes,
            before: None,
            shown: 0.0,
        })
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn show(&mut self, scene: Scene) {
        if scene != self.scene {
            self.before = Some(std::mem::replace(&mut self.scene, scene));
            self.shown = 0.0;
        }
    }

    /// Other scenes, after a change of the plugins. That on the screen stays if it is still there. `false`:
    /// there is none, and nothing changes.
    pub fn replace(&mut self, scenes: Vec<Scene>) -> bool {
        let same = scenes.iter().find(|scene| scene.id == self.scene.id);
        let Some(next) = same.or(scenes.first()).cloned() else {
            return false;
        };
        self.scenes = scenes;
        self.show(next);
        true
    }

    /// Goes on without a scene that cannot be drawn. `false`: it was the last one.
    pub fn leave_out(&mut self, broken: &Scene) -> bool {
        let next = step(&self.scenes, broken, 1);
        self.scenes.retain(|scene| scene != broken);
        if self.before.as_ref() == Some(broken) {
            self.before = None;
        }
        if self.scene == *broken
            && let Some(next) = next
        {
            self.scene = next;
            self.shown = 0.0;
        }
        !self.scenes.is_empty()
    }

    /// `auto`: goes to the next scene after a while, on a beat when there is one.
    pub fn advance(&mut self, dt: f32, auto: bool, beat: bool) {
        self.shown += dt;
        if self.shown >= FADE {
            self.before = None;
        }
        if auto
            && (self.shown >= STAY && beat || self.shown >= STAY + 5.0)
            && let Some(next) = step(&self.scenes, &self.scene, 1)
        {
            self.show(next);
        }
    }

    /// The scenes to draw one over the other, with their opacities.
    pub fn layers(&self) -> impl Iterator<Item = (Scene, f32)> {
        let before = self.before.clone().map(|scene| (scene, 1.0));
        let opacity = match before {
            Some(_) => (self.shown / FADE).clamp(0.0, 1.0),
            None => 1.0,
        };
        before.into_iter().chain([(self.scene.clone(), opacity)])
    }
}

#[cfg(test)]
mod tests {
    use super::effects::Effect;
    use super::*;

    fn scenes(ids: &[&str]) -> Vec<Scene> {
        let scene = |id: &&str| {
            Scene::new(Effect {
                id: (*id).to_owned(),
                ..Effect::default()
            })
        };
        ids.iter().map(scene).collect()
    }

    #[test]
    fn scenes_go_around() {
        let all = scenes(&["a", "b", "c"]);
        assert_eq!(step(&all, &all[2], 1).unwrap(), all[0]);
        assert_eq!(step(&all, &all[0], -1).unwrap(), all[2]);
        assert_eq!(step(&[], &all[0], 1), None);
        assert!(Director::new(Vec::new(), &all[0]).is_none());
    }

    #[test]
    fn scenes_fade_into_one_another() {
        let all = scenes(&["a", "b"]);
        let mut director = Director::new(all.clone(), &all[0]).unwrap();
        assert!(director.layers().eq([(all[0].clone(), 1.0)]));
        director.show(all[1].clone());
        director.advance(FADE / 2.0, false, false);
        let layers = [(all[0].clone(), 1.0), (all[1].clone(), 0.5)];
        assert!(director.layers().eq(layers));
        director.advance(FADE, false, false);
        assert!(director.layers().eq([(all[1].clone(), 1.0)]));
    }

    #[test]
    fn scenes_change_by_themselves_on_a_beat() {
        let all = scenes(&["a", "b", "c"]);
        let mut director = Director::new(all.clone(), &all[0]).unwrap();
        director.advance(STAY, true, false);
        assert_eq!(*director.scene(), all[0]);
        director.advance(0.1, true, true);
        assert_eq!(*director.scene(), all[1]);
        // Without a beat, a little later.
        director.advance(STAY + 5.0, true, false);
        assert_eq!(*director.scene(), all[2]);
        director.advance(STAY * 10.0, false, true);
        assert_eq!(*director.scene(), all[2]);
    }

    #[test]
    fn goes_on_without_broken_scenes() {
        let all = scenes(&["a", "b", "c"]);
        let mut director = Director::new(all.clone(), &all[0]).unwrap();
        director.show(all[2].clone());
        assert!(director.leave_out(&all[2]));
        assert_eq!(*director.scene(), all[0]);
        assert!(director.leave_out(&all[0]));
        assert!(director.layers().eq([(all[1].clone(), 1.0)]));
        assert!(!director.leave_out(&all[1]));
    }

    #[test]
    fn keeps_its_scene_when_the_plugins_change() {
        let all = scenes(&["a", "b"]);
        let mut director = Director::new(all.clone(), &all[1]).unwrap();
        let newer = scenes(&["c", "b"]);
        assert!(director.replace(newer.clone()));
        assert_eq!(*director.scene(), newer[1]);
        let others = scenes(&["d"]);
        assert!(director.replace(others.clone()));
        assert_eq!(*director.scene(), others[0]);
        assert!(!director.replace(Vec::new()));
        assert_eq!(*director.scene(), others[0]);
    }
}
