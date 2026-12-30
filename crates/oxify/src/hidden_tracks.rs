//! Playlist-scoped hiding on this computer. Spotify playlist contents stay intact.
use super::*;

type Playlists = HashMap<String, HashSet<String>>;

fn list_of(uri: &str) -> &str {
    uri.strip_prefix("oxify:found:")
        .or_else(|| uri.strip_prefix("mystify:found:"))
        .and_then(|s| s.split('?').next())
        .unwrap_or(uri)
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferences {
    by_user: HashMap<String, Playlists>,
}

impl Preferences {
    fn hidden(&self, user: &str, playlist: &str) -> Option<&HashSet<String>> {
        self.by_user.get(user)?.get(list_of(playlist))
    }

    fn contains(&self, user: &str, playlist: &str, track: &str) -> bool {
        self.hidden(user, playlist).is_some_and(|songs| songs.contains(track))
    }

    fn hide(&mut self, user: &str, playlist: &str, track: &str) -> bool {
        self.by_user
            .entry(user.into())
            .or_default()
            .entry(playlist.into())
            .or_default()
            .insert(track.into())
    }

    fn restore(&mut self, user: &str, playlist: &str) -> bool {
        let Some(playlists) = self.by_user.get_mut(user) else {
            return false;
        };
        let changed = playlists.remove(playlist).is_some();
        if playlists.is_empty() {
            self.by_user.remove(user);
        }
        changed
    }

    pub fn configure_player(&self, player: &Player, user: &str) {
        player.send(PlayerCommand::SetHiddenTracks(
            self.by_user.get(user).cloned().unwrap_or_default(),
        ));
    }
}

impl Desk {
    pub fn can_dismiss_tracks(&self, uri: &str) -> bool {
        self.pages
            .get(&Route::item(uri))
            .is_some_and(|page| matches!(page.as_ref(), Page::List(list) if list.is_discover_weekly()))
    }

    pub fn hidden_track(&self, playlist: &str, track: &str) -> bool {
        self.extra.hidden_tracks.contains(&self.jobs.user, playlist, track)
    }

    pub fn visible_track_order(&self, playlist: &str, tracks: &[Track], order: &mut Vec<usize>) {
        let Some(hidden) = self.extra.hidden_tracks.hidden(&self.jobs.user, playlist) else {
            return;
        };
        order.retain(|&i| tracks.get(i).is_some_and(|track| !hidden.contains(&track.uri)));
    }

    pub fn dismiss_track(&mut self, ctx: &mut Context, playlist: &str, track: &Track) {
        if self.v.rendering_old
            || !self.can_dismiss_tracks(playlist)
            || !track.uri.starts_with("spotify:track:")
        {
            return;
        }
        if !self.extra.hidden_tracks.hide(&self.jobs.user, playlist, &track.uri) {
            return;
        }
        self.v.selected_tracks.remove(&track.uri);
        self.extra.hidden_tracks.configure_player(&self.player, &self.jobs.user);
        self.save();
        ctx.toast(Some(Icon::Close), tr("Song hidden in this playlist on this computer"));
        ctx.request_repaint();
    }

    pub fn restore_hidden_tracks(&mut self, ctx: &mut Context, playlist: &str) {
        if self.v.rendering_old || !self.extra.hidden_tracks.restore(&self.jobs.user, playlist) {
            return;
        }
        self.extra.hidden_tracks.configure_player(&self.player, &self.jobs.user);
        self.save();
        ctx.toast(Some(Icon::Check), tr("Hidden songs restored"));
        ctx.request_repaint();
    }

    pub fn hidden_tracks_tools(&mut self, ui: &mut Ui, list: &PlaylistPage) {
        if !list.is_discover_weekly()
            || !self
                .extra
                .hidden_tracks
                .hidden(&self.jobs.user, &list.uri)
                .is_some_and(|songs| !songs.is_empty())
        {
            return;
        }
        let r = row(ui, 22.);
        text(ui, r, tr("Hidden songs stay hidden in this playlist on this computer."), 13., Weight::Regular, MUTED);
        if action(ui, tr("Restore hidden songs"), Icon::Undo, false) {
            self.restore_hidden_tracks(ui.ctx, &list.uri);
        }
        ui.space(8.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_songs_are_persistent_and_scoped_to_account_and_playlist() {
        let mut prefs: Preferences = serde_json::from_str("{}").unwrap();
        assert!(prefs.hide("alice", "weekly", "song"));
        assert!(!prefs.hide("alice", "weekly", "song"));
        let mut saved: Preferences =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert!(saved.contains("alice", "weekly", "song"));
        assert!(saved.contains("alice", "oxify:found:weekly?song?query", "song"));
        assert!(!saved.contains("bob", "weekly", "song"));
        assert!(!saved.contains("alice", "other", "song"));
        saved.hide("bob", "weekly", "song");
        saved.hide("alice", "other", "song");
        assert!(saved.restore("alice", "weekly"));
        assert!(!saved.restore("alice", "weekly"));
        assert!(!saved.contains("alice", "weekly", "song"));
        assert!(saved.contains("bob", "weekly", "song"));
        assert!(saved.contains("alice", "other", "song"));
    }

    #[test]
    fn old_interface_settings_default_to_no_hidden_songs() {
        let extras: Extras = serde_json::from_str("{}").unwrap();
        assert!(extras.hidden_tracks.by_user.is_empty());
    }
}
