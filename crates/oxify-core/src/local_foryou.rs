//! What the listener does with local songs and the mixes made from it.
//!
//! The counts live in a small file in the app data folder. Reading and writing it is up to the
//! caller, outside the frame loop; this module only classifies, stores and builds the mixes.

use crate::catalog::Track;
use crate::local_files;
use crate::user_data;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

/// A song left before this was skipped.
const SKIPPED_BEFORE_MS: u64 = 30_000;
/// A song heard up to this share of its length, or to within four seconds of its end, was played.
const PLAYED_SHARE: u64 = 85;
/// How close to the end a song counts as finished even if it is shorter than the share allows.
const FINISHED_WITHIN_MS: u64 = 4_000;
/// Songs of one listening session belong together if they ended this close to each other.
const SESSION_WINDOW_SECS: u64 = 8 * 3600;
/// A mix longer than this is cut.
const MAX_SONGS: usize = 50;
/// A mix shorter than this is not worth showing.
const MIN_SONGS: usize = 3;

/// What the listener did with one local song.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stat {
    pub plays: u32,
    pub skips: u32,
    pub listened_ms: u64,
    /// When it last ended, in seconds since 1970.
    pub last: u64,
}

impl Stat {
    /// How much the listener seems to like a song. A skip weighs more than a play.
    pub fn score(&self) -> f32 {
        self.plays as f32 * 2. - self.skips as f32 * 3. + (self.listened_ms as f32 / 600_000.).min(3.)
    }

    /// A song the listener keeps leaving.
    pub fn unwanted(&self) -> bool {
        self.skips >= 2 && self.skips > self.plays
    }
}

/// The song that just stopped playing and the state it was in when it did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    pub uri: String,
    pub position_ms: u64,
    pub duration_ms: u64,
}

/// Follows what plays and reports a local song when the next one starts.
#[derive(Debug, Default)]
pub struct Tracker {
    /// The song that plays, how far it came and how long it is.
    current: Option<(String, u64, u64)>,
}

impl Tracker {
    /// Feeds the current playback state. Returns the local song that ended when it changed.
    pub fn observe(&mut self, uri: Option<&str>, position_ms: u64, duration_ms: u64) -> Option<Ended> {
        let same = match (&self.current, uri) {
            (Some((now, _, _)), Some(next)) => now == next,
            (None, None) => true,
            _ => false,
        };
        if same {
            if let Some(current) = self.current.as_mut() {
                current.1 = position_ms;
                current.2 = duration_ms.max(current.2);
            }
            return None;
        }
        let ended = self.current.take();
        self.current = uri.map(|u| (u.to_owned(), position_ms, duration_ms));
        let (uri, position_ms, duration_ms) = ended?;
        if !local_files::is_local_uri(&uri) || duration_ms == 0 {
            return None;
        }
        Some(Ended { uri, position_ms, duration_ms })
    }
}

/// Counts the end of a local song. Always updates the time and heard length; returns whether the
/// song was played or skipped.
pub fn record(stats: &mut HashMap<String, Stat>, ended: &Ended, now: u64) -> bool {
    let heard_all = ended.position_ms * 100 >= ended.duration_ms * PLAYED_SHARE
        || ended.duration_ms.saturating_sub(ended.position_ms) <= FINISHED_WITHIN_MS;
    let skipped = !heard_all && ended.position_ms < SKIPPED_BEFORE_MS;
    let stat = stats.entry(ended.uri.clone()).or_default();
    stat.listened_ms += ended.position_ms;
    stat.last = now;
    if heard_all {
        stat.plays += 1;
    } else if skipped {
        stat.skips += 1;
    }
    heard_all || skipped
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn stats_path() -> PathBuf {
    user_data::data_dir().join("local_stats.json")
}

pub fn load_stats() -> HashMap<String, Stat> {
    load_stats_from(&stats_path())
}

pub fn save_stats(stats: &HashMap<String, Stat>) -> io::Result<()> {
    save_stats_to(&stats_path(), stats)
}

fn load_stats_from(path: &Path) -> HashMap<String, Stat> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save_stats_to(path: &Path, stats: &HashMap<String, Stat>) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let bytes = serde_json::to_vec(stats).map_err(io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, path)
}

/// A mix of local songs made from what the listener played and skipped.
#[derive(Clone, Debug)]
pub struct Mix {
    pub kind: MixKind,
    /// The first distinct artists on it, up to three.
    pub artists: Vec<String>,
    /// More than those artists appear on it.
    pub more_artists: bool,
    /// Indices into the list of local songs.
    pub songs: Vec<usize>,
    pub color: u32,
}

impl Mix {
    /// A stable name for the mix while it is shown.
    pub fn key(&self) -> String {
        self.kind.key()
    }
}

/// Which mix this is and, where it depends on a song or an artist, on what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MixKind {
    OnRepeat,
    BecausePlayed { title: String },
    LastSession,
    HeardALot { artist: String },
    ArtistMix { artist: String },
    FreshPicks,
    ShortAndSweet,
    LongListens,
    Shuffle,
}

impl MixKind {
    pub fn key(&self) -> String {
        match self {
            Self::OnRepeat => "repeat".into(),
            Self::BecausePlayed { title } => format!("because:{title}"),
            Self::LastSession => "session".into(),
            Self::HeardALot { artist } => format!("heard:{artist}"),
            Self::ArtistMix { artist } => format!("artist:{artist}"),
            Self::FreshPicks => "fresh".into(),
            Self::ShortAndSweet => "short".into(),
            Self::LongListens => "long".into(),
            Self::Shuffle => "shuffle".into(),
        }
    }
}

/// A number from 0 to 1 that stays the same for a song on one day, and changes from day to day.
fn jitter(uri: &str, day: u64, salt: u64) -> f32 {
    let mut h = 0xcbf2_9ce4_8422_2325 ^ day.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ salt;
    for b in uri.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    (h % 997) as f32 / 997.
}

fn artists_of(ts: &[Track], songs: &[usize]) -> (Vec<String>, bool) {
    let mut names: Vec<String> = Vec::new();
    for &i in songs {
        let name = &ts[i].artist_names;
        if !names.iter().any(|n| n == name) {
            names.push(name.clone());
            if names.len() == 3 {
                break;
            }
        }
    }
    let more = songs
        .iter()
        .any(|&i| !names.iter().any(|n| n == &ts[i].artist_names));
    (names, more)
}

/// Every mix there is material for. `day` is the number of the day, so the shuffled ones change
/// daily.
pub fn build(ts: &[Track], stats: &HashMap<String, Stat>, day: u64) -> Vec<Mix> {
    let stat = |i: usize| stats.get(&ts[i].uri).copied().unwrap_or_default();
    let shuffled = |salt: u64| {
        move |a: &usize, b: &usize| {
            jitter(&ts[*b].uri, day, salt).total_cmp(&jitter(&ts[*a].uri, day, salt))
        }
    };
    let mut mixes = Vec::new();
    let mut add = |kind: MixKind, mut songs: Vec<usize>, color: u32| {
        if songs.len() >= MIN_SONGS {
            songs.truncate(MAX_SONGS);
            let (artists, more_artists) = artists_of(ts, &songs);
            mixes.push(Mix { kind, artists, more_artists, songs, color });
        }
    };

    let mut repeat: Vec<usize> = (0..ts.len()).filter(|&i| stat(i).plays > 0).collect();
    repeat.sort_by(|&a, &b| stat(b).plays.cmp(&stat(a).plays));
    add(MixKind::OnRepeat, repeat, 0xcdf564);

    if let Some(top) = (0..ts.len()).filter(|&i| stat(i).plays >= 2).max_by_key(|&i| stat(i).plays) {
        let mut same: Vec<usize> = (0..ts.len())
            .filter(|&i| i != top && ts[i].artist_names == ts[top].artist_names)
            .collect();
        same.sort_by(shuffled(6));
        same.insert(0, top);
        add(
            MixKind::BecausePlayed { title: ts[top].title.clone() },
            same,
            0xff9f8a,
        );
    }

    let newest = (0..ts.len()).map(|i| stat(i).last).max().unwrap_or(0);
    if newest > 0 {
        let mut session: Vec<usize> = (0..ts.len())
            .filter(|&i| stat(i).last > 0 && newest - stat(i).last <= SESSION_WINDOW_SECS)
            .collect();
        session.sort_by(|&a, &b| stat(b).last.cmp(&stat(a).last));
        add(MixKind::LastSession, session, 0x5aa9ff);
    }

    let mut heard: HashMap<&str, u32> = HashMap::new();
    for i in 0..ts.len() {
        *heard.entry(ts[i].artist_names.as_str()).or_default() += stat(i).plays;
    }
    let mut top_artists: Vec<(&str, u32)> = heard
        .into_iter()
        .filter(|(a, n)| *n > 0 && *a != "Unknown artist")
        .collect();
    top_artists.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    for (k, (artist, _)) in top_artists.into_iter().take(3).enumerate() {
        let mut songs: Vec<usize> = (0..ts.len())
            .filter(|&i| ts[i].artist_names == artist)
            .collect();
        songs.sort_by(|&a, &b| {
            stat(b)
                .plays
                .cmp(&stat(a).plays)
                .then_with(|| shuffled(4)(&a, &b))
        });
        let kind = if k == 0 {
            MixKind::HeardALot { artist: artist.to_owned() }
        } else {
            MixKind::ArtistMix { artist: artist.to_owned() }
        };
        add(kind, songs, [0xd8d0ff, 0xffb4c8, 0xa8e6a1][k]);
    }

    let mut fresh: Vec<usize> = (0..ts.len())
        .filter(|&i| stat(i).plays == 0 && stat(i).skips == 0)
        .collect();
    fresh.sort_by(shuffled(2));
    add(MixKind::FreshPicks, fresh, 0xb79bff);

    let mut short: Vec<usize> = (0..ts.len())
        .filter(|&i| ts[i].duration_ms > 0 && ts[i].duration_ms < 180_000)
        .collect();
    short.sort_by(shuffled(7));
    add(MixKind::ShortAndSweet, short, 0x7fe0d0);

    let mut long: Vec<usize> = (0..ts.len()).filter(|&i| ts[i].duration_ms > 300_000).collect();
    long.sort_by(shuffled(8));
    add(MixKind::LongListens, long, 0xf4a6d7);

    let mut any: Vec<usize> = (0..ts.len()).filter(|&i| !stat(i).unwanted()).collect();
    any.sort_by(shuffled(5));
    add(MixKind::Shuffle, any, 0xffd166);
    mixes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(uri: &str, title: &str, artist: &str, duration_ms: u64) -> Track {
        Track {
            uri: uri.into(),
            title: title.into(),
            artist_names: artist.into(),
            duration_ms,
            ..Track::default()
        }
    }

    fn song(uri: &str, artist: &str, duration_ms: u64) -> Track {
        track(&format!("spotify:local:{uri}"), uri, artist, duration_ms)
    }

    #[test]
    fn a_skip_weighs_more_than_a_play() {
        let liked = Stat { plays: 2, ..Stat::default() };
        let left = Stat { plays: 2, skips: 2, ..Stat::default() };
        assert!(liked.score() > left.score());
    }

    #[test]
    fn songs_that_are_left_again_and_again_are_unwanted() {
        assert!(Stat { plays: 1, skips: 2, ..Stat::default() }.unwanted());
        assert!(!Stat { plays: 3, skips: 2, ..Stat::default() }.unwanted());
        assert!(!Stat { skips: 1, ..Stat::default() }.unwanted());
    }

    #[test]
    fn the_same_song_gets_the_same_number_on_one_day_and_another_the_next() {
        assert_eq!(jitter("a", 1, 2), jitter("a", 1, 2));
        assert_ne!(jitter("a", 1, 2), jitter("a", 2, 2));
        assert!((0. ..1.).contains(&jitter("a", 1, 2)));
    }

    #[test]
    fn a_finished_song_counts_as_played_and_an_early_one_as_skipped() {
        let mut stats = HashMap::new();
        let played = Ended {
            uri: "spotify:local:a".into(),
            position_ms: 90_000,
            duration_ms: 100_000,
        };
        assert!(record(&mut stats, &played, 500));
        assert_eq!(stats["spotify:local:a"].plays, 1);
        assert_eq!(stats["spotify:local:a"].skips, 0);
        let skipped = Ended {
            uri: "spotify:local:b".into(),
            position_ms: 12_000,
            duration_ms: 100_000,
        };
        assert!(record(&mut stats, &skipped, 600));
        assert_eq!(stats["spotify:local:b"].skips, 1);
        // Left in the middle: only the heard length and time are kept.
        let left = Ended {
            uri: "spotify:local:c".into(),
            position_ms: 50_000,
            duration_ms: 100_000,
        };
        assert!(!record(&mut stats, &left, 700));
        assert_eq!(stats["spotify:local:c"].listened_ms, 50_000);
        assert_eq!(stats["spotify:local:c"].plays, 0);
        assert_eq!(stats["spotify:local:c"].skips, 0);
        // Near the end counts as finished even below the share.
        let short = Ended {
            uri: "spotify:local:d".into(),
            position_ms: 7_000,
            duration_ms: 10_000,
        };
        assert!(record(&mut stats, &short, 800));
        assert_eq!(stats["spotify:local:d"].plays, 1);
    }

    #[test]
    fn the_tracker_reports_only_local_songs_that_end() {
        let mut tracker = Tracker::default();
        assert!(tracker.observe(Some("spotify:track:x"), 10_000, 100_000).is_none());
        assert!(tracker.observe(Some("spotify:local:a"), 10_000, 100_000).is_none());
        let ended = tracker.observe(Some("spotify:track:y"), 0, 100_000).expect("ended");
        assert_eq!(ended.uri, "spotify:local:a");
        assert_eq!(ended.position_ms, 10_000);
        assert_eq!(ended.duration_ms, 100_000);
        // Leaving a local song for nothing counts too, and a zero length is ignored.
        assert!(tracker.observe(None, 0, 0).is_none());
        assert!(tracker.observe(Some("spotify:local:b"), 5_000, 0).is_none());
        assert!(tracker.observe(Some("spotify:local:c"), 0, 10_000).is_none());
        let ended = tracker.observe(Some("spotify:local:d"), 3_000, 90_000).expect("ended c");
        assert_eq!(ended.uri, "spotify:local:c");
        // Staying on the same song reports nothing, however often it is observed.
        assert!(tracker.observe(Some("spotify:local:d"), 3_500, 90_000).is_none());
        assert!(tracker.observe(Some("spotify:local:d"), 4_000, 90_000).is_none());
    }

    #[test]
    fn mixes_follow_plays_skips_and_duration() {
        let ts = vec![
            song("a", "Juno", 120_000),
            song("b", "Juno", 240_000),
            song("c", "Juno", 320_000),
            song("d", "Vera", 150_000),
            song("e", "Vera", 400_000),
            song("f", "Night", 100_000),
            song("g", "Night", 200_000),
            song("h", "Sky", 360_000),
            song("i", "Sky", 210_000),
        ];
        let mut stats = HashMap::new();
        stats.insert("spotify:local:a".into(), Stat { plays: 3, last: 100, ..Stat::default() });
        stats.insert("spotify:local:b".into(), Stat { plays: 1, last: 200, ..Stat::default() });
        stats.insert("spotify:local:c".into(), Stat { plays: 0, skips: 3, last: 300, ..Stat::default() });
        stats.insert("spotify:local:d".into(), Stat { plays: 2, last: 400, ..Stat::default() });
        stats.insert("spotify:local:e".into(), Stat { plays: 1, last: 500, ..Stat::default() });

        let mixes = build(&ts, &stats, 1);
        let on_repeat = mixes.iter().find(|m| m.kind == MixKind::OnRepeat).expect("on repeat");
        assert_eq!(on_repeat.songs[0], 0, "most played first");
        assert_eq!(on_repeat.songs.len(), 4);
        let because = mixes
            .iter()
            .find(|m| matches!(m.kind, MixKind::BecausePlayed { .. }))
            .expect("because you played");
        assert!(matches!(&because.kind, MixKind::BecausePlayed { title } if title == "a"));
        assert_eq!(because.songs[0], 0, "the song itself comes first");
        assert!(because.songs.contains(&1));
        let session = mixes.iter().find(|m| m.kind == MixKind::LastSession).expect("session");
        assert_eq!(session.songs, vec![4, 3, 2, 1, 0]);
        let heard = mixes
            .iter()
            .find(|m| matches!(&m.kind, MixKind::HeardALot { artist } if artist == "Juno"))
            .expect("top artist");
        assert_eq!(&heard.songs, &[0, 1, 2]);
        let fresh = mixes.iter().find(|m| m.kind == MixKind::FreshPicks).expect("fresh");
        assert!(fresh.songs.contains(&5) && fresh.songs.contains(&6));
        assert!(!fresh.songs.contains(&0) && !fresh.songs.contains(&2));
        let short = mixes.iter().find(|m| m.kind == MixKind::ShortAndSweet).expect("short");
        assert!(short.songs.iter().all(|&i| ts[i].duration_ms < 180_000));
        let long = mixes.iter().find(|m| m.kind == MixKind::LongListens).expect("long");
        assert!(long.songs.iter().all(|&i| ts[i].duration_ms > 300_000));
        let shuffle = mixes.iter().find(|m| m.kind == MixKind::Shuffle).expect("shuffle");
        assert!(!shuffle.songs.contains(&2), "unwanted songs are left out");
        // Same day gives the same shuffled order; another day changes it.
        let again = build(&ts, &stats, 1);
        assert_eq!(
            mixes.iter().map(|m| m.key()).collect::<Vec<_>>(),
            again.iter().map(|m| m.key()).collect::<Vec<_>>()
        );
        for a in mixes.iter().filter(|m| matches!(m.kind, MixKind::FreshPicks | MixKind::Shuffle | MixKind::ShortAndSweet | MixKind::LongListens)) {
            let b = again.iter().find(|m| m.kind == a.kind).expect("same mix");
            assert_eq!(a.songs, b.songs);
        }
        let tomorrow = build(&ts, &stats, 2);
        let order = |list: &[Mix]| {
            list.iter()
                .find(|m| m.kind == MixKind::Shuffle)
                .map(|m| m.songs.clone())
                .unwrap_or_default()
        };
        assert_ne!(order(&mixes), order(&tomorrow));
    }

    #[test]
    fn mixes_need_at_least_three_songs_and_keep_their_artists() {
        let ts = vec![song("a", "A", 60_000), song("b", "B", 60_000)];
        assert!(build(&ts, &HashMap::new(), 1).is_empty());
        let ts = vec![
            song("a", "A", 60_000),
            song("b", "B", 60_000),
            song("c", "C", 60_000),
            song("d", "D", 60_000),
        ];
        let mixes = build(&ts, &HashMap::new(), 1);
        let shuffle = mixes.iter().find(|m| m.kind == MixKind::Shuffle).expect("shuffle");
        assert_eq!(shuffle.artists.len(), 3);
        assert!(shuffle.more_artists);
    }

    #[test]
    fn the_file_round_trips_and_a_missing_one_is_empty() {
        let path = std::env::temp_dir().join(format!("oxify-local-stats-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert!(load_stats_from(&path).is_empty());
        let mut stats = HashMap::new();
        stats.insert(
            "spotify:local:a".into(),
            Stat { plays: 2, skips: 1, listened_ms: 1234, last: 99 },
        );
        save_stats_to(&path, &stats).expect("saved");
        let read = load_stats_from(&path);
        assert_eq!(read.get("spotify:local:a"), stats.get("spotify:local:a"));
        let _ = std::fs::remove_file(&path);
    }
}
