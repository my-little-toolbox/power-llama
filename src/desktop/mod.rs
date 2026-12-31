//! Tells the desktop which files this program opens.
//!
//! It is told again when plugins that play other files come or go. On macOS, the application itself would say it
//! (`Info.plist`), which cannot change.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::register;
#[cfg(windows)]
pub use windows::register;

#[cfg(not(any(target_os = "linux", windows)))]
pub fn register(_: &std::path::Path, _: &crate::plugins::Files) -> std::io::Result<()> {
    Ok(())
}
