use std::io::{Cursor, Write};

use serde_json::{Value, json};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use super::*;
use package::{INTERFACE, Kind};

fn description(id: &str) -> Value {
    json!({
        "id": id, "kind": "formats", "name": "Modules", "description": "Tracker music",
        "version": "1.2.0", "interface": INTERFACE, "license": "MIT", "came later": true,
        "formats": [
            { "name": "Impulse Tracker", "extensions": ["it"],
              "signatures": [{ "at": 0, "bytes": "494D504d" }] },
            { "name": "Scream Tracker", "extensions": ["s3m"],
              "signatures": [{ "at": 44, "bytes": "5343524d" }] },
            { "name": "Module", "extensions": ["mod"] },
        ],
    })
}

fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn plugin(description: &Value) -> Vec<u8> {
    let text = description.to_string();
    pack(&[("plugin.json", text.as_bytes()), ("sound.bin", b"llama")])
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("power-llama-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn entry(id: &str) -> Value {
    let mut entry = description(id);
    entry["size"] = json!(5);
    entry["sha256"] = json!("ab");
    entry
}

#[test]
fn installs_replaces_and_removes_while_it_runs() {
    let folder = folder("plugins");
    let plugins = Plugins::new(folder.clone(), || ());
    assert!(plugins.installed().is_empty());

    plugins.add(&plugin(&description("modules"))).unwrap();
    let opened = folder.join("midi-1.2.0.LLAMA");
    fs::write(&opened, plugin(&description("midi"))).unwrap();
    assert!(package::is_plugin(&opened));
    plugins.add_file(&opened).unwrap();
    assert_eq!(plugins.add_file(&folder), Err(Error::Damaged));
    fs::remove_file(&opened).unwrap();
    let mut newer = description("modules");
    newer["version"] = json!("1.10.0");
    plugins.add(&plugin(&newer)).unwrap();

    let installed = plugins.installed();
    let ids = installed.iter().map(|p| p.description.id.as_str());
    assert_eq!(ids.collect::<Vec<_>>(), ["midi", "modules"]);
    let modules = &installed[1];
    assert_eq!(modules.description.version.to_string(), "1.10.0");
    assert_eq!(modules.description.kind, Kind::Formats);
    assert_eq!(modules.file("sound.bin").unwrap(), b"llama");
    assert_eq!(modules.file("missing"), Err(Error::Damaged));
    // The next launch finds them.
    assert_eq!(Plugins::new(folder.clone(), || ()).installed(), installed);

    plugins.remove("modules").unwrap();
    plugins.remove("modules").unwrap();
    assert_eq!(plugins.installed().len(), 1);
    // Someone may still hold it.
    assert_eq!(modules.file("sound.bin"), Err(Error::Damaged));
    assert_eq!(Plugins::new(folder.clone(), || ()).installed().len(), 1);
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn refuses_what_does_not_fit_and_keeps_the_old_one() {
    let folder = folder("refused");
    let plugins = Plugins::new(folder.clone(), || ());
    let good = plugin(&description("modules"));
    plugins.add(&good).unwrap();

    // Of an interface to come, the rest may be anything.
    let later = json!({ "interface": INTERFACE + 1, "id": 5 });
    let later = Error::Interface(INTERFACE + 1) == plugins.add(&plugin(&later)).unwrap_err();
    assert!(later);
    let mut old = description("modules");
    old["interface"] = json!(0);
    assert_eq!(plugins.add(&plugin(&old)), Err(Error::Interface(0)));
    let half = &good[..good.len() / 2];
    let nameless = pack(&[("other.json", b"{}")]);
    let long = vec![b' '; 100 << 10];
    let long = pack(&[("plugin.json", &long)]);
    for bytes in [half, b"", &nameless, &long, &plugin(&description("../up"))] {
        assert_eq!(plugins.add(bytes), Err(Error::Damaged));
    }
    assert_eq!(plugins.installed().len(), 1);
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn starts_with_damaged_files_in_the_folder() {
    let folder = folder("damaged");
    let good = plugin(&description("modules"));
    fs::write(folder.join("modules.llama"), &good).unwrap();
    fs::write(folder.join("copy.llama"), &good).unwrap();
    fs::write(folder.join("half.llama"), &good[..40]).unwrap();
    fs::write(folder.join("notes.txt"), "mine").unwrap();
    fs::write(folder.join(CATALOG), "404: Not Found").unwrap();
    let plugins = Plugins::new(folder.clone(), || ());
    assert_eq!(plugins.installed().len(), 1);
    assert!(plugins.catalog().is_empty());
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_catalog_keeps_the_entries_that_it_can_read() {
    let mut unknown = entry("later");
    unknown["kind"] = json!("smells");
    let list = json!({ "plugins": [unknown, entry("../up"), entry("modules"), { "id": "bare" }] });
    let entries = catalog::read(list.to_string().as_bytes()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].description.id, "modules");
    assert!(entries[0].description.fits());
    assert_eq!(catalog::read(b"404: Not Found"), None);
    assert_eq!(catalog::read(b"{\"plugins\": []}"), Some(Vec::new()));
}

#[test]
fn tells_which_plugin_plays_a_file() {
    let folder = folder("which");
    let mut midi = entry("midi");
    midi["formats"] = json!([{ "name": "MIDI", "extensions": ["mid", "it"],
        "signatures": [{ "at": 0, "bytes": "4d546864" }, { "at": 5000, "bytes": "00" },
                       { "at": 0, "bytes": "" }] }]);
    let list = json!({ "plugins": [midi, entry("modules")] });
    fs::write(folder.join(CATALOG), list.to_string()).unwrap();
    let plugins = Plugins::new(folder.clone(), || ());
    let which = |name: &str, start: &[u8]| {
        let path = folder.join(name);
        fs::write(&path, start).unwrap();
        plugins.which_plays(&path).map(|e| e.description.id)
    };
    // The content wins over the name.
    assert_eq!(which("a.it", b"IMPM...").as_deref(), Some("modules"));
    assert_eq!(which("a.txt", b"MThd...").as_deref(), Some("midi"));
    let mut tracker = [0; 60];
    tracker[44..48].copy_from_slice(b"SCRM");
    assert_eq!(which("b", &tracker).as_deref(), Some("modules"));
    assert_eq!(which("c.MOD", b"").as_deref(), Some("modules"));
    assert_eq!(which("c.txt", b"text"), None);
    let missing = plugins.which_plays(Path::new("nowhere/song.mod"));
    assert_eq!(missing.unwrap().description.id, "modules");
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_recent_catalog_is_not_downloaded_again() {
    let folder = folder("fresh");
    let path = folder.join(CATALOG);
    assert!(!is_fresh(&path));
    fs::write(&path, "{\"plugins\": []}").unwrap();
    assert!(is_fresh(&path));
    let plugins = Plugins::new(folder.clone(), || ());
    plugins.refresh();
    assert!(!plugins.shared.lock().unwrap().refreshing);
    let file = File::options().write(true).open(&path).unwrap();
    let now = std::time::SystemTime::now();
    for date in [now - 2 * FRESH, now + 2 * FRESH] {
        file.set_modified(date).unwrap();
        assert!(!is_fresh(&path));
    }
    drop(file);
    let _ = fs::remove_dir_all(&folder);
}
