//! A theme: a `.poncho` file, which is a .zip one with `theme.toml`, its pictures and its fonts, a folder with
//! the same, or only a picture. They come from strangers: what is wrong is told, and the rest is shown.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use image::RgbaImage;
use toml::de::{DeTable, DeValue};
use toml::{Table, Value};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use super::colors::{self, Color, Palette, Sample};
use super::{ICONS, PLACEHOLDER, Theme, merge};
use crate::playlist::cover;

pub const EXTENSION: &str = "poncho";
pub const PICTURES: [&str; 3] = ["jpg", "jpeg", "png"];
const FONTS: [&str; 3] = ["ttf", "otf", "ttc"];
pub const DESCRIPTION: &str = "theme.toml";
/// Given with the theme when they are there.
const NOTES: [&str; 3] = ["LICENSE", "LICENSE.txt", "README.md"];

/// In bytes, once unpacked: of the description, of another file, and of all of them.
const LONGEST_DESCRIPTION: u64 = 256 << 10;
const LARGEST: u64 = 32 << 20;
const LARGEST_ALL: u64 = 64 << 20;
/// Pictures and fonts.
const MOST_FILES: usize = 64;
/// The longest side of a picture, in pixels: larger ones are reduced.
const SIDE: u32 = 2048;
/// Nobody reads more.
const MOST_PROBLEMS: usize = 20;

const DARK: &str = include_str!("dark.toml");
/// Sections that the small player has in common with the large one.
const SHARED: [&str; 6] = ["name", "author", "colors", "fonts", "icons", "small"];

#[derive(Debug)]
pub enum Error {
    Read(io::Error),
    /// Neither a picture, nor an archive or a folder with a description.
    Unknown,
    TooLarge,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(error) => error.fmt(f),
            Self::Unknown => f.write_str("not a theme"),
            Self::TooLarge => f.write_str("the file is too large"),
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Read(error)
    }
}

/// What is wrong in the description, in English: it is for who makes the theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Font {
    /// One of the computer.
    Named(String),
    File(Arc<Vec<u8>>),
}

#[derive(Debug, Clone)]
pub struct Package {
    pub name: String,
    pub large: Theme,
    pub small: Theme,
    pub colors: Palette,
    /// By the name of the file.
    pub pictures: BTreeMap<String, Arc<RgbaImage>>,
    /// Those that are repeated.
    pub tiles: BTreeSet<String>,
    /// `None`: that of the program.
    pub text_font: Option<Font>,
    pub title_font: Option<Font>,
    pub problems: Vec<Problem>,
    /// All the settings, where colors still have their names.
    table: Table,
    /// What the theme is made of.
    files: BTreeMap<String, Vec<u8>>,
}

/// Where the files of a theme come from.
enum Place {
    Folder(PathBuf),
    /// And the folder where everything is in it, often none.
    Archive(ZipArchive<Cursor<Vec<u8>>>, String),
    Memory,
}

struct Source {
    place: Place,
    files: BTreeMap<String, Vec<u8>>,
    pictures: BTreeMap<String, Arc<RgbaImage>>,
    size: u64,
}

fn read_up_to(reader: impl Read, most: u64) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    reader.take(most + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > most {
        return Err(Error::TooLarge);
    }
    Ok(bytes)
}

fn read_file(path: &Path, most: u64) -> Result<Vec<u8>, Error> {
    // Not a pipe, which would never end.
    if !fs::metadata(path)?.is_file() {
        return Err(Error::Unknown);
    }
    read_up_to(File::open(path)?, most)
}

fn has_extension(path: &Path, known: &[&str]) -> bool {
    path.extension()
        .is_some_and(|e| known.iter().any(|known| e.eq_ignore_ascii_case(known)))
}

pub fn is_picture(path: &Path) -> bool {
    has_extension(path, &PICTURES)
}

/// A theme that says so: a picture is also something else.
pub fn is_theme(path: &Path) -> bool {
    has_extension(path, &[EXTENSION]) || path.join(DESCRIPTION).is_file()
}

/// In a folder, and nowhere else.
fn is_plain(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':', '\0'])
}

impl Source {
    fn new(place: Place) -> Self {
        Self {
            place,
            files: BTreeMap::new(),
            pictures: BTreeMap::new(),
            size: 0,
        }
    }

    fn read(&mut self, name: &str, most: u64) -> Result<(), String> {
        if self.files.contains_key(name) {
            return Ok(());
        }
        if !is_plain(name) {
            return Err(format!("`{name}` is not the name of a file of the theme"));
        }
        if self.files.len() >= MOST_FILES {
            return Err(format!("a theme has at most {MOST_FILES} files"));
        }
        let read = match &mut self.place {
            Place::Folder(folder) => read_file(&folder.join(name), most),
            Place::Archive(archive, start) => match archive.by_name(&format!("{start}{name}")) {
                Ok(file) => read_up_to(file, most),
                Err(_) => Err(Error::Unknown),
            },
            Place::Memory => Err(Error::Unknown),
        };
        let bytes = read.map_err(|error| match error {
            Error::TooLarge => format!("`{name}` is too large"),
            _ => format!("there is no `{name}` in the theme"),
        })?;
        self.size += bytes.len() as u64;
        if self.size > LARGEST_ALL {
            return Err("the files of the theme are too large".to_owned());
        }
        self.files.insert(name.to_owned(), bytes);
        Ok(())
    }

    fn picture(&mut self, name: &str) -> Result<(), String> {
        if self.pictures.contains_key(name) {
            return Ok(());
        }
        if !is_picture(Path::new(name)) {
            return Err(format!("`{name}` is neither a .png nor a .jpg file"));
        }
        self.read(name, LARGEST)?;
        let Some(picture) = cover::decode(&self.files[name], SIDE) else {
            self.files.remove(name);
            return Err(format!("`{name}` cannot be read"));
        };
        self.pictures.insert(name.to_owned(), Arc::new(picture));
        Ok(())
    }

    fn font(&mut self, name: &str) -> Result<Option<Font>, String> {
        if name == "default" {
            return Ok(None);
        }
        if !has_extension(Path::new(name), &FONTS) {
            return Ok(Some(Font::Named(name.to_owned())));
        }
        self.read(name, LARGEST)?;
        Ok(Some(Font::File(Arc::new(self.files[name].clone()))))
    }
}

/// A value without its places in the file.
fn plain(value: &DeValue<'_>) -> Value {
    match value {
        DeValue::String(text) => Value::String(text.clone().into_owned()),
        DeValue::Integer(number) => {
            let read = i64::from_str_radix(number.as_str(), number.radix());
            read.map_or_else(|_| Value::String(number.to_string()), Value::Integer)
        }
        DeValue::Float(number) => Value::Float(number.as_str().parse().unwrap_or(f64::NAN)),
        DeValue::Boolean(value) => Value::Boolean(*value),
        DeValue::Datetime(date) => Value::Datetime(*date),
        DeValue::Array(values) => {
            Value::Array(values.iter().map(|value| plain(value.get_ref())).collect())
        }
        DeValue::Table(table) => {
            let values = table.iter();
            let values = values.map(|(key, value)| (key.to_string(), plain(value.get_ref())));
            Value::Table(values.collect())
        }
    }
}

/// A setting: its path, its value, and where it is in the text.
type Setting = (Vec<String>, Value, usize);

/// Cuts a theme in settings as small as those of `dark.toml`.
fn settings(
    own: &DeTable<'_>,
    model: &Table,
    path: &[String],
    found: &mut Vec<Setting>,
    wrong: &mut Vec<(usize, String)>,
) {
    for (key, value) in own {
        let at = key.span().start;
        let name = key.get_ref().to_string();
        // Read before the rest, which uses them.
        if path.is_empty() && name == "colors" {
            continue;
        }
        let mut path = path.to_vec();
        path.push(name.clone());
        match (model.get(&name), value.get_ref()) {
            (None, _) => wrong.push((at, format!("`{name}` is not a setting of a theme"))),
            (Some(Value::Table(model)), DeValue::Table(own)) => {
                settings(own, model, &path, found, wrong);
            }
            (Some(Value::Table(_)), _) if path.len() == 1 => {
                wrong.push((at, format!("`{name}` is a section: write [{name}]")));
            }
            (Some(_), own) => found.push((path, plain(own), value.span().start)),
        }
    }
}

fn set(table: &mut Table, path: &[String], value: Value) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut table = table;
    for name in parents {
        let inside = table
            .entry(name.clone())
            .or_insert_with(|| Value::Table(Table::new()));
        let Value::Table(inside) = inside else {
            return;
        };
        table = inside;
    }
    table.insert(last.clone(), value);
}

fn get<'a>(table: &'a Table, path: &[String]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    let value = table.get(first)?;
    if rest.is_empty() {
        return Some(value);
    }
    get(value.as_table()?, rest)
}

fn remove(table: &mut Table, path: &[String]) {
    match path {
        [] => {}
        [last] => _ = table.remove(last),
        [first, rest @ ..] => {
            if let Some(Value::Table(inside)) = table.get_mut(first) {
                remove(inside, rest);
            }
        }
    }
}

/// The pictures of a value, and those that are repeated.
fn images(value: &Value, found: &mut Vec<(String, bool)>) {
    match value {
        Value::Table(table) => {
            if let Some(Value::String(name)) = table.get("image") {
                let tile = table.get("tile").and_then(Value::as_bool) == Some(true);
                found.push((name.clone(), tile));
            }
            table.iter().for_each(|(_, value)| images(value, found));
        }
        Value::Array(values) => values.iter().for_each(|value| images(value, found)),
        _ => {}
    }
}

fn dark() -> &'static Table {
    static TABLE: LazyLock<Table> =
        LazyLock::new(|| DARK.parse().expect("the theme of the program"));
    &TABLE
}

/// The settings of the large player, or those of the small one.
fn sections(table: &Table, small: bool) -> Table {
    let mut all = table.clone();
    let own = all.remove("small");
    if let Some(Value::Table(own)) = own
        && small
    {
        merge(&mut all, &own);
    }
    all
}

/// Without the first lines of a message of the parser, which show the text again.
fn message(error: &toml::de::Error) -> String {
    error.message().replace('\n', ", ")
}

impl Package {
    pub fn read(path: &Path) -> Result<Self, Error> {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            let mut source = Source::new(Place::Folder(path.to_owned()));
            let text = read_file(&path.join(DESCRIPTION), LONGEST_DESCRIPTION);
            let text = text.map_err(|error| match error {
                Error::Read(e) if e.kind() == io::ErrorKind::NotFound => Error::Unknown,
                error => error,
            })?;
            for note in NOTES {
                let _ = source.read(note, LONGEST_DESCRIPTION);
            }
            return Ok(Self::build(&name, &String::from_utf8_lossy(&text), source));
        }
        let bytes = read_file(path, LARGEST_ALL)?;
        if is_picture(path) {
            let extension = path.extension().unwrap_or_default().to_string_lossy();
            let file = format!("picture.{}", extension.to_lowercase());
            let picture = Drawing::new(file, bytes).ok_or(Error::Unknown)?;
            let (background, accent) = (picture.sample.background, picture.sample.accent);
            return Ok(Self::sketch(&name, background, accent, Some(&picture)));
        }
        Self::from_bytes(&name, bytes)
    }

    /// An archive. `name`: when the theme does not say its own.
    pub fn from_bytes(name: &str, bytes: Vec<u8>) -> Result<Self, Error> {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).map_err(|_| Error::Unknown)?;
        // Some programs put the folder itself in the archive.
        let descriptions = archive.file_names().filter_map(|file| {
            let file = file.ok()?;
            let start = file.strip_suffix(DESCRIPTION)?;
            let is_whole = start.is_empty() || start.ends_with('/');
            is_whole.then(|| start.to_owned())
        });
        let start = descriptions.min_by_key(|start| start.len());
        let start = start.ok_or(Error::Unknown)?;
        let file = archive.by_name(&format!("{start}{DESCRIPTION}"));
        let text = read_up_to(file.map_err(|_| Error::Unknown)?, LONGEST_DESCRIPTION)?;
        let mut source = Source::new(Place::Archive(archive, start));
        for note in NOTES {
            let _ = source.read(note, LONGEST_DESCRIPTION);
        }
        Ok(Self::build(name, &String::from_utf8_lossy(&text), source))
    }

    /// That of the program.
    pub fn dark() -> Self {
        Self::build("", DARK, Source::new(Place::Memory))
    }

    /// A quick theme: two colors, and the picture that goes behind everything.
    pub fn sketch(name: &str, background: Color, accent: Color, picture: Option<&Drawing>) -> Self {
        let quoted = |text: &str| Value::String(text.to_owned()).to_string();
        let mut text = format!(
            "name = {}\n\n# The other colors are computed from these. All the settings: `Copy this theme`, in the \
             preferences.\n[colors]\nbackground = \"{}\"\naccent = \"{}\"\n",
            quoted(name),
            background.text(),
            accent.text()
        );
        let mut source = Source::new(Place::Memory);
        if let Some(picture) = picture {
            let colors = colors::complete(&Palette::new(), background, accent);
            text += &format!(
                "\n[window]\nbackground = {{ image = {}, fit = \"cover\", shade = \"{}\" }}\n\
                 \n[playlist]\nbackground = {{ color = \"surface\", opacity = 0.8 }}\n\
                 \n[controls]\nbackground = {{ color = \"raised\", opacity = 0.8 }}\n",
                quoted(&picture.file),
                picture.sample.shade(&colors).text()
            );
            source
                .files
                .insert(picture.file.clone(), picture.bytes.clone());
            source
                .pictures
                .insert(picture.file.clone(), picture.picture.clone());
        }
        Self::build(name, &text, source)
    }

    /// `name`: when the text does not say it.
    fn build(name: &str, text: &str, mut source: Source) -> Self {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let (own, errors) = DeTable::parse_recoverable(text);
        let mut wrong: Vec<(usize, String)> = errors
            .iter()
            .map(|error| (error.span().map_or(0, |span| span.start), message(error)))
            .collect();

        let mut table = dark().clone();
        let colors = read_colors(own.get_ref(), &mut wrong);
        let model = {
            let mut model = dark().clone();
            let mut small = model.clone();
            SHARED.iter().for_each(|key| _ = small.remove(*key));
            model.remove("colors");
            model.insert("small".to_owned(), Value::Table(small));
            let icons = ICONS.map(|name| (name.to_owned(), Value::String(String::new())));
            model.insert("icons".to_owned(), Value::Table(Table::from_iter(icons)));
            model
        };
        let mut found = Vec::new();
        let own = own.get_ref();
        settings(own, &model, &[], &mut found, &mut wrong);

        // What the theme says of both players counts more than what the program says of the small one.
        for (path, ..) in &found {
            if let Some(Value::Table(small)) = table.get_mut("small") {
                remove(small, path);
            }
        }
        let mut tiles = BTreeSet::new();
        let (mut text_font, mut title_font) = (None, None);
        for (path, value, at) in found {
            let names: Vec<&str> = path.iter().map(String::as_str).collect();
            let result = match names[..] {
                ["name" | "author"] => match &value {
                    Value::String(_) => Ok(()),
                    _ => Err("a text is needed, between quotes".to_owned()),
                },
                ["fonts", which] => match value.as_str().map(|name| source.font(name)) {
                    Some(Ok(font)) => {
                        *(if which == "text" {
                            &mut text_font
                        } else {
                            &mut title_font
                        }) = font;
                        Ok(())
                    }
                    Some(Err(error)) => Err(error),
                    None => Err("the name of a font is needed".to_owned()),
                },
                _ => check(&path, &value, &colors, &mut source, &mut tiles),
            };
            match result {
                Ok(()) => set(&mut table, &path, value),
                Err(error) => wrong.push((at, error)),
            }
        }
        let named = |name: &String, color: &Color| (name.clone(), Value::String(color.text()));
        let all = colors.iter().map(|(name, color)| named(name, color));
        table.insert("colors".to_owned(), Value::Table(all.collect()));

        let mut problems: Vec<Problem> = wrong
            .into_iter()
            .map(|(at, text_of)| {
                let before = text.as_bytes().iter().take(at);
                Problem {
                    line: 1 + before.filter(|byte| **byte == b'\n').count(),
                    text: text_of,
                }
            })
            .collect();
        // One for each line: those of the parser come first, and explain the others.
        problems.sort_by_key(|problem| problem.line);
        problems.dedup_by_key(|problem| problem.line);
        problems.truncate(MOST_PROBLEMS);
        // Each setting was tried by itself.
        let theme = |small| {
            let read = Theme::from_table(&sections(&table, small), &colors);
            read.unwrap_or_else(|_| {
                let (dark, colors) = (dark(), dark_colors());
                Theme::from_table(&sections(dark, small), &colors)
                    .expect("the theme of the program")
            })
        };
        let (large, small) = (theme(false), theme(true));
        let given = get(&table, &["name".to_owned()]).and_then(Value::as_str);
        // That of the program is in the table when the theme has none.
        let has_name = own.iter().any(|(key, _)| key.get_ref() == "name");
        let name = match given
            .map(str::trim)
            .filter(|given| has_name && !given.is_empty())
        {
            Some(given) => given.chars().take(80).collect(),
            None => name.to_owned(),
        };
        let mut files = source.files;
        files.insert(DESCRIPTION.to_owned(), text.as_bytes().to_vec());
        Self {
            name,
            large,
            small,
            colors,
            pictures: source.pictures,
            tiles,
            text_font,
            title_font,
            problems,
            table,
            files,
        }
    }

    /// A single file to give to others.
    pub fn pack(&self) -> Result<Vec<u8>, zip::result::ZipError> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in &self.files {
            zip.start_file(name.as_str(), SimpleFileOptions::default())?;
            zip.write_all(bytes)?;
        }
        Ok(zip.finish()?.into_inner())
    }

    /// Writes its files in a new folder, to change them.
    pub fn write(&self, folder: &Path) -> io::Result<()> {
        fs::create_dir_all(folder)?;
        for (name, bytes) in &self.files {
            fs::write(folder.join(name), bytes)?;
        }
        Ok(())
    }

    /// The same theme with every setting and its comment.
    pub fn with_everything(&self, name: &str) -> Self {
        let mut copy = self.clone();
        copy.name = name.to_owned();
        let quoted = Value::String(name.to_owned());
        copy.table.insert("name".to_owned(), quoted);
        let text = complete(&copy.table);
        copy.files.insert(DESCRIPTION.to_owned(), text.into_bytes());
        copy.problems.clear();
        copy
    }
}

/// A picture that a theme is made from.
#[derive(Clone)]
pub struct Drawing {
    file: String,
    bytes: Vec<u8>,
    picture: Arc<RgbaImage>,
    pub sample: Sample,
}

impl Drawing {
    fn new(file: String, bytes: Vec<u8>) -> Option<Self> {
        let picture = cover::decode(&bytes, SIDE)?;
        Some(Self {
            sample: Sample::of(&picture),
            file,
            bytes,
            picture: Arc::new(picture),
        })
    }

    pub fn read(path: &Path) -> Result<Self, Error> {
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        let bytes = read_file(path, LARGEST)?;
        Self::new(format!("picture.{}", extension.to_lowercase()), bytes).ok_or(Error::Unknown)
    }
}

fn dark_colors() -> Palette {
    let colors = dark()["colors"]
        .as_table()
        .expect("the colors of the program");
    let colors = colors
        .iter()
        .filter_map(|(name, color)| Some((name.clone(), Color::parse(color.as_str()?)?)));
    colors.collect()
}

fn read_colors(own: &DeTable<'_>, wrong: &mut Vec<(usize, String)>) -> Palette {
    let mut given = Palette::new();
    let section = own.iter().find(|(key, _)| key.get_ref() == "colors");
    match section.map(|(key, value)| (key.span().start, value.get_ref())) {
        None => {}
        Some((_, DeValue::Table(colors))) => {
            for (name, value) in colors {
                let text = value.get_ref().as_str();
                match text.and_then(Color::parse) {
                    Some(color) => _ = given.insert(name.get_ref().to_string(), color),
                    None => {
                        let text = "a color is needed, such as \"#4fd1c5\"".to_owned();
                        wrong.push((value.span().start, text));
                    }
                }
            }
        }
        Some((at, _)) => wrong.push((at, "`colors` is a section: write [colors]".to_owned())),
    }
    let mut dark = dark_colors();
    let (background, accent) = (given.get("background"), given.get("accent"));
    if background.is_none() && accent.is_none() {
        dark.extend(given);
        return dark;
    }
    let background = background.copied().unwrap_or(dark["background"]);
    let accent = accent.copied().unwrap_or(dark["accent"]);
    colors::complete(&given, background, accent)
}

/// Tries a setting alone in the theme of the program.
fn check(
    path: &[String],
    value: &Value,
    colors: &Palette,
    source: &mut Source,
    tiles: &mut BTreeSet<String>,
) -> Result<(), String> {
    let (small, path) = match path {
        [first, rest @ ..] if first == "small" => (true, rest),
        path => (false, path),
    };
    let mut table = sections(dark(), small);
    set(&mut table, path, value.clone());
    Theme::from_table(&table, colors).map_err(|error| message(&error))?;
    let mut found = Vec::new();
    images(value, &mut found);
    if let Value::String(name) = value {
        let is_cover = path == ["cover", "placeholder"] && name != PLACEHOLDER;
        if is_cover || path[0] == "icons" {
            found.push((name.clone(), false));
        }
    }
    for (name, tile) in found {
        source.picture(&name)?;
        if tile {
            tiles.insert(name);
        }
    }
    Ok(())
}

/// The text of `dark.toml`, with the values of another theme.
fn complete(table: &Table) -> String {
    let mut left = table.clone();
    let mut text = String::new();
    let mut section: Vec<String> = Vec::new();
    // Before an empty line and the comment of the next section.
    let add_rest = |text: &mut String, left: &mut Table, section: &[String]| {
        let Some(Value::Table(rest)) = get(left, section).cloned() else {
            return;
        };
        let end = text.trim_end_matches('\n').len();
        let mut more = String::new();
        for (key, value) in rest
            .iter()
            .filter(|(_, value)| section.len() != 1 || section[0] != "small" || !value.is_table())
        {
            more += &format!(
                "\n{} = {value}",
                Value::String(key.clone()).to_string().trim_matches('"')
            );
        }
        text.insert_str(end, &more);
        remove(left, section);
    };
    let mut pending = String::new();
    for line in DARK.lines() {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            if !section.is_empty() {
                add_rest(&mut text, &mut left, &section);
            }
            text += &pending;
            pending.clear();
            section = name.split('.').map(str::to_owned).collect();
            text += &format!("{line}\n");
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            pending += &format!("{line}\n");
            continue;
        }
        text += &pending;
        pending.clear();
        let Some((key, rest)) = line.split_once(" = ") else {
            continue;
        };
        let mut path = section.clone();
        path.push(key.to_owned());
        // One that the theme gives up, in the small player.
        let Some(value) = get(&left, &path) else {
            continue;
        };
        let comment = rest.find(" # ").map_or("", |at| &rest[at..]);
        text += &format!("{key} = {value}{comment}\n");
        remove(&mut left, &path);
    }
    add_rest(&mut text, &mut left, &section);
    if let Some(Value::Table(small)) = left.get("small").cloned() {
        for (name, value) in &small {
            if value.as_table().is_some_and(|table| !table.is_empty()) {
                text += &format!("\n[small.{name}]\n");
                add_rest(&mut text, &mut left, &["small".to_owned(), name.clone()]);
                text += "\n";
            }
        }
    }
    text.trim_end().to_owned() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Fill, Fit, NONE, Place as SlidePlace};

    fn read(text: &str) -> Package {
        Package::build("file", text, Source::new(Place::Memory))
    }

    fn told(text: &str) -> Vec<(usize, String)> {
        let problems = read(text).problems.into_iter();
        problems
            .map(|problem| (problem.line, problem.text))
            .collect()
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut file = Cursor::new(Vec::new());
        let picture = RgbaImage::from_pixel(width, height, image::Rgba([20, 60, 140, 255]));
        picture
            .write_to(&mut file, image::ImageFormat::Png)
            .unwrap();
        file.into_inner()
    }

    fn folder(name: &str) -> PathBuf {
        let name = format!("power-llama-theme-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        crate::plugins::tests::pack(files)
    }

    #[test]
    fn the_theme_of_the_program_is_right() {
        let dark = Package::dark();
        assert_eq!(dark.problems, []);
        assert_eq!(dark.name, "Dark");
        assert_eq!(
            dark.large.window.background,
            Fill::Plain(Color([0x38, 0x33, 0x44, 0xff]))
        );
        assert_eq!(dark.large.playlist.odd, Fill::Plain(NONE));
        assert_eq!(dark.small.window.background, dark.large.controls.background);
        assert_eq!(dark.small.window.rounding, dark.large.window.rounding);
        assert_ne!(dark.small.main_button.frame.rounding, 30.0);
    }

    #[test]
    fn a_theme_only_says_what_differs() {
        let theme = read("[colors]\nbackground = \"#0b2733\"\naccent = \"#4fd1c5\"");
        assert_eq!(theme.problems, []);
        assert_eq!(theme.name, "file");
        let accent = Fill::Plain(Color([0x4f, 0xd1, 0xc5, 0xff]));
        assert_eq!(theme.large.main_button.frame.background, accent);
        assert_eq!(theme.large.position.slide.before, accent);
        assert_eq!(theme.large.window.rounding, 10.0);
    }

    #[test]
    fn a_part_of_a_setting_keeps_the_rest() {
        let theme = read("[position]\nplace = \"edge\"\nhandle = { size = 20 }");
        assert_eq!(theme.problems, []);
        let position = &theme.large.position;
        assert_eq!(position.place, SlidePlace::Edge);
        assert_eq!(
            (position.slide.handle.size, position.slide.handle.rounding),
            (20.0, 8.0)
        );
    }

    #[test]
    fn the_small_player_follows_unless_it_has_its_own() {
        let theme = read("[window]\nbackground = \"accent\"\n[main_button]\nrounding = 3");
        assert_eq!(theme.small.window.background, theme.large.window.background);
        assert_eq!(theme.small.main_button.frame.rounding, 3.0);
        let theme =
            read("[window]\nbackground = \"accent\"\n[small.window]\nbackground = \"line\"");
        assert_ne!(theme.small.window.background, theme.large.window.background);
        assert_eq!(theme.problems, []);
    }

    #[test]
    fn bars_take_their_colors_in_turn() {
        let theme = read("[spectrum]\nbars = [\"accent\", \"#01020304\"]");
        let spectrum = theme.large.spectrum;
        assert_eq!(spectrum.bar(3), &Fill::Plain(Color([1, 2, 3, 4])));
        assert_eq!(spectrum.bar(2), spectrum.bar(0));
    }

    #[test]
    fn problems_have_their_line_and_the_rest_is_shown() {
        let text = "name = \"One\"\n[window]\nbackground = \"acent\"\nrounding = 900\ncolour = 1\n\n\
                    [song]\ntitle = \"accent\"\n[button]\nhovered = { background = 3 }\n\
                    [spectrum]\nbars = []\ncount = 100000\n[nothing]\n[icons]\nplay = \"play.png\"\nshout = \"a.png\"\n";
        let theme = read(text);
        let lines: Vec<usize> = theme.problems.iter().map(|problem| problem.line).collect();
        assert_eq!(
            lines,
            [3, 4, 5, 10, 12, 13, 14, 16, 17],
            "{:?}",
            theme.problems
        );
        assert!(theme.problems[0].text.contains("`acent` is not a color"));
        assert!(theme.problems[1].text.contains("between 0 and 100"));
        assert_eq!(theme.large.song.title, theme.colors["accent"]);
        assert_eq!(theme.large.window, Package::dark().large.window);
    }

    #[test]
    fn a_text_that_is_not_toml_is_told() {
        let problems = told("name = \"One\"\n[song]\ntitle = \n");
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].0, 3);
        for odd in [
            "\u{0}",
            "[[window]]",
            "window = 3",
            "colors = 3",
            "small = 3",
            "[small]\nname = \"a\"",
            "a.b.c = 1",
            "name = 3",
            "[fonts]\ntext = 1",
            "[position]\nsize = nan",
            "[position]\nsize = 99999999999999999999999",
        ] {
            assert!(!told(odd).is_empty(), "{odd}");
        }
    }

    #[test]
    fn only_files_of_the_theme_are_read() {
        for name in [
            "../a.png",
            "/etc/a.png",
            "C:a.png",
            ".a.png",
            "a\\\\b.png",
            "a.svg",
            "a.png",
        ] {
            let text = format!("[window]\nbackground = {{ image = \"{name}\" }}");
            assert_eq!(told(&text).len(), 1, "{name}");
        }
    }

    #[test]
    fn pictures_go_with_the_theme() {
        let text = "[window]\nbackground = { image = \"a.png\", tile = true, shade = \"accent\" }\n\
                    [cover]\nplaceholder = \"a.png\"";
        for start in ["", "my theme/"] {
            let bytes = zip(&[
                (&format!("{start}theme.toml"), text.as_bytes()),
                (&format!("{start}a.png"), &png(8, 4)),
                (&format!("{start}other.png"), b"?"),
            ]);
            let theme = Package::from_bytes("file", bytes).unwrap();
            assert_eq!(theme.problems, []);
            assert!(theme.tiles.contains("a.png"));
            assert_eq!(theme.pictures["a.png"].dimensions(), (8, 4));
            let Fill::Picture(picture) = &theme.large.window.background else {
                panic!("not a picture");
            };
            assert_eq!(
                (picture.fit, picture.shade),
                (Fit::Tile(None), theme.colors["accent"])
            );
            // What is not used stays behind.
            let again = Package::from_bytes("file", theme.pack().unwrap()).unwrap();
            assert_eq!(again.large, theme.large);
            assert_eq!(again.files.len(), 2);
        }
    }

    #[test]
    fn what_is_not_a_theme_is_refused() {
        for bytes in [b"llama".to_vec(), zip(&[("plugin.json", b"{}")])] {
            assert!(Package::from_bytes("a", bytes).is_err());
        }
        let long = vec![b' '; LONGEST_DESCRIPTION as usize + 1];
        let long = Package::from_bytes("a", zip(&[("theme.toml", &long)]));
        assert!(matches!(long, Err(Error::TooLarge)));
        let folder = folder("none");
        assert!(matches!(Package::read(&folder), Err(Error::Unknown)));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_picture_alone_is_a_theme() {
        let folder = folder("picture");
        let path = folder.join("Blue sky.PNG");
        fs::write(&path, png(64, 36)).unwrap();
        let theme = Package::read(&path).unwrap();
        assert_eq!(
            (theme.name.as_str(), &theme.problems[..]),
            ("Blue sky", &[][..])
        );
        assert!(matches!(theme.large.window.background, Fill::Picture(_)));
        assert_eq!(theme.small.window, theme.large.window);
        // Written, then read from its folder.
        let copy = folder.join("copy");
        theme.write(&copy).unwrap();
        assert!(is_theme(&copy) && !is_theme(&path));
        let again = Package::read(&copy).unwrap();
        assert_eq!(again.large, theme.large);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_copy_has_everything_and_looks_the_same() {
        let text = "name = \"One\"\n[colors]\nbackground = \"#7d0b22\"\naccent = \"#f0a13a\"\nblue = \"#38b3c8\"\n\
                    [spectrum]\nbars = [\"blue\", \"accent\"]\n[window]\nrounding = 3\n\
                    background = { from = \"blue\", to = \"line\", angle = 45.5 }\n\
                    [position]\nhandle = { size = 30 }\n[small.position]\nsize = 20\n[small.song]\ntitle = \"blue\"\n";
        for theme in [read(text), Package::dark()] {
            let copy = theme.with_everything("A \"copy\"");
            let text = String::from_utf8(copy.files[DESCRIPTION].clone()).unwrap();
            let again = read(&text);
            assert_eq!(again.problems, [], "{text}");
            assert_eq!(again.name, "A \"copy\"");
            assert_eq!(again.large, theme.large, "{text}");
            assert_eq!(again.small, theme.small, "{text}");
            assert_eq!(again.colors, theme.colors);
            assert!(text.contains("# numbers and durations"));
        }
        // Nothing else changes in that of the program.
        let copy = Package::dark().with_everything("Dark");
        let copy = String::from_utf8(copy.files[DESCRIPTION].clone()).unwrap();
        assert_eq!(copy, DARK);
    }
}
