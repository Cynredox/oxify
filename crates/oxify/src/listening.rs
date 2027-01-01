//! Local, account-scoped listening history. Only sample the device's own player.
//! The UI keeps recent plays in memory. A single writer orders saves and clears.
use super::*;
pub(crate) use crate::model::{civil_from_days, days_from_civil};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub(super) fn tone(a: f32) -> Color {
    text_color().fade(a)
}

mod journal;
mod page;
pub mod picture;
mod recap;
#[cfg(test)]
mod tests;

const KEEP: usize = 100_000;

pub(crate) fn account_key(user: &str) -> String {
    use ring::digest::{digest, SHA256};
    digest(&SHA256, user.trim().as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Save the day and time as the listener saw them, even if they later change zones.
fn local_time() -> (i64, u16) {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::SYSTEMTIME;
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLocalTime(time: *mut SYSTEMTIME);
        }
        let mut t = SYSTEMTIME::default();
        // SAFETY: GetLocalTime initializes a single caller-owned SYSTEMTIME.
        unsafe { GetLocalTime(&mut t) };
        (days_from_civil(t.wYear.into(), t.wMonth.into(), t.wDay.into()), t.wHour * 60 + t.wMinute)
    }
    #[cfg(not(windows))]
    {
        use std::ffi::{c_char, c_int, c_long};
        #[repr(C)]
        struct Tm {
            tm_sec: c_int,
            tm_min: c_int,
            tm_hour: c_int,
            tm_mday: c_int,
            tm_mon: c_int,
            tm_year: c_int,
            tm_wday: c_int,
            tm_yday: c_int,
            tm_isdst: c_int,
            tm_gmtoff: c_long,
            tm_zone: *const c_char,
        }
        extern "C" {
            fn localtime_r(timep: *const i64, result: *mut Tm) -> *mut Tm;
        }
        let seconds = (session::now_ms() / 1000) as i64;
        let mut t = std::mem::MaybeUninit::<Tm>::uninit();
        // SAFETY: Both pointers refer to valid storage. Only read on success.
        if unsafe { localtime_r(&seconds, t.as_mut_ptr()) }.is_null() {
            return (seconds / 86_400, (seconds / 60 % 1440) as u16);
        }
        let t = unsafe { t.assume_init() };
        (
            days_from_civil(1900 + i64::from(t.tm_year), 1 + i64::from(t.tm_mon), t.tm_mday.into()),
            (t.tm_hour * 60 + t.tm_min) as u16,
        )
    }
}

pub(crate) fn today() -> i64 {
    local_time().0
}

pub(crate) fn local_hour() -> u8 {
    (local_time().1 / 60) as u8
}

pub(super) fn image_set_from_url(url: &str) -> ImageSet {
    if url.is_empty() {
        return ImageSet::default();
    }
    ImageSet {
        sources: vec![ImageSource {
            url: url.to_owned(),
            width: Some(300),
            height: Some(300),
        }],
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Play {
    started_ms: u64,
    day: i64,
    minute: u16,
    uri: String,
    title: String,
    artists: Vec<ArtistRef>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    art: String,
    duration_ms: u64,
    explicit: bool,
    source: String,
    playlist: Option<String>,
    heard_ms: u64,
    skipped: bool,
}

impl Play {
    fn new(t: &Track, state: &PlayerState) -> Self {
        let (day, minute) = local_time();
        let mut artists = t.artists.clone();
        if artists.is_empty() && !t.artist_names.is_empty() {
            artists.push(ArtistRef { name: t.artist_names.clone(), uri: String::new() });
        }
        let source = if state.context_uri.is_empty() {
            tr("Queue or autoplay")
        } else if state.context_label.is_empty() {
            tr("Playback")
        } else {
            &state.context_label
        };
        let playlist = Some(state.context_uri.strip_prefix("oxify:found:").and_then(|s| s.split("?").next()).unwrap_or(&state.context_uri))
            .filter(|list| !list.is_empty() && list.starts_with("spotify:playlist:"))
            .map(str::to_owned);
        Self {
            started_ms: session::now_ms(),
            day,
            minute,
            uri: t.uri.clone(),
            title: t.title.clone(),
            artists,
            art: t.art.pick(300).unwrap_or_default().to_owned(),
            duration_ms: t.duration_ms,
            explicit: t.explicit,
            source: source.into(),
            playlist,
            heard_ms: 0,
            skipped: false,
        }
    }

    fn artist_names(&self) -> String {
        self.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
    }

    fn track(&self) -> Track {
        Track {
            uri: self.uri.clone(),
            title: self.title.clone(),
            artists: self.artists.clone(),
            artist_names: self.artist_names(),
            art: image_set_from_url(&self.art),
            duration_ms: self.duration_ms,
            explicit: self.explicit,
            playable: true,
            ..Track::default()
        }
    }
}

struct Active {
    generation: u64,
    uri: String,
    sample: Option<(Instant, u64)>,
    saved_ms: u64,
}

/// The decoded position advances in steps. Keep the anchor until it moves, then
/// accept at most the time that actually elapsed. A seek never adds its distance.
impl Active {
    fn progress(&mut self, now: Instant, pos: u64) -> u64 {
        if let Some((then, old)) = self.sample {
            if pos == old {
                return 0;
            }
            self.sample = Some((now, pos));
            let elapsed = now.saturating_duration_since(then).as_millis() as u64;
            let delta = pos.saturating_sub(old);
            if delta > elapsed + 1000 {
                return 0;
            }
            return delta.min(elapsed + 50);
        }
        self.sample = Some((now, pos));
        0
    }
}

#[derive(Default)]
pub struct Listening {
    plays: VecDeque<Play>,
    active: Option<Active>,
    last_skip: u64,
    cleared: Option<(u64, String)>,
    journal: Option<journal::Journal>,
    loading: bool,
    error: Option<&'static str>,
    confirm_clear: bool,
    page: page::Page,
    pub(crate) art_cache: HashMap<String, ImageSet>,
    pub(crate) art_requested: HashMap<String, f64>,
}

impl Listening {
    const ART_CACHE_CAP: usize = 400;
    const ART_RETRY_CAP: usize = 500;

    pub(crate) fn insert_art(&mut self, uri: String, art: ImageSet) {
        if art.sources.is_empty() {
            return;
        }
        if self.art_cache.len() >= Self::ART_CACHE_CAP && !self.art_cache.contains_key(&uri) {
            let drop_keys: Vec<String> = self.art_cache.keys().take(100).cloned().collect();
            for key in drop_keys {
                self.art_cache.remove(&key);
            }
        }
        self.art_cache.insert(uri, art);
    }

    pub(crate) fn mark_art_retry(&mut self, uri: String, until: f64, now: f64) {
        if self.art_requested.len() >= Self::ART_RETRY_CAP {
            self.art_requested.retain(|_, &mut t| now < t);
            if self.art_requested.len() >= Self::ART_RETRY_CAP {
                let drop_keys: Vec<String> = self
                    .art_requested
                    .iter()
                    .filter(|(_, t)| t.is_finite())
                    .take(100)
                    .map(|(k, _)| k.clone())
                    .collect();
                for key in drop_keys {
                    self.art_requested.remove(&key);
                }
            }
        }
        self.art_requested.insert(uri, until);
    }
    fn send(&mut self, change: journal::Change) {
        if let Some(j) = &self.journal {
            if j.send(change).is_err() {
                self.error = Some("Could not update listening history on disk.");
            }
        }
    }

    fn checkpoint(&mut self) {
        if let (Some(a), Some(p)) = (&mut self.active, self.plays.back()) {
            a.saved_ms = p.heard_ms;
            self.send(journal::Change::Progress(p.started_ms, p.heard_ms, p.skipped));
        }
    }

    fn finish(&mut self) {
        if self.active.is_some() {
            self.checkpoint();
            self.active = None;
        }
    }

    fn clear(&mut self, generation: u64, uri: String) {
        self.active = None;
        self.cleared = Some((generation, uri));
        self.plays.clear();
        self.page = page::Page::default();
        self.art_cache.clear();
        self.art_requested.clear();
        self.loading = false; // Ignore a load that was queued before Clear.
        self.confirm_clear = false;
        self.send(journal::Change::Clear);
    }

    fn observe(&mut self, state: &PlayerState, enabled: bool, now: Instant) {
        if !enabled {
            if let Some(a) = &mut self.active {
                if a.sample.take().is_some() {
                    self.checkpoint();
                }
            }
            return;
        }
        let uri = state.now_playing.as_ref().map(|t| t.uri.as_str());
        if self.active.as_ref().is_some_and(|a| a.generation != state.playback_generation || Some(a.uri.as_str()) != uri) {
            self.finish();
        }
        if !state.is_playing() || state.audio_loading || state.mix_preview.is_some() || state.clip.is_some() {
            if let Some(a) = &mut self.active {
                a.sample = None;
            }
            return;
        }
        let Some(track) = &state.now_playing else {
            return;
        };
        if self.cleared.as_ref().is_some_and(|(gen, cleared_uri)| *gen == state.playback_generation && cleared_uri == &track.uri) {
            return;
        }
        if track.narration.is_some()
            || !(track.uri.starts_with("spotify:track:") || local_files::is_local_uri(&track.uri))
        {
            return;
        }
        if self.active.is_none() {
            let p = Play::new(track, state);
            self.send(journal::Change::Start(Box::new(p.clone())));
            let evicted = self.plays.len() >= KEEP;
            if evicted {
                self.plays.pop_front();
            }
            self.plays.push_back(p);
            self.page.appended(&self.plays, evicted);
            self.active = Some(Active {
                generation: state.playback_generation,
                uri: track.uri.clone(),
                sample: None,
                saved_ms: 0,
            });
        }
        let active_idx = self.plays.len().saturating_sub(1);
        if let (Some(a), Some(p)) = (&mut self.active, self.plays.back_mut()) {
            let delta = a.progress(now, state.position_ms);
            if delta != 0 {
                p.heard_ms += delta;
                self.page.progress(p.day, delta, active_idx);
                if p.heard_ms - a.saved_ms >= 60_000 {
                    self.checkpoint();
                }
            }
        }
    }

    fn poll(&mut self, user: &str, _player: &Player, _enabled: bool) {
        if self.journal.is_none() && self.error.is_none() {
            let path = user_data::data_dir().join("listening").join(format!("{}.jsonl", account_key(user)));
            match journal::Journal::open(path) {
                Ok(j) => {
                    self.journal = Some(j);
                    self.loading = true;
                }
                Err(_) => self.error = Some("Could not start the local listening history writer."),
            }
        }
        while let Some(msg) = self.journal.as_ref().and_then(|j| j.events.try_recv().ok()) {
            match msg {
                journal::Event::Loaded(mut log) if self.loading => {
                    self.loading = false;
                    log.append(&mut self.plays);
                    log.drain(..log.len().saturating_sub(KEEP));
                    self.plays = log;
                    self.page.invalidate();
                }
                journal::Event::Loaded(_) => {}
                journal::Event::Error(message) => {
                    self.error = Some(message);
                    self.loading = false;
                }
                journal::Event::Cleared => self.error = None,
            }
        }
    }

    #[cfg(all(test, feature = "lab"))]
    pub(crate) fn count(&self) -> usize {
        self.plays.len()
    }

    /// Songs heard on `day` or later. Skipped ones do not count.
    pub(crate) fn played_since(&self, day: i64) -> HashSet<&str> {
        self.plays.iter().rev().take_while(|p| p.day >= day).filter(|p| !p.skipped).map(|p| p.uri.as_str()).collect()
    }

    fn recent(&self) -> Vec<String> {
        self.plays.iter().rev().take(500).map(|p| p.uri.clone()).collect()
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.finish();
    }
}

impl Desk {
    pub fn tick_listening(&mut self) {
        if self.jobs.user.trim().is_empty() {
            return;
        }
        let enabled = !self.extra.no_local_history;
        let log = &mut self.v.listening;
        let was_loading = log.loading;
        if !cfg!(any(test, feature = "lab")) {
            log.poll(&self.jobs.user, &self.player, enabled);
        }
        log.observe(&self.audio, enabled, Instant::now());
        if was_loading && !log.loading {
            self.place_own_sections();
        }
    }

    pub fn listening_settings(&mut self, ui: &mut Ui) {
        if self.setting_switch(ui, tr("Remember local listening"), !self.extra.no_local_history) {
            self.extra.no_local_history = !self.extra.no_local_history;
            if self.extra.no_local_history {
                self.v.listening.checkpoint();
            }
            self.save();
        }
        if let Some(b) = self.setting(ui, tr("Listening history")) {
            if pill(ui, "open-listening-history", b, tr("Open"), Some(Icon::Clock), false) {
                self.go(Route::Listening);
            }
        }
        if self.v.listening.confirm_clear {
            para(ui, tr("Permanently delete this account’s local listening history and statistics?"));
            if action(ui, tr("Delete history"), Icon::Trash, true) {
                self.v.listening.clear(
                    self.audio.playback_generation,
                    self.audio.now_playing.as_ref().map(|t| t.uri.clone()).unwrap_or_default(),
                );
                self.extra.played.clear();
                self.v.played_last = self.audio.now_playing.as_ref().map(|t| t.uri.clone()).unwrap_or_default();
                self.clear_saved_sessions();
                self.save();
            }
            if action(ui, tr("Cancel"), Icon::Close, false) { self.v.listening.confirm_clear = false; }
        } else if let Some(b) = self.setting(ui, tr("Clear history")) {
            if pill(ui, "clear-listening-history", b, tr("Clear"), Some(Icon::Trash), false) {
                self.v.listening.confirm_clear = true;
            }
        }
        if let Some(error) = self.v.listening.error { para(ui, tr(error)); }
    }

    fn clear_saved_sessions(&self) {
        if !self.jobs.user.trim().is_empty() && !cfg!(any(test, feature = "lab")) {
            let path = user_data::data_dir()
                .join(format!("sessions-{}.json", listening::account_key(&self.jobs.user)));
            let _ = std::fs::remove_file(path);
        }
    }
}
