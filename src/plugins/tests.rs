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

pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn plugin(description: &Value) -> Vec<u8> {
    plugin_with(description, b"(module)")
}

pub fn plugin_with(description: &Value, code: &[u8]) -> Vec<u8> {
    let text = description.to_string();
    pack(&[
        ("plugin.json", text.as_bytes()),
        ("decoder.wasm", code),
        ("sound.bin", b"llama"),
    ])
}

pub fn folder(name: &str) -> PathBuf {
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
fn opens_behind_the_program() {
    let folder = folder("opened");
    let (sender, woken) = std::sync::mpsc::channel();
    let plugins = Plugins::new(folder.clone(), move || _ = sender.send(()));
    plugins.open(|plugins| plugins.add(&plugin(&description("midi"))));
    woken.recv().unwrap();
    let opened = plugins.take_opened();
    assert_eq!(opened[0].as_ref().unwrap().id, "midi");
    assert!(plugins.take_opened().is_empty() && plugins.take_changed());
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
    assert!(plugins.shared.lock().unwrap().catalog.is_empty());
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

#[test]
fn lists_what_is_installed_and_what_can_be() {
    let folder = folder("known");
    let mut others = [entry("midi"), entry("modules"), entry("later")];
    others[0]["name"] = json!("a MIDI player");
    others[2]["name"] = json!("Zither");
    others[2]["interface"] = json!(INTERFACE + 1);
    let list = json!({ "plugins": others });
    fs::write(folder.join(CATALOG), list.to_string()).unwrap();
    let plugins = Plugins::new(folder.clone(), || ());
    let mut own = description("own");
    own["name"] = json!("Own");
    for description in [&description("modules"), &own] {
        plugins.add(&plugin(description)).unwrap();
    }
    let known = plugins.known();
    let found = known.iter().map(|p| {
        let description = &p.description;
        (description.id.as_str(), p.installed, description.fits())
    });
    let expected = [
        ("midi", false, true),
        ("modules", true, true),
        ("own", true, true),
        ("later", false, false),
    ];
    assert_eq!(found.collect::<Vec<_>>(), expected);
    // Of the file rather than of the catalog.
    assert_ne!(known[1].size, 5);

    // Nothing is asked of the network for these.
    for id in ["later", "own", "unknown"] {
        plugins.install(id);
    }
    assert!(plugins.shared.lock().unwrap().jobs.is_empty());
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn speaks_the_language_of_the_interface() {
    let mut texts = entry("modules");
    texts["offers"] = json!(["Loop"]);
    texts["translations"] = json!({ "fr": { "name": "Modules", "description": "Musique de trackers",
        "offers": ["Boucle"] } });
    let entry = serde_json::from_value::<Entry>(texts).unwrap();
    let french = entry.description.texts("fr-CA");
    assert_eq!(french.description, "Musique de trackers");
    assert_eq!(french.offers, ["Boucle"]);
    let german = entry.description.texts("de");
    assert_eq!(german.description, "Tracker music");
    assert_eq!(german.offers, ["Loop"]);
}

#[test]
fn only_takes_what_the_catalog_says() {
    let bytes = plugin(&description("modules"));
    let read = |entry: Value| serde_json::from_value::<Entry>(entry).unwrap();
    assert!(is_the_one(&read(entry("modules")), &bytes));
    assert!(!is_the_one(&read(entry("midi")), &bytes));
    let mut newer = entry("modules");
    newer["version"] = json!("1.3.0");
    let newer = read(newer);
    assert!(!is_the_one(&newer, &bytes));
    let name = package_name(&newer.description.id, &newer.description.version);
    assert_eq!(name, "modules-1.3.0.llama");

    let mut huge = entry("modules");
    huge["size"] = json!(package::LARGEST + 1);
    assert_eq!(fetch(&read(huge), |_| ()), Err(update::Error::Damaged));
}

#[test]
fn updates_what_is_installed_with_what_fits() {
    let folder = folder("newer");
    // An older version of the program would have installed it.
    let mut old = description("old");
    old["interface"] = json!(INTERFACE + 1);
    old["version"] = json!("9.0.0");
    fs::write(folder.join("old.llama"), plugin(&old)).unwrap();
    let plugins = Plugins::new(folder.clone(), || ());
    for id in ["same", "modules", "later", "gone"] {
        plugins.add(&plugin(&description(id))).unwrap();
    }
    let unfit = plugins.unfit();
    assert_eq!(unfit.len(), 1);
    assert_eq!(unfit[0].description.id, "old");
    assert_eq!(plugins.installed().len(), 4);
    assert!(plugins.known().iter().any(|p| p.description.id == "old"));

    let mut entries = ["same", "modules", "later", "old", "midi"].map(entry);
    entries[1]["version"] = json!("1.10.0");
    entries[2]["version"] = json!("2.0.0");
    entries[2]["interface"] = json!(INTERFACE + 1);
    let list = json!({ "plugins": entries }).to_string();
    let mut shared = plugins.shared.lock().unwrap();
    shared.catalog = catalog::read(list.as_bytes()).unwrap();
    let ids = newer(&shared).into_iter().map(|entry| entry.description.id);
    assert_eq!(ids.collect::<Vec<_>>(), ["modules", "old"]);
    drop(shared);

    let bytes = plugin(&description("old"));
    assert_eq!(replace(&folder, &plugins.shared, &bytes), Ok(true));
    assert!(plugins.unfit().is_empty());
    // Removed while its new version was downloaded.
    plugins.remove("gone").unwrap();
    let bytes = plugin(&description("gone"));
    assert_eq!(replace(&folder, &plugins.shared, &bytes), Ok(false));
    assert_eq!(plugins.installed().len(), 4);
    let _ = fs::remove_dir_all(&folder);
}
