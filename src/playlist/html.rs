//! The playlist as a web page.

use super::Entry;
use crate::render::duration_text;

const STYLE: &str = "\
:root { color-scheme: light dark; font-family: sans-serif; }
body { max-width: 45em; margin: 2em auto; padding: 0 1em; }
li { padding: 0.15em 0; }
li span { float: right; margin-left: 1em; font-variant-numeric: tabular-nums; }";

/// `language`: code of that of the texts. `summary`: under the title.
pub fn page(entries: &[Entry], language: &str, title: &str, summary: &str) -> String {
    let (title, summary) = (escape(title), escape(summary));
    let mut page = format!(
        "<!DOCTYPE html>\n<html lang=\"{language}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width\">\n<title>{title}</title>\n\
         <style>\n{STYLE}\n</style>\n</head>\n<body>\n<h1>{title}</h1>\n<p>{summary}</p>\n<ol>\n"
    );
    for entry in entries {
        let duration = entry.seconds.map(duration_text);
        let duration = duration.map(|text| format!("<span>{text}</span>"));
        page += &format!(
            "<li>{}{}</li>\n",
            duration.unwrap_or_default(),
            escape(&entry.title)
        );
    }
    page + "</ol>\n</body>\n</html>\n"
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_only_text() {
        let entry = |title: &str, seconds| Entry {
            id: 1,
            path: "a.mp3".into(),
            title: title.to_owned(),
            album: None,
            seconds,
            read: false,
        };
        let entries = [entry("Tom & <b>Jerry</b>", Some(65)), entry("Été", None)];
        let page = page(&entries, "fr", "Liste", "2 fichiers");
        assert!(page.contains("<li><span>1:05</span>Tom &amp; &lt;b&gt;Jerry&lt;/b&gt;</li>"));
        assert!(page.contains("<li>Été</li>"));
        assert!(page.contains("<html lang=\"fr\">"));
    }
}
