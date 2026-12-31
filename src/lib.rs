//! Power Llama: an audio player that loads classic Winamp skins.

pub mod app;
pub mod audio;
pub mod config;
#[cfg(target_os = "linux")]
pub mod desktop;
pub mod i18n;
pub mod instance;
pub mod media;
pub mod playlist;
pub mod radios;
pub mod render;
pub mod skin;
pub mod update;
pub mod visualizer;
pub mod visuals;
