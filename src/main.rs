// No console next to the window on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;
use std::process::ExitCode;

use power_llama::config::Folders;
use power_llama::instance::{ADD, Instance, OPTIONS, Request, Start};
use power_llama::is_address;
use power_llama::link::{is_link, opened};
use power_llama::update::install::just_restarted;

const HELP: &str = "\
Usage: power-llama [OPTION]... [FILE|ADDRESS]...

Plays audio files, folders, playlists (M3U, PLS) and Internet addresses, or loads a Winamp skin (.wsz)
or a theme of the modern view (.poncho). A plugin (.llama) is installed, and so is what a power-llama:// link gives.
When the player is already open, it receives them, and the options too.

      --add         Add the files to the playlist, instead of replacing it
      --play        Play, or go on
      --pause       Pause
      --play-pause  Pause, or go on
      --stop        Stop
      --next        Play the next file
      --previous    Play the previous file
  -h, --help        Show this help
  -V, --version     Show the version";

fn main() -> ExitCode {
    let restarted = just_restarted();
    let mut request = Request::default();
    for arg in std::env::args_os().skip(1).map(opened) {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            Some("-V" | "--version") => {
                println!("power-llama {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            Some(ADD) => request.add = true,
            Some(option) if let Some((_, action)) = OPTIONS.iter().find(|(o, _)| *o == option) => {
                request.actions.push(*action);
            }
            Some(option) if option.starts_with('-') => {
                eprintln!("Unknown option: {option}\n\n{HELP}");
                return ExitCode::FAILURE;
            }
            _ if is_address(Path::new(&arg)) || is_link(&arg) => request.files.push(arg),
            // Absolute: the playlist outlives the current folder.
            _ => {
                let path = std::path::absolute(&arg).map(|path| path.into_os_string());
                request.files.push(path.unwrap_or(arg));
            }
        }
    }
    let folder = Folders::new().instance();
    if request.needs_a_player() && !Instance::exists(&folder) {
        eprintln!("The player is not open.");
        return ExitCode::FAILURE;
    }
    let instance = match Instance::start(&folder, &request, restarted) {
        Start::First(instance) => instance,
        Start::Given => return ExitCode::SUCCESS,
    };
    match power_llama::app::run(request, instance) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("power-llama: {e}");
            ExitCode::FAILURE
        }
    }
}
