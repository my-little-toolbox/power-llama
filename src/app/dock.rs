//! Windows that touch are docked: the main one takes them along, and they still touch when their
//! sizes change.

use eframe::egui::{self, Pos2, Rangef, Rect, Vec2, ViewportCommand};

use super::surface::Surface;
use super::{App, Panel};

/// Between two windows that touch. Places in points are not always whole pixels.
const TOLERANCE: f32 = 1.0;

/// Places of the windows on the desktop, by part.
pub type Places = [Option<Rect>; 3];

/// How a window touches another one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
    Above,
    Below,
}

/// A window and the one that holds it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Link {
    holder: usize,
    held: usize,
    side: Side,
}

/// Side of `holder` where `held` is. A corner is not enough.
fn side(holder: Rect, held: Rect) -> Option<Side> {
    let same = |a: f32, b: f32| (a - b).abs() <= TOLERANCE;
    if overlap(holder.x_range(), held.x_range()) > TOLERANCE {
        if same(held.min.y, holder.max.y) {
            return Some(Side::Below);
        }
        if same(held.max.y, holder.min.y) {
            return Some(Side::Above);
        }
    }
    if overlap(holder.y_range(), held.y_range()) > TOLERANCE {
        if same(held.min.x, holder.max.x) {
            return Some(Side::Right);
        }
        if same(held.max.x, holder.min.x) {
            return Some(Side::Left);
        }
    }
    None
}

fn overlap(a: Rangef, b: Rangef) -> f32 {
    a.max.min(b.max) - a.min.max(b.min)
}

/// The windows docked to `first`, directly or through others, the closest first.
fn links(places: &Places, first: usize) -> Vec<Link> {
    let mut found: Vec<Link> = Vec::new();
    let mut holders = vec![first];
    let mut next = 0;
    while let Some(&holder) = holders.get(next) {
        next += 1;
        for held in 0..places.len() {
            if !holders.contains(&held)
                && let Some((a, b)) = places[holder].zip(places[held])
                && let Some(side) = side(a, b)
            {
                holders.push(held);
                found.push(Link { holder, held, side });
            }
        }
    }
    found
}

/// The windows, by those docked together.
pub fn groups(places: &Places) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for first in (0..places.len()).filter(|&window| places[window].is_some()) {
        if !groups.iter().flatten().any(|&window| window == first) {
            let held = links(places, first).into_iter().map(|link| link.held);
            groups.push(std::iter::once(first).chain(held).collect());
        }
    }
    groups
}

/// The windows that the main one takes along.
fn docked(places: &Places) -> Vec<Panel> {
    let links = links(places, Panel::Main as usize);
    links.iter().map(|link| Panel::ALL[link.held]).collect()
}

/// The windows that `window` takes along. `together`: all of them, wherever they are.
pub fn companions(places: &Places, window: Panel, together: bool) -> Vec<Panel> {
    if together {
        let others = Panel::ALL.into_iter().filter(|panel| *panel != window);
        others
            .filter(|panel| places[*panel as usize].is_some())
            .collect()
    } else if window == Panel::Main {
        docked(places)
    } else {
        // It leaves those that it touches.
        Vec::new()
    }
}

/// Where windows go when they take new sizes, for those that touch to still touch. `zoom`: how much
/// everything grows. The main window stays, or else the first one of those docked together.
fn arrange(old: &Places, sizes: [Vec2; 3], zoom: f32) -> Places {
    let mut new: Places = [None; 3];
    for first in 0..old.len() {
        let Some(place) = old[first].filter(|_| new[first].is_none()) else {
            continue;
        };
        new[first] = Some(Rect::from_min_size(place.min, sizes[first]));
        for Link { holder, held, side } in links(old, first) {
            let (Some(old_holder), Some(old_held), Some(place)) =
                (old[holder], old[held], new[holder])
            else {
                continue;
            };
            let size = sizes[held];
            // Along the side where they touch: the same shift, as far as they still touch as much.
            let along = |holder: Rangef, held: Rangef, new: Rangef, size: f32| {
                let touching = overlap(holder, held) * zoom;
                let touching = touching.min(new.span()).min(size);
                let shift = (held.min - holder.min) * zoom;
                new.min + shift.clamp(touching - size, new.span() - touching)
            };
            let x = || {
                let (holder, held) = (old_holder.x_range(), old_held.x_range());
                along(holder, held, place.x_range(), size.x)
            };
            let y = || {
                let (holder, held) = (old_holder.y_range(), old_held.y_range());
                along(holder, held, place.y_range(), size.y)
            };
            let at = match side {
                Side::Below => Pos2::new(x(), place.max.y),
                Side::Above => Pos2::new(x(), place.min.y - size.y),
                Side::Right => Pos2::new(place.max.x, y()),
                Side::Left => Pos2::new(place.min.x - size.x, y()),
            };
            new[held] = Some(Rect::from_min_size(at.round(), size));
        }
    }
    new
}

impl App {
    pub(super) fn places(&self) -> Places {
        Panel::ALL.map(|panel| self.windows[panel as usize].as_ref()?.place)
    }

    /// `at`: in units of the desktop.
    pub(super) fn move_window(&mut self, ctx: &egui::Context, window: Panel, at: Pos2) {
        if let Some(state) = &mut self.windows[window as usize]
            && let Some(place) = &mut state.place
            && place.min != at
        {
            *place = Rect::from_min_size(at, place.size());
            let command = ViewportCommand::OuterPosition(at / state.unit);
            ctx.send_viewport_cmd_to(window.viewport(), command);
        }
    }

    /// Changes sizes, and keeps docked the windows that are.
    pub(super) fn resize_docked(&mut self, ctx: &egui::Context, change: impl FnOnce(&mut Self)) {
        let old = self.places();
        let before = Surface::new(ctx, &self.config, Panel::Main).scale.points();
        change(self);
        let after = Surface::new(ctx, &self.config, Panel::Main).scale.points();
        let sizes = Panel::ALL.map(|panel| {
            let unit = self.windows[panel as usize]
                .as_ref()
                .map_or(1.0, |state| state.unit);
            Surface::new(ctx, &self.config, panel).size() * unit
        });
        for (panel, place) in Panel::ALL
            .into_iter()
            .zip(arrange(&old, sizes, after / before))
        {
            if let Some(place) = place {
                self.move_window(ctx, panel, place.min);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(x: f32, y: f32, width: f32, height: f32) -> Option<Rect> {
        let size = Vec2::new(width, height);
        Some(Rect::from_min_size(Pos2::new(x, y), size))
    }

    fn corners(places: Places) -> [(f32, f32); 3] {
        places.map(|place| place.map_or((f32::NAN, f32::NAN), |place| place.min.into()))
    }

    const MAIN: Vec2 = Vec2::new(275.0, 116.0);
    const SHADE: Vec2 = Vec2::new(275.0, 14.0);
    const LIST: Vec2 = Vec2::new(275.0, 232.0);

    fn stacked() -> Places {
        [
            place(100.0, 100.0, 275.0, 116.0),
            place(100.0, 216.0, 275.0, 116.0),
            place(100.0, 332.0, 275.0, 232.0),
        ]
    }

    #[test]
    fn docking_goes_through_other_windows() {
        assert_eq!(docked(&stacked()), [Panel::Equalizer, Panel::Playlist]);
        let [main, _, playlist] = stacked();
        // Nothing holds the playlist any more.
        assert_eq!(docked(&[main, None, playlist]), []);
        let aside = place(500.0, 216.0, 275.0, 116.0);
        assert_eq!(docked(&[main, aside, playlist]), []);
    }

    #[test]
    fn any_window_takes_all_the_others_along_when_they_move_together() {
        let [main, equalizer, _] = stacked();
        let playlist = place(900.0, 50.0, 275.0, 232.0);
        let places = [main, equalizer, playlist];
        let with = |window, together| companions(&places, window, together);
        assert_eq!(with(Panel::Playlist, true), [Panel::Main, Panel::Equalizer]);
        assert_eq!(with(Panel::Main, true), [Panel::Equalizer, Panel::Playlist]);
        assert_eq!(with(Panel::Main, false), [Panel::Equalizer]);
        assert_eq!(with(Panel::Equalizer, false), []);
        // A closed window has no place.
        let places = [main, None, playlist];
        assert_eq!(companions(&places, Panel::Playlist, true), [Panel::Main]);
    }

    #[test]
    fn only_sides_that_touch_are_docked() {
        let main = place(100.0, 100.0, 275.0, 116.0);
        let with = |x, y| docked(&[main, place(x, y, 275.0, 116.0), None]).len();
        assert_eq!(with(375.0, 150.0), 1);
        assert_eq!(with(-175.0, 50.0), 1);
        assert_eq!(with(200.0, -16.0), 1);
        // A corner, an overlap, and a gap.
        assert_eq!(with(375.0, 216.0), 0);
        assert_eq!(with(300.0, 150.0), 0);
        assert_eq!(with(378.0, 150.0), 0);
    }

    #[test]
    fn windowshade_mode_keeps_windows_docked() {
        let main = arrange(&stacked(), [SHADE, MAIN, LIST], 1.0);
        assert_eq!(
            corners(main),
            [(100.0, 100.0), (100.0, 114.0), (100.0, 230.0)]
        );
        let equalizer = arrange(&stacked(), [MAIN, SHADE, LIST], 1.0);
        assert_eq!(
            corners(equalizer),
            [(100.0, 100.0), (100.0, 216.0), (100.0, 230.0)]
        );
        // And back.
        let back = arrange(&equalizer, [MAIN, MAIN, LIST], 1.0);
        assert_eq!(back, stacked());
    }

    #[test]
    fn above_and_aside() {
        // The equalizer is above the main window, the playlist on its right, lower.
        let places = [
            place(300.0, 300.0, 275.0, 116.0),
            place(300.0, 184.0, 275.0, 116.0),
            place(575.0, 350.0, 275.0, 232.0),
        ];
        let equalizer = arrange(&places, [MAIN, SHADE, LIST], 1.0);
        assert_eq!(
            corners(equalizer),
            [(300.0, 300.0), (300.0, 286.0), (575.0, 350.0)]
        );
        // The playlist goes up to still touch the main window.
        let main = arrange(&places, [SHADE, MAIN, LIST], 1.0);
        assert_eq!(
            corners(main),
            [(300.0, 300.0), (300.0, 184.0), (575.0, 300.0)]
        );
    }

    #[test]
    fn double_size_keeps_windows_docked() {
        let places = [
            place(300.0, 300.0, 275.0, 116.0),
            place(400.0, 416.0, 275.0, 116.0),
            place(900.0, 50.0, 275.0, 232.0),
        ];
        let double = arrange(&places, [MAIN * 2.0, MAIN * 2.0, LIST * 2.0], 2.0);
        // The playlist touches nothing: it stays.
        assert_eq!(
            corners(double),
            [(300.0, 300.0), (500.0, 532.0), (900.0, 50.0)]
        );
        assert_eq!(arrange(&double, [MAIN, MAIN, LIST], 0.5), places);
    }
}
