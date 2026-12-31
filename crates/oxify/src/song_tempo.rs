//! Songs at another tempo: the BPM of a song, and what opens when they are pressed.
use super::*;
use crate::transpose::{steps, SongMenu};
use rust_glass::widgets::popup::popup_at;
use oxify_player::{Paces, SONG_PACE};

/// What all songs can be brought to in the settings.
const ALL_BPM: std::ops::RangeInclusive<f32> = 40.0..=220.;
/// Where that slider stands while there is no BPM for all songs.
const RESTING_BPM: f32 = 120.;

/// How much faster or slower, in percent.
pub fn percent(pace: f32) -> String {
    match (pace * 100.).round() as i32 - 100 {
        0 => "0%".into(),
        n if n < 0 => format!("−{}%", -n),
        n => format!("+{n}%"),
    }
}
/// The whole numbers a song of this tempo can be played at.
fn span(own: f32) -> std::ops::RangeInclusive<f32> {
    (own * SONG_PACE.start()).ceil()..=(own * SONG_PACE.end()).floor()
}
/// The pace that makes `bpm` of a song. Its own tempo is not a whole number, and has to be found again.
fn pace_for(own: f32, bpm: f32) -> f32 {
    if bpm.round() == own.round() { 1. } else { (bpm / own).clamp(*SONG_PACE.start(), *SONG_PACE.end()) }
}

impl Desk {
    pub fn tempo_menu_id() -> Id {
        Id::new("tempo-menu")
    }
    /// How many times as fast as it was recorded the song that plays here goes.
    pub fn paced(&self, uri: &str) -> f32 {
        self.movable().filter(|t| t.uri == uri).map_or(1., |t| self.extra.paces.of(&t.uri))
    }
    pub fn change_paces(&mut self, change: impl FnOnce(&mut Paces)) {
        change(&mut self.extra.paces);
        self.player.set_paces(self.extra.paces.clone())
    }
    /// The tempo of what plays, next to what opened it: the BPM on the bar or the menu of the player.
    pub fn tempo_menu(&mut self, ctx: &mut Context) {
        let id = Self::tempo_menu_id();
        const HEIGHT: f32 = 208.;
        let Some((song, from, at)) = self.song_menu_at(ctx, id, HEIGHT, |v| &mut v.tempo_menu) else { return };
        let own = self.tempo(&song.uri).map(|t| t.bpm).filter(|bpm| bpm.is_finite() && *bpm > 0.);
        let pace = self.extra.paces.of(&song.uri);
        let every = self.extra.paces.changes_all() && !self.extra.paces.songs.contains_key(&song.uri);
        // Without a tempo it goes by percent.
        let base = own.unwrap_or(100.);
        let (range, now) = (span(base), (base * pace).round());
        let (mut value, mut all, mut auto, mut done, mut stepped) = (now, every, false, false, false);
        // A song may not reach the BPM of all songs. The steps go on from that one all the same.
        let target = self.extra.paces.all_bpm.filter(|_| every && own.is_some()).map(f32::round);
        popup_at(ctx, id, from, Some(at), SongMenu::WIDTH, |ui| {
            let line = |ui: &mut Ui, h: f32| row(ui, h).shrink2(vec2(8., 0.));
            let a = line(ui, 48.);
            let title = if own.is_some() { format!("{now:.0} {}", tr("BPM")) } else { tr("Tempo").to_string() };
            text(ui, sub(a, 0., 4., a.width() - 70., 24.), &title, 17., Weight::Bold, WHITE);
            let about = match own {
                Some(own) if pace != 1. => tf("Recorded at {bpm} BPM", &[("bpm", &format!("{own:.0}"))]),
                Some(_) => tr("As recorded").to_string(),
                None => tr("The tempo of this song is not known").to_string(),
            };
            text(ui, sub(a, 0., 26., a.width(), 18.), &about, 12.5, Weight::Regular, MUTED);
            if pace != 1. {
                right(ui, sub(a, a.width() - 70., 4., 70., 24.), &percent(pace), 14., Weight::Semibold, accent_color())
            }
            let a = line(ui, 54.);
            let r = ui.in_rect("tempo", sub(a, 0., 2., a.width(), 34.), |ui| {
                ui.add(Slider::new(&mut value, range.clone()).step(1.).scale(0.62).width(ui.available_width()).tint(accent_color()).track_color(Color::white(0.18)))
            });
            ui.ctx.access_label(r.id, tr("Tempo"));
            done = r.released || r.changed() && !r.held;
            // The ends, and between them the tempo it was recorded at.
            let marks = sub(a, 0., 36., a.width(), 16.);
            let unit = if own.is_some() { "" } else { "%" };
            text(ui, marks, &format!("{:.0}{unit}", range.start()), 11., Weight::Regular, MUTED);
            center(ui, marks, &format!("{base:.0}{unit}"), 11., Weight::Regular, MUTED);
            right(ui, marks, &format!("{:.0}{unit}", range.end()), 11., Weight::Regular, MUTED);
            let a = line(ui, 44.);
            let w = button_width(ui, tr("Auto"), 13., 15., 72.);
            if chip(ui, "auto", sub(a, 0., 6., w, 32.), tr("Auto"), 13., pace == 1.) {
                (auto, done) = (true, true)
            }
            let (from, limits) = target.map_or((value, &range), |bpm| (bpm, &ALL_BPM));
            let shown = if own.is_some() { format!("{from:.0}") } else { percent(from / 100.) };
            let names = [tr("A little slower"), tr("A little faster")];
            if let Some(by) = steps(ui, sub(a, a.width() - 116., 5., 116., 34.), &shown, pace != 1., names, [from > *limits.start(), from < *limits.end()]) {
                (value, done, stepped) = (from + by as f32, true, true)
            }
            let a = line(ui, 40.);
            text(ui, sub(a, 0., 0., a.width() - 60., 40.), tr("For all songs"), 14., Weight::Medium, WHITE);
            let r = ui.in_rect("all", sub(a, a.width() - 52., 6., 52., 28.), |ui| {
                ui.enabled &= pace != 1. || every || own.is_some();
                ui.add(Toggle::new(&mut all).scale(0.86).tint(accent_color()))
            });
            ui.ctx.access_label(r.id, tr("For all songs"))
        });
        let uri = song.uri.as_str();
        // A BPM for all songs cannot be changed from one whose own is not known. That one gets its own pace.
        let shared = every && (own.is_some() || self.extra.paces.all_bpm.is_none());
        if auto {
            self.change_paces(|p| if shared { p.set_all(1.) } else { p.set(uri, 1.) })
        } else if value != now || stepped {
            let pace = pace_for(base, value);
            // What holds for all songs is changed for all of them.
            self.change_paces(|p| match p.all_bpm {
                _ if !shared => p.set(uri, pace),
                Some(_) => p.set_all_bpm(Some(value)),
                None => p.set_all(pace),
            })
        } else if all != every {
            done = true;
            self.change_paces(|p| {
                p.songs.remove(uri);
                match own {
                    Some(_) if all => p.set_all_bpm(Some(now)),
                    _ => p.set_all(if all { pace } else { 1. }),
                }
                if !all {
                    p.set(uri, pace)
                }
            })
        }
        // A drag is written down when it ends.
        if done {
            self.save()
        }
    }
    /// A tempo for all songs, and a way back for those with one of their own.
    pub fn tempo_settings(&mut self, ui: &mut Ui) {
        if let Some(b) = self.setting(ui, tr("Tempo of all songs")) {
            let all = self.extra.paces.all;
            let range = SONG_PACE.start() * 100.0..=SONG_PACE.end() * 100.;
            let (picked, done) = library::slider_in(ui, b, "paces", tr("Tempo of all songs"), all * 100., range, "%", all != 1.);
            if let Some(n) = picked {
                self.change_paces(|p| p.set_all(n.unwrap_or(100.) / 100.))
            }
            if done {
                self.save()
            }
        }
        if self.setting_switch(ui, tr("Same BPM for all songs"), self.extra.paces.all_bpm.is_some()) {
            let on = self.extra.paces.all_bpm.is_some();
            self.change_paces(|p| p.set_all_bpm(if on { None } else { Some(RESTING_BPM) }));
            self.save();
        }
        if let Some(target) = self.extra.paces.all_bpm {
            if let Some(b) = self.setting(ui, tr("BPM")) {
                let (picked, done) = library::slider_in(ui, b, "all-bpm", tr("BPM"), target, ALL_BPM, "", true);
                if let Some(n) = picked {
                    self.change_paces(|p| p.set_all_bpm(n.or(Some(RESTING_BPM))));
                }
                if done {
                    self.save();
                }
            }
            if self.v.settings_query.trim().is_empty() {
                para(ui, tr("The key stays the same. Press the BPM next to a song on the player to change only that one."));
            }
        }
        let own = self.extra.paces.songs.len();
        if own == 0 {
            return;
        }
        if let Some(b) = self.setting(ui, tr("Songs with a tempo of their own")) {
            let label = format!("{} ({own})", tr("Reset"));
            if pill(ui, "paces-reset", b, &label, Some(Icon::Undo), false) {
                self.change_paces(|p| p.songs.clear());
                self.save()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_numbers_lead_to_a_pace_and_back() {
        for own in [61.4, 99.5, 129.98, 143., 218.7] {
            let range = span(own);
            assert_eq!(pace_for(own, own.round()), 1.);
            for bpm in *range.start() as i32..=*range.end() as i32 {
                let pace = pace_for(own, bpm as f32);
                assert!(SONG_PACE.contains(&pace) && (own * pace).round() as i32 == bpm, "{bpm} of {own}: {pace}");
            }
        }
        assert_eq!([0.8, 1., 1.004, 1.25].map(percent), ["−20%", "0%", "0%", "+25%"]);
    }
}
