//! Windows with the generic frame of the skin, and the few controls they need.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, ResizeDirection,
    ScrollArea, Sense, Stroke, TextureHandle, TextureId, TextureOptions, Vec2, ViewportBuilder,
    ViewportCommand, ViewportId,
};

use super::App;
use super::view::{self, Scale};
use crate::render::generic::{self, GenericView};
use crate::skin::canvas::Canvas;
use crate::skin::sprites::{Sheet, generic as sprites};
use crate::skin::{GenericColors, Skin};

const MARGIN: f32 = 10.0;
const FONT_SIZE: f32 = 12.0;
/// Height of a line of a list.
const ROW: f32 = 17.0;
/// Around the text of a button.
const PADDING: f32 = 10.0;

/// What is kept of an open window from one picture to the next.
#[derive(Default)]
pub struct Window {
    shown: Option<(Canvas, TextureHandle)>,
    /// The mouse button went down on the one that closes it.
    closing: bool,
    dragged: bool,
    /// Of what `shown` was made, when the caller tells when the skin changes.
    drawn: Option<Drawn>,
}

/// The size, the title, and whether the window is focused and its button pressed.
type Drawn = ((i32, i32), String, bool, bool);

/// What happens in a frame.
pub struct Framed {
    /// The room inside.
    pub content: Rect,
    /// Its button closed the window.
    pub closed: bool,
}

/// How the skin draws the content of these windows.
#[derive(Clone)]
pub struct Look {
    pub colors: GenericColors,
    controls: TextureHandle,
}

pub fn color(color: crate::skin::canvas::Color) -> Color32 {
    view::color(color)
}

impl App {
    pub(super) fn look(&mut self, ctx: &egui::Context) -> Look {
        let skin = &self.skin;
        let controls = self.controls.get_or_insert_with(|| {
            let image = view::image(skin.sheet(Sheet::GenEx));
            ctx.load_texture("controls", image, TextureOptions::NEAREST)
        });
        Look {
            colors: skin.window_colors(),
            controls: controls.clone(),
        }
    }
}

impl Look {
    fn apply(&self, ui: &mut egui::Ui) {
        let colors = &self.colors;
        let visuals = ui.visuals_mut();
        let text = color(colors.window_fg);
        visuals.override_text_color = Some(text);
        visuals.hyperlink_color = text;
        visuals.extreme_bg_color = color(colors.item_bg);
        visuals.selection.bg_fill = color(colors.selected_bg);
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_stroke.color = color(colors.divider);
        for widget in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            widget.corner_radius = CornerRadius::ZERO;
            widget.bg_fill = color(colors.item_bg);
            widget.bg_stroke = Stroke::new(1.0, color(colors.divider));
            widget.fg_stroke.color = color(colors.item_fg);
        }
    }

    pub fn button_height(&self, ui: &egui::Ui) -> f32 {
        let pixel = Scale::new(ui.ctx(), false).points();
        let font = FontId::proportional(FONT_SIZE);
        let text = ui.fonts_mut(|fonts| fonts.row_height(&font));
        let lines = (text / pixel).max(sprites::BUTTON.normal.rect.h as f32);
        lines.ceil() * pixel
    }

    /// A button of genex.bmp.
    pub fn button(&self, ui: &mut egui::Ui, text: &str) -> bool {
        let pixel = Scale::new(ui.ctx(), false).points();
        let font = FontId::proportional(FONT_SIZE);
        let text_color = color(self.colors.button_fg);
        let text = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font, text_color);
        let ends = sprites::BUTTON_END as f32;
        let size = Vec2::new(text.size().x + 2.0 * PADDING, self.button_height(ui));
        let (place, response) = ui.allocate_exact_size(size, Sense::click());
        let pressed = response.is_pointer_button_down_on();

        let from = sprites::BUTTON.get(pressed).rect;
        let whole = self.controls.resolution_vec2();
        let end = ends * pixel;
        let columns = [
            (0.0, ends, place.left(), place.left() + end),
            (
                ends,
                from.w as f32 - ends,
                place.left() + end,
                place.right() - end,
            ),
            (
                from.w as f32 - ends,
                from.w as f32,
                place.right() - end,
                place.right(),
            ),
        ];
        for (u0, u1, x0, x1) in columns {
            let at = |x: f32, y: i32| {
                Pos2::new((from.x as f32 + x) / whole.x, (from.y + y) as f32 / whole.y)
            };
            let uv = Rect::from_min_max(at(u0, 0), at(u1, from.h));
            let part = Rect::from_x_y_ranges(x0..=x1, place.y_range());
            let painter = ui.painter();
            painter.image(self.controls.id(), part, uv, Color32::WHITE);
        }
        let shift = if pressed { pixel } else { 0.0 };
        let at = Align2::CENTER_CENTER
            .anchor_size(place.center() + Vec2::splat(shift), text.size())
            .min;
        ui.painter().galley(at, text, text_color);
        response.clicked()
    }
}

impl Look {
    /// A list of `count` lines, of which only those on the screen are asked for. `reveal` scrolls to
    /// the selected one, once. Returns the line under the mouse button, and whether it is a double
    /// click.
    pub fn list(
        &self,
        ui: &mut egui::Ui,
        place: Rect,
        count: usize,
        selected: usize,
        reveal: &mut bool,
        text: impl Fn(usize) -> String,
    ) -> Option<(usize, bool)> {
        let colors = &self.colors;
        ui.painter()
            .rect_filled(place, CornerRadius::ZERO, color(colors.item_bg));
        let edge = Stroke::new(1.0, color(colors.divider));
        ui.painter()
            .rect_stroke(place, CornerRadius::ZERO, edge, egui::StrokeKind::Inside);
        let mut clicked = None;
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(place.shrink(2.0)));
        ScrollArea::vertical()
            .auto_shrink(false)
            .show_viewport(&mut inside, |ui, shown| {
                ui.set_height(ROW * count as f32);
                let all = ui.max_rect();
                let line = |row: usize| {
                    let top = all.top() + ROW * row as f32;
                    Rect::from_x_y_ranges(all.x_range(), top..=top + ROW)
                };
                if selected < count && std::mem::take(reveal) {
                    ui.scroll_to_rect(line(selected), None);
                }
                let first = (shown.top() / ROW).max(0.0) as usize;
                let end = ((shown.bottom() / ROW).ceil().max(0.0) as usize).min(count);
                for row in first..end {
                    let place = line(row);
                    let response = ui.interact(place, ui.scope_id().with(row), Sense::click());
                    let mut text_color = colors.item_fg;
                    if row == selected {
                        let fill = color(colors.selected_bg);
                        ui.painter().rect_filled(place, CornerRadius::ZERO, fill);
                        text_color = colors.selected_fg;
                    }
                    let at = Pos2::new(place.left() + 5.0, place.center().y);
                    let font = FontId::proportional(FONT_SIZE);
                    let painter = ui.painter().with_clip_rect(place.intersect(ui.clip_rect()));
                    painter.text(at, Align2::LEFT_CENTER, text(row), font, color(text_color));
                    if response.is_pointer_button_down_on() || response.clicked() {
                        clicked = Some((row, response.double_clicked()));
                    }
                }
            });
        ui.advance_cursor_after_rect(place);
        clicked
    }
}

/// Shows a window with room for `size` points inside. Returns whether it stays open.
pub fn show(
    ctx: &egui::Context,
    skin: &Skin,
    look: &Look,
    window: &mut Window,
    (id, title, size): (&str, &str, Vec2),
    mut add: impl FnMut(&mut egui::Ui),
) -> bool {
    let scale = Scale::new(ctx, false);
    let pixels = |points: f32| ((points + 2.0 * MARGIN) / scale.points()).ceil() as i32;
    let size = generic::size_around(pixels(size.x), pixels(size.y));
    let outer = Vec2::new(size.0 as f32, size.1 as f32) * scale.points();
    let builder = ViewportBuilder::default()
        .with_title(title)
        .with_decorations(false)
        .with_resizable(false)
        .with_inner_size(outer);
    ctx.show_viewport_immediate(ViewportId::from_hash_of(id), builder, |ui, _| {
        let scale = Scale::new(ui.ctx(), false);
        let closed = handle_frame(ui, window, scale, size);
        paint_frame(
            ui,
            skin,
            window,
            scale,
            &view(ui, window, scale, size, title),
        );

        let content = scale.rect(generic::content(size));
        ui.painter()
            .rect_filled(content, CornerRadius::ZERO, color(look.colors.window_bg));
        let inside = egui::UiBuilder::new().max_rect(content.shrink(MARGIN));
        let mut inside = ui.new_child(inside);
        inside.set_clip_rect(content);
        look.apply(&mut inside);
        add(&mut inside);
        !closed
            && ui.input(|input| {
                !input.key_pressed(egui::Key::Escape) && !input.viewport().close_requested()
            })
    })
}

/// Size in points of a window with room for `inside`, in points too.
pub fn outer_size(ctx: &egui::Context, inside: Vec2) -> Vec2 {
    let pixel = Scale::new(ctx, false).points();
    let pixels = |points: f32| (points / pixel).ceil() as i32;
    let (width, height) = generic::size_around(pixels(inside.x), pixels(inside.y));
    Vec2::new(width as f32, height as f32) * pixel
}

/// The frame of a window that the mouse can resize. It is often drawn: `window` must be a new one
/// when the skin changes.
pub fn show_resizable(ui: &egui::Ui, skin: &Skin, window: &mut Window, title: &str) -> Framed {
    let scale = Scale::new(ui.ctx(), false);
    let area = ui.max_rect();
    // The system may give a size that cuts the last pixels of the skin.
    let pixels = |points: f32| (points / scale.points() - 0.01).ceil() as i32;
    let size = (pixels(area.width()), pixels(area.height()));
    let closed = handle_frame(ui, window, scale, size);

    let (at, pressed, down) = ui.input(|input| {
        let pointer = &input.pointer;
        let at = pointer.latest_pos().map(|pos| scale.pixel(pos));
        (at, pointer.primary_pressed(), pointer.primary_down())
    });
    if let Some(edge) = at.and_then(|at| generic::edge(size, at))
        && let Some((direction, cursor)) = direction(edge)
    {
        if pressed {
            // The window does not move too.
            window.dragged = true;
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
        if pressed || !down {
            ui.ctx().set_cursor_icon(cursor);
        }
    }

    let view = view(ui, window, scale, size, title);
    let drawn = (size, title.to_owned(), view.focused, view.close_pressed);
    if window.drawn.as_ref() == Some(&drawn)
        && let Some((_, texture)) = &window.shown
    {
        show_frame(ui, texture.id(), scale, size);
    } else {
        paint_frame(ui, skin, window, scale, &view);
        window.drawn = Some(drawn);
    }
    Framed {
        content: scale.rect(generic::content(size)).intersect(area),
        closed,
    }
}

/// `edge`: -1 for the left or the top, 1 for the right or the bottom.
fn direction(edge: (i32, i32)) -> Option<(ResizeDirection, CursorIcon)> {
    Some(match edge {
        (-1, -1) => (ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
        (0, -1) => (ResizeDirection::North, CursorIcon::ResizeNorth),
        (1, -1) => (ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
        (-1, 0) => (ResizeDirection::West, CursorIcon::ResizeWest),
        (1, 0) => (ResizeDirection::East, CursorIcon::ResizeEast),
        (-1, 1) => (ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
        (0, 1) => (ResizeDirection::South, CursorIcon::ResizeSouth),
        (1, 1) => (ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
        _ => return None,
    })
}

fn view<'a>(
    ui: &egui::Ui,
    window: &Window,
    scale: Scale,
    size: (i32, i32),
    title: &'a str,
) -> GenericView<'a> {
    let close = generic::close_button(size.0);
    ui.input(|input| {
        let pointer = input.pointer.interact_pos().map(|pos| scale.pixel(pos));
        let over = pointer.is_some_and(|(x, y)| close.contains(x, y));
        GenericView {
            size,
            title,
            focused: input.focused,
            close_pressed: window.closing && over,
        }
    })
}

/// Moves the window by its frame. Returns whether its button closed it.
fn handle_frame(ui: &egui::Ui, window: &mut Window, scale: Scale, size: (i32, i32)) -> bool {
    let (at, origin, pressed, released, drag) = ui.input(|input| {
        let pointer = &input.pointer;
        (
            pointer.interact_pos().map(|pos| scale.pixel(pos)),
            pointer.press_origin().map(|pos| scale.pixel(pos)),
            pointer.primary_pressed(),
            pointer.primary_released(),
            pointer.primary_down() && pointer.is_decidedly_dragging(),
        )
    });
    let on_close = |(x, y)| generic::close_button(size.0).contains(x, y);
    let over = at.is_some_and(on_close);
    if pressed {
        window.closing = over;
        window.dragged = false;
    }
    // Both may come at once.
    let closed = released && window.closing && over;
    if released {
        window.closing = false;
    }
    let on_frame = |(x, y)| !generic::content(size).contains(x, y);
    if drag && !window.dragged && !window.closing && origin.is_some_and(on_frame) {
        window.dragged = true;
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    closed
}

fn paint_frame(ui: &egui::Ui, skin: &Skin, window: &mut Window, scale: Scale, view: &GenericView) {
    let canvas = generic::draw(skin, view);
    let texture = match &mut window.shown {
        Some((shown, texture)) => {
            if *shown != canvas {
                texture.set(view::image(&canvas), TextureOptions::NEAREST);
                *shown = canvas;
            }
            texture.id()
        }
        None => {
            let image = view::image(&canvas);
            let texture = ui
                .ctx()
                .load_texture("window", image, TextureOptions::NEAREST);
            window.shown.insert((canvas, texture)).1.id()
        }
    };
    show_frame(ui, texture, scale, view.size);
}

fn show_frame(ui: &egui::Ui, texture: TextureId, scale: Scale, (width, height): (i32, i32)) {
    let place = scale.rect(crate::skin::canvas::Rect::new(0, 0, width, height));
    let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    ui.painter().image(texture, place, whole, Color32::WHITE);
}
