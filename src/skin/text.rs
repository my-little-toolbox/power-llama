//! The bitmap font of skins (text.bmp): 31 characters of 5x6 pixels on 3 lines.

use super::canvas::Rect;

pub const CHAR_WIDTH: i32 = 5;
pub const CHAR_HEIGHT: i32 = 6;

/// Characters of the font, in the order of the bitmap. `\0`: nothing there.
pub const LINES: [&str; 3] = [
    "abcdefghijklmnopqrstuvwxyz\"@\0\0 ",
    // Winamp writes both the dot and the comma with the 28th cell, not with the 12th.
    "0123456789\u{2026}\0:()-'!_+\\/[]^&%.=$#",
    "\u{e5}\u{f6}\u{e4}?*",
];

/// Place of `c` in the bitmap. Characters the font lacks look like their closest neighbor.
pub fn cell(c: char) -> Rect {
    let c = simplify(c);
    for (row, line) in LINES.iter().enumerate() {
        if let Some(column) = line.chars().position(|known| known == c) {
            return at(column as i32, row as i32);
        }
    }
    at(30, 0)
}

const fn at(column: i32, row: i32) -> Rect {
    Rect::new(
        column * CHAR_WIDTH,
        row * CHAR_HEIGHT,
        CHAR_WIDTH,
        CHAR_HEIGHT,
    )
}

/// The closest character that the fonts of skins have, in lower case.
pub fn simplify(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'à' | 'á' | 'â' | 'ã' => 'a',
        'æ' => 'ä',
        'ç' | 'č' | 'ć' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ě' | 'ę' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' | 'ń' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'œ' => 'o',
        'ø' => 'ö',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        'š' | 'ś' | 'ß' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'ł' => 'l',
        '\u{2019}' | '\u{2018}' | '`' => '\'',
        '\u{201c}' | '\u{201d}' | '«' | '»' => '"',
        '\u{2013}' | '\u{2014}' | '~' => '-',
        '{' | '<' => '(',
        '}' | '>' => ')',
        ';' => ':',
        '|' => '!',
        ',' => '.',
        c => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_characters() {
        assert_eq!(cell('A'), Rect::new(0, 0, 5, 6));
        assert_eq!(cell('é'), cell('e'));
        assert_eq!(cell('0'), Rect::new(0, 6, 5, 6));
        assert_eq!(cell('#'), Rect::new(150, 6, 5, 6));
        assert_eq!(cell('?'), Rect::new(15, 12, 5, 6));
        assert_eq!(cell('.'), Rect::new(135, 6, 5, 6));
        assert_eq!(cell(','), cell('.'));
        // Unknown characters are blank.
        assert_eq!(cell('漢'), cell(' '));
    }
}
