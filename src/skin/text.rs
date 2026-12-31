//! The bitmap font of skins (text.bmp): 31 characters of 5x6 pixels on 3 lines.

use super::canvas::Rect;

pub const CHAR_WIDTH: i32 = 5;
pub const CHAR_HEIGHT: i32 = 6;

/// Characters of the font, in the order of the bitmap. `\0`: nothing there.
pub const LINES: [&str; 3] = [
    "abcdefghijklmnopqrstuvwxyz\"@\0\0 ",
    // Both the dot and the comma are written with the 28th cell, not with the 12th.
    "0123456789\u{2026}\0:()-'!_+\\/[]^&%.=$#",
    "\u{e5}\u{f6}\u{e4}?*",
];

/// Place of `c` in the bitmap. Characters the font lacks look like their closest neighbor, or are blank.
pub fn cell(c: char) -> Rect {
    find(c).unwrap_or(BLANK)
}

const BLANK: Rect = at(30, 0);

fn find(c: char) -> Option<Rect> {
    let c = simplify(c);
    LINES.iter().enumerate().find_map(|(row, line)| {
        let column = line.chars().position(|known| known == c)?;
        Some(at(column as i32, row as i32))
    })
}

/// A character that the font lacks, for a font of the system to draw in the middle of its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glyph {
    pub c: char,
    /// It may go out of the text, on the left or on the right.
    pub place: Rect,
}

/// Number of cells of a character. Those of Chinese, Japanese and Korean need two.
fn cells(c: char) -> usize {
    let wide = matches!(c,
        '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{303e}' | '\u{3041}'..='\u{a4cf}'
        | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe6f}'
        | '\u{ff01}'..='\u{ff60}' | '\u{ffe0}'..='\u{ffe6}' | '\u{1f300}'..='\u{1faff}'
        | '\u{20000}'..='\u{3ffff}');
    if wide { 2 } else { 1 }
}

/// Whether a font of the system can draw it alone, in a cell. Others, such as Arabic, need their neighbors.
fn stands_alone(c: char) -> bool {
    let narrow = matches!(c,
        '\u{a1}'..='\u{24f}' | '\u{370}'..='\u{482}' | '\u{48a}'..='\u{556}'
        | '\u{1e00}'..='\u{1fff}' | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{205e}'
        | '\u{20a0}'..='\u{20bf}' | '\u{2100}'..='\u{2bff}' | '\u{ff61}'..='\u{ff9f}');
    (narrow || cells(c) == 2) && !c.is_whitespace()
}

/// Number of cells of a text.
pub fn width(text: &str) -> usize {
    text.chars().map(cells).sum()
}

/// The character of each cell, and the number of the cell in this character.
pub fn columns(text: &str) -> Vec<(char, usize)> {
    text.chars()
        .flat_map(|c| (0..cells(c)).map(move |part| (c, part)))
        .collect()
}

/// What the font lacks in a text drawn at `x`, `y`.
pub fn missing(columns: &[(char, usize)], x: i32, y: i32) -> Vec<Glyph> {
    let columns = columns.iter().enumerate();
    columns
        .filter(|(i, (c, part))| {
            // A text that scrolls may start in the middle of a character.
            (*part == 0 || *i == 0) && find(*c).is_none() && stands_alone(*c)
        })
        .map(|(i, (c, part))| {
            let x = x + (i as i32 - *part as i32) * CHAR_WIDTH;
            let place = Rect::new(x, y, cells(*c) as i32 * CHAR_WIDTH, CHAR_HEIGHT);
            Glyph { c: *c, place }
        })
        .collect()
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

    #[test]
    fn leaves_room_for_the_characters_it_lacks() {
        assert_eq!(width("a漢b"), 4);
        let text = columns("a漢b");
        assert_eq!(text, [('a', 0), ('漢', 0), ('漢', 1), ('b', 0)]);
        let glyph = |x| Glyph {
            c: '漢',
            place: Rect::new(x, 7, 10, 6),
        };
        assert_eq!(missing(&text, 100, 7), [glyph(105)]);
        // Half of it left the display.
        assert_eq!(missing(&text[2..], 100, 7), [glyph(95)]);
        assert_eq!(missing(&columns("é, (B) ~"), 0, 0), []);
        // One cell, and nothing for what cannot be drawn alone.
        assert_eq!(missing(&columns("ж\u{627}\u{3000}"), 0, 0).len(), 1);
    }
}
