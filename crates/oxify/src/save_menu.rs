//! The menu of a heart that is on: the lists a song is in, and the ones it can go into.
use super::*;
use changes::Change;
use menus::Menu;
use std::collections::HashSet;

const WIDTH: f32 = 330.;
const HEIGHT: f32 = 480.;
const PAD: f32 = 12.;
const ROW_H: f32 = 56.;
const FOOTER_H: f32 = 46.;
/// Lists that did not arrive by then are not waited for.
const PATIENCE: f64 = 4.;

fn tone(alpha: f32) -> Color {
    text_color().fade(alpha)
}

fn item_title<'a>(uri: &str, name: &'a str) -> &'a str {
    if uri == LIKED {
        tr("Liked Songs")
    } else {
        name
    }
}

/// What is in one playlist, without anything else about its songs.
#[derive(Clone, Default)]
pub struct Contents {
    pub uris: HashSet<String>,
    pub total: u64,
    /// Whether `uris` has all of it.
    pub complete: bool,
    /// When the playlist last changed, in Unix milliseconds.
    pub updated: u64,
}

impl Contents {
    /// `None` when it can't be told, because only a part of the playlist is known.
    fn has(&self, uri: &str) -> Option<bool> {
        let found = self.uris.contains(uri);
        (found || self.complete).then_some(found)
    }
}

pub struct SaveMenu {
    track: Track,
    heart: Rect,
    area: Rect,
    opened: f64,
    closing: Option<f64>,
    query: String,
    request: u64,
    /// The listener's own playlists, also those in folders.
    lists: Vec<LibraryItem>,
    /// Every answer is in.
    loaded: bool,
    /// The playlists that had the song when they were first shown. Ticking one does not move it.
    order: Option<(Vec<LibraryItem>, Vec<LibraryItem>)>,
    /// Ticks that differ from how it is, by the address of the list.
    wants: HashMap<String, bool>,
}

/// The playlists with the song, and the others with the latest change first.
fn arrange(
    lists: &[LibraryItem],
    contents: &HashMap<String, Contents>,
    uri: &str,
) -> (Vec<LibraryItem>, Vec<LibraryItem>) {
    let mut sorted = lists.to_vec();
    sorted.sort_by_key(|i| std::cmp::Reverse(contents.get(&i.uri).map_or(0, |c| c.updated)));
    sorted
        .into_iter()
        .partition(|i| contents.get(&i.uri).and_then(|c| c.has(uri)) == Some(true))
}

/// Above the heart, or below it in the upper half of the window.
fn beside(screen: Rect, heart: Rect, size: Vec2) -> Rect {
    let y = if heart.center().y > screen.center().y {
        heart.top() - 8. - size.y
    } else {
        heart.bottom() + 8.
    };
    Rect::from_min_size(vec2(heart.center().x - size.x * 0.5, y), size)
        .clamp_inside(screen.shrink(8.))
}

/// The smallest change that does it, because likes and single songs can be undone on their own.
fn change_for(
    track: &Track,
    liked: Option<bool>,
    mut add: Vec<LibraryItem>,
    remove: Vec<LibraryItem>,
) -> Option<Change> {
    match (liked, add.len(), remove.len()) {
        (None, 0, 0) => None,
        (Some(on), 0, 0) => Some(Change::Like(track.clone(), on)),
        (None, 1, 0) => add
            .pop()
            .map(|i| Change::Add(i.uri, Arc::from([track.clone()]))),
        _ => Some(Change::Lists {
            track: track.clone(),
            liked,
            add: add.into_iter().map(|i| (i.uri, i.name)).collect(),
            remove: remove.into_iter().map(|i| i.uri).collect(),
        }),
    }
}

impl Desk {
    /// The first click on a heart likes the song. Once it is liked, a click shows where it is saved.
    pub fn press_heart(&mut self, ctx: &mut Context, t: &Track, heart: Rect) {
        if !self.saved(&t.uri) || !t.uri.starts_with("spotify:track:") {
            self.like(ctx, t);
            return;
        }
        if self
            .v
            .save_menu
            .as_ref()
            .is_some_and(|m| m.closing.is_none() && m.track.uri == t.uri)
        {
            self.close_save_menu(ctx);
            return;
        }
        self.v.save_request += 1;
        let request = self.v.save_request;
        let library = self.library().to_vec();
        self.v.save_menu = Some(SaveMenu {
            track: t.clone(),
            heart,
            area: beside(
                ctx.screen,
                heart,
                vec2(WIDTH, HEIGHT.min(ctx.screen.height() - 24.)),
            ),
            opened: ctx.time,
            closing: None,
            query: String::new(),
            request,
            lists: library.iter().filter(|i| own_playlist(i)).cloned().collect(),
            loaded: false,
            order: None,
            wants: HashMap::new(),
        });
        self.jobs.saved_in(request, library);
        ctx.set_focus(None);
        ctx.request_repaint();
    }

    pub fn close_save_menu(&mut self, ctx: &mut Context) {
        if let Some(m) = &mut self.v.save_menu {
            if m.closing.is_none() {
                m.closing = Some(ctx.time);
                ctx.set_focus(None);
                ctx.request_repaint();
            }
        }
    }

    pub fn save_lists_found(&mut self, request: u64, lists: Vec<LibraryItem>) {
        if let Some(m) = self.v.save_menu.as_mut().filter(|m| m.request == request) {
            m.lists = lists;
        }
    }

    pub fn save_lists_loaded(&mut self, request: u64) {
        if let Some(m) = self.v.save_menu.as_mut().filter(|m| m.request == request) {
            m.loaded = true;
        }
    }

    /// Changes wait here for the one before them, because only one is saved at a time.
    pub fn poll_queued_changes(&mut self, ctx: &mut Context) {
        if self.v.queued_changes.is_empty() {
            return;
        }
        if self.pending.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else {
            let next = self.v.queued_changes.remove(0);
            self.change(ctx, next);
        }
    }

    /// Whether the song is in a list now, if that is known.
    fn is_in(&self, list: &str, track: &str) -> Option<bool> {
        if list == LIKED {
            Some(self.saved(track))
        } else {
            self.v.list_contents.get(list)?.has(track)
        }
    }

    fn save_ticks(&mut self, m: &SaveMenu) {
        let differs = |uri: &str| {
            m.wants
                .get(uri)
                .copied()
                .filter(|want| self.is_in(uri, &m.track.uri) == Some(!want))
        };
        let liked = differs(LIKED);
        let (mut add, mut remove) = (Vec::new(), Vec::new());
        for i in &m.lists {
            match differs(&i.uri) {
                Some(true) => add.push(i.clone()),
                Some(false) => remove.push(i.clone()),
                None => (),
            }
        }
        for (items, on) in [(&add, true), (&remove, false)] {
            for i in items {
                if let Some(c) = self.v.list_contents.get_mut(&i.uri) {
                    if on {
                        c.uris.insert(m.track.uri.clone());
                        c.total += 1;
                    } else {
                        c.uris.remove(&m.track.uri);
                        c.total = c.total.saturating_sub(1);
                    }
                    c.updated = session::now_ms();
                }
            }
        }
        self.v
            .queued_changes
            .extend(change_for(&m.track, liked, add, remove));
    }

    pub fn save_menu(&mut self, ctx: &mut Context) {
        let Some(mut m) = self.v.save_menu.take() else {
            return;
        };
        if self.v.menu.is_some() {
            return;
        }
        let presence = if ctx.theme.reduce_motion {
            if m.closing.is_some() {
                return;
            }
            1.
        } else if let Some(at) = m.closing {
            1. - ((ctx.time - at) / 0.14) as f32
        } else {
            let t = ((ctx.time - m.opened) / 0.16).clamp(0., 1.) as f32;
            1. - (1. - t).powi(3)
        };
        if m.closing.is_some() && presence <= 0. {
            ctx.request_repaint();
            return;
        }
        if presence < 1. {
            ctx.request_repaint();
        }
        m.area = beside(
            ctx.screen,
            m.heart,
            vec2(WIDTH, HEIGHT.min(ctx.screen.height() - 24.)),
        );
        if m.order.is_none() {
            let known = !m.lists.is_empty()
                && m.lists
                    .iter()
                    .all(|i| self.v.list_contents.contains_key(&i.uri));
            if m.loaded || known || ctx.time - m.opened > PATIENCE {
                m.order = Some(arrange(&m.lists, &self.v.list_contents, &m.track.uri));
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        let open = m.closing.is_none();
        let outside = ctx.input.pressed
            && ctx
                .input
                .pointer
                .is_some_and(|p| !m.area.contains(p) && !m.heart.contains(p));
        let mut done = None;
        let grow = 1. - 0.05 * (1. - presence);
        Panel::new(("save-menu", m.request), m.area.scale_from_center(grow, grow))
            .presence(presence)
            .order(Order::Popup)
            .padding(PAD)
            .corner(if css::spotify() { 12. } else { 22. })
            .show(ctx, |ui| {
                ui.enabled = open;
                ui.spacing = 0.;
                done = self.save_menu_content(ui, &mut m);
            });
        match done {
            Some(Answer::Done) => self.save_ticks(&m),
            Some(Answer::Create) => {
                self.save_ticks(&m);
                self.v.create_add_track = Some(Arc::from([m.track.clone()]));
                self.popup(
                    ctx,
                    Menu::Edit {
                        uri: String::new(),
                        name: String::new(),
                        desc: String::new(),
                        folder: false,
                    },
                );
                return;
            }
            _ => (),
        }
        self.v.save_menu = Some(m);
        if done.is_some() || outside {
            self.close_save_menu(ctx);
        }
    }

    fn save_menu_content(&mut self, ui: &mut Ui, m: &mut SaveMenu) -> Option<Answer> {
        let mut answer = None;
        let a = row(ui, 30.);
        text(
            ui,
            sub(a, 8., 0., a.width() - 16., 26.),
            tr("Add to playlist"),
            13.5,
            Weight::Semibold,
            muted_color(),
        );
        let a = row(ui, 40.);
        ui.in_rect("save-search", a, |ui| {
            ui.add(
                TextEdit::new(&mut m.query)
                    .search()
                    .hint(tr("Find a playlist"))
                    .width(a.width()),
            )
        });
        let a = row(ui, 44.);
        let (r, h) = hit(ui, "save-new", a, tr("New playlist"));
        ui.painter().fill(a, 10., tone(0.08 * h));
        ui.painter()
            .icon(vec2(a.left() + 20., a.center().y), 18., Icon::Plus, text_color());
        text(
            ui,
            sub(a, 42., 0., a.width() - 50., a.height()),
            tr("New playlist"),
            15.,
            Weight::Medium,
            text_color(),
        );
        if r.clicked() {
            answer = Some(Answer::Create);
        }
        let line = row(ui, 9.);
        ui.painter().fill(
            rect(line.left() + 8., line.center().y, line.width() - 16., 1.),
            0.,
            tone(0.12),
        );
        let list_h = (ui.available_height() - FOOTER_H).max(60.);
        let q = m.query.trim().to_lowercase();
        let fits = |i: &&LibraryItem| {
            q.is_empty() || item_title(&i.uri, &i.name).to_lowercase().contains(&q)
        };
        let liked = LibraryItem {
            uri: LIKED.into(),
            kind: LibraryKind::LikedSongs,
            name: tr("Liked Songs").into(),
            ..Default::default()
        };
        let liked = self
            .library()
            .iter()
            .find(|i| i.kind == LibraryKind::LikedSongs)
            .map_or(liked, |i| LibraryItem {
                uri: LIKED.into(),
                ..i.clone()
            });
        let (inside, others) = m.order.clone().unwrap_or_default();
        let inside: Vec<_> = std::iter::once(&liked).chain(&inside).filter(fits).collect();
        let others: Vec<_> = others.iter().filter(fits).collect();
        let waiting = m.order.is_none();
        ScrollArea::new()
            .id("save-list")
            .height(list_h)
            .fade(6., 14.)
            .show(ui, |ui| {
                ui.spacing = 0.;
                for (title, items) in [(tr("Saved in"), &inside), (tr("Recently updated"), &others)] {
                    if items.is_empty() {
                        continue;
                    }
                    let a = row(ui, 34.);
                    text(
                        ui,
                        sub(a, 8., 6., a.width() - 16., 26.),
                        title,
                        13.5,
                        Weight::Semibold,
                        muted_color(),
                    );
                    for i in items {
                        self.save_row(ui, m, i);
                    }
                }
                if waiting {
                    let a = row(ui, 76.);
                    spinner(ui, a.center(), 1.);
                } else if inside.is_empty() && others.is_empty() {
                    let a = row(ui, 60.);
                    center(
                        ui,
                        a,
                        tr("No matching playlists"),
                        13.5,
                        Weight::Regular,
                        muted_color(),
                    );
                }
            });
        let a = row(ui, FOOTER_H);
        ui.painter()
            .fill(rect(a.left(), a.top() + 1., a.width(), 1.), 0., tone(0.08));
        let changed = m
            .wants
            .iter()
            .any(|(list, want)| self.is_in(list, &m.track.uri) == Some(!want));
        let mut right = a.right() - 4.;
        for (label, reply, strong) in [
            (tr("Done"), Answer::Done, true),
            (tr("Cancel"), Answer::Cancel, false),
        ] {
            if strong && !changed {
                continue;
            }
            let w = ui
                .ctx
                .text
                .layout(
                    label,
                    &rust_glass::text::TextStyle::new(14.5).weight(Weight::Semibold),
                )
                .size
                .x
                + 28.;
            let b = rect(right - w, a.top() + 9., w, 34.);
            right -= w + 4.;
            let (r, h) = hit(ui, ("save-answer", strong), b, label);
            let fill = if strong {
                text_color().fade(0.92 + 0.08 * h)
            } else {
                tone(0.08 * h)
            };
            ui.painter().fill(b, Corner::Capsule, fill);
            center(
                ui,
                b,
                label,
                14.5,
                Weight::Semibold,
                if strong {
                    ink_color()
                } else {
                    muted_color().lerp(text_color(), 0.4 + 0.6 * h)
                },
            );
            if r.clicked() {
                answer = Some(reply);
            }
        }
        answer
    }

    fn save_row(&mut self, ui: &mut Ui, m: &mut SaveMenu, i: &LibraryItem) {
        let a = row(ui, ROW_H);
        if !ui.clip.intersects(&a) {
            return;
        }
        let known = self.is_in(&i.uri, &m.track.uri);
        let on = m.wants.get(&i.uri).copied().or(known).unwrap_or(false);
        let name = item_title(&i.uri, &i.name);
        let (r, h) = hit(ui, ("save-row", &i.uri), a, name);
        ui.painter().fill(a, 8., tone(0.08 * h));
        let heart = i.kind == LibraryKind::LikedSongs;
        self.cover(
            ui,
            sub(a, 8., 7., 42., 42.),
            &i.art,
            false,
            if heart { Icon::Heart } else { Icon::Music },
        );
        let count = if heart {
            Some(self.likes.len() as u64)
        } else {
            self.v.list_contents.get(&i.uri).map(|c| c.total).or(i.count)
        };
        let w = a.width() - 62. - 44.;
        let opacity = ui.opacity;
        if known.is_none() {
            ui.opacity *= 0.5;
        }
        if let Some(count) = count {
            text(
                ui,
                sub(a, 62., 8., w, 21.),
                name,
                15.,
                Weight::Medium,
                text_color(),
            );
            text(
                ui,
                sub(a, 62., 29., w, 18.),
                &tf("{count} songs", &[("count", &count.to_string())]),
                12.5,
                Weight::Regular,
                muted_color(),
            );
        } else {
            text(
                ui,
                sub(a, 62., 0., w, a.height()),
                name,
                15.,
                Weight::Medium,
                text_color(),
            );
        }
        let mark = vec2(a.right() - 22., a.center().y);
        if on {
            ui.painter().icon(mark, 21., Icon::CheckCircle, accent_color());
        } else {
            ui.painter().stroke(
                Rect::from_center_size(mark, Vec2::splat(18.)),
                Corner::Capsule,
                1.4,
                muted_color().lerp(text_color(), h),
            );
        }
        ui.opacity = opacity;
        // Without knowing what is in it, a tick could add the song twice.
        if r.clicked() && known.is_some() {
            m.wants.insert(i.uri.clone(), !on);
        }
    }
}

#[derive(Clone, Copy)]
enum Answer {
    Done,
    Cancel,
    Create,
}

pub fn own_playlist(i: &LibraryItem) -> bool {
    i.kind == LibraryKind::Playlist && i.subtitle == "You"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(uri: &str) -> LibraryItem {
        LibraryItem {
            uri: uri.into(),
            name: uri.to_uppercase(),
            kind: LibraryKind::Playlist,
            subtitle: "You".into(),
            ..Default::default()
        }
    }
    fn contents(uris: &[&str], complete: bool, updated: u64) -> Contents {
        Contents {
            uris: uris.iter().map(|u| u.to_string()).collect(),
            total: 9,
            complete,
            updated,
        }
    }

    #[test]
    fn playlists_with_the_song_come_first_and_the_rest_by_change() {
        let known = HashMap::from([
            ("a".to_string(), contents(&["x"], true, 1)),
            ("b".to_string(), contents(&["song"], true, 2)),
            ("c".to_string(), contents(&["y"], true, 3)),
            // Only a part of it is known, but the song is in that part.
            ("d".to_string(), contents(&["song"], false, 4)),
        ]);
        let (inside, others) = arrange(
            &[list("a"), list("b"), list("c"), list("d"), list("e")],
            &known,
            "song",
        );
        let names = |l: &[LibraryItem]| l.iter().map(|i| i.uri.clone()).collect::<Vec<_>>();
        assert_eq!(names(&inside), ["d", "b"]);
        assert_eq!(names(&others), ["c", "a", "e"]);
        assert_eq!(
            contents(&["x"], false, 0).has("song"),
            None,
            "it could be in the rest"
        );
    }

    #[test]
    fn ticks_become_the_smallest_change() {
        let t = Track {
            uri: "spotify:track:t".into(),
            ..Default::default()
        };
        assert!(change_for(&t, None, vec![], vec![]).is_none());
        assert!(matches!(
            change_for(&t, Some(false), vec![], vec![]),
            Some(Change::Like(_, false))
        ));
        assert!(matches!(
            change_for(&t, None, vec![list("a")], vec![]),
            Some(Change::Add(u, ts)) if u == "a" && ts.len() == 1
        ));
        let Some(Change::Lists {
            liked,
            add,
            remove,
            ..
        }) = change_for(&t, Some(false), vec![list("a")], vec![list("b")])
        else {
            panic!()
        };
        assert_eq!(
            (liked, add, remove),
            (
                Some(false),
                vec![("a".into(), "A".into())],
                vec!["b".to_string()]
            )
        );
    }

    #[test]
    fn non_owned_playlists_are_excluded_from_editable_targets() {
        let other = LibraryItem {
            uri: "spotify:playlist:other".into(),
            name: "Shared".into(),
            kind: LibraryKind::Playlist,
            subtitle: "Alex".into(),
            ..Default::default()
        };
        assert!(!own_playlist(&other));
        assert!(own_playlist(&list("mine")));
    }

    #[test]
    fn the_menu_opens_on_the_roomier_side_of_the_heart() {
        let screen = rect(0., 0., 1000., 800.);
        let size = vec2(300., 400.);
        assert_eq!(
            beside(screen, rect(400., 740., 34., 34.), size).min,
            vec2(267., 332.)
        );
        assert_eq!(
            beside(screen, rect(400., 100., 34., 34.), size)
                .min
                .y,
            142.
        );
        assert_eq!(
            beside(screen, rect(960., 740., 34., 34.), size)
                .min
                .x,
            692.
        );
    }
}
