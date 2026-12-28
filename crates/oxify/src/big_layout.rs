use rust_glass::{Rect, vec2};

const MUSIC_DECK: f32 = 152.;
pub(crate) const SPLIT_MIN: f32 = 820.;

#[derive(Clone, Copy)]
pub(crate) struct BigLayout {
    pub(crate) art: Rect,
    pub(crate) deck: Rect,
    pub(crate) lyrics: Rect,
    pub(crate) show_art: bool,
}

/// The big-player geometry, shared by Music and the non-Apple themes.
///
/// Art size and top always use Music's 152 deck; only the returned deck height
/// differs (240 for Spotify/Glass, which extends downward). If the taller deck
/// would cross the bottom, the group moves up first (never above 76), then the
/// art shrinks.
pub(crate) fn big_layout(window: Rect, deck_height: f32, beside: bool) -> BigLayout {
    let w = window.width();
    let h = window.height();
    let origin = window.min;
    let split = beside && w >= SPLIT_MIN;
    let most = if split { w * 0.34 } else { w * 0.56 };
    let mut z = (h - MUSIC_DECK - 120.).min(most).clamp(160., 520.);
    let mid = if split { w * 0.25 } else { w * 0.5 };
    let mut top = ((h - z - MUSIC_DECK) * 0.5).max(76.);
    let mut deck_w = if beside && !split { z.max(320.).min(w - 60.) } else { z.max(280.) };
    let mut deck_y = if beside && !split { h - deck_height - 18. } else { top + z + 22. };
    if deck_y + deck_height > h {
        let overflow = deck_y + deck_height - h;
        let shift = overflow.min(top - 76.);
        if shift > 0. {
            top -= shift;
            deck_y -= shift;
        }
        if deck_y + deck_height > h {
            // The group is at 76 now; shrink the art by what is left.
            let remaining = deck_y + deck_height - h;
            z = (z - remaining).max(0.);
            deck_w = z.max(280.);
            top = 76.;
            deck_y = 76. + z + 22.;
        }
    }
    let art = Rect::from_min_size(origin + vec2(mid - z * 0.5, top), vec2(z, z));
    let deck = Rect::from_min_size(origin + vec2(mid - deck_w * 0.5, deck_y), vec2(deck_w, deck_height));
    let lyrics = if split {
        Rect::from_min_size(origin + vec2(w * 0.5, 76.), vec2(w * 0.5 - 48., h - 138.))
    } else {
        Rect::from_min_size(origin + vec2(40., 68.), vec2(w - 80., h - deck_height - 96.))
    };
    BigLayout { art, deck, lyrics, show_art: !beside || split }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_glass::vec2;

    fn window(w: f32, h: f32) -> Rect {
        Rect::from_min_size(vec2(0., 0.), vec2(w, h))
    }

    #[test]
    fn a_window_away_from_the_origin_moves_all_of_it() {
        for (w, h, beside) in [(1440., 1000., true), (1440., 700., true), (560., 500., true), (900., 700., false)] {
            let origin = vec2(200., 53.);
            let base = big_layout(window(w, h), 240., beside);
            let moved = big_layout(Rect::from_min_size(origin, vec2(w, h)), 240., beside);
            assert_eq!(moved.art.min, base.art.min + origin, "{w}x{h} beside={beside}: art");
            assert_eq!(moved.deck.min, base.deck.min + origin, "{w}x{h} beside={beside}: deck");
            assert_eq!(moved.lyrics.min, base.lyrics.min + origin, "{w}x{h} beside={beside}: lyrics");
        }
    }

    #[test]
    fn tall_split_art_matches_music_deck() {
        let music = big_layout(window(1440., 1000.), 152., true);
        let tall = big_layout(window(1440., 1000.), 240., true);
        assert_eq!(tall.art, music.art);
        assert!((tall.art.width() - 489.6).abs() < 0.1);
        assert!((tall.art.top() - 179.2).abs() < 0.1);
        assert_eq!(tall.deck.height(), 240.);
        assert_eq!(tall.deck.top(), tall.art.bottom() + 22.);
        assert!(tall.deck.bottom() <= 1000.);
    }

    #[test]
    fn short_split_moves_up_then_shrinks_art() {
        let l = big_layout(window(1440., 700.), 240., true);
        assert_eq!(l.art.top(), 76.);
        assert!(l.art.height() < 428., "art shrank after reaching the top: {}", l.art.height());
        assert_eq!(l.deck.bottom(), 700.);
        assert!(l.deck.top() >= 76.);

        let l = big_layout(window(1440., 800.), 240., true);
        assert_eq!(l.art.top(), 76.);
        assert!(l.art.height() < 489.6);
        assert_eq!(l.deck.bottom(), 800.);
    }

    #[test]
    fn split_starts_at_820() {
        assert!(!big_layout(window(819., 800.), 240., true).show_art);
        assert!(big_layout(window(820., 800.), 240., true).show_art);
        // With no beside column the art stays above the full-width lyrics.
        assert!(big_layout(window(819., 800.), 240., false).show_art);
    }

    #[test]
    fn narrow_has_no_art_and_anchors_deck_bottom() {
        let l = big_layout(window(560., 500.), 240., true);
        assert!(!l.show_art);
        assert_eq!(l.deck.width(), 320.);
        assert_eq!(l.deck.bottom(), 500. - 18.);
        assert_eq!(l.lyrics.min.x, 40.);
        assert_eq!(l.lyrics.width(), 480.);
        assert_eq!(l.lyrics.height(), 500. - 240. - 96.);
    }
}