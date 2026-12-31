//! Finds entries of the playlist from a few words.

use icu_normalizer::DecomposingNormalizerBorrowed;

use super::Playlist;

/// The entries of a playlist, ready to be searched as one types.
#[derive(Default)]
pub struct Index {
    /// Title and name of the file.
    texts: Vec<String>,
}

impl Index {
    pub fn new(playlist: &Playlist) -> Self {
        let entries = playlist.entries().iter();
        let texts = entries.map(|entry| {
            let file = entry.path.file_name().unwrap_or_default();
            simplify(&format!("{}\n{}", entry.title, file.to_string_lossy()))
        });
        Self {
            texts: texts.collect(),
        }
    }

    /// Lines of the entries that have all the words, in any order.
    pub fn find(&self, words: &str) -> Vec<usize> {
        let words = simplify(words);
        let words: Vec<&str> = words.split_whitespace().collect();
        let texts = self.texts.iter().enumerate();
        texts
            .filter(|(_, text)| words.iter().all(|word| text.contains(word)))
            .map(|(line, _)| line)
            .collect()
    }
}

/// Without accents, capitals, nor other ways to write the same letters.
pub fn simplify(text: &str) -> String {
    let mut simple = String::with_capacity(text.len());
    for c in DecomposingNormalizerBorrowed::new_nfkd()
        .normalize(text)
        .chars()
        .flat_map(char::to_lowercase)
    {
        match c {
            // Accents, which follow their letter.
            '\u{300}'..='\u{36f}' => {}
            'œ' => simple += "oe",
            'æ' => simple += "ae",
            'ß' => simple += "ss",
            'ø' => simple.push('o'),
            'ł' => simple.push('l'),
            '’' => simple.push('\''),
            c => simple.push(c),
        }
    }
    simple
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn finds_words_in_any_order_without_accents() {
        let mut list = Playlist::default();
        for name in ["Édith - La Vie", "Cœur d’été", "Vietnam", "Björk - Jóga"] {
            list.add(Path::new(&format!("{name}.mp3")));
        }
        let index = Index::new(&list);
        assert_eq!(index.find("vie edith"), [0]);
        assert_eq!(index.find("VIE"), [0, 2]);
        assert_eq!(index.find("coeur d'ete"), [1]);
        assert_eq!(index.find("bjork mp3"), [3]);
        assert_eq!(index.find("jóga"), [3]);
        assert_eq!(index.find("  "), [0, 1, 2, 3]);
        assert!(index.find("vie bjork").is_empty());
    }
}
