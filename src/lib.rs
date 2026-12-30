//! Power Llama: an audio player that works like Winamp and loads its classic skins.

pub mod app;
pub mod audio;
pub mod config;
#[cfg(target_os = "linux")]
pub mod desktop;
pub mod i18n;
pub mod playlist;
pub mod render;
pub mod skin;
pub mod update;
pub mod visualizer;
