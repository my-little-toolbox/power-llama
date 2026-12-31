//! Replaces the program with a newer version.
//!
//! The package is received and checked in memory, written next to the program, then takes its
//! place by a renaming: an error leaves the program as it was. The running one goes on until it
//! is restarted.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use sha2::{Digest as _, Sha256};

use super::Error;
use super::files;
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
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn program() -> Option<PathBuf> {
    option_env!("POWER_LLAMA_RELEASE")?;
    std::env::current_exe().ok()
}

/// On macOS, the whole application: its signature covers all its files.
#[cfg(target_os = "macos")]
pub fn program() -> Option<PathBuf> {
    option_env!("POWER_LLAMA_RELEASE")?;
    running_bundle(&std::env::current_exe().ok()?)
}

/// Until it is moved, macOS runs a downloaded application from a copy that cannot be written.
#[cfg(any(target_os = "macos", all(test, unix)))]
fn running_bundle(exe: &Path) -> Option<PathBuf> {
    let bundle = exe.ancestors().nth(3)?;
    let is_copy = exe.iter().any(|folder| folder == "AppTranslocation");
    (exe.strip_prefix(bundle).ok()? == Path::new(IN_BUNDLE)
        && bundle.extension()? == "app"
        && !is_copy)
        .then(|| bundle.to_owned())
}

/// The program in an application of macOS.
const IN_BUNDLE: &str = "Contents/MacOS/power-llama";

/// Name of the file of a release for this system, as given by the packaging scripts.
pub fn package_name(version: &str) -> String {
    let extension = match std::env::consts::OS {
        "linux" => ".AppImage",
        "windows" => ".exe",
        "macos" => ".zip",
        _ => "",
    };
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    format!("power-llama-{version}-{os}-{arch}{extension}")
}

/// In hexadecimal.
pub fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn install(
    program: &Path,
    package: &Package,
    from: impl Read,
    progress: impl Fn(u8),
) -> Result<(), Error> {
    let bytes = receive(from, package.size, progress)?;
    if !files::is_right(&bytes, package.size, &package.sha256) {
        return Err(Error::Damaged);
    }
    let mut name = program.file_name().unwrap_or_default().to_owned();
    name.push(format!(".update-{}", std::process::id()));
    let new = program.with_file_name(name);
    put(program, &new, &bytes).map_err(|e| Error::Write(format!("{} ({e})", program.display())))
}

/// Writes the package at `new`, which it leaves free again, and puts it in the place of `program`.
#[cfg(not(target_os = "macos"))]
fn put(program: &Path, new: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let result = write_program(new, bytes).and_then(|()| replace(program, new));
    let _ = fs::remove_file(new);
    result
}

#[cfg(target_os = "macos")]
fn put(program: &Path, new: &Path, bytes: &[u8]) -> std::io::Result<()> {
    put_bundle(program, new, bytes)
}

/// The same with an application of macOS: a folder, in a .zip file.
#[cfg(any(target_os = "macos", all(test, unix)))]
fn put_bundle(program: &Path, new: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let result = (|| {
        fs::create_dir(new)?;
        zip::ZipArchive::new(std::io::Cursor::new(bytes))?.extract(new)?;
        let found = fs::read_dir(new)?
            .filter_map(|entry| Some(entry.ok()?.path()))
            .find(|path| path.join(IN_BUNDLE).is_file())
            .ok_or_else(|| std::io::Error::other("no application in the package"))?;
        // A folder cannot take the place of another one: the old one leaves first.
        let old = new.join("old");
        fs::rename(program, &old)?;
        fs::rename(&found, program).inspect_err(|_| {
            let _ = fs::rename(&old, program);
        })
    })();
    // The running program does not need its files anymore: they are in memory, or still open. If the
    // old one could not come back, it is only there.
    if program.exists() {
        let _ = fs::remove_dir_all(new);
    }
    result
}

pub(super) fn receive(
    mut from: impl Read,
    size: u64,
    progress: impl Fn(u8),
) -> Result<Vec<u8>, Error> {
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

#[cfg(not(target_os = "macos"))]
fn write_program(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;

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
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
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
    } else if cfg!(target_os = "macos") {
        Command::new(program.join(IN_BUNDLE))
    } else {
        Command::new(program)
    };
    command.args(request.arguments()).env(RESTARTED, "1");
    command.spawn().map(drop)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    fn package(bytes: &[u8]) -> Package {
        let digest = Sha256::digest(bytes);
        Package {
            url: String::new(),
            sha256: digest.iter().map(|byte| format!("{byte:02x}")).collect(),
            size: bytes.len() as u64,
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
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
    fn replaces_an_application_of_macos() {
        use std::io::Write as _;
        use std::os::unix::fs::PermissionsExt as _;

        let folder = std::env::temp_dir().join(format!("power-llama-app-{}", std::process::id()));
        // Renamed by its user: it keeps this name.
        let program = folder.join("My Llama.app");
        let exe = program.join(IN_BUNDLE);
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, "old").unwrap();
        fs::write(program.join("Contents/gone"), "").unwrap();
        let new = folder.join("new");
        let package = |name: &str| {
            let mut file = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            let options = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
            file.start_file(name, options).unwrap();
            file.write_all(b"new").unwrap();
            file.finish().unwrap().into_inner()
        };

        for wrong in [b"no archive".to_vec(), package("Power Llama.app/other")] {
            assert!(put_bundle(&program, &new, &wrong).is_err());
            assert_eq!(fs::read(&exe).unwrap(), b"old");
        }

        let right = package(&format!("Power Llama.app/{IN_BUNDLE}"));
        put_bundle(&program, &new, &right).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert!(!program.join("Contents/gone").exists());
        assert_eq!(
            fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn knows_its_own_application() {
        let find = |exe: &str| running_bundle(Path::new(exe));
        let app = "/Applications/Power Llama.app";
        assert_eq!(find(&format!("{app}/{IN_BUNDLE}")), Some(app.into()));
        assert_eq!(find("/home/me/target/release/power-llama"), None);
        let copy = "/private/var/folders/a/T/AppTranslocation/b/d/Power Llama.app";
        assert_eq!(find(&format!("{copy}/{IN_BUNDLE}")), None);
    }

    #[test]
    #[cfg(target_os = "linux")]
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
