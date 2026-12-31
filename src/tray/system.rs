//! The icon of Windows and macOS.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::{Face, Line, Shared, Status, pixels};
use crate::instance::Action;
use crate::media::Order;

const SIZE: u32 = 32;

/// Who hears of the icon. The library only takes one answer for the whole life of the program, while the
/// icon may go and come back.
static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);

struct Listener {
    /// The lines of the menu, whose items are named by their number.
    lines: Vec<Line>,
    send: Box<dyn Fn(Option<Order>) + Send>,
}

fn listener() -> MutexGuard<'static, Option<Listener>> {
    LISTENER.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Icon(Option<TrayIcon>);

impl Icon {
    pub fn new(
        face: Face,
        status: Arc<Shared>,
        send: impl Fn(Option<Order>) + Send + Sync + 'static,
    ) -> Self {
        let picture = tray_icon::Icon::from_rgba(pixels(SIZE), SIZE, SIZE);
        let icon = picture.ok().and_then(|picture| {
            let builder = TrayIconBuilder::new()
                .with_icon(picture)
                .with_tooltip(&face.tip)
                .with_menu(Box::new(menu(&face.menu)))
                // On macOS, icons only have a menu.
                .with_menu_on_left_click(cfg!(target_os = "macos"));
            builder.build().ok()
        });
        status.set(match icon {
            Some(_) => Status::Shown,
            None => Status::Absent,
        });
        *listener() = Some(Listener {
            lines: face.menu,
            send: Box::new(send),
        });
        MenuEvent::set_event_handler(Some(Arc::new(chosen)));
        TrayIconEvent::set_event_handler(Some(clicked));
        Self(icon)
    }

    pub fn show(&self, face: Face) {
        let Some(icon) = &self.0 else {
            return;
        };
        let _ = icon.set_tooltip(Some(&face.tip));
        if let Some(listener) = &mut *listener()
            && listener.lines != face.menu
        {
            icon.set_menu(Some(Box::new(menu(&face.menu))));
            listener.lines = face.menu;
        }
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        *listener() = None;
    }
}

fn chosen(event: MenuEvent) {
    let number = event.id().as_ref().parse::<usize>().ok();
    if let Some(listener) = &*listener()
        && let Some(Line::Action(_, order)) = number.and_then(|number| listener.lines.get(number))
    {
        (listener.send)(Some(order.clone()));
    }
}

fn clicked(event: TrayIconEvent) {
    let TrayIconEvent::Click {
        button,
        button_state: MouseButtonState::Up,
        ..
    } = event
    else {
        return;
    };
    let order = match button {
        MouseButton::Left if cfg!(windows) => Order::ShowOrHide,
        MouseButton::Middle => Order::Act(Action::PlayPause),
        _ => return,
    };
    if let Some(listener) = &*listener() {
        (listener.send)(Some(order));
    }
}

fn menu(lines: &[Line]) -> Menu {
    let menu = Menu::new();
    for (number, line) in lines.iter().enumerate() {
        let id = number.to_string();
        // An ampersand marks the key of a line.
        let escaped = |text: &str| text.replace('&', "&&");
        // One that the system refuses is missing.
        let _ = match line {
            Line::Separator => menu.append(&PredefinedMenuItem::separator()),
            Line::Title(text) => menu.append(&MenuItem::with_id(id, escaped(text), false, None)),
            Line::Action(text, _) => menu.append(&MenuItem::with_id(id, escaped(text), true, None)),
        };
    }
    menu
}
