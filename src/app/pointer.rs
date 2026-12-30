//! Where the mouse is on the desktop, and whether its main button is down.
//!
//! egui only tells where it is in a window, which is not enough to move this window: what it says is
//! already late when the window has moved. It also misses a button released out of the window, which
//! may stick away from the mouse. Each system is asked directly.
//!
//! Places on the desktop are in pixels of the screen, but on macOS, which counts in points.

use eframe::egui::{self, Pos2};
use raw_window_handle::RawWindowHandle;

/// Units of the desktop for a point of egui.
pub fn unit(ctx: &egui::Context) -> f32 {
    if cfg!(target_os = "macos") {
        1.0
    } else {
        ctx.pixels_per_point()
    }
}

#[cfg(target_os = "linux")]
pub struct Pointer {
    connection: x11rb::rust_connection::RustConnection,
    root: u32,
}

#[cfg(target_os = "linux")]
impl Pointer {
    /// `None` on Wayland, where programs know neither that nor where their windows are.
    pub fn new(window: RawWindowHandle) -> Option<Self> {
        use x11rb::protocol::xproto::ConnectionExt as _;

        let window = super::shape::x11_id(window)?;
        let (connection, _) = x11rb::connect(None).ok()?;
        let root = connection.get_geometry(window).ok()?.reply().ok()?.root;
        Some(Self { connection, root })
    }

    pub fn state(&self) -> Option<(Pos2, bool)> {
        use x11rb::protocol::xproto::{ConnectionExt as _, KeyButMask};

        let found = self
            .connection
            .query_pointer(self.root)
            .ok()?
            .reply()
            .ok()?;
        let at = Pos2::new(found.root_x.into(), found.root_y.into());
        Some((at, found.mask.contains(KeyButMask::BUTTON1)))
    }
}

#[cfg(not(target_os = "linux"))]
pub struct Pointer;

#[cfg(windows)]
impl Pointer {
    pub fn new(_: RawWindowHandle) -> Option<Self> {
        Some(Self)
    }

    pub fn state(&self) -> Option<(Pos2, bool)> {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetCursorPos, GetSystemMetrics, SM_SWAPBUTTON,
        };

        let mut at = POINT { x: 0, y: 0 };
        // SAFETY: it only writes the point.
        let found = unsafe { GetCursorPos(&raw mut at) } != 0;
        // SAFETY: both only read. The buttons are those of the mouse, before the system swaps them.
        let down = unsafe {
            let swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
            let button = if swapped { VK_RBUTTON } else { VK_LBUTTON };
            GetAsyncKeyState(button.into()) < 0
        };
        found.then_some((Pos2::new(at.x as f32, at.y as f32), down))
    }
}

#[cfg(target_os = "macos")]
impl Pointer {
    pub fn new(_: RawWindowHandle) -> Option<Self> {
        Some(Self)
    }

    pub fn state(&self) -> Option<(Pos2, bool)> {
        use std::ffi::c_void;

        #[repr(C)]
        struct Point {
            x: f64,
            y: f64,
        }

        #[link(name = "ApplicationServices", kind = "framework")]
        unsafe extern "C" {
            fn CGEventCreate(source: *const c_void) -> *const c_void;
            fn CGEventGetLocation(event: *const c_void) -> Point;
            fn CGEventSourceButtonState(source: i32, button: u32) -> bool;
            fn CFRelease(object: *const c_void);
        }

        // SAFETY: a source is optional, and the event is released once, after its last use.
        unsafe {
            let event = CGEventCreate(std::ptr::null());
            if event.is_null() {
                return None;
            }
            let at = CGEventGetLocation(event);
            CFRelease(event);
            // The left button, for the whole session.
            let down = CGEventSourceButtonState(0, 0);
            Some((Pos2::new(at.x as f32, at.y as f32), down))
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
impl Pointer {
    pub fn new(_: RawWindowHandle) -> Option<Self> {
        None
    }

    pub fn state(&self) -> Option<(Pos2, bool)> {
        None
    }
}
