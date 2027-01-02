//! The signs of the buttons, in lines and shapes: sharp at any size.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Stop,
    Previous,
    Next,
    Shuffle,
    Repeat,
    Volume,
    Muted,
    Equalizer,
    Visuals,
    Search,
    Add,
    Menu,
    Classic,
    Small,
    Large,
    Minimize,
    Maximize,
    Close,
    List,
}

impl Icon {
    /// In the themes: one of `theme::ICONS`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Play => "play",
            Self::Pause => "pause",
            Self::Stop => "stop",
            Self::Previous => "previous",
            Self::Next => "next",
            Self::Shuffle => "shuffle",
            Self::Repeat => "repeat",
            Self::Volume => "volume",
            Self::Muted => "muted",
            Self::Equalizer => "equalizer",
            Self::Visuals => "visuals",
            Self::Search => "search",
            Self::Add => "add",
            Self::Menu => "menu",
            Self::Classic => "classic",
            Self::Small => "small",
            Self::Large => "large",
            Self::Minimize => "minimize",
            Self::Maximize => "maximize",
            Self::Close => "close",
            Self::List => "list",
        }
    }
}

/// Each sign is drawn in a square of this side.
const SIDE: f32 = 24.0;

struct Pen<'a> {
    painter: &'a Painter,
    place: Rect,
    color: Color32,
}

impl Pen<'_> {
    fn unit(&self) -> f32 {
        self.place.width() / SIDE
    }

    fn at(&self, (x, y): (f32, f32)) -> Pos2 {
        self.place.min + Vec2::new(x, y) * self.unit()
    }

    fn stroke(&self, width: f32) -> Stroke {
        Stroke::new(width * self.unit(), self.color)
    }

    /// With round ends, as the corners.
    fn thick(&self, points: &[(f32, f32)], width: f32) {
        let points: Vec<Pos2> = points.iter().map(|point| self.at(*point)).collect();
        for &point in &points {
            let radius = width * self.unit() / 2.0;
            self.painter.circle_filled(point, radius, self.color);
        }
        self.painter.add(Shape::line(points, self.stroke(width)));
    }

    fn line(&self, points: &[(f32, f32)]) {
        self.thick(points, 2.0);
    }

    fn fill(&self, points: &[(f32, f32)]) {
        let points = points.iter().map(|point| self.at(*point)).collect();
        // Round corners.
        let shape = Shape::convex_polygon(points, self.color, self.stroke(1.5));
        self.painter.add(shape);
    }

    /// Part of a circle, from an angle to another, in turns.
    fn arc(&self, center: (f32, f32), radius: f32, from: f32, to: f32) {
        let points = (0..=12).map(|step| {
            let angle = (from + (to - from) * step as f32 / 12.0) * std::f32::consts::TAU;
            self.at(center) + Vec2::angled(angle) * radius * self.unit()
        });
        let line = Shape::line(points.collect(), self.stroke(2.0));
        self.painter.add(line);
    }

    fn square(&self, from: f32, to: f32) {
        let square = Rect::from_min_max(self.at((from, from)), self.at((to, to)));
        let radius = 1.5 * self.unit();
        self.painter
            .rect_stroke(square, radius, self.stroke(2.0), StrokeKind::Middle);
    }
}

pub fn paint(painter: &Painter, place: Rect, icon: Icon, color: Color32) {
    let pen = Pen {
        painter,
        place,
        color,
    };
    match icon {
        Icon::Play => pen.fill(&[(8.0, 5.5), (19.0, 12.0), (8.0, 18.5)]),
        Icon::Pause => {
            pen.thick(&[(8.5, 6.5), (8.5, 17.5)], 4.0);
            pen.thick(&[(15.5, 6.5), (15.5, 17.5)], 4.0);
        }
        Icon::Stop => pen.fill(&[(7.0, 7.0), (17.0, 7.0), (17.0, 17.0), (7.0, 17.0)]),
        Icon::Previous => {
            pen.line(&[(6.0, 6.0), (6.0, 18.0)]);
            pen.fill(&[(18.5, 6.0), (18.5, 18.0), (9.5, 12.0)]);
        }
        Icon::Next => {
            pen.line(&[(18.0, 6.0), (18.0, 18.0)]);
            pen.fill(&[(5.5, 6.0), (14.5, 12.0), (5.5, 18.0)]);
        }
        Icon::Shuffle => {
            pen.line(&[(3.0, 7.0), (7.0, 7.0), (16.0, 17.0), (21.0, 17.0)]);
            pen.line(&[(3.0, 17.0), (7.0, 17.0), (10.0, 13.7)]);
            pen.line(&[(13.0, 10.3), (16.0, 7.0), (21.0, 7.0)]);
            pen.line(&[(18.0, 4.0), (21.0, 7.0), (18.0, 10.0)]);
            pen.line(&[(18.0, 14.0), (21.0, 17.0), (18.0, 20.0)]);
        }
        Icon::Repeat => {
            pen.line(&[(4.0, 11.0), (4.0, 9.0), (6.0, 7.0), (20.0, 7.0)]);
            pen.line(&[(17.0, 4.0), (20.0, 7.0), (17.0, 10.0)]);
            pen.line(&[(20.0, 13.0), (20.0, 15.0), (18.0, 17.0), (4.0, 17.0)]);
            pen.line(&[(7.0, 14.0), (4.0, 17.0), (7.0, 20.0)]);
        }
        Icon::Volume | Icon::Muted => {
            pen.fill(&[(4.0, 9.5), (8.0, 9.5), (8.0, 14.5), (4.0, 14.5)]);
            pen.fill(&[(7.0, 9.8), (12.0, 6.0), (12.0, 18.0), (7.0, 14.2)]);
            if icon == Icon::Volume {
                pen.arc((12.5, 12.0), 4.0, -0.13, 0.13);
                pen.arc((12.5, 12.0), 8.0, -0.13, 0.13);
            } else {
                pen.line(&[(16.0, 9.5), (21.0, 14.5)]);
                pen.line(&[(21.0, 9.5), (16.0, 14.5)]);
            }
        }
        Icon::Equalizer => {
            for (x, y) in [(6.0, 14.0), (12.0, 8.0), (18.0, 15.0)] {
                pen.line(&[(x, 4.0), (x, 20.0)]);
                pen.thick(&[(x - 2.0, y), (x + 2.0, y)], 3.5);
            }
        }
        Icon::Visuals => {
            for (x, y) in [(4.0, 4.0), (20.0, 4.0), (4.0, 20.0), (20.0, 20.0)] {
                let inside = |at: f32| if at < 12.0 { at + 5.0 } else { at - 5.0 };
                pen.line(&[(inside(x), y), (x, y), (x, inside(y))]);
            }
        }
        Icon::Search => {
            pen.arc((11.0, 11.0), 6.0, 0.0, 1.0);
            pen.line(&[(15.5, 15.5), (20.0, 20.0)]);
        }
        Icon::Add => {
            pen.line(&[(12.0, 5.0), (12.0, 19.0)]);
            pen.line(&[(5.0, 12.0), (19.0, 12.0)]);
        }
        Icon::Menu => {
            for y in [7.0, 12.0, 17.0] {
                pen.line(&[(4.0, y), (20.0, y)]);
            }
        }
        Icon::List => {
            for y in [7.0, 12.0, 17.0] {
                pen.line(&[(4.0, y), (4.2, y)]);
                pen.line(&[(9.0, y), (20.0, y)]);
            }
        }
        // Its three windows.
        Icon::Classic => {
            for y in [6.0, 12.0, 18.0] {
                pen.thick(&[(6.0, y), (18.0, y)], 4.0);
            }
        }
        Icon::Small => {
            pen.line(&[(10.0, 4.0), (10.0, 10.0), (4.0, 10.0)]);
            pen.line(&[(4.0, 4.0), (10.0, 10.0)]);
            pen.line(&[(14.0, 20.0), (14.0, 14.0), (20.0, 14.0)]);
            pen.line(&[(20.0, 20.0), (14.0, 14.0)]);
        }
        Icon::Large => {
            pen.line(&[(4.0, 10.0), (4.0, 4.0), (10.0, 4.0)]);
            pen.line(&[(4.0, 4.0), (10.0, 10.0)]);
            pen.line(&[(20.0, 14.0), (20.0, 20.0), (14.0, 20.0)]);
            pen.line(&[(20.0, 20.0), (14.0, 14.0)]);
        }
        Icon::Minimize => pen.line(&[(6.0, 12.0), (18.0, 12.0)]),
        Icon::Maximize => pen.square(6.0, 18.0),
        Icon::Close => {
            pen.line(&[(6.5, 6.5), (17.5, 17.5)]);
            pen.line(&[(17.5, 6.5), (6.5, 17.5)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_know_each_sign() {
        let all = [
            Icon::Play,
            Icon::Pause,
            Icon::Stop,
            Icon::Previous,
            Icon::Next,
            Icon::Shuffle,
            Icon::Repeat,
            Icon::Volume,
            Icon::Muted,
            Icon::Equalizer,
            Icon::Visuals,
            Icon::Search,
            Icon::Add,
            Icon::Menu,
            Icon::Classic,
            Icon::Small,
            Icon::Large,
            Icon::Minimize,
            Icon::Maximize,
            Icon::Close,
            Icon::List,
        ];
        assert_eq!(all.map(Icon::name), crate::theme::ICONS);
    }
}
