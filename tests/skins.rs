//! Loads skins as they are found: archives and folders, complete or not.

use std::io::{Cursor, Write as _};

use power_llama::render::main_window::{self, MainView};
use power_llama::skin::sprites::Sheet;
use power_llama::skin::{Skin, SkinError};
use power_llama::visualizer::Visualizer;

const RED: [u8; 3] = [200, 10, 20];

fn bmp(width: u32, height: u32) -> Vec<u8> {
    let picture = image::RgbImage::from_pixel(width, height, image::Rgb(RED));
    let mut bytes = Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Bmp)
        .unwrap();
    bytes.into_inner()
}

/// A bitmap of 256 colors, as most skins have. The `image` crate only writes 24 bits here.
fn paletted_bmp(width: u32, height: u32) -> Vec<u8> {
    let stride = width.div_ceil(4) * 4;
    let offset = 14 + 40 + 256 * 4;
    let size = stride * height;
    let mut b = b"BM".to_vec();
    for n in [offset + size, 0, offset, 40, width, height] {
        b.extend(n.to_le_bytes());
    }
    b.extend([1, 0, 8, 0]);
    for n in [0, size, 0, 0, 256, 0] {
        b.extend(n.to_le_bytes());
    }
    for i in 0..256 {
        b.extend(if i == 7 {
            [RED[2], RED[1], RED[0], 0]
        } else {
            [0; 4]
        });
    }
    b.extend(std::iter::repeat_n(7, size as usize));
    b
}

fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn pixel(skin: &Skin, x: i32, y: i32) -> [u8; 4] {
    let canvas = main_window::draw(skin, &MainView::default(), &Visualizer::default());
    canvas.get(x, y).unwrap()
}

#[test]
fn loads_an_archive() {
    let bytes = archive(&[
        // Any case, and maybe in a folder.
        ("My Skin/MAIN.BMP", &paletted_bmp(275, 116)),
        ("My Skin/Viscolor.TXT", b"1,2,3,\n"),
        ("My Skin/pledit.txt", b"[Text]\r\nNormal=#112233\r\n"),
        ("My Skin/readme.txt", b"hello"),
    ]);
    let skin = Skin::from_bytes(&bytes).unwrap();
    assert_eq!(pixel(&skin, 5, 110), [200, 10, 20, 255]);
    assert_eq!(skin.vis_colors[0], [1, 2, 3, 255]);
    assert_eq!(skin.playlist.normal, [0x11, 0x22, 0x33, 255]);
    // What is missing comes from the skin of Power Llama.
    let own = Skin::builtin();
    assert_eq!(skin.sheet(Sheet::PosBar), own.sheet(Sheet::PosBar));
}

#[test]
fn loads_a_folder() {
    let folder = std::env::temp_dir().join(format!("power-llama-skin-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("Main.bmp"), bmp(275, 116)).unwrap();
    let skin = Skin::load(&folder);
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(pixel(&skin.unwrap(), 5, 110), [200, 10, 20, 255]);
}

#[test]
fn follows_the_rules_of_winamp() {
    let numbers = archive(&[("numbers.bmp", &bmp(99, 13))]);
    assert!(!Skin::from_bytes(&numbers).unwrap().extended_numbers);
    let both = archive(&[
        ("numbers.bmp", &bmp(99, 13)),
        ("nums_ex.bmp", &bmp(108, 13)),
    ]);
    let both = Skin::from_bytes(&both).unwrap();
    assert!(both.extended_numbers);
    assert_eq!(both.sheet(Sheet::Numbers).width, 108);
    // Without balance.bmp, the balance looks like the volume.
    let volume = Skin::from_bytes(&archive(&[("volume.bmp", &bmp(68, 433))])).unwrap();
    assert_eq!(volume.sheet(Sheet::Balance), volume.sheet(Sheet::Volume));
}

#[test]
fn cuts_windows_with_region_txt() {
    let region = b"[Normal]\nNumPoints=4\nPointList=10,0, 275,0, 275,116, 10,116\n";
    let bytes = archive(&[("main.bmp", &bmp(275, 116)), ("region.txt", region)]);
    let skin = Skin::from_bytes(&bytes).unwrap();
    assert_eq!(pixel(&skin, 9, 110), [0; 4]);
    assert_eq!(pixel(&skin, 10, 110), [200, 10, 20, 255]);
}

#[test]
fn bitmaps_of_any_size_are_drawn() {
    let names = Sheet::ALL.map(|sheet| format!("{}.bmp", sheet.files()[0]));
    let tiny = bmp(3, 2);
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &tiny[..])).collect();
    let skin = Skin::from_bytes(&archive(&files)).unwrap();
    pixel(&skin, 0, 0);
}

#[test]
fn reads_text_files_in_utf16() {
    let text = "[Text]\r\nNormal=#112233\r\n";
    for (mark, bytes) in [
        ([0xff, 0xfe], u16::to_le_bytes as fn(u16) -> [u8; 2]),
        ([0xfe, 0xff], u16::to_be_bytes),
    ] {
        let mut file = mark.to_vec();
        file.extend(text.encode_utf16().flat_map(bytes));
        let skin = archive(&[("main.bmp", &bmp(275, 116)), ("pledit.txt", &file)]);
        let skin = Skin::from_bytes(&skin).unwrap();
        assert_eq!(skin.playlist.normal, [0x11, 0x22, 0x33, 255]);
    }
}

#[test]
fn title_buttons_at_rest_come_from_the_title_bar() {
    // Only the title bars are red, not the buttons on their left.
    let mut picture = image::RgbImage::new(344, 87);
    for (x, _, pixel) in picture.enumerate_pixels_mut() {
        if x >= 27 {
            *pixel = image::Rgb(RED);
        }
    }
    let mut bytes = Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Bmp)
        .unwrap();
    let skin = Skin::from_bytes(&archive(&[("titlebar.bmp", bytes.get_ref())])).unwrap();
    for x in [10, 248, 258, 268] {
        assert_eq!(pixel(&skin, x, 7), [200, 10, 20, 255]);
    }
}

#[test]
fn a_font_too_narrow_leaves_no_hole() {
    let skin = Skin::from_bytes(&archive(&[("text.bmp", &bmp(150, 18))])).unwrap();
    for x in 111..265 {
        assert_eq!(pixel(&skin, x, 30)[3], 255, "{x}");
    }
}

#[test]
fn refuses_other_files() {
    assert!(matches!(
        Skin::from_bytes(b"not a zip"),
        Err(SkinError::Archive(_))
    ));
    let modern = archive(&[("skin.xml", b"<WinampAbstractionLayer/>")]);
    assert!(matches!(
        Skin::from_bytes(&modern),
        Err(SkinError::NotASkin)
    ));
    let broken = archive(&[("main.bmp", b"BM broken")]);
    assert!(matches!(
        Skin::from_bytes(&broken),
        Err(SkinError::NotASkin)
    ));
}
