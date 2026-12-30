//! The chips above the liked songs: moods and genres that Spotify finds among them, and the tags of the
//! songs that those are matched with.

use crate::mix::entries;
use crate::proto::{first_bytes, parse_fields};
use crate::{SpClient, SpotifyError};
use oxify_proto::endpoints::SPCLIENT_BASE;
use serde_json::Value;
use std::collections::HashMap;

/// Kind of `extended-metadata` with the tags of a song.
const DESCRIPTORS: u64 = 6;
/// Songs per request for tags.
pub const TAG_BATCH: usize = 300;

/// One chip: its name in the language of the account, and what it looks for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mood {
    pub title: String,
    pub query: String,
}
impl Mood {
    /// What it looks for. The query is read here, once for all songs.
    pub fn wanted(&self) -> Wanted {
        Wanted::read(&self.query)
    }
}
/// The tags that a chip looks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    Tag(String),
    All(Vec<Wanted>),
    Any(Vec<Wanted>),
}
impl Wanted {
    fn read(query: &str) -> Self {
        let query = query.trim();
        for (word, join) in [(" OR ", Self::Any as fn(Vec<Self>) -> Self), (" AND ", Self::All)] {
            let parts = split_outside(query, word);
            if parts.len() > 1 {
                return join(parts.into_iter().map(Self::read).collect());
            }
        }
        if let Some(inside) = query.strip_prefix('(').and_then(|q| q.strip_suffix(')')) {
            return Self::read(inside);
        }
        Self::Tag(query.strip_prefix("tags contains ").unwrap_or(query).trim().trim_matches(['"', '\'']).into())
    }
    /// Whether a song with these tags belongs to it.
    pub fn fits(&self, tags: &[String]) -> bool {
        match self {
            Self::Tag(tag) => !tag.is_empty() && tags.iter().any(|t| t.eq_ignore_ascii_case(tag)),
            Self::All(all) => all.iter().all(|w| w.fits(tags)),
            Self::Any(any) => any.iter().any(|w| w.fits(tags)),
        }
    }
}
/// The parts of a query between the words that stand in no brackets.
fn split_outside<'a>(query: &'a str, word: &str) -> Vec<&'a str> {
    let (mut parts, mut from, mut depth) = (Vec::new(), 0, 0);
    for (at, c) in query.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 && at >= from && query[at..].starts_with(word) => {
                parts.push(&query[from..at]);
                from = at + word.len()
            }
            _ => (),
        }
    }
    parts.push(&query[from..]);
    parts
}

fn parse_moods(v: &Value) -> Vec<Mood> {
    let text = |f: &Value, key: &str| f.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let all = v.get("contentFilters").and_then(Value::as_array).into_iter().flatten();
    all.map(|f| Mood { title: text(f, "title"), query: text(f, "query") }).filter(|m| !m.title.is_empty() && !m.query.is_empty()).collect()
}

/// The strongest words of a song say enough. The rest would put it under nearly every filter.
const MAX_TAGS: usize = 8;
/// Genre, mood and activity. Others name instruments, times and eras.
const WANTED: std::ops::RangeInclusive<u8> = 1..=3;

fn parse_tags(value: &[u8]) -> Vec<String> {
    let mut all: Vec<(f32, String)> = Vec::new();
    for word in parse_fields(value)
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f.num == 1 && f.wire == 2)
    {
        let Ok(fields) = parse_fields(word.bytes) else {
            continue;
        };
        let Some(text) = first_bytes(&fields, 1)
            .and_then(|b| std::str::from_utf8(b).ok())
            .map(str::trim)
            .filter(|t| !t.is_empty())
        else {
            continue;
        };
        let weight = fields
            .iter()
            .find(|f| f.num == 2 && f.wire == 5)
            .and_then(|f| f.bytes.try_into().ok())
            .map_or(0., f32::from_le_bytes);
        // Small numbers, either one by one or packed into one field.
        let types: Vec<u8> = fields
            .iter()
            .filter(|f| f.num == 3)
            .flat_map(|f| {
                if f.wire == 0 {
                    vec![f.varint as u8]
                } else {
                    f.bytes.to_vec()
                }
            })
            .collect();
        let wanted = types.is_empty() || types.iter().any(|t| WANTED.contains(t));
        if wanted && !all.iter().any(|(_, t)| t.eq_ignore_ascii_case(text)) {
            all.push((weight, text.to_owned()));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().take(MAX_TAGS).map(|(_, text)| text).collect()
}

impl SpClient {
    /// The chips for the liked songs of this account, in the order of Spotify.
    pub async fn liked_moods(&self) -> Result<Vec<Mood>, SpotifyError> {
        Ok(parse_moods(&self.api.get_json(&format!("{SPCLIENT_BASE}/content-filter/v1/liked-songs?subjective=true")).await?))
    }
    /// The tags of up to [`TAG_BATCH`] songs. A song without any is there too.
    pub async fn tags(&self, uris: &[String]) -> Result<HashMap<String, Vec<String>>, SpotifyError> {
        let raw = self.extended_metadata(uris, DESCRIPTORS).await?;
        let mut all: HashMap<_, _> = uris.iter().map(|u| (u.clone(), Vec::new())).collect();
        all.extend(entries(&raw)?.into_iter().map(|(uri, value)| (uri, parse_tags(value))));
        Ok(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::{field_bytes, field_string, field_varint};
    use serde_json::json;

    #[test]
    fn chips_find_songs_by_their_tags() {
        let moods = parse_moods(&json!({"contentFilters": [
            {"title": "Sad", "query": "tags contains sad"},
            {"title": "Alternative Pop", "query": "tags contains alternative pop"},
            {"title": "Loud", "query": "tags contains \"metal\" OR tags contains \"punk\""},
            {"title": "", "query": "tags contains x"}
        ]}));
        assert_eq!(moods.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(), ["Sad", "Alternative Pop", "Loud"]);
        let mut value = Vec::new();
        for tag in ["Sad", "alternative pop"] {
            let mut one = Vec::new();
            field_string(&mut one, 1, tag);
            field_bytes(&mut value, 1, &one);
        }
        let tags = parse_tags(&value);
        assert_eq!(tags, ["Sad", "alternative pop"]);
        assert_eq!(moods.iter().map(|m| m.wanted().fits(&tags)).collect::<Vec<_>>(), [true, true, false]);
        assert!(moods[2].wanted().fits(&["punk".into()]));
        assert!(!moods[0].wanted().fits(&["sadcore".into()]) && !moods[0].wanted().fits(&[]));
    }
    #[test]
    fn brackets_hold_a_query_together() {
        let fits = |query: &str, tags: &[&str]| {
            Wanted::read(query).fits(&tags.iter().map(|t| t.to_string()).collect::<Vec<_>>())
        };
        let both = "(tags contains \"metal\" OR tags contains \"punk\") AND tags contains live";
        assert!(fits(both, &["punk", "live"]) && !fits(both, &["metal"]) && !fits(both, &["live"]));
        let either = "tags contains metal OR (tags contains punk AND tags contains live)";
        assert!(fits(either, &["metal"]) && fits(either, &["punk", "live"]) && !fits(either, &["punk"]));
        assert!(fits("(tags contains a) AND (tags contains b)", &["a", "b"]) && !fits("", &["a"]));
    }

    #[test]
    fn genres_moods_and_activities_are_read_by_weight() {
        fn word(text: &str, weight: f32, types: &[u8], packed: bool) -> Vec<u8> {
            let mut out = Vec::new();
            field_string(&mut out, 1, text);
            out.push(2 << 3 | 5);
            out.extend(weight.to_le_bytes());
            if packed {
                field_bytes(&mut out, 3, types);
            } else {
                types.iter().for_each(|t| field_varint(&mut out, 3, u64::from(*t)));
            }
            out
        }
        let mut value = Vec::new();
        for w in [
            word("Chill", 0.4, &[2], true),
            word("piano", 0.9, &[4], true),
            word("indie rock", 0.8, &[1], false),
            word("chill", 0.3, &[2, 3], true),
            word("odd", 0.1, &[], true),
        ] {
            field_bytes(&mut value, 1, &w);
        }
        assert_eq!(parse_tags(&value), ["indie rock", "Chill", "odd"]);
        assert!(parse_tags(&[0xff, 0x01]).is_empty(), "nonsense has no words");
    }
}
