//! Tells the desktop which files this program opens.
//!
//! It is told again when plugins that play other files come or go. On macOS, the application itself says it
//! (`Info.plist`), which cannot change: not the files that plugins play.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::register;
#[cfg(target_os = "macos")]
pub use macos::{listen, on_open, take_opened};
#[cfg(windows)]
pub use windows::register;

#[cfg(not(any(target_os = "linux", windows)))]
pub fn register(_: &std::path::Path, _: &crate::plugins::Files) -> std::io::Result<()> {
    Ok(())
}

// Elsewhere, what is opened comes on the command line.

#[cfg(not(target_os = "macos"))]
pub fn listen() {}

#[cfg(not(target_os = "macos"))]
pub fn on_open(_: impl Fn() + Send + Sync + 'static) {}

#[cfg(not(target_os = "macos"))]
pub fn take_opened() -> Vec<std::ffi::OsString> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_application_for_macos_opens_the_same_files() {
        let text = include_str!("../../packaging/macos/Info.plist");
        let files = crate::audio::EXTENSIONS.iter();
        let files = files.chain(&crate::playlist::formats::EXTENSIONS);
        for name in files.chain(&[
            "wsz",
            crate::plugins::package::EXTENSION,
            crate::theme::package::EXTENSION,
            crate::link::SCHEME,
        ]) {
            assert!(text.contains(&format!("<string>{name}</string>")), "{name}");
        }
        let (_, schemes) = text.split_once("CFBundleURLSchemes").unwrap();
        let (schemes, _) = schemes.split_once("</array>").unwrap();
        assert!(schemes.contains(crate::link::SCHEME));
    }
}
