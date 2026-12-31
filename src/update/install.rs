//! Replaces the program with a newer version.
//!
//! The package is received and checked in memory, written next to the program, then takes its
//! place by a renaming: an error leaves the program as it was. The running one goes on until it
//! is restarted.

use std::fs;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use sha2::{Digest as _, Sha256};

use super::Error;
use super::release::Package;
use crate::instance::Request;

/// The file to replace. `None`: built from the sources, or installed by something else, which
/// takes care of the updates.
#[cfg(target_os = "linux")]
pub fn program() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from);
    let exe = std::env::current_exe().ok()?;
    running_appimage(&exe, var("APPIMAGE"), var("APPDIR"))
}

/// Variables are inherited: those of another AppImage, which started this program, do not count.
#[cfg(target_os = "linux")]
fn running_appimage(
    exe: &Path,
    appimage: Option<PathBuf>,
    appdir: Option<PathBuf>,
) -> Option<PathBuf> {
    exe.starts_with(appdir?).then_some(appimage?)
}

/// On the other systems, the program itself, when it was built to be published.
#[cfg(not(target_os = "linux"))]
pub fn program() -> Option<PathBuf> {
    option_env!("POWER_LLAMA_RELEASE")?;
    std::env::current_exe().ok()
}

/// Name of the file of a release for this system, as given by the packaging scripts.
pub fn package_name(version: &str) -> String {
    let extension = match std::env::consts::OS {
        "linux" => ".AppImage",
        "windows" => ".exe",
        _ => "",
    };
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    format!("power-llama-{version}-{os}-{arch}{extension}")
}

pub fn install(
    program: &Path,
    package: &Package,
    from: impl Read,
    progress: impl Fn(u8),
) -> Result<(), Error> {
    let bytes = receive(from, package.size, progress)?;
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if bytes.len() as u64 != package.size || digest != package.sha256 {
        return Err(Error::Damaged);
    }
    let mut name = program.file_name().unwrap_or_default().to_owned();
    name.push(format!(".update-{}", std::process::id()));
    let new = program.with_file_name(name);
    let result = write_program(&new, &bytes).and_then(|()| replace(program, &new));
    let _ = fs::remove_file(&new);
    result.map_err(|e| Error::Write(format!("{} ({e})", program.display())))
}

fn receive(mut from: impl Read, size: u64, progress: impl Fn(u8)) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let count = from
            .read(&mut buffer)
            .map_err(|e| Error::Network(e.to_string()))?;
        if count == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&buffer[..count]);
        progress((bytes.len() as u64 * 100 / size.max(1)).min(100) as u8);
    }
}

fn write_program(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        file.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    // On the disk before it takes the place of the program.
    file.sync_all()
}

#[cfg(target_os = "linux")]
fn replace(program: &Path, new: &Path) -> std::io::Result<()> {
    fs::rename(new, program)
}

/// Windows refuses to replace a running program, but lets it be renamed.
#[cfg(not(target_os = "linux"))]
fn replace(_program: &Path, new: &Path) -> std::io::Result<()> {
    self_replace::self_replace(new)
}

/// Tells the new program that it comes from an update.
const RESTARTED: &str = "POWER_LLAMA_RESTARTED";

/// To ask first when no other thread runs: it forgets the variable, which the programs that this one
/// starts must not see.
pub fn just_restarted() -> bool {
    static FOUND: OnceLock<bool> = OnceLock::new();
    *FOUND.get_or_init(|| {
        let found = std::env::var_os(RESTARTED).is_some();
        // SAFETY: `main` asks before it starts any thread.
        unsafe { std::env::remove_var(RESTARTED) };
        found
    })
}

/// Starts the new version, which is asked the same.
pub fn restart(program: &Path, request: &Request) -> std::io::Result<()> {
    // An AppImage stays mounted as long as a program holds a pipe inherited from it: the new one
    // must not keep the old one.
    let mut command = if cfg!(target_os = "linux") {
        let mut command = Command::new("/bin/sh");
        command.args([
            "-c",
            "exec 3>&- 4>&- 5>&- 6>&- 7>&- 8>&- 9>&-; exec \"$0\" \"$@\"",
        ]);
        command.arg(program);
        command
    } else {
        Command::new(program)
    };
    command.args(request.arguments()).env(RESTARTED, "1");
    command.spawn().map(drop)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn package(bytes: &[u8]) -> Package {
        let digest = Sha256::digest(bytes);
        Package {
            url: String::new(),
            sha256: digest.iter().map(|byte| format!("{byte:02x}")).collect(),
            size: bytes.len() as u64,
        }
    }

    #[test]
    fn only_replaces_with_the_right_file() {
        let folder = std::env::temp_dir().join(format!("power-llama-up-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("p.AppImage");
        fs::write(&program, "old").unwrap();

        let result = install(&program, &package(b"new"), &b"bad"[..], |_| ());
        assert_eq!(result, Err(Error::Damaged));
        assert_eq!(fs::read(&program).unwrap(), b"old");

        install(&program, &package(b"new"), &b"new"[..], |_| ()).unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"new");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn knows_its_own_appimage() {
        let find = |exe: &str| {
            running_appimage(
                Path::new(exe),
                Some("/a.AppImage".into()),
                Some("/tmp/m".into()),
            )
        };
        assert_eq!(find("/tmp/m/usr/bin/x"), Some("/a.AppImage".into()));
        assert_eq!(find("/home/me/target/x"), None);
        assert_eq!(running_appimage(Path::new("/x"), None, None), None);
    }
}
