//! A list of songs from a file: a table, Spotify's export of your data, or only links.
use std::path::Path;

/// More than any list needs. Something else was chosen or dropped by mistake.
const MOST_BYTES: u64 = 16 << 20;
const ID: usize = 22;

/// The name of the file and the songs in it.
pub fn read(path: &Path) -> (String, Vec<String>) {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let small = std::fs::metadata(path).is_ok_and(|m| m.len() <= MOST_BYTES);
    let bytes = small.then(|| std::fs::read(path).ok()).flatten().unwrap_or_default();
    (name, songs(&String::from_utf8_lossy(&bytes)))
}

/// Every song that `text` links to, in its order.
fn songs(text: &str) -> Vec<String> {
    let mut all = Vec::new();
    for line in text.lines() {
        // A table may have the link and the URI of a song side by side.
        let mut last = "";
        for (at, word) in line.match_indices("track") {
            let (before, after) = (&line[..at], &line[at + word.len()..]);
            let link = before.rsplit(|c: char| c.is_whitespace() || "\"',;".contains(c)).next().unwrap_or_default();
            let known = after.starts_with(':') && link.ends_with("spotify:")
                || after.starts_with('/') && link.contains("open.spotify.com/") && link.ends_with('/');
            let id = after.get(1..).unwrap_or_default();
            let id = &id[..id.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(id.len())];
            if known && id.len() == ID && id != last {
                all.push(format!("spotify:track:{id}"));
                last = id
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0000000000000000000001";
    const B: &str = "0000000000000000000002";

    #[test]
    fn a_table_with_two_links_a_row_has_each_song_once() {
        let table = format!(
            "\u{feff}title,artists,link,uri\r\n\
             \"Track, one\",Ann,https://open.spotify.com/track/{A},spotify:track:{A}\r\n\
             Two,Bo,https://open.spotify.com/track/{B},spotify:track:{B}\r\n\
             One again,Ann,https://open.spotify.com/track/{A},spotify:track:{A}\r\n"
        );
        assert_eq!(songs(&table), [A, B, A].map(|id| format!("spotify:track:{id}")));
    }

    #[test]
    fn links_are_known_in_every_form() {
        for link in [
            format!("spotify:track:{A}"),
            format!("https://open.spotify.com/track/{A}?si=abc"),
            format!("https://open.spotify.com/intl-fr/track/{A}"),
            format!("  \"trackUri\": \"spotify:track:{A}\","),
        ] {
            assert_eq!(songs(&link), [format!("spotify:track:{A}")], "{link}");
        }
        assert_eq!(songs(&format!(r#"[{{"uri":"spotify:track:{A}"}},{{"uri":"spotify:track:{B}"}}]"#)).len(), 2);
    }

    #[test]
    fn nothing_else_is_taken_for_a_song() {
        for text in [
            "",
            "Soundtrack: the best tracks",
            "spotify:track:short",
            &format!("spotify:track:{A}9"),
            &format!("spotify:album:{A}"),
            &format!("https://example.com/track/{A}"),
            &format!("https://open.spotify.com/playlist/{A}"),
            "spotify:track:é",
            "spotify:track",
        ] {
            assert!(songs(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn a_file_gives_its_name_and_a_missing_one_no_songs() {
        let file = std::env::temp_dir().join(format!("oxify import {}.csv", std::process::id()));
        std::fs::write(&file, format!("spotify:track:{A}")).unwrap();
        let read_back = read(&file);
        let _ = std::fs::remove_file(&file);
        assert_eq!(read_back, (format!("oxify import {}", std::process::id()), vec![format!("spotify:track:{A}")]));
        assert!(read(&file).1.is_empty());
    }
}
