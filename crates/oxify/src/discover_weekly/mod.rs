//! Spotify-provided Discover Weekly choices and their in-flight playlist updates.
use super::*;
use oxify_core::playlist_signals::RESET_SIGNAL;

mod ui;

/// A refresh must confirm the requested choice before it replaces the visible list.
pub fn confirms(list: &PlaylistPage, identifier: &str) -> bool {
    !list.signals.is_empty()
        && if identifier == RESET_SIGNAL {
            list.signals.iter().all(|s| !s.selected)
        } else {
            list.signals
                .iter()
                .any(|s| s.identifier == identifier && s.selected)
        }
}

#[derive(Default)]
pub struct Weekly {
    updates: HashMap<String, Update>,
}

struct Update {
    request: u64,
    identifier: String,
    loading: bool,
    refresh_only: bool,
    error: Option<&'static str>,
}

pub struct UpdateError {
    pub message: &'static str,
    /// Spotify accepted the choice; retry only the read so the signal is not sent twice.
    pub applied: bool,
}

impl Weekly {
    pub fn busy(&self, uri: &str) -> bool {
        self.updates.get(uri).is_some_and(|u| u.loading)
    }

    fn begin(&mut self, uri: &str, request: u64, identifier: String, refresh_only: bool) {
        self.updates.insert(
            uri.into(),
            Update {
                request,
                identifier,
                loading: true,
                refresh_only,
                error: None,
            },
        );
    }

    pub fn accepts(&self, uri: &str, request: u64) -> bool {
        self.updates
            .get(uri)
            .is_some_and(|u| u.loading && u.request == request)
    }

    pub fn finish(&mut self, uri: &str, request: u64, error: Option<&UpdateError>) {
        if !self.accepts(uri, request) {
            return;
        }
        if let Some(error) = error {
            let update = self.updates.get_mut(uri).unwrap();
            update.loading = false;
            update.refresh_only |= error.applied;
            update.error = Some(error.message);
        } else {
            self.updates.remove(uri);
        }
    }

    /// An ordinary refresh also resolves an earlier failed update.
    pub fn refreshed(&mut self, uri: &str) {
        if !self.busy(uri) {
            self.updates.remove(uri);
        }
    }
}

impl Desk {
    pub fn weekly_chips(&mut self, ui: &mut Ui, list: &PlaylistPage) {
        if list.signals.is_empty() {
            return;
        }
        let loading = self.v.weekly.busy(&list.uri);
        let enabled = !loading && !false && !self.v.rendering_old;
        let selected: Vec<String> = list
            .signals
            .iter()
            .filter(|s| s.selected)
            .map(|s| s.identifier.clone())
            .collect();
        let mut options = vec![(RESET_SIGNAL.to_owned(), tr("All").to_owned())];
        options.extend(
            list.signals
                .iter()
                .map(|s| (s.identifier.clone(), s.label.clone())),
        );
        let highlighted = if selected.is_empty() {
            vec![RESET_SIGNAL.to_owned()]
        } else {
            selected.clone()
        };
        ui.space(8.);
        if let Some(identifier) = ui::signal_chips(ui, &list.uri, &options, &highlighted, enabled) {
            let identifier = if selected.contains(&identifier) {
                RESET_SIGNAL.to_owned()
            } else {
                identifier
            };
            self.update_weekly(&list.uri, identifier, false);
            ui.ctx.request_repaint();
        }
        if false {
            let a = row(ui, 24.);
            text(
                ui,
                a,
                tr("You're offline. Reconnect to refresh recommendations."),
                12.,
                Weight::Medium,
                muted_color(),
            );
        } else if loading {
            let a = row(ui, 24.);
            spinner(ui, vec2(a.left() + 8., a.center().y), 1.);
            text(
                ui,
                sub(a, 24., 0., (a.width() - 24.).max(0.), a.height()),
                tr("Loading…"),
                12.,
                Weight::Medium,
                muted_color(),
            );
            ui.ctx.request_repaint_after(Duration::from_millis(80));
        } else if let Some(update) = self
            .v
            .weekly
            .updates
            .get(&list.uri)
            .filter(|u| u.error.is_some())
        {
            let (identifier, refresh_only, message) = (
                update.identifier.clone(),
                update.refresh_only,
                update.error.unwrap(),
            );
            let width = (ui.ctx.measure(tr("Retry"), 12., Weight::Semibold).x + 24.)
                .min(ui.available_width());
            let a = row(ui, 30.);
            if ui.add_enabled(enabled, |ui| {
                chip(
                    ui,
                    ("weekly-retry", &list.uri),
                    sub(a, 0., 0., width, 30.),
                    tr("Retry"),
                    12.,
                    false,
                )
            }) {
                self.update_weekly(&list.uri, identifier, refresh_only);
            }
            text(
                ui,
                sub(a, width + 10., 0., (a.width() - width - 10.).max(0.), 30.),
                message,
                12.,
                Weight::Medium,
                muted_color(),
            );
        }
        ui.space(10.);
    }

    fn update_weekly(&mut self, uri: &str, identifier: String, refresh_only: bool) {
        if false || self.v.rendering_old || self.v.weekly.busy(uri) {
            return;
        }
        let route = Route::item(uri);
        let offered = self.pages.get(&route).is_some_and(|p| match p.as_ref() {
            Page::List(l) => {
                !l.signals.is_empty()
                    && (identifier == RESET_SIGNAL
                        || l.signals.iter().any(|s| s.identifier == identifier))
            }
            _ => false,
        });
        if !offered {
            return;
        }
        self.serial += 1;
        self.v
            .weekly
            .begin(uri, self.serial, identifier.clone(), refresh_only);
        self.errors.remove(&route);
        // Reuse normal page request IDs: a read started before this click cannot replace it.
        self.loading.insert(route, self.serial);
        self.jobs
            .playlist_signal(uri.to_owned(), self.serial, identifier, !refresh_only);
    }

    pub fn weekly_rows_changed(&mut self, uri: &str) {
        
        if self.route.uri() == uri {
            self.v.selected_tracks.clear();
            self.v.selection_uri.clear();
            self.v.selection_anchor = None;
            self.v.selecting = false;
            
            self.v.right_targets.clear();
            self.v.menu = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_replies_cannot_finish_a_newer_choice() {
        let mut weekly = Weekly::default();
        weekly.begin("playlist", 1, "indie".into(), false);
        weekly.begin("playlist", 2, "soul".into(), false);
        weekly.finish("playlist", 1, None);
        assert!(weekly.busy("playlist"));
        assert!(weekly.accepts("playlist", 2));
        weekly.finish("playlist", 2, None);
        assert!(!weekly.busy("playlist"));
        assert!(!weekly.accepts("playlist", 2));
    }

    #[test]
    fn failed_refresh_retries_the_read_and_keeps_the_choice() {
        let mut weekly = Weekly::default();
        weekly.begin("playlist", 1, "indie".into(), false);
        weekly.finish(
            "playlist",
            1,
            Some(&UpdateError {
                message: "unavailable",
                applied: true,
            }),
        );
        let update = &weekly.updates["playlist"];
        assert_eq!(update.identifier, "indie");
        assert!(update.refresh_only);
        assert!(!weekly.busy("playlist"));
        weekly.begin("playlist", 2, "indie".into(), true);
        weekly.finish(
            "playlist",
            2,
            Some(&UpdateError {
                message: "unavailable",
                applied: false,
            }),
        );
        assert!(weekly.updates["playlist"].refresh_only);
        weekly.refreshed("playlist");
        assert!(!weekly.updates.contains_key("playlist"));
    }

    #[test]
    fn refreshed_tracks_need_confirmation_of_the_requested_choice() {
        use oxify_core::playlist_signals::PlaylistSignal;
        let mut list = PlaylistPage::default();
        assert!(
            !confirms(&list, RESET_SIGNAL),
            "missing metadata cannot confirm a reset"
        );
        list.signals.push(PlaylistSignal {
            identifier: "indie".into(),
            label: "Indie".into(),
            selected: false,
        });
        assert!(confirms(&list, RESET_SIGNAL));
        assert!(!confirms(&list, "indie"));
        list.signals[0].selected = true;
        assert!(confirms(&list, "indie"));
        assert!(!confirms(&list, RESET_SIGNAL));
        assert!(!confirms(&list, "unknown"));
    }
}


impl Desk {
    pub fn playlist_signal_loaded(&mut self, uri: String, id: u64, result: Result<std::sync::Arc<Page>, UpdateError>) {
        let route = Route::item(&uri);
        if !self.v.weekly.accepts(&uri, id) {
            return;
        }
        match result {
            Ok(page) => {
                self.pages.insert(route.clone(), page);
                self.loading.remove(&route);
                self.errors.remove(&route);
                self.v.weekly.finish(&uri, id, None);
                self.v.weekly.refreshed(&uri);
                self.weekly_rows_changed(&uri);
                
            }
            Err(err) => {
                self.v.weekly.finish(&uri, id, Some(&err));
                self.loading.remove(&route);
                if !err.applied {
                    self.errors.insert(route, err.message);
                }
                
            }
        }
    }
}


