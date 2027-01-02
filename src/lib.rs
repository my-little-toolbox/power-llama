//! Power Llama: an audio player that loads classic Winamp skins.
//!
//! Only what `main.rs`, `tests/` and `examples/` use is public: the compiler finds what nothing uses in the rest.

pub mod app;
pub(crate) mod audio;
pub mod config;
pub(crate) mod desktop;
pub(crate) mod i18n;
pub mod instance;
pub mod link;
pub(crate) mod media;
pub(crate) mod pictures;
pub(crate) mod playlist;
pub(crate) mod plugins;
pub mod render;
pub(crate) mod shortcuts;
pub mod skin;
pub(crate) mod sources;
pub(crate) mod theme;
pub(crate) mod translations;
pub(crate) mod tray;
pub mod update;
pub mod visualizer;
pub(crate) mod visuals;

pub use audio::stream::is_address;
