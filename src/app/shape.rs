//! The parts of the window that receive the mouse: elsewhere, clicks go to what is behind.
//!
//! No toolkit does this, so each system is asked directly. It happens only when the shape changes:
//! nothing is kept open for it.

use eframe::egui;
use raw_window_handle::{HasDisplayHandle as _, HasWindowHandle as _};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

use super::view::Scale;
use super::{App, Panel};
use crate::skin::canvas::Rect;

/// What decides of the shape, with the skin.
pub type Key = (Vec<(Panel, Rect)>, Scale);

impl App {
    pub(super) fn update_shape(
        &mut self,
        ctx: &egui::Context,
        frame: &eframe::Frame,
        scale: Scale,
    ) {
        let key = (self.panels(), scale);
        if self.shape.as_ref() == Some(&key) {
            return;
        }
        let zoom = (scale.points() * ctx.pixels_per_point()).round() as i32;
        let rects = self.visible_parts(&key.0).map(|rects| {
            let zoomed = |r: Rect| Rect::new(r.x * zoom, r.y * zoom, r.w * zoom, r.h * zoom);
            rects.into_iter().map(zoomed).collect::<Vec<_>>()
        });
        set(frame, rects.as_deref(), ctx.pixels_per_point());
        self.shape = Some(key);
    }

    /// `None`: the whole window.
    fn visible_parts(&self, panels: &[(Panel, Rect)]) -> Option<Vec<Rect>> {
        let width = panels.iter().map(|(_, place)| place.w).max()?;
        let mut rects = Vec::new();
        for (panel, place) in panels {
            let regions = &self.skin.regions;
            let region = match panel {
                Panel::Main if self.config.main_shade => Some(&regions.main_shade),
                Panel::Main => Some(&regions.main),
                Panel::Equalizer if self.config.equalizer.shade => Some(&regions.equalizer_shade),
                Panel::Equalizer => Some(&regions.equalizer),
                Panel::Playlist => None,
            };
            let whole = || vec![Rect::new(0, 0, place.w, place.h)];
            let parts = region.map_or_else(whole, |region| region.rects(place.w, place.h));
            let moved = |r: Rect| Rect::new(place.x + r.x, place.y + r.y, r.w, r.h);
            rects.extend(parts.into_iter().map(moved));
        }
        let whole = rects.len() == panels.len() && rects.iter().all(|rect| rect.w == width);
        (!whole).then_some(rects)
    }
}

/// `rects`: in pixels of the screen.
fn set(frame: &eframe::Frame, rects: Option<&[Rect]>, density: f32) {
    let handles = frame.window_handle().ok().zip(frame.display_handle().ok());
    let Some((window, display)) = handles else {
        return;
    };
    // Without it, the transparent parts only keep the clicks.
    _ = set_for(window.as_raw(), display.as_raw(), rects, density);
}

#[cfg(target_os = "linux")]
fn set_for(
    window: RawWindowHandle,
    display: RawDisplayHandle,
    rects: Option<&[Rect]>,
    density: f32,
) -> Result<(), Box<dyn std::error::Error>> {
    match (window, display) {
        (RawWindowHandle::Xlib(window), _) => x11(window.window as u32, rects),
        (RawWindowHandle::Xcb(window), _) => x11(window.window.get(), rects),
        (RawWindowHandle::Wayland(window), RawDisplayHandle::Wayland(display)) => {
            // SAFETY: eframe borrows both from its window, which outlives this call.
            unsafe { wayland(window, display, rects, density) }
        }
        _ => Ok(()),
    }
}

#[cfg(target_os = "linux")]
fn x11(window: u32, rects: Option<&[Rect]>) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
    use x11rb::protocol::xproto::{ClipOrdering, Rectangle};

    let (connection, _) = x11rb::connect(None)?;
    if let Some(rects) = rects {
        let rects: Vec<_> = rects
            .iter()
            .map(|r| Rectangle {
                x: r.x as i16,
                y: r.y as i16,
                width: r.w as u16,
                height: r.h as u16,
            })
            .collect();
        let order = ClipOrdering::UNSORTED;
        connection
            .shape_rectangles(SO::SET, SK::INPUT, order, window, 0, 0, &rects)?
            .check()?;
    } else {
        connection
            .shape_mask(SO::SET, SK::INPUT, window, 0, 0, x11rb::NONE)?
            .check()?;
    }
    connection.flush()?;
    Ok(())
}

/// The compositor applies it with the next picture of the window.
///
/// # Safety
///
/// Both handles are those of a window that is still open.
#[cfg(target_os = "linux")]
unsafe fn wayland(
    window: raw_window_handle::WaylandWindowHandle,
    display: raw_window_handle::WaylandDisplayHandle,
    rects: Option<&[Rect]>,
    density: f32,
) -> Result<(), Box<dyn std::error::Error>> {
    use wayland_backend::client::{Backend, ObjectId};
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_compositor, wl_region, wl_registry, wl_surface};
    use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};

    struct Nothing;
    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Nothing {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }
    wayland_client::delegate_noop!(Nothing: ignore wl_compositor::WlCompositor);
    wayland_client::delegate_noop!(Nothing: ignore wl_region::WlRegion);

    // SAFETY: the display is open, and the connection made from it is dropped before the end.
    let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
    let connection = Connection::from_backend(backend);
    // SAFETY: the pointer is that of a living surface.
    let id = unsafe {
        ObjectId::from_ptr(
            wl_surface::WlSurface::interface(),
            window.surface.as_ptr().cast(),
        )
    }?;
    let surface = wl_surface::WlSurface::from_id(&connection, id)?;
    let Some(rects) = rects else {
        surface.set_input_region(None);
        return Ok(connection.flush()?);
    };
    let (globals, queue) = registry_queue_init::<Nothing>(&connection)?;
    let handle = queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(&handle, 1..=1, ())?;
    let region = compositor.create_region(&handle, ());
    for r in rects {
        // In points here. Rounded outwards, for no hole between two lines.
        let low = |at: i32| (at as f32 / density).floor() as i32;
        let high = |at: i32| (at as f32 / density).ceil() as i32;
        let (x, y) = (low(r.x), low(r.y));
        region.add(x, y, high(r.x + r.w) - x, high(r.y + r.h) - y);
    }
    surface.set_input_region(Some(&region));
    region.destroy();
    Ok(connection.flush()?)
}

/// Here the shape also cuts what is drawn, which is transparent anyway.
#[cfg(windows)]
fn set_for(
    window: RawWindowHandle,
    _: RawDisplayHandle,
    rects: Option<&[Rect]>,
    _: f32,
) -> Result<(), Box<dyn std::error::Error>> {
    use windows_sys::Win32::Graphics::Gdi::{
        CombineRgn, CreateRectRgn, DeleteObject, RGN_OR, SetWindowRgn,
    };

    let RawWindowHandle::Win32(window) = window else {
        return Ok(());
    };
    // SAFETY: the window is open, and each region is deleted, but the one that the window takes.
    unsafe {
        let mut shape = std::ptr::null_mut();
        if let Some(rects) = rects {
            shape = CreateRectRgn(0, 0, 0, 0);
            for r in rects {
                let part = CreateRectRgn(r.x, r.y, r.x + r.w, r.y + r.h);
                CombineRgn(shape, shape, part, RGN_OR);
                DeleteObject(part);
            }
        }
        if SetWindowRgn(window.hwnd.get() as _, shape, 1) == 0 && !shape.is_null() {
            DeleteObject(shape);
        }
    }
    Ok(())
}

/// macOS already gives the clicks on transparent pixels to the window behind.
#[cfg(not(any(target_os = "linux", windows)))]
fn set_for(
    _: RawWindowHandle,
    _: RawDisplayHandle,
    _: Option<&[Rect]>,
    _: f32,
) -> Result<(), Box<dyn std::error::Error>> {
    Ok(())
}
