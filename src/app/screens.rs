//! The screens, on which the title bar of every window must stay within reach: a screen may be gone,
//! or have changed since the places were saved.

use std::time::{Duration, Instant};

use eframe::egui::{self, Pos2, Rect, Vec2};

use super::dock::{self, Places};
use super::{App, Panel, pointer};
use crate::config::Config;
use crate::render::layout::SHADE_HEIGHT;

/// What must be seen of a title bar, in pixels of the skin.
const REACH: f32 = 40.0;
/// Nothing tells that a screen came or went.
const WATCH: Duration = Duration::from_secs(2);
/// The system may move windows by itself when screens change, and new windows take time to open.
const PATIENCE: Duration = Duration::from_millis(700);

/// Changes after which a window may be out of reach.
#[derive(PartialEq)]
struct Cause {
    screens: Vec<Rect>,
    double_size: bool,
    shades: [bool; 3],
    visible: [bool; 3],
    attached: bool,
    modern: (bool, bool),
}

#[derive(Default)]
pub struct Watch {
    looked: Option<Instant>,
    cause: Option<Cause>,
    /// When to check the places.
    due: Option<Instant>,
}

/// In units of the desktop.
pub fn screens(frame: &eframe::Frame) -> Vec<Rect> {
    let Some(window) = frame.winit_window() else {
        return Vec::new();
    };
    let screens = window.available_monitors().map(|monitor| {
        let (at, size) = (monitor.position(), monitor.size());
        let unit = if cfg!(target_os = "macos") {
            monitor.scale_factor() as f32
        } else {
            1.0
        };
        let at = Pos2::new(at.x as f32, at.y as f32);
        Rect::from_min_size(at, Vec2::new(size.width as f32, size.height as f32)) / unit
    });
    screens.collect()
}

/// Whether the title bar can be seen and grabbed. `pixel`: of the skin, on the desktop.
fn is_within_reach(window: Rect, screens: &[Rect], pixel: f32) -> bool {
    let bar = Vec2::new(window.width(), SHADE_HEIGHT as f32 * pixel);
    let bar = Rect::from_min_size(window.min, bar);
    screens.iter().any(|screen| {
        let seen = screen.intersect(bar);
        seen.width() >= REACH * pixel && seen.height() >= bar.height() / 2.0
    })
}

/// How far to move something to have it whole on the closest screen, or else its top left corner.
fn bring_back(place: Rect, screens: &[Rect]) -> Vec2 {
    let far = |screen: &&Rect| screen.distance_sq_to_pos(place.center());
    let closest = screens.iter().min_by(|a, b| far(a).total_cmp(&far(b)));
    let Some(screen) = closest else {
        return Vec2::ZERO;
    };
    let at = place.min.min(screen.max - place.size()).max(screen.min);
    (at - place.min).round()
}

/// Brings back the windows that are out of reach, with those docked to them.
pub fn rescue(places: &Places, screens: &[Rect], pixel: f32) -> Places {
    let mut new = *places;
    if screens.is_empty() {
        return new;
    }
    let is_lost =
        |place: Option<Rect>| place.is_some_and(|place| !is_within_reach(place, screens, pixel));
    for group in dock::groups(places) {
        if group.iter().any(|&window| is_lost(places[window])) {
            let whole = group.iter().filter_map(|&window| places[window]);
            let by = bring_back(whole.fold(Rect::NOTHING, Rect::union), screens);
            for window in group {
                new[window] = new[window].map(|place| place.translate(by));
            }
        }
    }
    // The group may be larger than the screen.
    new.map(|place| {
        let by = is_lost(place).then(|| place.map(|place| bring_back(place, screens)));
        place.map(|place| place.translate(by.flatten().unwrap_or_default()))
    })
}

impl App {
    /// Follows the screens, and brings back the windows that are no longer on one.
    pub(super) fn watch_screens(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.watch.looked.is_none_or(|at| at.elapsed() >= WATCH) {
            self.watch.looked = Some(Instant::now());
            self.screens = screens(frame);
        }
        // On Wayland, only the system knows.
        if self.places() == [None; 3] {
            return;
        }
        let Config {
            equalizer,
            playlist,
            ..
        } = &self.config;
        let cause = Cause {
            screens: self.screens.clone(),
            double_size: self.config.double_size,
            shades: [self.config.main_shade, equalizer.shade, playlist.shade],
            visible: [
                self.config.main_visible,
                equalizer.visible,
                playlist.visible,
            ],
            attached: self.config.is_attached(),
            modern: (self.config.modern.on, self.config.modern.small),
        };
        if self.watch.cause.as_ref() != Some(&cause) {
            self.watch.cause = Some(cause);
            self.watch.due = Some(Instant::now() + PATIENCE);
        }
        let minimized = self.is_minimized(ctx);
        let busy = self.drag.is_some() || self.pressed.is_some() || minimized;
        let due = self.watch.due.is_some_and(|due| Instant::now() >= due);
        if due && !busy {
            self.watch.due = None;
            let mut places = self.places();
            let hidden = !self.config.main_visible && !self.config.is_attached();
            if hidden && !self.config.modern.on {
                // It is checked when it comes back.
                places[Panel::Main as usize] = None;
            }
            let pixel = self.pixel(ctx);
            for (panel, place) in Panel::ALL
                .into_iter()
                .zip(rescue(&places, &self.screens, pixel))
            {
                if let Some(place) = place {
                    self.move_window(ctx, panel, place.min);
                }
            }
        }
        ctx.request_repaint_after(if self.watch.due.is_some() {
            PATIENCE
        } else {
            WATCH
        });
    }

    /// Of the skin, on the desktop.
    fn pixel(&self, ctx: &egui::Context) -> f32 {
        pointer::unit(ctx) * super::view::Scale::new(ctx, self.config.double_size).points()
    }

    /// Where to open a window that would be at `at`, in points.
    pub(super) fn within_reach(&self, ctx: &egui::Context, at: Pos2, size: Vec2) -> Pos2 {
        let unit = pointer::unit(ctx);
        let place = Rect::from_min_size(at * unit, size * unit);
        match rescue(&[Some(place), None, None], &self.screens, self.pixel(ctx))[0] {
            Some(new) if new != place => new.min / unit,
            _ => at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        min: Pos2::ZERO,
        max: Pos2::new(1920.0, 1080.0),
    };

    fn window(x: f32, y: f32) -> Option<Rect> {
        Some(Rect::from_min_size(
            Pos2::new(x, y),
            Vec2::new(275.0, 116.0),
        ))
    }

    #[test]
    fn windows_within_reach_stay() {
        let right = SCREEN.translate(Vec2::new(1920.0, 0.0));
        for (x, y) in [
            (-235.0, 0.0),
            (1880.0, 500.0),
            (600.0, 1073.0),
            (600.0, -7.0),
        ] {
            let places = [window(x, y), None, None];
            assert_eq!(rescue(&places, &[SCREEN], 1.0), places);
        }
        let places = [window(1800.0, 0.0), window(3000.0, 0.0), None];
        assert_eq!(rescue(&places, &[SCREEN, right], 1.0), places);
        // Nothing is known of the screens.
        let places = [window(9000.0, 0.0), None, None];
        assert_eq!(rescue(&places, &[], 1.0), places);
    }

    #[test]
    fn lost_windows_come_back() {
        let at = |x, y| rescue(&[window(x, y), None, None], &[SCREEN], 1.0)[0];
        assert_eq!(at(2500.0, 400.0), window(1645.0, 400.0));
        assert_eq!(at(-1000.0, -900.0), window(0.0, 0.0));
        assert_eq!(at(600.0, 1075.0), window(600.0, 964.0));
        // The title bar is above the screen, not the rest.
        assert_eq!(at(600.0, -20.0), window(600.0, 0.0));
        let left = SCREEN.translate(Vec2::new(-1920.0, 0.0));
        let back = rescue(&[window(-3000.0, 10.0), None, None], &[SCREEN, left], 1.0);
        assert_eq!(back[0], window(-1920.0, 10.0));
    }

    #[test]
    fn docked_windows_come_back_together() {
        // The playlist, alone, stays where it is.
        let places = [
            window(2500.0, 100.0),
            window(2500.0, 216.0),
            window(50.0, 50.0),
        ];
        let back = rescue(&places, &[SCREEN], 1.0);
        assert_eq!(
            back,
            [window(1645.0, 100.0), window(1645.0, 216.0), places[2]]
        );
        // Larger than the screen: each one comes back.
        let small = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 200.0));
        let places = [
            window(900.0, 0.0),
            window(900.0, 116.0),
            window(900.0, 232.0),
        ];
        let back = rescue(&places, &[small], 1.0);
        assert_eq!(
            back,
            [
                window(525.0, 0.0),
                window(525.0, 116.0),
                window(525.0, 84.0)
            ]
        );
    }
}
