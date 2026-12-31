//! Songs at another tempo: all of them, or each at its own.

use oxify_core::catalog::Track;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use oxify_audio::SONG_PACE;

/// How many times as fast as they were recorded songs are played. They keep their key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Paces {
    pub all: f32,
    /// The BPM that all songs are brought to instead, as far as their own is known.
    pub all_bpm: Option<f32>,
    /// Songs with a pace of their own, by uri. 1 keeps one as it is while the others are changed.
    pub songs: BTreeMap<String, f32>,
    /// The BPM that songs were recorded at, learned while they play.
    #[serde(skip)]
    pub bpms: BTreeMap<String, f32>,
}
impl Default for Paces {
    fn default() -> Self {
        Self { all: 1., all_bpm: None, songs: BTreeMap::new(), bpms: BTreeMap::new() }
    }
}
impl Paces {
    /// Whether songs without a pace of their own are changed.
    pub fn changes_all(&self) -> bool {
        self.all != 1. || self.all_bpm.is_some()
    }
    /// The pace of a song that has none of its own.
    fn shared(&self, uri: &str) -> f32 {
        match (self.all_bpm, self.bpms.get(uri)) {
            // Shown as the same number, so the song stays as it is.
            (Some(target), Some(own)) if target.round() == own.round() => 1.,
            (Some(target), Some(own)) => target / own,
            (Some(_), None) => 1.,
            (None, _) => self.all,
        }
    }
    pub fn of(&self, uri: &str) -> f32 {
        let pace = self.songs.get(uri).copied().unwrap_or_else(|| self.shared(uri));
        if pace.is_finite() { pace.clamp(*SONG_PACE.start(), *SONG_PACE.end()) } else { 1. }
    }
    /// Gives one song its own pace.
    pub fn set(&mut self, uri: &str, pace: f32) {
        if pace == self.shared(uri) {
            self.songs.remove(uri);
        } else {
            self.songs.insert(uri.into(), pace);
        }
    }
    /// Brings all songs to one BPM, or with `None` leaves them as they are.
    pub fn set_all_bpm(&mut self, bpm: Option<f32>) {
        (self.all, self.all_bpm) = (1., bpm)
    }
    /// Plays all songs so many times as fast.
    pub fn set_all(&mut self, pace: f32) {
        (self.all, self.all_bpm) = (pace, None)
    }
    /// Podcasts have a speed of their own, and the DJ speaks as it is.
    pub(crate) fn pace(&self, track: &Track) -> f32 {
        if crate::Transpose::moves(&track.uri) && track.narration.is_none() { self.of(&track.uri) } else { 1. }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_can_differ_from_the_others() {
        let mut p = Paces::default();
        p.set("spotify:track:a", 1.25);
        assert_eq!((p.of("spotify:track:a"), p.of("spotify:track:b")), (1.25, 1.));
        p.all = 0.9;
        p.set("spotify:track:b", 1.);
        assert_eq!((p.of("spotify:track:b"), p.of("spotify:track:c")), (1., 0.9));
        p.set("spotify:track:a", 0.9);
        assert_eq!(p.songs.len(), 1, "the same as the others is nothing of its own");
        let track = |uri: &str| Track { uri: uri.into(), ..Default::default() };
        assert_eq!((p.pace(&track("spotify:episode:e")), p.pace(&track("spotify:track:c"))), (1., 0.9));
        for (wrong, right) in [(9., 1.5), (0., 0.5), (f32::NAN, 1.)] {
            p.all = wrong;
            assert_eq!(p.of("spotify:track:c"), right);
        }
        assert_eq!(serde_json::from_str::<Paces>("{}").unwrap(), Paces::default());
    }

    #[test]
    fn all_songs_are_brought_to_one_bpm() {
        let mut p = Paces::default();
        p.set_all(0.8);
        p.set_all_bpm(Some(120.));
        for (uri, bpm) in [("slow", 100.), ("fast", 160.), ("half", 60.), ("same", 119.7)] {
            p.bpms.insert(uri.into(), bpm);
        }
        assert_eq!((p.of("slow"), p.of("fast")), (1.2, 0.75));
        assert_eq!(p.of("half"), 1.5, "as near as it can be");
        assert_eq!(p.of("same"), 1., "119.7 is shown as 120");
        assert_eq!(p.of("unknown"), 1., "and not at the percent of before");
        p.set("fast", 1.);
        assert_eq!(p.of("fast"), 1., "a song can differ");
        p.set("fast", 0.75);
        assert!(p.songs.is_empty(), "the same as the others is nothing of its own");
        p.set_all(1.25);
        assert_eq!((p.of("slow"), p.of("unknown")), (1.25, 1.25));
        p.set_all(1.);
        assert!(!p.changes_all());
    }

    #[test]
    fn saved_tempos_come_back() {
        // As it was written before there was a BPM for all songs.
        let old: Paces = serde_json::from_str(r#"{"all":0.8,"songs":{"a":1.25}}"#).unwrap();
        assert_eq!((old.of("a"), old.of("b"), old.all_bpm), (1.25, 0.8, None));
        let mut p = Paces::default();
        p.set_all_bpm(Some(128.));
        p.bpms.insert("a".into(), 64.);
        let saved = serde_json::to_string(&p).unwrap();
        assert!(!saved.contains("bpms"), "{saved}");
        assert_eq!(serde_json::from_str::<Paces>(&saved).unwrap().all_bpm, Some(128.));
    }
}
