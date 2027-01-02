//! Network and blocking work live outside the render loop. Each signed-in
//! session owns a separate channel, so a late reply cannot reach a new account.
use super::*;
use native::decode_canvas;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};

/// No request is waited for longer than this. A stalled network never answers by itself.
const PATIENCE: Duration = Duration::from_secs(40);

/// The answer, or `None` when it failed or did not come in time.
async fn in_time<T, E>(work: impl Future<Output = Result<T, E>>) -> Option<T> {
    tokio::time::timeout(PATIENCE, work).await.ok()?.ok()
}

pub enum DownloadOutcome {
    Done(Box<OfflinePlaylist>),
    Cancelled,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct ExportSummary {
    pub saved: usize,
    pub failed: usize,
    pub last: String,
    pub saved_tracks: Vec<(Track, String)>,
}

pub enum ExportOutcome {
    Done(ExportSummary),
    Cancelled,
    Failed(String),
}

pub enum Event {
    Outputs(Vec<(String, String)>),
    Account(String, String),
    Saved(String, Option<bool>),
    Page(Route, u64, Result<Arc<Page>, &'static str>),
    BetterLyrics(String, lyrics::Lyrics),
    /// `Err(true)` if the server does not have the picture. The bool is true
    /// when the bytes came from a local/disk cache and should show without a fade.
    Art(String, Result<(u32, u32, Vec<u8>, u32, Vec<u8>), bool>, bool),
    SearchMore(Route, SearchGroup, u64, Result<SearchData, &'static str>),
    Canvas(String, u64, Result<Option<canvas::CanvasInfo>, ()>),
    Movie(String, u64, Vec<Arc<Vec<u8>>>),
    History(Option<Vec<RecentItem>>),
    /// The chips above the liked songs, and the tags of some of those songs.
    Moods(Vec<oxify_core::moods::Mood>),
    Tags(HashMap<String, Vec<String>>),
    Suggestions(oxify_core::catalog::Suggestions),
    Changed(Result<Option<String>, &'static str>),
    PlaylistChecked(u64, Option<bool>),
    Picked(Option<String>),
    Scanned(bool),
    /// The songs of these folders and files are off the list.
    Forgotten(Vec<String>),
    LocalStats(HashMap<String, oxify_core::local_foryou::Stat>),
    Cache(Option<u64>, Option<u64>),
    ArtistYear(String, Option<u32>),
    DjAccess(Option<bool>),
    /// Songs in the history, with their artists.
    Played(Vec<Track>),
    /// What is said in this episode.
    Transcript(String, Result<podcast::Transcript, &'static str>),
    /// What it is made from, the number of the request, and the playlist.
    Radio(String, u64, Result<String, &'static str>),
    LibraryFolder(String, u64, Result<Vec<LibraryItem>, &'static str>),
    Credits(String, Result<TrackCredits, &'static str>),
    /// A feed of previews, from which song on, and those with the place of the next ones.
    Feed(String, u64, Result<(Vec<oxify_core::feed::Preview>, Option<u64>), &'static str>),
    /// The sound of a preview by its address.
    Clip(String, Option<Vec<u8>>),
    Readings(String, Vec<oxify_core::readings::LineReading>),
    /// The listening activity list, with the request number it answers.
    Friends(
        u64,
        Result<Vec<oxify_core::friends::FriendActivity>, oxify_core::friends::FriendsError>,
    ),
    PlaylistSignal(String, u64, Result<Arc<Page>, crate::discover_weekly::UpdateError>),
    ConnectTracks(Vec<String>, Vec<(String, Track)>),
    SaveLists(u64, Vec<LibraryItem>),
    SaveContents(String, crate::save_menu::Contents),
    SaveLoaded(u64),
    PictureShared(crate::listening::picture::Shared),
    DownloadProgress(String, String, usize, usize),
    DownloadTrackState(String, String, bool),
    DownloadDone(String, DownloadOutcome),
    ExportProgress(u64, String, usize, usize),
    ExportTrackState(u64, String, bool),
    ExportDone(u64, ExportOutcome),
    DownloadsCleaned(OfflineManifest),
    ProfileSaved(String, String, Result<(), ()>),
    Person(String, Person),
    /// The name to show, and whether it worked.
    PersonChanged(String, String, PersonChange, bool),
    /// The songs that recommendations are not made from.
    Ignored(Option<Vec<String>>),
    /// A song, whether it was to be ignored, and whether that was saved.
    IgnoreChanged(String, bool, bool),
    PickedDownloadFolder(Option<String>),
    PickedCover(String, Option<String>),
    /// The name of a list from a file, and its songs.
    List(String, Vec<String>),
}
#[derive(Clone)]
pub struct Jobs {
    pub api: ApiClient,
    pub user: String,
    pub tx: mpsc::Sender<Event>,
    pub limit: Arc<tokio::sync::Semaphore>,
    pub tracks: Arc<std::sync::Mutex<HashMap<String, Track>>>,
    pub show_sort: Arc<std::sync::Mutex<HashMap<String, EpisodeSort>>>,
    pub lyrics_providers: Arc<std::sync::Mutex<Vec<oxify_core::lyrics::LyricsProviderPref>>>,
}
impl Jobs {
    pub fn send(&self, event: Event) {
        let _ = self.tx.send(event);
    }
    pub fn check_saved(&self, uri: String) {
        let j = self.clone();
        tokio::spawn(async move {
            let result = in_time(actions::are_in_library(&j.api, std::slice::from_ref(&uri))).await;
            let saved = result.and_then(|rows| rows.first().map(|(_, value)| *value));
            j.send(Event::Saved(uri, saved));
        });
    }
    /// Changes the display name of the signed-in listener.
    pub fn set_profile_name(&self, username: String, name: String) {
        let j = self.clone();
        tokio::spawn(async move {
            let sp = SpClient::new(j.api.clone());
            let res = sp.edit_profile_name(&username, &name).await.map_err(|_| ());
            j.send(Event::ProfileSaved(username, name, res));
        });
    }
    pub fn person(&self, username: String) {
        let j = self.clone();
        tokio::spawn(async move {
            let sp = SpClient::new(j.api.clone());
            let (hidden, blocked) = tokio::join!(in_time(sp.activity_hidden(&username)), in_time(sp.is_blocking(&j.user, &username)));
            let known = hidden.is_some() && blocked.is_some();
            j.send(Event::Person(username, Person { hidden: hidden.flatten(), blocked: blocked.unwrap_or(false), known }));
        });
    }
    /// Asks for the `chips` above the liked songs, and for the tags of these songs.
    pub fn moods(&self, chips: bool, uris: Vec<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                j.send(Event::Moods(lab::fixture::moods()));
                return j.send(Event::Tags(lab::fixture::tags(&uris)));
            }
            let sp = SpClient::new(j.api.clone());
            if chips {
                match in_time(sp.liked_moods()).await {
                    Some(chips) if !chips.is_empty() => j.send(Event::Moods(chips)),
                    _ => return,
                }
            }
            // What has arrived stays, and the rest is asked for on the next visit.
            for batch in uris.chunks(oxify_core::moods::TAG_BATCH) {
                match in_time(sp.tags(batch)).await {
                    Some(tags) => j.send(Event::Tags(tags)),
                    None => break,
                }
            }
        });
    }
    pub fn ignored(&self) {
        let j = self.clone();
        tokio::spawn(async move {
            let songs = in_time(SpClient::new(j.api.clone()).ignored_songs(&j.user)).await;
            j.send(Event::Ignored(songs))
        });
    }
    pub fn ignore(&self, uri: String, ignore: bool) {
        let j = self.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                return j.send(Event::IgnoreChanged(uri, ignore, true));
            }
            let done = in_time(SpClient::new(j.api.clone()).ignore_song(&j.user, &uri, ignore)).await;
            j.send(Event::IgnoreChanged(uri, ignore, done.is_some()));
        });
    }
    pub fn change_person(&self, username: String, name: String, change: PersonChange) {
        let j = self.clone();
        tokio::spawn(async move {
            let sp = SpClient::new(j.api.clone());
            let done = match change {
                PersonChange::Hide(hide) => in_time(sp.hide_activity(&username, hide)).await,
                PersonChange::Block(block) => in_time(sp.block_user(&j.user, &username, block)).await,
            };
            j.send(Event::PersonChanged(username, name, change, done.is_some()));
        });
    }
    pub fn episode_sort(&self, uri: &str) -> EpisodeSort {
        self.show_sort
            .lock()
            .ok()
            .and_then(|sorts| sorts.get(uri).copied())
            .unwrap_or_default()
    }
    pub fn dj_access(&self) {
        let j = self.clone();
        tokio::spawn(async move {
            let available = oxify_core::dj::available(&j.api).await;
            j.send(Event::DjAccess(available))
        });
    }
    pub fn artist_year(&self, uri: String, total: u64) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let year = oxify_core::catalog::load_artist_first_year(&pf, &uri, total).await;
            j.send(Event::ArtistYear(uri, year));
        });
    }
    pub fn load(&self, r: Route, id: u64) {
        let j = self.clone();
        if r == Route::Profile {
            let profile = self.clone();
            tokio::spawn(async move {
                if let Ok((plan, market)) = actions::account_summary(&profile.api).await {
                    profile.send(Event::Account(plan, market))
                }
            });
        }
        tokio::spawn(async move {
            let data = tokio::time::timeout(Duration::from_secs(40), j.fetch(&r))
                .await
                .map_err(|_| tr("Request timed out. Try again."))
                .and_then(|x| x.map(Arc::new).map_err(|e| friendly(&e.to_string())));
            j.send(Event::Page(r, id, data));
        });
    }
    pub fn search_more(&self, r: Route, query: String, group: SearchGroup, offset: u64) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let data = tokio::time::timeout(
                Duration::from_secs(40),
                load_search_page(&pf, &query, group, offset),
            )
            .await
            .map_err(|_| tr("Request timed out. Try again."))
            .and_then(|x| x.map_err(|e| friendly(&e.to_string())));
            j.send(Event::SearchMore(r, group, offset, data));
        });
    }
    pub(crate) async fn fetch(&self, r: &Route) -> Result<Page, SpotifyError> {
        #[cfg(feature = "lab")]
        if let Some(page) = lab::fixture::page(r).await {
            return page.map(|mut page| {
                if let Page::Show(show, tracks) = &mut page {
                    if show.show.is_podcast && self.episode_sort(&show.show.uri) == EpisodeSort::Newest {
                        show.episodes.reverse();
                        tracks.reverse();
                    }
                }
                page
            });
        }
        match self.fetch_online(r).await {
            Ok(page) => {
                crate::page_cache::save(&self.user, r, &page);
                Ok(page)
            }
            Err(e) => {
                let offline = OfflineManifest::load_default();
                match r {
                    Route::Item(u, _) => offline
                        .get(u)
                        .map(|p| match p.kind {
                            OfflineKind::Album => Page::Album(p.to_album()),
                            OfflineKind::Playlist => Page::List(p.to_page()),
                        })
                        .or_else(|| crate::page_cache::load(&self.user, r))
                        .ok_or(e),
                    Route::Library(f) if f.is_empty() && !offline.is_empty() => {
                        Ok(Page::Library(offline.library()))
                    }
                    _ => crate::page_cache::load(&self.user, r).ok_or(e),
                }
            }
        }
    }

    async fn fetch_online(&self, r: &Route) -> Result<Page, SpotifyError> {
        let api = &self.api;
        let pf = Pathfinder::new(api.clone());
        let sp = SpClient::new(api.clone());
        let user = (!self.user.is_empty()).then_some(self.user.as_str());
        Ok(match r {
            Route::Home(f) if f == WHATS_NEW => {
                let cards = load_whats_new(&pf).await?.into_iter().map(|(c, stamp)| {
                    let day = pages::day(&stamp, false);
                    Card { subtitle: [c.subtitle.as_str(), &day].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "), ..c }
                });
                let all = HomeSection { cards: cards.collect(), ..Default::default() };
                Page::Home(HomeData { sections: vec![all], ..Default::default() })
            }
            Route::Home(f) => {
                #[cfg(feature = "lab")]
                if f.is_empty() {
                    self.write_reports()
                }
                Page::Home(load_home(&pf, f).await?)
            }
            Route::Search(q) if q.is_empty() => Page::Browse(load_browse(&pf).await?),
            Route::Genre(u) => Page::Genre(load_genre(&pf, u).await?),
            Route::Search(q) => {
                Page::Search(load_search(&pf, q).await?)
            }
            Route::Library(f) => Page::Library(if f.is_empty() {
                load_library_v3(&pf, user).await?
            } else {
                load_library_folder(&pf, user, Some(f)).await?
            }),
            Route::Item(u, offset) => match u.split(':').nth(1) {
                Some("album") => Page::Album(load_album(&pf, u).await?),
                Some("artist") => Page::Artist(load_artist(&pf, u).await?),
                Some("show") => {
                    let p = match self.episode_sort(u) {
                        EpisodeSort::Oldest => podcast::load_show_oldest(&pf, u, *offset, 40).await?,
                        EpisodeSort::Newest => podcast::load_show(&pf, u, *offset, 40).await?,
                    };
                    let tracks = p.episodes.iter().map(|e| e.as_track()).collect();
                    Page::Show(p, tracks)
                }
                Some("episode") => Page::Episode(podcast::load_episode(&pf, u).await?),
                Some("track") => Page::Track(load_track(&pf, u).await?),
                Some("collection") if u == LIKED => {
                    Page::List(load_liked_songs_for(&sp, api, user).await?)
                }
                _ => Page::List(load_playlist_for(&sp, api, u, user).await?),
            },
            Route::User(u) => {
                let (profile, follow) = tokio::join!(
                    load_user_profile(&sp, u),
                    actions::is_following_users(api, std::slice::from_ref(u))
                );
                let mut profile = profile?;
                if let Ok(f) = follow {
                    if let Some((_, on)) = f.first() {
                        profile.is_following = *on;
                    }
                }
                if profile.is_current_user {
                    if let Ok(top) = load_user_top_artists(&pf, 10).await {
                        profile.top_artists = top;
                    }
                }
                Page::User(profile)
            }
            Route::Recents(n) => Page::Recent(load_recents(&pf, *n, 50).await?),
            Route::Profile | Route::Settings => Page::Profile(actions::load_profile(api).await?),
            Route::Downloads => {
                return Err(SpotifyError::Status {
                    status: 200,
                    body: "downloads are local".into(),
                });
            }
            Route::Files => Page::Files(
                tokio::task::spawn_blocking(local_files::all_tracks)
                    .await
                    .unwrap_or_default(),
            ),
            Route::Lyrics(u) => Page::Lyrics(self.first_lyrics(u).await?),
            Route::Records(u) => Page::Records(load_artist_records(&pf, u).await?),
            Route::Author(u) => Page::Genre(load_author(&sp, &pf, u).await?),
            Route::Section(u) => {
                let s = load_home_section(&pf, u).await?;
                Page::Cards(CardPage { title: s.title, subtitle: s.subtitle, cards: s.cards, cut: s.cut, from: None })
            }
            Route::Shelf(u, shelf) => {
                let (name, cards) = load_artist_shelf(&pf, u, *shelf).await?;
                Page::Cards(CardPage { title: pages::shelf_title(*shelf, &name), cards, ..Default::default() })
            }
            Route::Cards(_) | Route::Listening | Route::Themes | Route::Theme(_) | Route::Stems => {
                return Err(SpotifyError::Status {
                    status: 200,
                    body: "card pages are local".into(),
                });
            }
        })
    }
    async fn first_lyrics(&self, uri: &str) -> Result<lyrics::Lyrics, SpotifyError> {
        let (j, uri) = (self.clone(), uri.to_owned());
        let (first, answer) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let mut first = Some(first);
            let show = |found| match first.take() {
                Some(first) => drop(first.send(Ok(found))),
                None => j.send(Event::BetterLyrics(uri.clone(), found)),
            };
            let providers = j.lyrics_providers.lock().unwrap().clone();
            let search = lyrics::load_lyrics(&j.api, &uri, &providers, show).await;
            if let (Some(first), Err(e)) = (first, search) {
                drop(first.send(Err(e)))
            }
        });
        answer.await.unwrap_or_else(|_| Err(SpotifyError::Status { status: 200, body: "the search for lyrics stopped".into() }))
    }
    /// `full` keeps up to 1280 pixels instead of [`COVER_PX`].
    pub fn image(&self, url: String, avatar: bool, full: bool) {
        fn local_cover_bytes(url: &str) -> Option<Vec<u8>> {
            use std::path::Component;
            let raw = url.strip_prefix("oxify-cover:")?;
            let path = PathBuf::from(raw);
            let covers = oxify_core::user_data::data_dir().join("covers");
            if !path.is_absolute()
                || !path.starts_with(&covers)
                || path.components().any(|c| c == Component::ParentDir)
            {
                return None;
            }
            let meta = std::fs::symlink_metadata(&path).ok()?;
            if !meta.file_type().is_file() || meta.len() > 8 * 1024 * 1024 {
                return None;
            }
            std::fs::read(&path).ok()
        }
        let j = self.clone();
        tokio::spawn(async move {
            // The profile photo has its own slot, even while Home is fetching covers.
            let _slot = if avatar {
                None
            } else {
                let Ok(slot) = j.limit.acquire().await else {
                    return;
                };
                Some(slot)
            };
            let (data, gone, cached) = if let Some(bytes) = themes::bundled(&url)
                .or_else(|| local_cover_bytes(&url))
                .or_else(|| oxify_core::local_files::embedded_cover_for_url(&url))
            {
                (Some(bytes), false, true)
            } else if let Some(bytes) = cover_cache::load(&url) {
                (Some(bytes), false, true)
            } else {
                let data = tokio::time::timeout(
                    Duration::from_secs(14),
                    j.api
                        .get_public_bytes(&url, &[("User-Agent", "Spotify/1.3.14.3042")]),
                )
                .await;
                let gone = matches!(&data, Ok(Err(SpotifyError::Status { status: 404, .. })));
                let data = data.ok().and_then(Result::ok);
                if let Some(bytes) = &data {
                    cover_cache::store(&url, bytes);
                }
                #[cfg(feature = "lab")]
                let data = data.or_else(|| lab::fixture::image(&url));
                (data, gone, false)
            };
            let img = tokio::task::spawn_blocking(move || {
                let data = data?;
                let img = image::load_from_memory(&data).ok()?;
                drop(data);
                let avg = img.thumbnail_exact(1, 1).to_rgb8().get_pixel(0, 0).0;
                let mut backdrop = img.thumbnail_exact(80, 80).blur(3.2).to_rgba8().into_raw();
                // Lift dark covers and preserve the original hue under the contrast scrim.
                for px in backdrop.chunks_exact_mut(4) {
                    let l = (px[0] as f32 + px[1] as f32 + px[2] as f32) / 3.;
                    for c in &mut px[..3] {
                        *c = (l * 1.12 + (*c as f32 - l) * 1.62).clamp(0., 255.) as u8
                    }
                }
                // The big player at a scale of 2. Larger originals only cost memory.
                let most = if full { 1280 } else { COVER_PX };
                let img = if img.width().max(img.height()) > most {
                    img.resize(most, most, image::imageops::FilterType::Lanczos3)
                } else {
                    img
                };
                Some((
                    img.width(),
                    img.height(),
                    img.into_rgba8().into_raw(),
                    u32::from_be_bytes([0, avg[0], avg[1], avg[2]]),
                    backdrop,
                ))
            })
            .await
            .ok()
            .flatten();
            if img.is_none() && cached {
                cover_cache::forget(&url)
            }
            j.send(Event::Art(url, img.ok_or(gone), cached));
        });
    }
    pub fn tempos(&self, uris: Vec<String>, tx: mpsc::Sender<mixer::Loaded>) {
        let sp = SpClient::new(self.api.clone());
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                let _ = tx.send(mixer::Loaded::Tempos(Some(lab::fixture::tempos(&uris))));
                let _ = tx.send(mixer::Loaded::TemposEnd);
                return;
            }
            // What has arrived stays, also when a later request of a long list fails.
            for batch in uris.chunks(oxify_core::mix::TEMPO_BATCH) {
                let tempos = sp.tempos(batch).await.ok();
                let failed = tempos.is_none();
                let _ = tx.send(mixer::Loaded::Tempos(tempos));
                if failed {
                    break;
                }
            }
            let _ = tx.send(mixer::Loaded::TemposEnd);
            crate::tray::wake()
        });
    }
    /// The best order for a mixed list, whose places are those of the `items` and of the `rest`, which
    /// comes last. Long ones take a moment.
    pub fn arrange(&self, uri: String, key: u64, items: Vec<oxify_core::mix::order::Item>, first: usize, [heard, rest]: [Vec<usize>; 2], tx: mpsc::Sender<mixer::Loaded>) {
        tokio::task::spawn_blocking(move || {
            let order = oxify_core::mix::order::arrange(&items, first).into_iter().map(|i| heard[i]).chain(rest).collect();
            let _ = tx.send(mixer::Loaded::Order(uri, key, order));
            crate::tray::wake()
        });
    }
    pub fn grid(&self, uri: String, tx: mpsc::Sender<mixer::Loaded>) {
        let api = self.api.clone();
        let sp = SpClient::new(api.clone());
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                let grid = lab::fixture::grid(&uri);
                let _ = tx.send(mixer::Loaded::Grid(uri, Some(grid)));
                return;
            }
            let song = uri.clone();
            let sung = lyrics::load_sung(&api, &song);
            tokio::pin!(sung);
            // Both at once, but no plan waits long for the lyrics. It gets better when they arrive.
            let (grid, early) = tokio::join!(sp.grid(&uri), tokio::time::timeout(Duration::from_millis(1200), &mut sung));
            let Ok(mut grid) = grid else {
                let _ = tx.send(mixer::Loaded::Grid(uri, None));
                return;
            };
            let late = early.is_err();
            grid.sung = early.ok().flatten();
            let _ = tx.send(mixer::Loaded::Grid(uri.clone(), Some(grid.clone())));
            if late {
                if let Ok(Some(sung)) = tokio::time::timeout(Duration::from_secs(10), sung).await {
                    grid.sung = Some(sung);
                    let _ = tx.send(mixer::Loaded::Grid(uri, Some(grid)));
                }
            }
        });
    }
    /// Reads what friends are listening to, off the render loop.
    pub fn friends(&self, request: u64, cache: Arc<oxify_core::friends::FriendsCache>) {
        let j = self.clone();
        tokio::spawn(async move {
            let result = tokio::time::timeout(
                Duration::from_secs(40),
                oxify_core::friends::load(&j.api, &cache),
            )
            .await
            .unwrap_or(Err(oxify_core::friends::FriendsError::Network));
            j.send(Event::Friends(request, result));
        });
    }
    pub fn outputs(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::Outputs(Player::outputs())));
    }
    pub fn scan(&self, dirs: Vec<String>) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            let paths: Vec<_> = dirs.into_iter().map(PathBuf::from).collect();
            let done = local_files::scan_and_register(&paths);
            j.send(Event::Scanned(done.is_ok_and(|(_, missed)| missed.is_none())));
        });
    }
    pub fn load_local_stats(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::LocalStats(oxify_core::local_foryou::load_stats())));
    }
    pub fn save_local_stats(&self, stats: HashMap<String, oxify_core::local_foryou::Stat>) {
        tokio::task::spawn_blocking(move || {
            let _ = oxify_core::local_foryou::save_stats(&stats);
        });
    }
    pub fn pick_folder(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::Picked(native::pick_folder())));
    }
    pub fn pick_download_folder(&self) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::PickedDownloadFolder(native::pick_folder())));
    }
    pub fn pick_cover(&self, playlist: String) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::PickedCover(playlist, native::pick_image())));
    }
    /// Reads the list of songs in `file`, or asks for one.
    pub fn read_list(&self, file: Option<PathBuf>) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(file) = file.or_else(|| native::pick_list().map(PathBuf::from)) {
                let (name, songs) = import::read(&file);
                j.send(Event::List(name, songs))
            }
        });
    }
    pub fn export_tracks(
        &self,
        id: u64,
        tracks: Vec<Track>,
        folder: String,
        folder_name: Option<String>,
        cancel: Arc<AtomicBool>,
        quality: AudioQuality,
        export_format: oxify_core::export_audio::ExportFormat,
        export_sample_rate: oxify_core::export_audio::ExportSampleRate,
        export_bit_depth: oxify_core::export_audio::ExportBitDepth,
        export_bitrate: oxify_core::export_audio::ExportBitrate,
        export_lyrics: bool,
    ) {
        let j = self.clone();
        tokio::spawn(async move {
            let result = export_tracks_job(
                &j,
                id,
                tracks,
                &folder,
                folder_name.as_deref(),
                &cancel,
                quality,
                export_format,
                export_sample_rate,
                export_bit_depth,
                export_bitrate,
                export_lyrics,
            )
            .await;
            j.send(Event::ExportDone(id, result));
        });
    }
    pub fn cache(&self, clear: bool) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || {
            let cache = AudioCache::default_dir();
            let res = (|| -> std::io::Result<(u64, u64)> {
                let mut bytes = 0;
                if cache.dir().is_dir() {
                    for entry in std::fs::read_dir(cache.dir())? {
                        let entry = entry?;
                        let p = entry.path();
                        if !entry.file_type()?.is_file()
                            || p.extension().and_then(|x| x.to_str()) != Some("ogg")
                            || !p.with_extension("fmt").is_file()
                        {
                            continue;
                        }
                        if clear {
                            std::fs::remove_file(&p)?;
                            std::fs::remove_file(p.with_extension("fmt"))?
                        } else {
                            bytes += entry.metadata()?.len()
                        }
                    }
                }
                if clear {
                    cover_cache::clear()?;
                    crate::page_cache::clear_all()?;
                } else if let Ok(cover_bytes) = cover_cache::bytes() {
                    bytes = bytes.saturating_add(cover_bytes);
                }
                let downloads = if cache.pinned_dir().is_dir() {
                    std::fs::read_dir(cache.pinned_dir())?
                        .filter_map(Result::ok)
                        .filter_map(|entry| {
                            let path = entry.path();
                            if path.extension().and_then(|x| x.to_str()) == Some("ogg") {
                                entry.metadata().ok().map(|metadata| metadata.len())
                            } else {
                                None
                            }
                        })
                        .sum()
                } else {
                    0
                };
                Ok((bytes, downloads))
            })();
            let event = match res {
                Ok((cache, downloads)) => Event::Cache(Some(cache), Some(downloads)),
                Err(_) => Event::Cache(None, None),
            };
            j.send(event)
        });
    }
    pub fn history(&self) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let searches = tokio::time::timeout(Duration::from_secs(40), load_recent_searches(&pf))
                .await
                .ok()
                .and_then(Result::ok);
            j.send(Event::History(searches));
        });
    }
    /// What Spotify offers for a search that is being typed.
    pub fn suggest(&self, query: String) {
        let j = self.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if let Some(found) = lab::fixture::suggestions(&query) {
                return j.send(Event::Suggestions(found));
            }
            let pf = Pathfinder::new(j.api.clone());
            let found = tokio::time::timeout(Duration::from_secs(15), oxify_core::catalog::load_suggestions(&pf, &query)).await;
            j.send(Event::Suggestions(found.ok().and_then(Result::ok).unwrap_or_else(|| oxify_core::catalog::Suggestions { query, ..Default::default() })))
        });
    }
    pub fn remove_recent_searches(&self, uris: Vec<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let _ = remove_recent_searches(&pf, &uris).await;
        });
    }
    pub fn save_recent_search(&self, uri: String) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let _ = save_recent_searches(&pf, &[uri]).await;
        });
    }
    pub fn radio(&self, seed: String, request: u64) {
        let j = self.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                return j.send(Event::Radio(seed, request, Ok(lab::fixture::RADIO.into())));
            }
            let list = in_time(SpClient::new(j.api.clone()).radio_playlist(&seed)).await;
            j.send(Event::Radio(seed, request, list.ok_or(tr("Couldn't start radio. Try again."))));
        });
    }
    /// Apply a Discover Weekly choice, then load the complete updated playlist.
    /// Retry only the read after Spotify already acknowledged the signal.
    pub fn playlist_signal(&self, uri: String, id: u64, identifier: String, emit: bool) {
        let j = self.clone();
        tokio::spawn(async move {
            let result = async {
                if emit {
                    tokio::time::timeout(
                        Duration::from_secs(40),
                        oxify_core::playlist_signals::emit_playlist_signal(&j.api, &uri, &identifier),
                    )
                    .await
                    .map_err(|_| crate::discover_weekly::UpdateError {
                        message: tr("Request timed out. Try again."),
                        applied: false,
                    })?
                    .map_err(|e| crate::discover_weekly::UpdateError {
                        message: friendly(&e.to_string()),
                        applied: false,
                    })?;
                }
                let route = Route::item(&uri);
                let page = tokio::time::timeout(Duration::from_secs(40), j.fetch_online(&route))
                    .await
                    .map_err(|_| crate::discover_weekly::UpdateError {
                        message: tr("Request timed out. Try again."),
                        applied: true,
                    })?
                    .map_err(|e| crate::discover_weekly::UpdateError {
                        message: friendly(&e.to_string()),
                        applied: true,
                    })?;
                if !matches!(&page, Page::List(list) if crate::discover_weekly::confirms(list, &identifier)) {
                    return Err(crate::discover_weekly::UpdateError {
                        message: tr("Something went wrong."),
                        applied: true,
                    });
                }
                Ok(Arc::new(page))
            }
            .await;
            j.send(Event::PlaylistSignal(uri, id, result));
        });
    }
    pub fn library_folder(&self, folder: String, request: u64) {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let user = (!j.user.is_empty()).then_some(j.user.as_str());
            let result = tokio::time::timeout(
                Duration::from_secs(40),
                load_library_folder(&pf, user, Some(&folder)),
            )
            .await
            .map_err(|_| tr("Request timed out. Try again."))
            .and_then(|x| {
                x.map(|library| library.items)
                    .map_err(|_| tr("Couldn't load this folder."))
            });
            j.send(Event::LibraryFolder(folder, request, result));
        });
    }
    pub fn readings(&self, uri: String, lines: Vec<String>) {
        let j = self.clone();
        tokio::task::spawn_blocking(move || j.send(Event::Readings(uri, oxify_core::readings::read(&lines))));
    }
    pub fn transcript(&self, uri: String, url: String) {
        let j = self.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                return j.send(Event::Transcript(uri, Ok(lab::fixture::transcript())));
            }
            let result = tokio::time::timeout(Duration::from_secs(40), podcast::load_transcript(&j.api, &url))
                .await
                .map_err(|_| tr("Request timed out. Try again."))
                .and_then(|x| x.map_err(|_| tr("Couldn't load the transcript.")));
            j.send(Event::Transcript(uri, result));
        });
    }
    /// `seen` are the songs that came before `offset`.
    pub fn feed(&self, uri: String, offset: u64, seen: Vec<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                return j.send(Event::Feed(uri, offset, Ok(lab::fixture::previews(offset))));
            }
            let pf = Pathfinder::new(j.api.clone());
            let result = tokio::time::timeout(Duration::from_secs(40), oxify_core::feed::load_feed(&pf, &uri, offset, &seen))
                .await
                .map_err(|_| tr("Request timed out. Try again."))
                .and_then(|x| x.map_err(|e| friendly(&e.to_string())));
            j.send(Event::Feed(uri, offset, result));
        });
    }
    /// The sound of a preview.
    pub fn clip(&self, url: String) {
        let j = self.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                return j.send(Event::Clip(url, lab::fixture::sound()));
            }
            let data = tokio::time::timeout(Duration::from_secs(40), oxify_core::feed::load_preview(&j.api, &url)).await;
            j.send(Event::Clip(url, data.ok().and_then(Result::ok)));
        });
    }
    pub fn credits(&self, uri: String) {
        let j = self.clone();
        tokio::spawn(async move {
            #[cfg(feature = "lab")]
            if lab::fixture::active() {
                return j.send(Event::Credits(uri.clone(), Ok(lab::fixture::credits(&uri))));
            }
            let pf = Pathfinder::new(j.api.clone());
            let result = tokio::time::timeout(
                Duration::from_secs(40),
                load_track_credits(&pf, &uri),
            )
            .await
            .map_err(|_| tr("Request timed out. Try again."))
            .and_then(|x| x.map_err(|_| tr("Couldn't load credits.")));
            j.send(Event::Credits(uri, result));
        });
    }
    pub fn played(&self, uris: Vec<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            // Without an answer they are asked for on the next start.
            if let Ok(songs) = tokio::time::timeout(PATIENCE, load_tracks(&j.api, &uris)).await {
                j.send(Event::Played(songs))
            }
        });
    }
    /// Finds out what is in the listener's playlists in `library`, also in those of its folders.
    pub fn saved_in(&self, request: u64, library: Vec<LibraryItem>) {
        const AT_ONCE: usize = 8;
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let user = (!j.user.is_empty()).then_some(j.user.as_str());
            let mut lists: Vec<LibraryItem> = Vec::new();
            let mut todo = library;
            let mut folders = 0;
            while let Some(item) = todo.pop() {
                if crate::save_menu::own_playlist(&item) {
                    if !lists.iter().any(|l| l.uri == item.uri) {
                        lists.push(item);
                    }
                } else if item.kind == LibraryKind::Folder && folders < 50 {
                    folders += 1;
                    if let Ok(folder) = load_library_folder(&pf, user, Some(&item.uri)).await {
                        todo.extend(folder.items);
                    }
                }
            }
            let uris: Vec<String> = lists.iter().map(|l| l.uri.clone()).collect();
            j.send(Event::SaveLists(request, lists));
            let mut running = tokio::task::JoinSet::new();
            for uri in uris {
                if running.len() >= AT_ONCE {
                    running.join_next().await;
                }
                let j = j.clone();
                running.spawn(async move {
                    if let Ok(Some(contents)) =
                        tokio::time::timeout(Duration::from_secs(10), j.contents(&uri)).await
                    {
                        j.send(Event::SaveContents(uri, contents));
                    }
                });
            }
            while running.join_next().await.is_some() {}
            j.send(Event::SaveLoaded(request));
        });
    }
    /// The addresses in a playlist, which is one small request however long it is.
    async fn contents(&self, uri: &str) -> Option<crate::save_menu::Contents> {
        #[cfg(feature = "lab")]
        if lab::fixture::active() {
            let Ok(Page::List(l)) = self.fetch(&Route::item(uri)).await else {
                return None;
            };
            return Some(crate::save_menu::Contents {
                uris: l.tracks.iter().map(|t| t.uri.clone()).collect(),
                total: l.total_tracks,
                complete: true,
                updated: 0,
            });
        }
        let v = SpClient::new(self.api.clone()).playlist_v2_json(uri).await.ok()?;
        playlist_contents(&v)
    }
    pub fn connect_tracks(&self, uris: Vec<String>) {
        let j = self.clone();
        tokio::spawn(async move {
            let mut out = Vec::new();
            let tracks: Vec<String> = uris
                .iter()
                .filter(|u| u.starts_with("spotify:track:"))
                .cloned()
                .collect();
            let results = load_track_results(&j.api, &tracks).await;
            for (uri, result) in tracks.into_iter().zip(results) {
                if let Some(track) = result {
                    out.push((uri, track));
                }
            }
            let pf = Pathfinder::new(j.api.clone());
            for uri in uris.iter().filter(|u| u.starts_with("spotify:episode:")) {
                if let Ok(ep) = podcast::load_episode(&pf, uri).await {
                    out.push((uri.clone(), ep.as_track()));
                }
            }
            if let Ok(mut cache) = j.tracks.lock() {
                for (uri, track) in &out {
                    if track.playable {
                        cache.insert(uri.clone(), track.clone());
                    }
                }
            }
            j.send(Event::ConnectTracks(uris, out));
        });
    }
    pub fn canvas_meta(&self, u: String, token: u64) -> tokio::task::JoinHandle<()> {
        let j = self.clone();
        tokio::spawn(async move {
            let pf = Pathfinder::new(j.api.clone());
            let result = canvas::load_canvas(&pf, &u).await.map_err(|_| ());
            j.send(Event::Canvas(u, token, result));
        })
    }
    pub fn movie(
        &self,
        u: String,
        info: canvas::CanvasInfo,
        token: u64,
    ) -> tokio::task::JoinHandle<()> {
        let j = self.clone();
        tokio::spawn(async move {
            let frames = async {
                let bytes = canvas::download_canvas(&j.api, &info).await.ok()?;
                if bytes.len() > 24 * 1024 * 1024 {
                    return None;
                }
                tokio::task::spawn_blocking(move || decode_canvas(bytes))
                    .await
                    .ok()?
            }
            .await
            .unwrap_or_default();
            j.send(Event::Movie(u, token, frames));
        })
    }
    pub fn download_playlist(
        &self,
        uri: String,
        snapshot: Option<OfflinePlaylist>,
        cancel: Arc<AtomicBool>,
        quality: AudioQuality,
    ) {
        let j = self.clone();
        tokio::spawn(async move {
            let cache = AudioCache::default_dir();
            let result = download_playlist_job(&j, &uri, snapshot, &cache, &cancel, quality).await;
            if matches!(result, DownloadOutcome::Cancelled | DownloadOutcome::Failed(_)) {
                OfflineManifest::cleanup_unsaved(&OfflineManifest::default_path(), &cache);
            }
            j.send(Event::DownloadDone(uri, result));
        });
    }
}

async fn wait_or_cancel<F: std::future::Future>(
    fut: F,
    cancel: &AtomicBool,
) -> Option<F::Output> {
    tokio::pin!(fut);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        tokio::select! {
            out = &mut fut => return Some(out),
            _ = tokio::time::sleep(Duration::from_millis(120)) => {}
        }
    }
}

async fn download_playlist_job(
    j: &Jobs,
    uri: &str,
    snapshot: Option<OfflinePlaylist>,
    cache: &AudioCache,
    cancel: &AtomicBool,
    quality: AudioQuality,
) -> DownloadOutcome {
    let playlist = match snapshot {
        Some(p) => p,
        None => {
            let sp = SpClient::new(j.api.clone()).with_quality(quality);
            let viewer = (!j.user.is_empty()).then_some(j.user.as_str());
            let loaded = wait_or_cancel(
                async {
                    if uri.starts_with("spotify:album:") {
                        let pf = Pathfinder::new(j.api.clone());
                        load_album(&pf, uri).await.map(|a| OfflinePlaylist::from_album(&a))
                    } else if uri == LIKED {
                        load_liked_songs_for(&sp, &j.api, viewer).await.map(|p| OfflinePlaylist::from(&p))
                    } else {
                        load_playlist_for(&sp, &j.api, uri, viewer).await.map(|p| OfflinePlaylist::from(&p))
                    }
                },
                cancel,
            )
            .await;
            match loaded {
                None => return DownloadOutcome::Cancelled,
                Some(Ok(page)) => page,
                Some(Err(e)) => return DownloadOutcome::Failed(download_error(&e)),
            }
        }
    };
    if cancel.load(Ordering::Relaxed) {
        return DownloadOutcome::Cancelled;
    }
    let uris = playlist.download_uris();
    if uris.is_empty() {
        return DownloadOutcome::Failed(tr("No playable tracks to download.").into());
    }
    let total = uris.len();
    j.send(Event::DownloadProgress(
        playlist.uri.clone(),
        playlist.title.clone(),
        0,
        total,
    ));
    let sp = SpClient::new(j.api.clone()).with_quality(quality);
    for (idx, track_uri) in uris.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return DownloadOutcome::Cancelled;
        }
        if !cache.is_pinned(track_uri) {
            j.send(Event::DownloadTrackState(
                playlist.uri.clone(),
                track_uri.clone(),
                false,
            ));
            let result = wait_or_cancel(download_track(&sp, cache, track_uri), cancel).await;
            match result {
                None => return DownloadOutcome::Cancelled,
                Some(Err(e)) => {
                    if cancel.load(Ordering::Relaxed) {
                        return DownloadOutcome::Cancelled;
                    }
                    return DownloadOutcome::Failed(download_error(&e));
                }
                Some(Ok(())) => {}
            }
        }
        j.send(Event::DownloadTrackState(
            playlist.uri.clone(),
            track_uri.clone(),
            true,
        ));
        j.send(Event::DownloadProgress(
            playlist.uri.clone(),
            playlist.title.clone(),
            idx + 1,
            total,
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        return DownloadOutcome::Cancelled;
    }
    DownloadOutcome::Done(Box::new(playlist))
}

async fn export_tracks_job(
    j: &Jobs,
    id: u64,
    tracks: Vec<Track>,
    folder: &str,
    folder_name: Option<&str>,
    cancel: &AtomicBool,
    quality: AudioQuality,
    export_format: oxify_core::export_audio::ExportFormat,
    export_sample_rate: oxify_core::export_audio::ExportSampleRate,
    export_bit_depth: oxify_core::export_audio::ExportBitDepth,
    export_bitrate: oxify_core::export_audio::ExportBitrate,
    export_lyrics: bool,
) -> ExportOutcome {
    let base_dir = PathBuf::from(folder);
    let dir = match folder_name.filter(|n| !n.trim().is_empty()) {
        Some(name) => base_dir.join(oxify_core::downloads::sanitize_folder_name(name)),
        None => base_dir,
    };
    let is_subfolder = folder_name.is_some_and(|n| !n.trim().is_empty());
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return ExportOutcome::Failed(tf(
            "Couldn't create the download folder: {error}",
            &[("error", &e.to_string())],
        ));
    }
    let sp = SpClient::new(j.api.clone()).with_quality(quality);
    let pf = Pathfinder::new(j.api.clone());
    let http = oxify_core::proxy::client_builder()
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap_or_default();
    let cache = AudioCache::default_dir();
    let mut album_cache: std::collections::HashMap<String, Option<AlbumPage>> =
        std::collections::HashMap::new();
    let mut cover_cache: std::collections::HashMap<String, Option<oxify_core::ogg_tag::CoverArt>> =
        std::collections::HashMap::new();
    let lyrics_providers = j.lyrics_providers.lock().unwrap().clone();
    let total = tracks.len();
    let mut saved = 0usize;
    let mut failed = 0usize;
    let mut last_error = None;
    let mut last_saved = String::new();
    let mut saved_tracks = Vec::new();
    let first_album = tracks
        .first()
        .and_then(|t| t.album.as_ref())
        .map(|a| a.uri.as_str())
        .unwrap_or("");
    let same_album = total > 1
        && !first_album.is_empty()
        && tracks
            .iter()
            .all(|t| t.album.as_ref().is_some_and(|a| a.uri == first_album));
    let first = tracks.first().map_or_else(String::new, |t| t.title.clone());
    j.send(Event::ExportProgress(id, first, 0, total));
    for (idx, track) in tracks.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return ExportOutcome::Cancelled;
        }
        let title = track.title.clone();
        let track_uri = track.uri.clone();
        if idx > 0 {
            j.send(Event::ExportProgress(id, title.clone(), idx, total));
        }
        j.send(Event::ExportTrackState(id, track_uri.clone(), false));
        let order = (total > 1).then_some((idx + 1, total, same_album));
        match wait_or_cancel(
            export_track(
                &j.api,
                &sp,
                &pf,
                &http,
                &cache,
                &track,
                &dir,
                is_subfolder,
                order,
                export_format,
                export_sample_rate,
                export_bit_depth,
                export_bitrate,
                export_lyrics,
                &lyrics_providers,
                &mut album_cache,
                &mut cover_cache,
            ),
            cancel,
        )
        .await
        {
            None => return ExportOutcome::Cancelled,
            Some(Ok(path)) => {
                saved += 1;
                last_saved = title.clone();
                saved_tracks.push((track, path.to_string_lossy().into_owned()));
                j.send(Event::ExportTrackState(id, track_uri, true));
            }
            Some(Err(e)) => {
                failed += 1;
                if last_error.is_none() {
                    last_error = Some(export_error(&e));
                }
            }
        }
        j.send(Event::ExportProgress(id, title, idx + 1, total));
    }
    if saved == 0 && failed > 0 {
        ExportOutcome::Failed(last_error.unwrap_or_else(|| {
            tr("Couldn't download this track. Check your connection and try again.").into()
        }))
    } else {
        ExportOutcome::Done(ExportSummary {
            saved,
            failed,
            last: last_saved,
            saved_tracks,
        })
    }
}

#[allow(clippy::too_many_arguments)]
async fn export_track(
    api: &ApiClient,
    sp: &SpClient,
    pf: &Pathfinder,
    http: &reqwest::Client,
    cache: &AudioCache,
    track: &Track,
    dir: &std::path::Path,
    save_cover_file: bool,
    order: Option<(usize, usize, bool)>,
    export_format: oxify_core::export_audio::ExportFormat,
    export_sample_rate: oxify_core::export_audio::ExportSampleRate,
    export_bit_depth: oxify_core::export_audio::ExportBitDepth,
    export_bitrate: oxify_core::export_audio::ExportBitrate,
    export_lyrics: bool,
    lyrics_providers: &[oxify_core::lyrics::LyricsProviderPref],
    album_cache: &mut std::collections::HashMap<String, Option<AlbumPage>>,
    cover_cache: &mut std::collections::HashMap<String, Option<oxify_core::ogg_tag::CoverArt>>,
) -> Result<PathBuf, SpotifyError> {
    if !track.playable
        || track.uri.is_empty()
        || !track.uri.starts_with("spotify:")
        || oxify_core::local_files::is_local_uri(&track.uri)
    {
        return Err(SpotifyError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "track is not downloadable",
        )));
    }
    let resolved = sp
        .resolved_track_uri(&track.uri)
        .await
        .unwrap_or_else(|| track.uri.clone());
    let cached = cache
        .get(&track.uri)
        .or_else(|| (resolved != track.uri).then(|| cache.get(&resolved)).flatten());
    let (format, data) = match cached {
        Some(v) => v,
        None => sp.fetch_decrypted_ogg(&resolved).await?,
    };
    let playable = oxify_core::downloads::playable_ogg(&data);
    cache.put_pinned(&track.uri, format, playable)?;

    // Enrich metadata from the full album page (cached per job so albums fetch once).
    let album_uri = track
        .album
        .as_ref()
        .map(|a| a.uri.clone())
        .filter(|u| u.starts_with("spotify:album:"));
    let album_page = if let Some(ref uri) = album_uri {
        if let Some(entry) = album_cache.get(uri) {
            entry.clone()
        } else {
            let loaded = load_album(pf, uri).await.ok();
            album_cache.insert(uri.clone(), loaded.clone());
            loaded
        }
    } else {
        None
    };

    let matched = album_page.as_ref().and_then(|a| {
        a.tracks
            .iter()
            .find(|t| t.uri == track.uri || t.uri == resolved)
    });
    let mut track_number = if track.track_number > 0 {
        track.track_number
    } else {
        matched.map_or(0, |t| t.track_number)
    };
    let mut disc_number = if track.disc_number > 0 {
        track.disc_number
    } else {
        matched.map_or(0, |t| t.disc_number)
    };
    let (album_track_total, album_disc_total) = if let Some(ref a) = album_page {
        let discs = a
            .tracks
            .iter()
            .map(|t| t.disc_number.max(1))
            .max()
            .unwrap_or(1);
        let d = disc_number.max(1);
        let on_disc = a
            .tracks
            .iter()
            .filter(|t| t.disc_number.max(1) == d)
            .count() as u32;
        (on_disc, discs)
    } else {
        (0, 0)
    };

    let (file_track_num, file_track_total, file_disc_num, file_disc_total) = match order {
        Some((pos, total, true)) => (
            if track_number > 0 { track_number } else { pos as u32 },
            if album_track_total > 0 { album_track_total } else { total as u32 },
            disc_number,
            album_disc_total,
        ),
        Some((pos, total, false)) => (pos as u32, total as u32, 0, 0),
        None => (0, 0, 0, 0),
    };
    if track_number == 0 {
        track_number = file_track_num;
    }
    if disc_number == 0 && album_disc_total > 0 {
        disc_number = 1;
    }

    let cover_candidates: Vec<String> = [
        track.art.best_url(),
        album_page.as_ref().and_then(|a| a.art.best_url()),
        track.art.pick(u32::MAX),
        album_page.as_ref().and_then(|a| a.art.pick(u32::MAX)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut cover = None;
    for url in cover_candidates {
        if let Some(entry) = cover_cache.get(&url) {
            if entry.is_some() {
                cover = entry.clone();
                break;
            }
            continue;
        }
        let fetched = match http.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => resp
                .bytes()
                .await
                .ok()
                .and_then(|b| oxify_core::ogg_tag::CoverArt::from_bytes(b.to_vec())),
            _ => None,
        };
        cover_cache.insert(url, fetched.clone());
        if fetched.is_some() {
            cover = fetched;
            break;
        }
    }
    // Also save a high-resolution cover file next to the exported album/playlist subfolder.
    if save_cover_file {
        if let Some(ref c) = cover {
            let ext = match c.mime.as_str() {
                "image/png" => "png",
                "image/webp" => "webp",
                _ => "jpg",
            };
            let cover_path = dir.join(format!("cover.{ext}"));
            if !cover_path.exists() {
                let _ = std::fs::write(&cover_path, &c.data);
            }
        }
    }

    let meta = oxify_core::ogg_tag::ExportMetadata {
        title: track.title.clone(),
        artists: track.artists.iter().map(|a| a.name.clone()).collect(),
        artist_names: track.artist_names.clone(),
        album: album_page
            .as_ref()
            .map(|a| a.title.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| track.album.as_ref().map(|a| a.name.clone()))
            .unwrap_or_default(),
        album_artist: album_page
            .as_ref()
            .map(|a| a.artist_names.clone())
            .unwrap_or_default(),
        track_number,
        track_total: if album_track_total > 0 { album_track_total } else { file_track_total },
        disc_number,
        disc_total: album_disc_total,
        date: album_page.as_ref().map(|a| a.year.clone()).unwrap_or_default(),
        label: album_page.as_ref().map(|a| a.label.clone()).unwrap_or_default(),
        copyright: album_page.as_ref().map(|a| a.copyright.clone()).unwrap_or_default(),
        cover,
    };

    let ext = export_format.extension();
    let playable_owned = playable.to_vec();
    let meta_owned = meta;
    let tagged = tokio::task::spawn_blocking(move || {
        oxify_core::export_audio::convert_for_export(
            &playable_owned,
            &meta_owned,
            export_format,
            export_sample_rate,
            export_bit_depth,
            export_bitrate,
        )
    })
    .await
    .map_err(|e| SpotifyError::Io(std::io::Error::other(e.to_string())))?
    .map_err(|e| SpotifyError::Io(std::io::Error::other(e)))?;

    let path = oxify_core::downloads::export_file_path_with_ext(
        dir,
        track,
        ext,
        file_track_num,
        file_track_total,
        file_disc_num,
        file_disc_total,
    );
    let tmp = path.with_extension(format!("{ext}.part"));
    std::fs::write(&tmp, &tagged)?;
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    if export_lyrics {
        let mut found = oxify_core::lyrics::Lyrics::default();
        if oxify_core::lyrics::load_lyrics(api, &track.uri, lyrics_providers, |lyrics| found = lyrics)
            .await
            .is_ok()
        {
            if let Some(lrc) = found.to_lrc() {
                let lrc_path = path.with_extension("lrc");
                let _ = std::fs::write(lrc_path, lrc);
            }
        }
    }
    Ok(path)
}

fn playlist_contents(v: &serde_json::Value) -> Option<crate::save_menu::Contents> {
    let number = |v: &serde_json::Value| v.as_u64().or_else(|| v.as_str()?.parse().ok());
    let total = v.get("length").and_then(number)?;
    let items = v
        .pointer("/contents/items")
        .and_then(|i| i.as_array())
        .map_or(&[][..], |i| i);
    Some(crate::save_menu::Contents {
        uris: items
            .iter()
            .filter_map(|i| i.get("uri")?.as_str().map(str::to_owned))
            .collect(),
        total,
        complete: items.len() as u64 >= total,
        updated: v.get("timestamp").and_then(number).unwrap_or_default(),
    })
}

fn export_error(e: &SpotifyError) -> String {
    let s = e.to_string();
    if s.contains("http status 429") || s.contains("rate-limited") {
        tr("Spotify rate limit reached. Wait a minute and try again.").into()
    } else if s.contains("http status 403") {
        tr("Some tracks can't be downloaded on your account.").into()
    } else {
        tr("Couldn't download this track. Check your connection and try again.").into()
    }
}

async fn download_track(
    sp: &SpClient,
    cache: &AudioCache,
    track_uri: &str,
) -> Result<(), SpotifyError> {
    let resolved = sp
        .resolved_track_uri(track_uri)
        .await
        .unwrap_or_else(|| track_uri.to_string());
    if let Some((format, data)) = cache.get(track_uri) {
        return cache.put_pinned(track_uri, format, oxify_core::downloads::playable_ogg(&data));
    }
    if resolved != track_uri {
        if let Some((format, data)) = cache.get(&resolved) {
            return cache.put_pinned(track_uri, format, oxify_core::downloads::playable_ogg(&data));
        }
    }
    let (format, data) = sp.fetch_decrypted_ogg(&resolved).await?;
    cache.put_pinned(track_uri, format, oxify_core::downloads::playable_ogg(&data))
}

fn download_error(e: &SpotifyError) -> String {
    let s = e.to_string();
    if s.contains("http status 429") || s.contains("rate-limited") {
        tr("Spotify rate limit reached. Wait a minute and try again.").into()
    } else if s.contains("http status 403") {
        tr("Some tracks can’t be downloaded on your account.").into()
    } else {
        tr("Couldn't download this playlist. Check your connection and try again.").into()
    }
}

// Only short public Canvas clips. No audio, network protocols or persistent files.
// Native NV12 uploads reuse one GPU texture for the whole loop.
pub const VW: u32 = 288;
pub const VH: u32 = 512;
pub const FPS: f64 = 20.;

#[cfg(test)]
mod tests {
    /// Spotify sends covers of some playlists as WebP.
    #[test]
    fn covers_come_in_three_formats() {
        let webp = [
            82, 73, 70, 70, 34, 0, 0, 0, 87, 69, 66, 80, 86, 80, 56, 32, 22, 0, 0, 0, 48, 1, 0, 157, 1, 42, 1, 0, 1, 0, 14, 192, 254, 37, 164, 0, 3, 112,
            0, 0, 0, 0,
        ];
        assert!(image::load_from_memory(&webp).is_ok());
        for format in [image::ImageFormat::Jpeg, image::ImageFormat::Png] {
            assert!(format.reading_enabled(), "{format:?}");
        }
    }
}
