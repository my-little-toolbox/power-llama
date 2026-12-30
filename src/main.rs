// No console next to the window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use power_llama::audio::stream::is_address;

const HELP: &str = "\
Usage: power-llama [FILE|ADDRESS]...

Plays audio files, folders, playlists (M3U, PLS) and Internet addresses, or loads a Winamp skin (.wsz).

  -h, --help     Show this help
  -V, --version  Show the version";

fn main() -> ExitCode {
    let mut files = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            Some("-V" | "--version") => {
                println!("power-llama {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            Some(option) if option.starts_with('-') => {
                eprintln!("Unknown option: {option}\n\n{HELP}");
                return ExitCode::FAILURE;
            }
            _ if is_address(Path::new(&arg)) => files.push(PathBuf::from(arg)),
            // Absolute: the playlist outlives the current folder.
            _ => files.push(std::path::absolute(&arg).unwrap_or(PathBuf::from(arg))),
        }
    }
    match power_llama::app::run(files) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("power-llama: {e}");
            ExitCode::FAILURE
        }
    }
}
