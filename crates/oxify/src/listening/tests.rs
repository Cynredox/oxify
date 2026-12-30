use super::*;

fn playing() -> PlayerState {
    PlayerState {
        playing: true,
        playback_generation: 1,
        context_label: "Morning walk".into(),
        context_uri: "spotify:playlist:test".into(),
        now_playing: Some(Track {
            uri: "spotify:track:abc".into(),
            title: "Piano study".into(),
            artist_names: "Listener".into(),
            duration_ms: 200_000,
            playable: true,
            ..Track::default()
        }),
        ..PlayerState::default()
    }
}

#[test]
fn paused_loading_preview_and_remote_time_are_excluded() {
    let mut state = playing();
    let mut log = Listening::default();
    let start = Instant::now();
    log.observe(&state, false, start);
    state.audio_loading = true;
    log.observe(&state, true, start);
    state.audio_loading = false;
    state.mix_preview = Some(0.4);
    log.observe(&state, true, start);
    assert!(log.plays.is_empty());
    state.mix_preview = None;
    for (time, position, paused, local) in [
        (0, 0, false, true),
        (2, 2000, false, true),
        (3, 2000, true, true),
        (8, 2000, false, true),
        (9, 82_000, false, true), // seek
        (10, 83_000, false, true),
        (11, 83_000, false, false),
        (20, 90_000, false, true),
        (21, 91_000, false, true),
    ] {
        state.position_ms = position;
        state.paused = paused;
        log.observe(&state, local, start + Duration::from_secs(time));
    }
    assert_eq!(log.plays.len(), 1);
    assert_eq!(log.plays[0].heard_ms, 4000);
    assert_eq!(log.plays[0].source, "Morning walk");
}

#[test]
fn repeat_and_skip_use_generation_and_clear_stays_clear() {
    let mut state = playing();
    let mut log = Listening::default();
    let now = Instant::now();
    log.observe(&state, true, now);
    state.playback_generation += 1;
    state.context_uri.clear();
    log.observe(&state, true, now);
    log.observe(&state, true, now);
    assert_eq!(log.plays.len(), 2);
    assert!(!log.plays[1].skipped);
    assert!(log.plays[1].playlist.is_none());
    let uri = state.now_playing.as_ref().unwrap().uri.clone();
    log.clear(state.playback_generation, uri);
    log.observe(&state, true, now);
    assert!(log.plays.is_empty());
    state.playback_generation += 1;
    log.observe(&state, true, now);
    assert_eq!(log.plays.len(), 1);
}

#[test]
fn remote_connect_tracks_record_when_uri_changes() {
    let mut state = playing();
    state.playback_generation = 0;
    let mut log = Listening::default();
    let now = Instant::now();
    log.observe(&state, true, now);
    state.position_ms = 2_000;
    log.observe(&state, true, now + Duration::from_secs(2));
    state.now_playing.as_mut().unwrap().uri = "spotify:track:phone2".into();
    state.position_ms = 0;
    log.observe(&state, true, now + Duration::from_secs(3));
    assert_eq!(log.plays.len(), 2);
    assert_eq!(log.plays[0].heard_ms, 2_000);
    assert_eq!(log.plays[1].uri, "spotify:track:phone2");
}

#[test]
fn local_files_keep_song_uris_without_paths() {
    let mut state = playing();
    let mut log = Listening::default();
    let now = Instant::now();
    state.now_playing.as_mut().unwrap().uri = "file:///personal/music.mp3".into();
    log.observe(&state, true, now);
    assert!(log.plays.is_empty());
    state.now_playing.as_mut().unwrap().uri = "spotify:local:author:album:music:300".into();
    log.observe(&state, true, now);
    assert_eq!(log.recent(), ["spotify:local:author:album:music:300"]);
    assert_eq!(log.plays[0].track().artist_names, "Listener");
}

#[test]
fn journal_recovers_checkpoints_and_clear_removes_account_data() {
    assert_ne!(account_key("alice"), account_key("bob"));
    assert!(!account_key("../../someone").contains('/'));
    let path = std::env::temp_dir().join(format!("oxify-{}.jsonl", uuid::Uuid::new_v4()));
    std::fs::write(&path, b"{broken").unwrap();
    {
        let mut log = Listening::default();
        log.journal = Some(journal::Journal::open(path.clone()).unwrap());
        let mut state = playing();
        let start = Instant::now();
        log.observe(&state, true, start);
        state.position_ms = 61_000;
        log.observe(&state, true, start + Duration::from_secs(61));
        state.position_ms += 1_000;
        log.observe(&state, true, start + Duration::from_secs(62));
    }
    let journal = journal::Journal::open(path.clone()).unwrap();
    let journal::Event::Loaded(log) = journal.events.recv_timeout(Duration::from_secs(5)).unwrap() else {
        panic!("expected saved log");
    };
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].heard_ms, 62_000);
    journal.send(journal::Change::Clear).unwrap();
    drop(journal);
    assert!(!path.exists());
}
