//! The icon in the notification area, with its menu.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, target_os = "macos"))]
mod system;

#[cfg(target_os = "linux")]
use linux as system;

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, channel};

use crate::media::Order;

const ICON: &[u8] = include_bytes!("../../assets/power-llama.png");

/// What the icon shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Face {
    /// Next to the pointer.
    pub tip: String,
    pub menu: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// Cannot be chosen.
    Title(String),
    Action(String, Order),
    Separator,
}

/// Whether the icon can be seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Not known yet.
    Waiting,
    Shown,
    /// This desktop has no place for it, now at least.
    Absent,
}

/// `Status`, from another thread.
#[derive(Default)]
struct Shared(AtomicU8);

impl Shared {
    fn set(&self, status: Status) {
        self.0.store(status as u8, Ordering::Relaxed);
    }

    /// Only when nothing is known yet.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn first(&self, status: Status) {
        let (waiting, status) = (Status::Waiting as u8, status as u8);
        let order = Ordering::Relaxed;
        let _ = self.0.compare_exchange(waiting, status, order, order);
    }

    fn get(&self) -> Status {
        let all = [Status::Waiting, Status::Shown, Status::Absent];
        all[usize::from(self.0.load(Ordering::Relaxed))]
    }
}

/// The icon goes away with it.
pub struct Tray {
    orders: Receiver<Order>,
    status: Arc<Shared>,
    face: Face,
    system: system::Icon,
}

impl Tray {
    /// From the thread of the windows. `wake` is called after each order, and when the status changes,
    /// from any thread.
    pub fn new(face: Face, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (sender, orders) = channel();
        let status = Arc::new(Shared::default());
        let send = move |order: Option<Order>| {
            if let Some(order) = order {
                let _ = sender.send(order);
            }
            wake();
        };
        Self {
            orders,
            system: system::Icon::new(face.clone(), status.clone(), send),
            status,
            face,
        }
    }

    pub fn next(&self) -> Option<Order> {
        self.orders.try_recv().ok()
    }

    pub fn status(&self) -> Status {
        self.status.get()
    }

    /// To call often: it only tells what changes.
    pub fn update(&mut self, face: Face) {
        if self.face != face {
            self.face = face.clone();
            self.system.show(face);
        }
    }
}

/// The icon of the program: its pixels, in RGBA.
fn pixels(size: u32) -> Vec<u8> {
    let icon = image::load_from_memory(ICON).expect("the icon of the program");
    let filter = image::imageops::FilterType::CatmullRom;
    icon.resize_exact(size, size, filter)
        .into_rgba8()
        .into_raw()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_has_its_size() {
        let pixels = pixels(32);
        assert_eq!(pixels.len(), 32 * 32 * 4);
        // Neither empty, nor a full square.
        let opaque = pixels.chunks(4).filter(|pixel| pixel[3] > 128).count();
        assert!((200..1024).contains(&opaque), "{opaque}");
    }

    #[test]
    fn the_status_is_kept() {
        let shared = Shared::default();
        assert_eq!(shared.get(), Status::Waiting);
        for status in [Status::Shown, Status::Absent, Status::Waiting] {
            shared.set(status);
            assert_eq!(shared.get(), status);
        }
        shared.first(Status::Absent);
        shared.first(Status::Shown);
        assert_eq!(shared.get(), Status::Absent);
    }
}
