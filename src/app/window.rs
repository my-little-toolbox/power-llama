//! The windows that are not those of the player: their frame, and the few controls they need.

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, InputState, Key, Modifiers, Pos2,
    Rangef, Rect, ResizeDirection, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel,
};

use eframe::emath::GuiRounding as _;

use super::App;
use super::view::{self, Scale, color};
use crate::audio::output::{self, Device};
use crate::render::generic;
use crate::skin::GenericColors;
use crate::skin::sprites::{Sheet, generic as sprites};

const MARGIN: f32 = 10.0;
/// How many times its usual size a window may take for its texts.
const MOST: f32 = 2.0;
const FONT_SIZE: f32 = 12.0;
/// Height of a line of a list.
const ROW: f32 = 17.0;
/// Of a list that a button opens, at most.
const CHOICES_HEIGHT: f32 = 260.0;
/// Room for the one of a list, which is above its lines.
const SCROLL_BAR: f32 = 12.0;
/// Before the texts of a list.
const LIST_MARGIN: f32 = 5.0;
/// Around the text of a button.
const PADDING: f32 = 13.0;
/// Above its capitals, and below the letters that go down.
const BUTTON_PADDING: f32 = 4.0;

/// What is kept of an open window from one picture to the next.
#[derive(Default)]
pub struct Window {
    /// The mouse button went down on the one that closes it.
    closing: bool,
    dragged: bool,
}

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
    /// Of the skin. `None` in the modern view: plain buttons.
    controls: Option<TextureHandle>,
    level: WindowLevel,
    /// Of the preferences, and of what asks something: above all our windows.
    first: WindowLevel,
}

/// Rows for the keys Page Up and Page Down.
const PAGE: usize = 10;

/// Where a key leads in a list of `count` rows.
pub(super) fn moved(key: Key, selected: usize, count: usize) -> Option<usize> {
    let target = match key {
        Key::ArrowUp => selected.saturating_sub(1),
        Key::ArrowDown => selected + 1,
        Key::PageUp => selected.saturating_sub(PAGE),
        Key::PageDown => selected + PAGE,
        Key::Home => 0,
        Key::End => count,
        _ => return None,
    };
    Some(target.min(count.checked_sub(1)?)).filter(|target| *target != selected)
}

/// Where the keys lead in a list, also while a field has the keyboard: no one else gets them.
pub(super) fn list_keys(input: &mut InputState, selected: usize, count: usize) -> Option<usize> {
    let mut target = None;
    for key in [Key::ArrowUp, Key::ArrowDown, Key::PageUp, Key::PageDown] {
        if input.consume_key(Modifiers::NONE, key) {
            target = moved(key, target.unwrap_or(selected), count).or(target);
        }
    }
    target
}

/// Of the widest of these texts, in a label or a cell.
pub(super) fn widest<T: AsRef<str>>(ui: &egui::Ui, texts: impl IntoIterator<Item = T>) -> f32 {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let widths = texts
        .into_iter()
        .map(|text| text_width(ui.ctx(), text.as_ref(), font.clone()));
    // The cells cut what misses a part of a pixel.
    widths.fold(0.0, f32::max).ceil() + 1.0
}

pub(super) fn text_width(ctx: &egui::Context, text: &str, font: FontId) -> f32 {
    let text = text.to_owned();
    ctx.fonts_mut(|fonts| fonts.layout_no_wrap(text, font, Color32::WHITE).size().x)
}

/// Text at the left of a line, as wide as those above and below.
pub(super) fn cell(ui: &mut egui::Ui, width: f32, height: f32, text: &str) {
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(Vec2::new(width, height), layout, |ui| {
        ui.set_min_width(width);
        ui.add(egui::Label::new(text).truncate());
    });
}

/// Those of the sound, once the system gave them.
pub(super) type Outputs = Arc<OnceLock<Vec<Device>>>;

/// In a thread: the system may be slow to answer.
pub(super) fn find_outputs(ctx: &egui::Context) -> Outputs {
    let outputs = Outputs::default();
    let (found, ctx) = (outputs.clone(), ctx.clone());
    std::thread::spawn(move || {
        let _ = found.set(output::devices());
        ctx.request_repaint();
    });
    outputs
}

/// Brings in front a window that nobody asked for, once the others are in place.
pub(super) struct Raise {
    opened: Instant,
    done: bool,
}

impl Raise {
    const SETTLING: Duration = Duration::from_millis(300);

    pub fn new() -> Self {
        Self {
            opened: Instant::now(),
            done: false,
        }
    }

    /// While the window is drawn.
    pub fn update(&mut self, ctx: &egui::Context) {
        if self.done {
            return;
        }
        if self.opened.elapsed() >= Self::SETTLING {
            self.done = true;
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        } else {
            ctx.request_repaint_after(Self::SETTLING);
        }
    }
}

impl App {
    pub(super) fn look(&mut self, ctx: &egui::Context) -> Look {
        let skin = &self.skin;
        let controls = self.controls.get_or_insert_with(|| {
            let image = view::image(skin.sheet(Sheet::GenEx));
            ctx.load_texture("controls", image, TextureOptions::NEAREST)
        });
        let controls = controls.clone();
        // Not above the windows of the other programs, unless the user wants it.
        let focused = ctx.input(|input| {
            let mut ours = input.raw.viewports.values();
            ours.any(|window| window.focused == Some(true))
        });
        let first = if focused || self.config.always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        };
        Look {
            colors: self.window_colors(),
            controls: (!self.config.modern.on).then_some(controls),
            level: self.level(),
            first,
        }
    }
}

impl Look {
    fn apply(&self, visuals: &mut egui::Visuals) {
        let colors = &self.colors;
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
            &mut widgets.open,
        ] {
            widget.corner_radius = CornerRadius::ZERO;
            widget.bg_fill = color(colors.item_bg);
            widget.weak_bg_fill = widget.bg_fill;
            widget.bg_stroke = Stroke::new(1.0, color(colors.divider));
            widget.fg_stroke.color = color(colors.item_fg);
        }
    }

    /// From the top of the capitals to the bottom of letters such as `p`, in a line of a button: the same
    /// for all of them, which are then aligned.
    fn letters(ui: &egui::Ui) -> Rangef {
        let font = FontId::proportional(FONT_SIZE);
        let text = "Hp".to_owned();
        let text = ui.painter().layout_no_wrap(text, font, Color32::WHITE);
        text.mesh_bounds.y_range()
    }

    pub fn button_height(&self, ui: &egui::Ui) -> f32 {
        let pixel = Scale::new(ui.ctx(), false).points();
        let height = Self::letters(ui).span() + 2.0 * BUTTON_PADDING;
        let lines = (height / pixel).max(sprites::BUTTON.normal.rect.h as f32);
        lines.ceil() * pixel
    }

    fn paint_button(&self, ui: &egui::Ui, place: Rect, pressed: bool, hovered: bool) {
        let Some(controls) = &self.controls else {
            let face = if pressed || hovered {
                self.colors.selected_bg
            } else {
                self.colors.item_bg
            };
            let edge = Stroke::new(1.0, color(self.colors.divider));
            ui.painter()
                .rect(place, 6.0, color(face), edge, StrokeKind::Inside);
            return;
        };
        let pixel = Scale::new(ui.ctx(), false).points();
        let ends = sprites::BUTTON_END as f32;
        let from = sprites::BUTTON.get(pressed).rect;
        let whole = controls.resolution_vec2();
        // The ends keep their pixels, and the middle is stretched.
        let parts = |length: i32, from: f32, to: f32| {
            let (length, end) = (length as f32, ends * pixel);
            [
                (0.0, ends, from, from + end),
                (ends, length - ends, from + end, to - end),
                (length - ends, length, to - end, to),
            ]
        };
        for (v0, v1, y0, y1) in parts(from.h, place.top(), place.bottom()) {
            for (u0, u1, x0, x1) in parts(from.w, place.left(), place.right()) {
                let at = |x: f32, y: f32| {
                    Pos2::new((from.x as f32 + x) / whole.x, (from.y as f32 + y) / whole.y)
                };
                let uv = Rect::from_min_max(at(u0, v0), at(u1, v1));
                let part = Rect::from_x_y_ranges(x0..=x1, y0..=y1);
                let painter = ui.painter();
                painter.image(controls.id(), part, uv, Color32::WHITE);
            }
        }
    }

    /// A button of genex.bmp, or a plain one.
    pub fn button(&self, ui: &mut egui::Ui, text: &str) -> bool {
        let pixel = Scale::new(ui.ctx(), false).points();
        let font = FontId::proportional(FONT_SIZE);
        let text_color = color(self.colors.button_fg);
        let text = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font, text_color);
        let size = Vec2::new(text.size().x + 2.0 * PADDING, self.button_height(ui));
        let (place, response) = ui.allocate_exact_size(size, Sense::click());
        // Between two pixels of the screen, a border of a single one may be lost.
        let place = place.round_to_pixels(ui.ctx().pixels_per_point());
        let pressed = response.is_pointer_button_down_on();

        self.paint_button(ui, place, pressed, response.hovered());
        let shift = if pressed { pixel } else { 0.0 };
        let corner = Vec2::new(text.size().x / 2.0, Self::letters(ui).center());
        let at = place.center() - corner + Vec2::splat(shift);
        ui.painter().galley(at, text, text_color);
        // Chosen with Tab.
        if response.has_focus() {
            let stroke = Stroke::new(pixel, text_color);
            let around = place.expand(pixel);
            ui.painter()
                .rect_stroke(around, 0.0, stroke, StrokeKind::Outside);
        }
        response.clicked()
    }
}

impl Look {
    /// A button that opens a list, to choose one of `choices` by its name. Returns whether another one
    /// was chosen.
    pub fn choose<T: Clone + PartialEq>(
        &self,
        ui: &mut egui::Ui,
        id: &str,
        width: f32,
        choices: &[(T, String)],
        chosen: &mut T,
    ) -> bool {
        let before = chosen.clone();
        let name = choices.iter().find(|(choice, _)| *choice == before);
        let name = name.map_or("", |(_, name)| name.as_str());
        let colors = self.colors;
        let look = self.clone();
        let style = move |style: &mut egui::Style| {
            let visuals = &mut style.visuals;
            look.apply(visuals);
            visuals.window_fill = color(colors.item_bg);
            visuals.window_stroke = Stroke::new(1.0, color(colors.divider));
            visuals.menu_corner_radius = CornerRadius::ZERO;
            visuals.popup_shadow = egui::Shadow::NONE;
        };
        egui::ComboBox::from_id_salt(id)
            .width(width)
            .height(CHOICES_HEIGHT)
            .truncate()
            .selected_text(name)
            .popup_style(style.into())
            .show_ui(ui, |ui| {
                for (choice, name) in choices {
                    let text_color = if *choice == before {
                        self.colors.selected_fg
                    } else {
                        self.colors.item_fg
                    };
                    let name = egui::RichText::new(name).color(color(text_color));
                    ui.selectable_value(chosen, choice.clone(), name);
                }
            });
        *chosen != before
    }

    /// Of a list that shows these texts whole.
    pub fn list_width(&self, ui: &egui::Ui, texts: impl IntoIterator<Item = String>) -> f32 {
        let font = FontId::proportional(FONT_SIZE);
        let widths = texts
            .into_iter()
            .map(|text| text_width(ui.ctx(), &text, font.clone()));
        (widths.fold(0.0, f32::max) + LIST_MARGIN + SCROLL_BAR + 4.0).ceil()
    }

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
        let text = |row| (text(row), String::new());
        self.detailed_list(ui, place, count, selected, reveal, text)
    }

    /// The same, with a second text at the right of each line, which is never cut.
    pub fn detailed_list(
        &self,
        ui: &mut egui::Ui,
        place: Rect,
        count: usize,
        selected: usize,
        reveal: &mut bool,
        text: impl Fn(usize) -> (String, String),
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
                    let at = Pos2::new(place.left() + LIST_MARGIN, place.center().y);
                    let font = FontId::proportional(FONT_SIZE);
                    let (text, details) = text(row);
                    let text_color = color(text_color);
                    let mut room = place.intersect(ui.clip_rect());
                    if !details.is_empty() {
                        let end = Pos2::new(place.right() - SCROLL_BAR, place.center().y);
                        let align = Align2::RIGHT_CENTER;
                        let painter = ui.painter().with_clip_rect(room);
                        let details = painter.text(end, align, details, font.clone(), text_color);
                        room.max.x = details.left() - PADDING;
                    }
                    let painter = ui.painter().with_clip_rect(room);
                    painter.text(at, Align2::LEFT_CENTER, text, font, text_color);
                    if response.is_pointer_button_down_on() || response.clicked() {
                        clicked = Some((row, response.double_clicked()));
                    }
                }
            });
        ui.advance_cursor_after_rect(place);
        clicked
    }
}

/// The room that a window needs inside. `now` is what it asked for, `room` what it got, and `used` what
/// its content took, which is more when a text is longer than expected. What fills the room takes all of
/// it: the window then stays as it is.
fn fitted(least: Vec2, now: Vec2, room: Vec2, used: Vec2) -> Vec2 {
    let fit = |axis: usize| {
        let (used, room) = (used[axis], room[axis]);
        if used > room + 0.5 || used < room - 1.0 {
            // Never without an end, whatever the content does.
            used.clamp(least[axis], MOST * least[axis])
        } else {
            now[axis]
        }
    };
    Vec2::new(fit(0), fit(1))
}

/// Shows a window with room for `size` points inside, or wider when its texts need it: they are longer in
/// some languages. Returns whether it stays open.
///
/// Its height does not change: a list takes all that is left, and would take what the window gains.
pub fn show(
    ctx: &egui::Context,
    look: &Look,
    window: &mut Window,
    frame: (&str, &str, Vec2),
    add: impl FnMut(&mut egui::Ui),
) -> bool {
    show_sized(ctx, look, window, frame, false, add)
}

/// The same, which also becomes higher, for a content that does not fill the height, and stays above our other
/// windows.
pub fn show_whole(
    ctx: &egui::Context,
    look: &Look,
    window: &mut Window,
    frame: (&str, &str, Vec2),
    add: impl FnMut(&mut egui::Ui),
) -> bool {
    show_sized(ctx, look, window, frame, true, add)
}

fn show_sized(
    ctx: &egui::Context,
    look: &Look,
    window: &mut Window,
    (id, title, size): (&str, &str, Vec2),
    grows: bool,
    mut add: impl FnMut(&mut egui::Ui),
) -> bool {
    // Kept once it is closed, to open at the right size. The title changes with the language.
    let fitting = egui::Id::unique(("window size", id, title));
    let now = ctx.data(|data| data.get_temp(fitting)).unwrap_or(size);
    let builder = ViewportBuilder::default()
        .with_title(title)
        .with_decorations(false)
        .with_resizable(false)
        .with_window_level(if grows { look.first } else { look.level })
        .with_inner_size(outer_size(ctx, now + Vec2::splat(2.0 * MARGIN)));
    ctx.show_viewport_immediate(ViewportId::from_hash_of(id), builder, |ui, _| {
        let frame = show_frame(ui, &look.colors, window, title, false);
        let room = frame.content.shrink(MARGIN);
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(room));
        inside.set_clip_rect(frame.content);
        look.apply(inside.visuals_mut());
        add(&mut inside);
        let mut used = inside.min_rect().max - room.min;
        let around = ui.max_rect().width() - room.width();
        used.x = used.x.max(title_room(ui.ctx(), title) - around);
        if !grows {
            used.y = room.height();
        }
        let fitted = fitted(size, now, room.size(), used);
        if (fitted - now).abs().max_elem() > 0.1 {
            ui.data_mut(|data| data.insert_temp(fitting, fitted));
            ui.ctx().request_repaint_of(ViewportId::ROOT);
        }
        !frame.closed
            && ui.input(|input| {
                !input.key_pressed(egui::Key::Escape) && !input.viewport().close_requested()
            })
    })
}

/// Width of a window that shows its title whole, between two places as wide as that of its button.
fn title_room(ctx: &egui::Context, title: &str) -> f32 {
    let button = -generic::close_button(0).x as f32 + 2.0;
    let text = text_width(ctx, title, FontId::proportional(FONT_SIZE));
    text.ceil() + 2.0 * button * Scale::new(ctx, false).points()
}

/// Size in points of a window with room for `inside`, in points too.
pub fn outer_size(ctx: &egui::Context, inside: Vec2) -> Vec2 {
    let pixel = Scale::new(ctx, false).points();
    let pixels = |points: f32| (points / pixel).ceil() as i32;
    let (width, height) = generic::size_around(pixels(inside.x), pixels(inside.y));
    Vec2::new(width as f32, height as f32) * pixel
}

/// Draws the frame of a window, and moves it with the mouse, or resizes it if it can be.
pub fn show_frame(
    ui: &egui::Ui,
    colors: &GenericColors,
    window: &mut Window,
    title: &str,
    resizable: bool,
) -> Framed {
    let scale = Scale::new(ui.ctx(), false);
    let area = ui.max_rect();
    // The system may give a size that cuts the last pixels of the skin.
    let pixels = |points: f32| (points / scale.points() - 0.01).ceil() as i32;
    let size = (pixels(area.width()), pixels(area.height()));
    let closed = handle_frame(ui, window, scale, size, resizable);
    paint_frame(ui, colors, window, scale, size, title);
    Framed {
        content: scale.rect(generic::content(size)).intersect(area),
        closed,
    }
}

/// `edge`: -1 for the left or the top, 1 for the right or the bottom.
pub(super) fn direction(edge: (i32, i32)) -> Option<(ResizeDirection, CursorIcon)> {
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

/// Returns whether the button of the frame closed the window.
fn handle_frame(
    ui: &egui::Ui,
    window: &mut Window,
    scale: Scale,
    size: (i32, i32),
    resizable: bool,
) -> bool {
    let (at, origin, pressed, released, down, drag) = ui.input(|input| {
        let pointer = &input.pointer;
        (
            pointer.interact_pos().map(|pos| scale.pixel(pos)),
            pointer.press_origin().map(|pos| scale.pixel(pos)),
            pointer.primary_pressed(),
            pointer.primary_released(),
            pointer.primary_down(),
            pointer.primary_down() && pointer.is_decidedly_dragging(),
        )
    });
    let over = at.is_some_and(|(x, y)| generic::close_button(size.0).contains(x, y));
    if pressed {
        window.closing = over;
        window.dragged = false;
    }
    // Both may come at once.
    let closed = released && window.closing && over;
    if released {
        window.closing = false;
    }
    let edge = at.filter(|_| resizable);
    if let Some((direction, cursor)) = edge
        .and_then(|at| generic::edge(size, at))
        .and_then(direction)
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
    let on_frame = |(x, y)| !generic::content(size).contains(x, y);
    if drag && !window.dragged && !window.closing && origin.is_some_and(on_frame) {
        window.dragged = true;
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    closed
}

fn paint_frame(
    ui: &egui::Ui,
    colors: &GenericColors,
    window: &Window,
    scale: Scale,
    size: (i32, i32),
    title: &str,
) {
    let (focused, pointer) = ui.input(|input| (input.focused, input.pointer.latest_pos()));
    let (back, front) = (color(colors.window_bg), color(colors.window_fg));
    let line = back.lerp_to_gamma(front, 0.3);
    let text = if focused {
        accent(back, color(colors.selected_bg), front)
    } else {
        back.lerp_to_gamma(front, 0.55)
    };
    let (painter, area) = (ui.painter(), ui.max_rect());
    painter.rect_filled(area, CornerRadius::ZERO, back);
    let bar = scale.rect(generic::title_bar(size.0));
    painter.rect_filled(bar, CornerRadius::ZERO, back.lerp_to_gamma(front, 0.08));
    let edge = Stroke::new(scale.points(), line);
    painter.rect_stroke(area, CornerRadius::ZERO, edge, StrokeKind::Inside);

    let close = scale.rect(generic::close_button(size.0));
    let over = pointer.is_some_and(|pos| close.contains(pos));
    if over {
        painter.rect_filled(close, CornerRadius::ZERO, line);
    }
    let cross = close.shrink(if over && window.closing { 4.5 } else { 3.5 } * scale.points());
    let stroke = Stroke::new(1.5 * scale.points(), text);
    painter.line_segment([cross.left_top(), cross.right_bottom()], stroke);
    painter.line_segment([cross.left_bottom(), cross.right_top()], stroke);

    // In the middle, and never under the button.
    let room = bar.shrink2(Vec2::new(area.right() - close.left() + scale.points(), 0.0));
    let font = FontId::proportional(FONT_SIZE);
    let title = egui::WidgetText::from(egui::RichText::new(title).font(font).color(text));
    let wrap = Some(egui::TextWrapMode::Truncate);
    let title = title.into_galley(ui, wrap, room.width(), egui::FontSelection::Default);
    let at = Align2::CENTER_CENTER.anchor_size(bar.center(), title.size());
    for (x, y, width) in
        generic::title_lines(size.0, (title.size().x / scale.points()).ceil() as i32)
    {
        let line = scale.rect(crate::skin::canvas::Rect::new(x, y, width, 1));
        painter.rect_filled(line, CornerRadius::ZERO, text);
    }
    painter.galley(at.min.round_to_pixels(ui.pixels_per_point()), title, text);
}

/// The color of the skin for what is chosen, or that of the texts where it would not be seen.
fn accent(back: Color32, chosen: Color32, front: Color32) -> Color32 {
    let light = |color: Color32| {
        let [r, g, b, _] = color.to_array().map(f32::from);
        0.3 * r + 0.59 * g + 0.11 * b
    };
    if (light(chosen) - light(back)).abs() > 70.0 {
        chosen
    } else {
        front
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_move_the_selection() {
        assert_eq!(moved(Key::ArrowDown, 0, 3), Some(1));
        assert_eq!(moved(Key::ArrowDown, 2, 3), None);
        assert_eq!(moved(Key::ArrowUp, 0, 3), None);
        assert_eq!(moved(Key::PageDown, 1, 30), Some(11));
        assert_eq!(moved(Key::End, 0, 30), Some(29));
        assert_eq!(moved(Key::A, 0, 30), None);
    }

    #[test]
    fn windows_follow_their_texts() {
        let least = Vec2::new(300.0, 100.0);
        let fit = |now, room, used| fitted(least, now, room, used);
        // The system gives whole pixels: a little more than asked.
        let room = Vec2::new(300.4, 100.4);
        assert_eq!(fit(least, room, room), least);
        assert_eq!(fit(least, room, Vec2::new(200.0, 50.0)), least);
        let long = Vec2::new(380.3, 120.0);
        assert_eq!(fit(least, room, long), long);
        // Nothing moves once the window has this size, whether its content fills it or not.
        let room = Vec2::new(381.0, 120.0);
        assert_eq!(fit(long, room, long), long);
        assert_eq!(fit(long, room, room), long);
        assert_eq!(fit(long, room, Vec2::new(200.0, 50.0)), least);
        assert_eq!(fit(long, room, Vec2::splat(9000.0)), least * MOST);
    }

    #[test]
    fn titles_can_always_be_read() {
        let (dark, light) = (Color32::from_rgb(56, 51, 68), Color32::WHITE);
        let amber = Color32::from_rgb(255, 180, 50);
        assert_eq!(accent(dark, amber, light), amber);
        let blue = Color32::from_rgb(0, 0, 198);
        assert_eq!(accent(Color32::BLACK, blue, light), light);
    }
}
