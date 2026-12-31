//! Tells the desktop which files this program opens.
//!
//! On macOS, it is the application itself that says it (`Info.plist`).

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::register;
#[cfg(windows)]
pub use windows::register;

#[cfg(not(any(target_os = "linux", windows)))]
pub fn register(_: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}
