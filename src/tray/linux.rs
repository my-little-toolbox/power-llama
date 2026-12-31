//! The icon of Linux desktops, on D-Bus:
//! <https://www.freedesktop.org/wiki/Specifications/StatusNotifierItem>.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use ksni::blocking::TrayMethods as _;
use ksni::menu::StandardItem;
use ksni::{MenuItem, OfflineReason, Orientation, ToolTip};

use super::{Face, Line, Shared, Status, pixels};
use crate::instance::Action;
use crate::media::Order;

/// For screens of all densities.
const SIZES: [u32; 3] = [22, 32, 64];
/// For each step of the wheel.
const VOLUME: f32 = 0.04;

/// A thread of its own: the player never waits for the desktop. It ends with this.
pub struct Icon(Sender<Face>);

impl Icon {
    pub fn new(
        face: Face,
        status: Arc<Shared>,
        send: impl Fn(Option<Order>) + Send + Sync + 'static,
    ) -> Self {
        let (sender, faces) = channel();
        let item = Item {
            face,
            status,
            send: Box::new(send),
            icons: SIZES.map(picture).into(),
        };
        std::thread::spawn(move || serve(item, &faces));
        Self(sender)
    }

    pub fn show(&self, face: Face) {
        let _ = self.0.send(face);
    }
}

fn serve(item: Item, faces: &Receiver<Face>) {
    // The desktop may start after this program.
    let status = item.status.clone();
    let Ok(handle) = item.assume_sni_available(true).spawn() else {
        // No D-Bus.
        return status.set(Status::Absent);
    };
    // Unless it was told meanwhile that there is no place for it.
    status.first(Status::Shown);
    handle.update(|item| (item.send)(None));
    while let Ok(face) = faces.recv() {
        handle.update(|item| item.face = face);
    }
    handle.shutdown().wait();
}

/// These want ARGB.
fn picture(size: u32) -> ksni::Icon {
    let mut data = pixels(size);
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.rotate_right(1);
    }
    let size = size as i32;
    ksni::Icon {
        width: size,
        height: size,
        data,
    }
}

struct Item {
    face: Face,
    status: Arc<Shared>,
    send: Box<dyn Fn(Option<Order>) + Send + Sync>,
    icons: Vec<ksni::Icon>,
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        "power-llama".to_owned()
    }

    fn title(&self) -> String {
        "Power Llama".to_owned()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icons.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            // The other text is read as HTML.
            title: self.face.tip.clone(),
            ..ToolTip::default()
        }
    }

    fn activate(&mut self, _: i32, _: i32) {
        (self.send)(Some(Order::ShowOrHide));
    }

    fn secondary_activate(&mut self, _: i32, _: i32) {
        (self.send)(Some(Order::Act(Action::PlayPause)));
    }

    fn scroll(&mut self, delta: i32, orientation: Orientation) {
        if orientation == Orientation::Vertical {
            // Up is negative, as on a page.
            let steps = -delta.signum() as f32;
            (self.send)(Some(Order::VolumeBy(steps * VOLUME)));
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let line = |line: &Line| match line.clone() {
            Line::Separator => MenuItem::Separator,
            Line::Title(text) => StandardItem {
                label: escaped(&text),
                enabled: false,
                ..StandardItem::default()
            }
            .into(),
            Line::Action(text, order) => StandardItem {
                label: escaped(&text),
                activate: Box::new(move |item: &mut Self| (item.send)(Some(order.clone()))),
                ..StandardItem::default()
            }
            .into(),
        };
        self.face.menu.iter().map(line).collect()
    }

    fn watcher_online(&self) {
        self.status.set(Status::Shown);
        (self.send)(None);
    }

    fn watcher_offline(&self, _: OfflineReason) -> bool {
        self.status.set(Status::Absent);
        (self.send)(None);
        // It may come back.
        true
    }
}

/// An underscore marks the key of a line.
fn escaped(text: &str) -> String {
    text.replace('_', "__")
}
