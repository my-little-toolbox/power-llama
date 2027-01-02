//! Offers this program for its files, for this user only: in "Open with", and in the default programs
//! of the settings. Windows lets nobody but the user choose the default one, except for the types that
//! no program opens.

use std::io;
use std::path::Path;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};

use crate::audio::EXTENSIONS;
use crate::link;
use crate::playlist::formats;
use crate::plugins::{Files, package};
use crate::theme;

const CLASSES: &str = r"Software\Classes";
const PROGRAM: &str = r"Software\PowerLlama";
const FILE: &str = "PowerLlama.File";
const SKIN: &str = "PowerLlama.Skin";
const PLUGIN: &str = "PowerLlama.Plugin";
const THEME: &str = "PowerLlama.Theme";
/// Windows finds what opens a link in the class that has the name of its scheme.
const LINK: &str = link::SCHEME;

/// Registers this program, if not already done: only again for a new version, another place, or when plugins that
/// play other files come or go.
pub fn register(program: &Path, files: &Files) -> io::Result<()> {
    let program = program.display().to_string();
    let mark = format!("{} {program}", env!("CARGO_PKG_VERSION"));
    let added = files.extensions.join(",");
    let before = read(HKEY_CURRENT_USER, PROGRAM, "Added").unwrap_or_default();
    if read(HKEY_CURRENT_USER, PROGRAM, "Registered").as_ref() == Some(&mark) && before == added {
        return Ok(());
    }
    let command = format!("\"{program}\" \"%1\"");
    // Numbers of the icons in the program: build.rs. The minus sign tells them from places in a list.
    for (class, name, icon) in [
        (FILE, "Audio file or playlist", "-1"),
        (SKIN, "Winamp skin", "-1"),
        (PLUGIN, "Power Llama plugin", "-2"),
        (THEME, "Power Llama theme", "-3"),
        (LINK, "URL:Power Llama", "-1"),
        (r"Applications\power-llama.exe", "", "-1"),
    ] {
        let class = format!(r"{CLASSES}\{class}");
        if !name.is_empty() {
            write(&class, "", name)?;
        }
        write(
            &format!(r"{class}\DefaultIcon"),
            "",
            &format!("{program},{icon}"),
        )?;
        write(&format!(r"{class}\shell\open\command"), "", &command)?;
    }
    // What makes it a scheme, even empty.
    write(&format!(r"{CLASSES}\{LINK}"), "URL Protocol", "")?;
    let capabilities = format!(r"{PROGRAM}\Capabilities");
    write(&format!(r"{capabilities}\URLAssociations"), LINK, LINK)?;
    write(&capabilities, "ApplicationName", "Power Llama")?;
    write(&capabilities, "ApplicationDescription", "Audio player")?;
    let files_added = &files.extensions;
    let is_added = |extension: &str| files_added.iter().any(|added| added == extension);
    let gone = before.split(',').filter(|extension| {
        let is_ours = extension.chars().all(|c| c.is_ascii_alphanumeric());
        !extension.is_empty() && is_ours && !is_added(extension) && !EXTENSIONS.contains(extension)
    });
    for extension in gone {
        let extension = format!(".{extension}");
        let key = format!(r"{CLASSES}\{extension}");
        remove(&format!(r"{key}\OpenWithProgids"), FILE)?;
        remove(&format!(r"{capabilities}\FileAssociations"), &extension)?;
        if read(HKEY_CURRENT_USER, &key, "").as_deref() == Some(FILE) {
            remove(&key, "")?;
        }
    }
    let files = EXTENSIONS.iter().chain(&formats::EXTENSIONS).copied();
    let files = files.chain(files_added.iter().map(String::as_str));
    let ours = [
        ("wsz", SKIN),
        (package::EXTENSION, PLUGIN),
        (theme::package::EXTENSION, THEME),
    ];
    for (extension, class) in files.map(|e| (e, FILE)).chain(ours) {
        let extension = format!(".{extension}");
        let key = format!(r"{CLASSES}\{extension}");
        write(&format!(r"{key}\OpenWithProgids"), class, "")?;
        write(
            &format!(r"{capabilities}\FileAssociations"),
            &extension,
            class,
        )?;
        // Of the user, or of the computer.
        if read(HKEY_CLASSES_ROOT, &extension, "").is_none_or(|class| class.is_empty()) {
            write(&key, "", class)?;
        }
    }
    write(
        r"Software\RegisteredApplications",
        "Power Llama",
        &capabilities,
    )?;
    // SAFETY: this event has no other data.
    unsafe {
        SHChangeNotify(
            SHCNE_ASSOCCHANGED as _,
            SHCNF_IDLIST,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    write(PROGRAM, "Added", &added)?;
    // Last: after an error, the next launch tries again.
    write(PROGRAM, "Registered", &mark)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// `name`: empty for the value of the key itself.
fn read(root: windows_sys::Win32::System::Registry::HKEY, key: &str, name: &str) -> Option<String> {
    let mut text = [0_u16; 2048];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: the texts end with a zero, and `size` is that of the buffer.
    let result = unsafe {
        RegGetValueW(
            root,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    match result {
        ERROR_SUCCESS => {}
        ERROR_FILE_NOT_FOUND => return None,
        // Something is there, which is not to be replaced.
        _ => return Some("?".to_owned()),
    }
    let length = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    Some(String::from_utf16_lossy(&text[..length]))
}

/// One that is not there is not an error.
fn remove(key: &str, name: &str) -> io::Result<()> {
    // SAFETY: the texts end with a zero.
    let result =
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) };
    match result {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
        error => Err(io::Error::from_raw_os_error(error as i32)),
    }
}

/// The keys that lead to it are created.
fn write(key: &str, name: &str, value: &str) -> io::Result<()> {
    let text = wide(value);
    // SAFETY: the texts end with a zero, and the size is that of `text`, in bytes.
    let result = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            REG_SZ,
            text.as_ptr().cast(),
            size_of_val(&text[..]) as u32,
        )
    };
    match result {
        ERROR_SUCCESS => Ok(()),
        error => Err(io::Error::from_raw_os_error(error as i32)),
    }
}
