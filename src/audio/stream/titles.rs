//! What radios say about what they play: ICY metadata in MP3 and AAC, comments in Ogg.

use crate::playlist::formats::decode;

/// A name or a title, on a single line.
pub fn text(bytes: &[u8]) -> String {
    let text = decode(bytes).replace(char::is_control, " ");
    text.trim().to_owned()
}

/// From `StreamTitle='Artist - Title';StreamUrl='';`, filled with zeros. `None` when there is no title
/// in it, not even an empty one.
pub fn from_icy(data: &[u8]) -> Option<String> {
    const START: &[u8] = b"StreamTitle='";
    let start = data.windows(START.len()).position(|part| part == START)? + START.len();
    let data = &data[start..];
    // Titles have quotes too.
    let end = data.windows(2).position(|part| part == b"';");
    let end = end.or_else(|| data.iter().rposition(|&byte| byte == b'\''));
    Some(text(&data[..end?]))
}

/// From the second packet of an Ogg sound: the comments of Vorbis or Opus. It may be cut.
pub fn from_comments(packet: &[u8]) -> Option<String> {
    let packet = [&b"\x03vorbis"[..], b"OpusTags"]
        .iter()
        .find_map(|start| packet.strip_prefix(*start))?;
    let mut left = packet;
    let number = |left: &mut &[u8]| {
        let (bytes, rest) = left.split_first_chunk()?;
        *left = rest;
        usize::try_from(u32::from_le_bytes(*bytes)).ok()
    };
    let program = number(&mut left)?;
    left = left.get(program..)?;
    let count = number(&mut left)?;
    let (mut artist, mut title) = (None, None);
    for _ in 0..count {
        let Some(length) = number(&mut left) else {
            break;
        };
        let Some((comment, rest)) = left.split_at_checked(length) else {
            break;
        };
        left = rest;
        let Some(at) = comment.iter().position(|&byte| byte == b'=') else {
            continue;
        };
        let value = Some(text(&comment[at + 1..])).filter(|text| !text.is_empty());
        match comment[..at].to_ascii_lowercase().as_slice() {
            b"artist" => artist = artist.or(value),
            b"title" => title = title.or(value),
            _ => {}
        }
    }
    match (artist, title) {
        (Some(artist), Some(title)) => Some(format!("{artist} - {title}")),
        // Empty too: the title of the sound before is over.
        (_, title) => Some(title.unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_icy() {
        let title = |data: &[u8]| from_icy(data);
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(
            title(b"StreamTitle='It's - Rock 'n' Roll';StreamUrl='http://a/';\0\0"),
            some("It's - Rock 'n' Roll")
        );
        assert_eq!(title(b"StreamTitle='\xc9t\xe9';\0"), some("Été"));
        assert_eq!(title("StreamTitle='Été'\0".as_bytes()), some("Été"));
        assert_eq!(title(b"StreamTitle='';"), some(""));
        assert_eq!(title(b"StreamUrl='';"), None);
        assert_eq!(title(b"StreamTitle='"), None);
        assert_eq!(title(b""), None);
    }

    #[test]
    fn reads_comments() {
        let packet = |comments: &[&str]| {
            let mut packet = b"OpusTags\x02\0\0\0me".to_vec();
            packet.extend((comments.len() as u32).to_le_bytes());
            for comment in comments {
                packet.extend((comment.len() as u32).to_le_bytes());
                packet.extend(comment.as_bytes());
            }
            packet
        };
        let both = packet(&["ARTIST=Björk", "Title=Jóga", "PICTURE=long"]);
        assert_eq!(from_comments(&both).unwrap(), "Björk - Jóga");
        assert_eq!(
            from_comments(&both[..both.len() - 5]).unwrap(),
            "Björk - Jóga"
        );
        assert_eq!(from_comments(&packet(&["title=A=B"])).unwrap(), "A=B");
        assert_eq!(from_comments(&packet(&["artist=A"])).unwrap(), "");
        assert_eq!(from_comments(b"OpusTags\xff\xff\xff\xff"), None);
        assert_eq!(from_comments(b"something else"), None);
    }
}
