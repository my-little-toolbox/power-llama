// No console next to the window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "\
Usage: power-llama [FILE]...

Plays audio files, folders and playlists (M3U, PLS), or loads a Winamp skin (.wsz).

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
