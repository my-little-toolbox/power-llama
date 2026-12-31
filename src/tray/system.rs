//! The icon of Windows and macOS.

use std::sync::{Arc, Mutex, PoisonError};

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::{Face, Line, Shared, Status, pixels};
use crate::instance::Action;
use crate::media::Order;

const SIZE: u32 = 32;

pub struct Icon {
    icon: Option<TrayIcon>,
    /// The lines of the menu, whose items are named by their number.
    lines: Arc<Mutex<Vec<Line>>>,
}

impl Icon {
    pub fn new(
        face: Face,
        status: Arc<Shared>,
        send: impl Fn(Option<Order>) + Send + Sync + 'static,
    ) -> Self {
        let send = Arc::new(send);
        let lines = Arc::new(Mutex::new(face.menu.clone()));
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
        let (known, to) = (lines.clone(), send.clone());
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let lines = known.lock().unwrap_or_else(PoisonError::into_inner);
            let number = event.id().as_ref().parse::<usize>().ok();
            if let Some(Line::Action(_, order)) = number.and_then(|number| lines.get(number)) {
                to(Some(order.clone()));
            }
        }));
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button,
                button_state: MouseButtonState::Up,
                ..
            } = event
                && cfg!(windows)
            {
                match button {
                    MouseButton::Left => send(Some(Order::ShowOrHide)),
                    MouseButton::Middle => send(Some(Order::Act(Action::PlayPause))),
                    MouseButton::Right => {}
                }
            }
        }));
        Self { icon, lines }
    }

    pub fn show(&self, face: Face) {
        let Some(icon) = &self.icon else {
            return;
        };
        let _ = icon.set_tooltip(Some(&face.tip));
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        if *lines != face.menu {
            icon.set_menu(Some(Box::new(menu(&face.menu))));
            *lines = face.menu;
        }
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
