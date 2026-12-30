//! Writes the skin of Power Llama as bitmaps, to start a new skin from it:
//!
//!     cargo run --example export_skin -- my-skin
//!
//! A zip of the folder, renamed to .wsz, is a skin.

use std::fs;
use std::path::PathBuf;

use power_llama::skin::Skin;
use power_llama::skin::sprites::Sheet;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder: PathBuf = std::env::args_os().nth(1).ok_or("Which folder?")?.into();
    fs::create_dir_all(&folder)?;
    let skin = Skin::builtin();
    for sheet in Sheet::ALL {
        let canvas = skin.sheet(sheet);
        let picture =
            image::RgbImage::from_fn(canvas.width as u32, canvas.height as u32, |x, y| {
                let [r, g, b, _] = canvas.get(x as i32, y as i32).unwrap_or_default();
                image::Rgb([r, g, b])
            });
        picture.save(folder.join(format!("{}.bmp", sheet.files()[0])))?;
    }
    let lines = skin
        .vis_colors
        .map(|[r, g, b, _]| format!("{r},{g},{b},\n"));
    fs::write(folder.join("viscolor.txt"), lines.concat())?;
    let hex = |[r, g, b, _]: [u8; 4]| format!("#{r:02X}{g:02X}{b:02X}");
    let colors = &skin.playlist;
    let text = format!(
        "[Text]\nNormal={}\nCurrent={}\nNormalBG={}\nSelectedBG={}\nFont=Arial\n",
        hex(colors.normal),
        hex(colors.current),
        hex(colors.normal_bg),
        hex(colors.selected_bg),
    );
    fs::write(folder.join("pledit.txt"), text)?;
    Ok(())
}
