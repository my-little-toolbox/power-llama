//! The parts of the window that receive the mouse: elsewhere, clicks go to what is behind.
//!
//! No toolkit does this, so each system is asked directly. It happens only when the shape changes:
//! nothing is kept open for it.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle as _};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

use super::{App, Panel};
use crate::skin::canvas::Rect;

/// A window as the system knows it.
#[derive(Clone, Copy)]
pub struct Handles {
    pub window: RawWindowHandle,
    display: RawDisplayHandle,
}

/// Whether programs cannot choose where their windows are.
pub fn system_places(display: &impl HasDisplayHandle) -> bool {
    let display = display.display_handle().map(|display| display.as_raw());
    matches!(display, Ok(RawDisplayHandle::Wayland(_)))
}

impl Handles {
    pub fn of(frame: &eframe::Frame) -> Option<Self> {
        Some(Self {
            window: frame.window_handle().ok()?.as_raw(),
            display: frame.display_handle().ok()?.as_raw(),
        })
    }

    /// Another window of this program, by its title: eframe only gives the main one.
    pub fn find(self, title: &str) -> Option<Self> {
        let window = find(self.window, title)?;
        Some(Self { window, ..self })
    }

    /// The window stays above its owner, and out of the taskbar.
    pub fn set_owner(self, owner: Self) {
        _ = set_owner(self.window, owner.window);
    }

    /// The main window, that the frame has too. Nothing on Wayland, which leaves this to the user.
    pub fn set_in_taskbar(self, frame: &eframe::Frame, shown: bool) {
        #[cfg(target_os = "linux")]
        if let Some(window) = x11_id(self.window) {
            _ = set_in_taskbar(window, shown);
        }
        #[cfg(windows)]
        if let Some(window) = frame.winit_window() {
            use winit::platform::windows::WindowExtWindows as _;
            window.set_skip_taskbar(!shown);
        }
        // The whole program, there.
        #[cfg(target_os = "macos")]
        if let Some(thread) = objc2::MainThreadMarker::new() {
            use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy as Policy};
            NSApplication::sharedApplication(thread).setActivationPolicy(if shown {
                Policy::Regular
            } else {
                Policy::Accessory
            });
        }
        #[cfg(not(windows))]
        let _ = frame;
    }

    /// Puts a new window of this program, that is always on top, before the others that are too.
    /// `false`: the system is still placing it, and should be asked again.
    pub fn bring_to_front(self, title: &str) -> bool {
        // A window may not be known yet, or already be closed.
        bring_to_front(self.window, title).unwrap_or(false)
    }
}

impl App {
    /// `None`: the whole window. Nothing for a hidden one.
    pub(super) fn visible_parts(&self, panels: &[(Panel, Rect)]) -> Option<Vec<Rect>> {
        let width = panels.iter().map(|(_, place)| place.w).max();
        let Some(width) = width else {
            return Some(Vec::new());
        };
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
pub fn set(handles: Handles, rects: Option<&[Rect]>, density: f32) {
    // Without it, the transparent parts only keep the clicks.
    _ = set_for(handles.window, handles.display, rects, density);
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
pub fn x11_id(window: RawWindowHandle) -> Option<u32> {
    match window {
        RawWindowHandle::Xlib(window) => Some(window.window as u32),
        RawWindowHandle::Xcb(window) => Some(window.window.get()),
        // Wayland does not tell programs about their windows.
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn find(main: RawWindowHandle, title: &str) -> Option<RawWindowHandle> {
    let id = x11_find(x11_id(main)?, title).ok()??;
    let window = raw_window_handle::XcbWindowHandle::new(id.try_into().ok()?);
    Some(RawWindowHandle::Xcb(window))
}

/// Among the windows that the window manager knows.
#[cfg(target_os = "linux")]
fn x11_find(main: u32, title: &str) -> Result<Option<u32>, Box<dyn std::error::Error>> {
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

    let (connection, _) = x11rb::connect(None)?;
    let atom = |name: &str| -> Result<u32, Box<dyn std::error::Error>> {
        Ok(connection
            .intern_atom(false, name.as_bytes())?
            .reply()?
            .atom)
    };
    let read = |window, name| -> Result<_, Box<dyn std::error::Error>> {
        let any = AtomEnum::ANY;
        let property = connection.get_property(false, window, name, any, 0, 4096)?;
        Ok(property.reply()?)
    };
    let (pid, name) = (atom("_NET_WM_PID")?, atom("_NET_WM_NAME")?);
    let root = connection.get_geometry(main)?.reply()?.root;
    let windows = read(root, atom("_NET_CLIENT_LIST")?)?;
    let ours = read(main, pid)?.value;
    for window in windows.value32().into_iter().flatten() {
        // One may close meanwhile.
        let is_ours = read(window, pid).is_ok_and(|found| found.value == ours);
        if is_ours && read(window, name).is_ok_and(|found| found.value == title.as_bytes()) {
            return Ok(Some(window));
        }
    }
    Ok(None)
}

#[cfg(target_os = "linux")]
fn set_owner(
    window: RawWindowHandle,
    owner: RawWindowHandle,
) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::protocol::xproto::{AtomEnum, PropMode};
    use x11rb::wrapper::ConnectionExt as _;

    let Some((window, owner)) = x11_id(window).zip(x11_id(owner)) else {
        return Ok(());
    };
    let (connection, _) = x11rb::connect(None)?;
    let (property, kind) = (AtomEnum::WM_TRANSIENT_FOR, AtomEnum::WINDOW);
    connection
        .change_property32(PropMode::REPLACE, window, property, kind, &[owner])?
        .check()?;

    // Some taskbars, such as that of Xfce, still show a window that has an owner.
    set_in_taskbar(window, false)
}

/// The state of a window belongs to the window manager, which is asked to change it.
#[cfg(target_os = "linux")]
fn set_in_taskbar(window: u32, shown: bool) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask};

    let (connection, _) = x11rb::connect(None)?;
    let atom = |name: &str| connection.intern_atom(false, name.as_bytes());
    let (state, skip) = (atom("_NET_WM_STATE")?, atom("_NET_WM_STATE_SKIP_TASKBAR")?);
    let (add, from_program) = (u32::from(!shown), 1);
    let data = [add, skip.reply()?.atom, 0, from_program, 0];
    let message = ClientMessageEvent::new(32, window, state.reply()?.atom, data);
    let root = connection.get_geometry(window)?.reply()?.root;
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    connection.send_event(false, root, mask, message)?.check()?;
    connection.flush()?;
    Ok(())
}

/// X11 opens a window first, and only then puts it on top: some window managers, such as that of Xfce,
/// place it below those that already are. Once its state says that it is on top, this is done, and it
/// can be raised.
#[cfg(target_os = "linux")]
fn bring_to_front(main: RawWindowHandle, title: &str) -> Result<bool, Box<dyn std::error::Error>> {
    use x11rb::protocol::xproto::{AtomEnum, ConfigureWindowAux, ConnectionExt as _, StackMode};

    let Some(main) = x11_id(main) else {
        return Ok(true);
    };
    let Some(window) = x11_find(main, title)? else {
        return Ok(false);
    };
    let (connection, _) = x11rb::connect(None)?;
    let atom = |name: &str| connection.intern_atom(false, name.as_bytes());
    let (state, above) = (atom("_NET_WM_STATE")?, atom("_NET_WM_STATE_ABOVE")?);
    let (state, above) = (state.reply()?.atom, above.reply()?.atom);
    let states = connection
        .get_property(false, window, state, AtomEnum::ATOM, 0, 64)?
        .reply()?;
    if !states.value32().into_iter().flatten().any(|at| at == above) {
        return Ok(false);
    }
    let front = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
    connection.configure_window(window, &front)?.check()?;
    Ok(true)
}

/// The others open a window where it stays.
#[cfg(not(target_os = "linux"))]
fn bring_to_front(_: RawWindowHandle, _: &str) -> Result<bool, Box<dyn std::error::Error>> {
    Ok(true)
}

#[cfg(target_os = "linux")]
fn x11(window: u32, rects: Option<&[Rect]>) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
    use x11rb::protocol::xproto::{ClipOrdering, Rectangle};

    let (connection, _) = x11rb::connect(None)?;
    // Without a compositor, a transparent window is black: a hidden one is cut too. A pixel stays, or
    // the system would say that the window is covered, and eframe would no longer draw it.
    if rects.is_some_and(<[Rect]>::is_empty) {
        let pixel = Rectangle {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        };
        let order = ClipOrdering::UNSORTED;
        connection
            .shape_rectangles(SO::SET, SK::BOUNDING, order, window, 0, 0, &[pixel])?
            .check()?;
    } else {
        connection
            .shape_mask(SO::SET, SK::BOUNDING, window, 0, 0, x11rb::NONE)?
            .check()?;
    }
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

#[cfg(windows)]
fn find(_: RawWindowHandle, title: &str) -> Option<RawWindowHandle> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetWindowTextW};
    use windows_sys::core::BOOL;

    struct Search {
        title: Vec<u16>,
        found: HWND,
    }

    unsafe extern "system" fn check(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` is the one below, which lives until the end of the enumeration.
        let search = unsafe { &mut *(search as *mut Search) };
        let mut text = [0; 256];
        // SAFETY: the length is that of the buffer.
        let length = unsafe { GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32) };
        if text[..length.max(0) as usize] == search.title[..] {
            search.found = window;
        }
        BOOL::from(search.found.is_null())
    }

    let mut search = Search {
        title: title.encode_utf16().collect(),
        found: std::ptr::null_mut(),
    };
    // SAFETY: all the windows of the program are made by this thread, that of the event loop.
    unsafe {
        EnumThreadWindows(GetCurrentThreadId(), Some(check), &raw mut search as LPARAM);
    }
    let window = std::num::NonZeroIsize::new(search.found as isize)?;
    Some(raw_window_handle::Win32WindowHandle::new(window).into())
}

#[cfg(windows)]
fn set_owner(
    window: RawWindowHandle,
    owner: RawWindowHandle,
) -> Result<(), Box<dyn std::error::Error>> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GWLP_HWNDPARENT, SetWindowLongPtrW};

    if let (RawWindowHandle::Win32(window), RawWindowHandle::Win32(owner)) = (window, owner) {
        // SAFETY: both windows are open.
        unsafe { SetWindowLongPtrW(window.hwnd.get() as _, GWLP_HWNDPARENT, owner.hwnd.get()) };
    }
    Ok(())
}

/// Nothing to do with it there: macOS cuts nothing (see `set_for`), and gathers the windows of a
/// program by itself.
#[cfg(not(any(target_os = "linux", windows)))]
fn find(_: RawWindowHandle, _: &str) -> Option<RawWindowHandle> {
    None
}

#[cfg(not(any(target_os = "linux", windows)))]
fn set_owner(_: RawWindowHandle, _: RawWindowHandle) -> Result<(), Box<dyn std::error::Error>> {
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
