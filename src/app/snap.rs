//! Moves the windows, the main one with those docked to it. They stick to each other and to the edges of the screens.

use eframe::egui::{self, Pos2, Rangef, Rect, Vec2, ViewportCommand};

use super::dock;
use super::pointer::{self, Pointer};
use super::surface::Surface;
use super::{App, Panel};

/// From there, a window sticks. In pixels, of the usual size on dense screens.
const DISTANCE: f32 = 10.0;

/// A window that follows the mouse.
pub struct Drag {
    pub window: Panel,
    pointer: Pointer,
    /// Where it is held, from its corner.
    held: Vec2,
    /// The windows it takes along, and where they are from it.
    docked: Vec<(Panel, Vec2)>,
    /// Filled once it has begun.
    pub screens: Vec<Rect>,
}

impl App {
    /// `held`: where the button was pressed, in points of the window.
    pub(super) fn start_drag(&mut self, ctx: &egui::Context, surface: &Surface, held: Pos2) {
        let knows_place = ctx.input(|input| input.viewport().outer_rect.is_some());
        let pointer = self
            .handles
            .filter(|_| knows_place)
            .and_then(|handles| Pointer::new(handles.window));
        match pointer {
            Some(pointer) => {
                let window = surface.window;
                let places = self.places();
                // The others leave those that they touch.
                let docked = match (window, places[window as usize]) {
                    (Panel::Main, Some(main)) => dock::docked(&places)
                        .into_iter()
                        .filter_map(|panel| Some((panel, places[panel as usize]?.min - main.min)))
                        .collect(),
                    _ => Vec::new(),
                };
                self.drag = Some(Drag {
                    window,
                    pointer,
                    held: held.to_vec2() * pointer::unit(ctx),
                    docked,
                    screens: Vec::new(),
                });
                ctx.request_repaint();
            }
            // The system moves the window and keeps the mouse.
            None => ctx.send_viewport_cmd(ViewportCommand::StartDrag),
        }
    }

    /// Moves the window if it is the one that follows the mouse.
    pub(super) fn follow_mouse(&mut self, ctx: &egui::Context, surface: &Surface) {
        let window = surface.window;
        let Some(drag) = self.drag.as_ref().filter(|drag| drag.window == window) else {
            return;
        };
        let unit = pointer::unit(ctx);
        let state = drag.pointer.state();
        if let Some((pointer, _)) = state {
            let wanted = Rect::from_min_size(pointer - drag.held, surface.size() * unit);
            let places = self.places();
            let mut moving = vec![wanted];
            let mut others = Vec::new();
            for panel in Panel::ALL.into_iter().filter(|panel| *panel != window) {
                let Some(place) = places[panel as usize] else {
                    continue;
                };
                // Hidden, it is still there.
                if panel == Panel::Main && !self.config.main_visible {
                    continue;
                }
                match drag.docked.iter().find(|(docked, _)| *docked == panel) {
                    Some((_, from)) => {
                        moving.push(Rect::from_min_size(wanted.min + *from, place.size()));
                    }
                    None => others.push(place),
                }
            }
            let distance = if cfg!(target_os = "macos") {
                DISTANCE
            } else {
                DISTANCE * ctx.pixels_per_point().round().max(1.0)
            };
            let by = snap(&moving, &others, &drag.screens, distance);
            let at = (wanted.min + by).round();
            let docked = drag.docked.clone();
            self.move_window(ctx, window, at);
            for (panel, from) in docked {
                self.move_window(ctx, panel, at + from);
            }
        }
        if state.is_some_and(|(_, down)| down) {
            // The mouse may move without moving in the window, which sends nothing then.
            ctx.request_repaint();
        } else {
            self.drag = None;
        }
    }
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

/// How far to move windows that would be at `moving`, together.
fn snap(moving: &[Rect], others: &[Rect], screens: &[Rect], distance: f32) -> Vec2 {
    let near = |a: Rangef, b: Rangef| a.min <= b.max + distance && b.min <= a.max + distance;
    let mut moves = [Vec::new(), Vec::new()];
    let pairs = |fixed| {
        moving
            .iter()
            .flat_map(move |m: &Rect| std::iter::repeat(*m).zip(fixed))
    };
    for (wanted, other) in pairs(others) {
        // Side by side, or with their sides in line.
        let mut add = |axis: usize, a: Rangef, b: Rangef| {
            moves[axis].extend([b.min - a.max, b.max - a.min, b.min - a.min, b.max - a.max]);
        };
        if near(wanted.y_range(), other.y_range()) {
            add(0, wanted.x_range(), other.x_range());
        }
        if near(wanted.x_range(), other.x_range()) {
            add(1, wanted.y_range(), other.y_range());
        }
    }
    // From the inside only.
    for (wanted, screen) in pairs(screens).filter(|(wanted, screen)| screen.intersects(*wanted)) {
        moves[0].extend([screen.min.x - wanted.min.x, screen.max.x - wanted.max.x]);
        moves[1].extend([screen.min.y - wanted.min.y, screen.max.y - wanted.max.y]);
    }
    let [x, y] = moves.map(|moves| {
        let close = moves.into_iter().filter(|by| by.abs() <= distance);
        close
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap_or(0.0)
    });
    Vec2::new(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        min: Pos2::ZERO,
        max: Pos2::new(1920.0, 1080.0),
    };

    fn window(x: f32, y: f32) -> Rect {
        Rect::from_min_size(Pos2::new(x, y), Vec2::new(275.0, 116.0))
    }

    fn snapped(x: f32, y: f32, others: &[Rect], screens: &[Rect]) -> (f32, f32) {
        let wanted = window(x, y);
        let at = wanted.min + snap(&[wanted], others, screens, DISTANCE);
        (at.x, at.y)
    }

    #[test]
    fn sticks_to_the_sides_of_windows() {
        let others = [window(500.0, 300.0)];
        let at = |x, y| snapped(x, y, &others, &[]);
        // Under, with the left sides in line.
        assert_eq!(at(507.0, 424.0), (500.0, 416.0));
        // Under, further on the right: only the height changes.
        assert_eq!(at(600.0, 407.0), (600.0, 416.0));
        // On the right, and on the left.
        assert_eq!(at(785.0, 340.0), (775.0, 340.0));
        assert_eq!(at(216.0, 340.0), (225.0, 340.0));
        // By a corner.
        assert_eq!(at(780.0, 420.0), (775.0, 416.0));
    }

    #[test]
    fn stays_free_further_away() {
        let others = [window(500.0, 300.0)];
        assert_eq!(snapped(786.0, 340.0, &others, &[]), (786.0, 340.0));
        // In line with a window, but far from it.
        assert_eq!(snapped(505.0, 700.0, &others, &[]), (505.0, 700.0));
    }

    #[test]
    fn sticks_to_the_edges_of_every_screen() {
        // The second one is on the left, and lower.
        let left = Rect::from_min_size(Pos2::new(-1280.0, 200.0), Vec2::new(1280.0, 1024.0));
        let at = |x, y| snapped(x, y, &[], &[SCREEN, left]);
        assert_eq!(at(6.0, -8.0), (0.0, 0.0));
        assert_eq!(at(1640.0, 970.0), (1645.0, 964.0));
        assert_eq!(at(-1275.0, 205.0), (-1280.0, 200.0));
        assert_eq!(at(-280.0, 1100.0), (-275.0, 1108.0));
        // The top of the second screen is nothing on the first one.
        assert_eq!(at(600.0, 205.0), (600.0, 205.0));
    }

    #[test]
    fn docked_windows_stick_too() {
        // The one under the main window reaches the bottom of the screen.
        let moving = [window(600.0, 842.0), window(600.0, 958.0)];
        assert_eq!(snap(&moving, &[], &[SCREEN], DISTANCE), Vec2::new(0.0, 6.0));
    }

    #[test]
    fn the_closest_wins() {
        let others = [window(8.0, 300.0)];
        assert_eq!(snapped(5.0, 416.0, &others, &[SCREEN]), (8.0, 416.0));
        assert_eq!(snapped(2.0, 416.0, &others, &[SCREEN]), (0.0, 416.0));
    }
}
