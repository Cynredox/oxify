//! Mobile-style Listening Stats analytics computed locally from the play log:
//! period-over-period deltas, rank changes, listening insights, and past weeks.

use super::{civil_from_days, days_from_civil, Play};
use super::page::{duration, weekday, Period, RankedItem, Stats};
use crate::i18n::{format_count, tr};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RankDelta {
    Up(usize),
    Down(usize),
    Same,
    New,
}

impl RankDelta {
    pub(super) fn badge_text(self) -> Option<String> {
        match self {
            Self::Up(n) if n > 0 => Some(format!("+{n}")),
            Self::Down(n) if n > 0 => Some(format!("-{n}")),
            Self::New => Some(tr("NEW").into()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum InsightKind {
    TopObsession,
    PeakHour,
    Streak,
    Variety,
}

#[derive(Clone, Debug)]
pub(super) struct Insight {
    pub kind: InsightKind,
    pub headline: String,
    pub detail: String,
    pub art_uri: String,
    pub art_url: String,
}

#[derive(Clone, Debug)]
pub(super) struct PastWeekSummary {
    pub monday: i64,
    pub sunday: i64,
    pub plays: u64,
    pub heard_ms: u64,
    pub top_title: String,
    pub top_uri: String,
    pub top_art: String,
}

/// Returns the immediately preceding period range for delta comparisons.
pub(super) fn previous_range(period: Period, today: i64) -> Range<i64> {
    let cur = period.days(today);
    match period {
        Period::Today => (today - 1)..today,
        Period::Week => {
            let len = (cur.end - cur.start).max(1);
            (cur.start - 7)..(cur.start - 7 + len)
        }
        Period::PastWeek(monday) => (monday - 7)..monday,
        Period::Month => {
            let (y, m, _) = civil_from_days(today);
            let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
            let prev_start = days_from_civil(py, pm, 1);
            let prev_end = cur.start;
            let len = (cur.end - cur.start).min(prev_end - prev_start).max(1);
            prev_start..(prev_start + len)
        }
        Period::Year(y) => days_from_civil(y - 1, 1, 1)..days_from_civil(y, 1, 1),
    }
}

pub(super) fn short_month(m: i64) -> &'static str {
    match m {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    }
}

/// Formats a week range concisely like `"Dec 21 - 27"` or `"Nov 30 - Dec 6"`.
pub(super) fn format_week_range(start_day: i64, end_day_inclusive: i64) -> String {
    let (y1, m1, d1) = civil_from_days(start_day);
    let (y2, m2, d2) = civil_from_days(end_day_inclusive);
    let sm1 = tr(short_month(m1));
    let sm2 = tr(short_month(m2));
    if y1 == y2 && m1 == m2 {
        format!("{sm1} {d1} – {d2}")
    } else if y1 == y2 {
        format!("{sm1} {d1} – {sm2} {d2}")
    } else {
        format!("{sm1} {d1}, {y1} – {sm2} {d2}, {y2}")
    }
}

pub(super) fn format_percent_delta(current: u64, previous: u64) -> Option<(String, bool)> {
    if current == 0 && previous == 0 {
        return None;
    }
    if previous == 0 {
        return Some((tr("New this period").into(), true));
    }
    let diff = current as i64 - previous as i64;
    let pct = ((diff as f64 / previous as f64) * 100.0).round() as i64;
    if pct == 0 {
        Some((tr("Same as previous").into(), true))
    } else if pct > 0 {
        Some((format!("+{pct}% {}", tr("vs previous")), true))
    } else {
        Some((format!("{pct}% {}", tr("vs previous")), false))
    }
}

/// Computes position changes for `current` ranked items against the previous period.
pub(super) fn compute_rank_deltas(
    current: &[RankedItem],
    prev_counts: &HashMap<&str, (&str, u64)>,
) -> HashMap<String, RankDelta> {
    if prev_counts.is_empty() {
        return HashMap::new();
    }
    let mut prev_order: Vec<(&str, &str, u64)> = prev_counts
        .iter()
        .map(|(&k, &(title, c))| (k, title, c))
        .collect();
    prev_order.sort_unstable_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(b.1)));
    let prev_rank: HashMap<&str, usize> = prev_order
        .into_iter()
        .enumerate()
        .map(|(idx, (k, _, _))| (k, idx))
        .collect();

    let mut deltas = HashMap::with_capacity(current.len());
    for (idx, item) in current.iter().enumerate() {
        let key = if item.uri.is_empty() {
            item.title.as_str()
        } else {
            item.uri.as_str()
        };
        let delta = match prev_rank.get(key) {
            None => RankDelta::New,
            Some(&old_idx) if old_idx > idx => RankDelta::Up(old_idx - idx),
            Some(&old_idx) if old_idx < idx => RankDelta::Down(idx - old_idx),
            Some(_) => RankDelta::Same,
        };
        deltas.insert(key.to_owned(), delta);
    }
    deltas
}

/// Computes previous-period totals and per-entity play counts in a single
/// allocation-free pass over borrowed `&str` keys.
pub(super) fn previous_period_stats<'a>(
    log: &'a VecDeque<Play>,
    prev_range: &Range<i64>,
) -> (
    u64,
    u64,
    HashMap<&'a str, (&'a str, u64)>,
    HashMap<&'a str, (&'a str, u64)>,
) {
    let mut heard = 0u64;
    let mut plays = 0u64;
    let mut songs: HashMap<&'a str, (&'a str, u64)> = HashMap::new();
    let mut artists: HashMap<&'a str, (&'a str, u64)> = HashMap::new();
    for p in log.iter().rev() {
        if !prev_range.contains(&p.day) {
            continue;
        }
        heard += p.heard_ms;
        if p.skipped {
            continue;
        }
        plays += 1;
        let song_key = if p.uri.is_empty() {
            p.title.as_str()
        } else {
            p.uri.as_str()
        };
        songs
            .entry(song_key)
            .or_insert((p.title.as_str(), 0))
            .1 += 1;
        for artist in &p.artists {
            let key = if artist.uri.is_empty() {
                artist.name.as_str()
            } else {
                artist.uri.as_str()
            };
            artists
                .entry(key)
                .or_insert((artist.name.as_str(), 0))
                .1 += 1;
        }
    }
    (heard, plays, songs, artists)
}

/// Generates up to 4 mobile-style Insight cards for the active period.
pub(super) fn compute_insights(
    log: &VecDeque<Play>,
    range: &Range<i64>,
    stats: &Stats,
) -> Vec<Insight> {
    if stats.plays == 0 && stats.heard == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(4);

    // 1. Top song obsession (time spent on #1 song).
    if let Some(top_song) = stats.songs.first() {
        let mins = (top_song.heard_ms / 60_000).max(1);
        out.push(Insight {
            kind: InsightKind::TopObsession,
            headline: format!("{} {}", format_count(mins), tr("min on #1 song")),
            detail: format!(
                "{} · {} {}",
                top_song.title,
                format_count(top_song.count),
                tr("plays")
            ),
            art_uri: top_song.uri.clone(),
            art_url: top_song.art.clone(),
        });
    }

    // 2. Peak listening hour.
    let mut hours = [0u64; 24];
    let mut active_days = BTreeMap::<i64, u64>::new();
    for p in log.iter() {
        if !range.contains(&p.day) {
            continue;
        }
        let h = ((p.minute / 60) as usize).min(23);
        hours[h] += p.heard_ms.max(1);
        *active_days.entry(p.day).or_default() += p.heard_ms;
    }
    if let Some((peak_h, &peak_ms)) = hours.iter().enumerate().max_by_key(|(_, &v)| v) {
        if peak_ms > 0 {
            let persona = match peak_h {
                5..=11 => tr("Morning listener"),
                12..=17 => tr("Afternoon listener"),
                18..=21 => tr("Evening listener"),
                _ => tr("Night owl"),
            };
            out.push(Insight {
                kind: InsightKind::PeakHour,
                headline: format!("{peak_h:02}:00 – {:02}:00", (peak_h + 1) % 24),
                detail: format!("{persona} · {}", tr("Peak listening hour")),
                art_uri: String::new(),
                art_url: String::new(),
            });
        }
    }

    // 3. Active days & longest consecutive streak inside the period.
    let total_days = (range.end - range.start).max(1) as usize;
    let active_count = active_days.len();
    let mut best_streak = 0usize;
    let mut cur_streak = 0usize;
    let mut prev_day: Option<i64> = None;
    for &day in active_days.keys() {
        if prev_day.is_some_and(|p| p + 1 == day) {
            cur_streak += 1;
        } else {
            cur_streak = 1;
        }
        best_streak = best_streak.max(cur_streak);
        prev_day = Some(day);
    }
    if active_count > 0 {
        let detail = if total_days <= 1 {
            format!("{} {}", duration(stats.heard), tr("listened"))
        } else {
            format!(
                "{active_count}/{total_days} {} · {best_streak}d {}",
                tr("active days"),
                tr("streak")
            )
        };
        out.push(Insight {
            kind: InsightKind::Streak,
            headline: format!("{} {}", format_count(stats.heard / 60_000), tr("minutes of music")),
            detail,
            art_uri: String::new(),
            art_url: String::new(),
        });
    }

    // 4. Variety & completion rate.
    let total_attempts = stats.plays + stats.skips;
    if total_attempts > 0 {
        let completion = ((stats.plays as f64 / total_attempts as f64) * 100.0).round() as u64;
        out.push(Insight {
            kind: InsightKind::Variety,
            headline: format!("{completion}% {}", tr("completed")),
            detail: format!(
                "{} {} · {} {}",
                format_count(stats.unique_songs as u64),
                tr("songs"),
                format_count(stats.unique_artists as u64),
                tr("artists")
            ),
            art_uri: String::new(),
            art_url: String::new(),
        });
    }

    out
}

/// Builds the list of past completed weeks (newest first, up to `limit`).
/// Scans newest-first and caps tracked weeks so large logs stay fast.
pub(super) fn compute_past_weeks(
    log: &VecDeque<Play>,
    today: i64,
    limit: usize,
) -> Vec<PastWeekSummary> {
    if limit == 0 {
        return Vec::new();
    }
    let current_monday = today - weekday(today);
    struct WeekAcc<'a> {
        plays: u64,
        heard_ms: u64,
        songs: HashMap<&'a str, (&'a str, &'a str, &'a str, u64)>,
    }
    let mut weeks: BTreeMap<i64, WeekAcc<'_>> = BTreeMap::new();
    for p in log.iter().rev() {
        let monday = p.day - weekday(p.day);
        if monday >= current_monday {
            continue;
        }
        if weeks.len() >= limit {
            if let Some(&oldest) = weeks.keys().next() {
                if monday < oldest {
                    continue;
                }
            }
        }
        let acc = weeks.entry(monday).or_insert_with(|| WeekAcc {
            plays: 0,
            heard_ms: 0,
            songs: HashMap::new(),
        });
        acc.heard_ms += p.heard_ms;
        if p.skipped {
            continue;
        }
        acc.plays += 1;
        let key = if p.uri.is_empty() {
            p.title.as_str()
        } else {
            p.uri.as_str()
        };
        let entry = acc
            .songs
            .entry(key)
            .or_insert((p.title.as_str(), p.uri.as_str(), p.art.as_str(), 0));
        entry.3 += 1;
        if entry.2.is_empty() && !p.art.is_empty() {
            entry.2 = p.art.as_str();
        }
        while weeks.len() > limit {
            if let Some(&oldest) = weeks.keys().next() {
                weeks.remove(&oldest);
            }
        }
    }

    weeks
        .into_iter()
        .rev()
        .map(|(monday, acc)| {
            let top = acc
                .songs
                .into_values()
                .max_by(|a, b| a.3.cmp(&b.3).then_with(|| b.0.cmp(a.0)));
            let (top_title, top_uri, top_art) = top
                .map(|(t, u, a, _)| (t.to_owned(), u.to_owned(), a.to_owned()))
                .unwrap_or_default();
            PastWeekSummary {
                monday,
                sunday: monday + 6,
                plays: acc.plays,
                heard_ms: acc.heard_ms,
                top_title,
                top_uri,
                top_art,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listening::image_set_from_url;
    use oxify_core::catalog::Track;
    use oxify_player::PlayerState;

    fn make_play(title: &str, artist: &str, day: i64, hour: u16, heard_ms: u64, skipped: bool) -> Play {
        let mut p = Play::new(
            &Track {
                uri: format!("spotify:track:{title}"),
                title: title.into(),
                artist_names: artist.into(),
                art: image_set_from_url(&format!("https://i.scdn.co/image/{title}")),
                ..Track::default()
            },
            &PlayerState::default(),
        );
        p.day = day;
        p.minute = hour * 60;
        p.heard_ms = heard_ms;
        p.skipped = skipped;
        p
    }

    #[test]
    fn rank_deltas_detect_up_down_same_and_new() {
        let item = |name: &str, count: u64| RankedItem {
            uri: format!("spotify:track:{name}"),
            title: name.into(),
            subtitle: String::new(),
            art: String::new(),
            count,
            heard_ms: 0,
            track: None,
        };
        let current = vec![
            item("B", 10), // was #2 (idx 1) -> Up(1)
            item("C", 8),  // not in prev -> New
            item("A", 5),  // was #1 (idx 0) -> Down(2)
            item("D", 2),  // was #4 (idx 3) -> Same
        ];
        let prev = HashMap::from([
            ("spotify:track:A", ("A", 20)),
            ("spotify:track:B", ("B", 15)),
            ("spotify:track:X", ("X", 10)),
            ("spotify:track:D", ("D", 4)),
        ]);
        let deltas = compute_rank_deltas(&current, &prev);
        assert_eq!(deltas.get("spotify:track:B"), Some(&RankDelta::Up(1)));
        assert_eq!(deltas.get("spotify:track:C"), Some(&RankDelta::New));
        assert_eq!(deltas.get("spotify:track:A"), Some(&RankDelta::Down(2)));
        assert_eq!(deltas.get("spotify:track:D"), Some(&RankDelta::Same));
    }

    #[test]
    fn past_weeks_groups_completed_weeks_newest_first() {
        // 2026-12-28 is a Monday.
        let monday = days_from_civil(2026, 12, 28);
        let today = monday + 1; // Tuesday
        let log = VecDeque::from([
            make_play("OldSong", "Art1", monday - 14, 10, 60_000, false),
            make_play("PrevTop", "Art2", monday - 7, 22, 120_000, false),
            make_play("PrevTop", "Art2", monday - 6, 22, 120_000, false),
            make_play("PrevSkip", "Art3", monday - 5, 22, 10_000, true),
            make_play("CurrentSong", "Art4", today, 15, 90_000, false),
        ]);
        let weeks = compute_past_weeks(&log, today, 8);
        assert_eq!(weeks.len(), 2);
        assert_eq!(weeks[0].monday, monday - 7);
        assert_eq!(weeks[0].sunday, monday - 1);
        assert_eq!(weeks[0].plays, 2);
        assert_eq!(weeks[0].heard_ms, 250_000);
        assert_eq!(weeks[0].top_title, "PrevTop");
        assert_eq!(weeks[1].monday, monday - 14);
        assert_eq!(weeks[1].plays, 1);
        assert_eq!(weeks[1].top_title, "OldSong");
    }

    #[test]
    fn week_range_formats_same_and_cross_month() {
        let dec21 = days_from_civil(2026, 12, 21);
        let dec27 = days_from_civil(2026, 12, 27);
        assert_eq!(format_week_range(dec21, dec27), "Dec 21 – 27");

        let nov30 = days_from_civil(2026, 11, 30);
        let dec6 = days_from_civil(2026, 12, 6);
        assert_eq!(format_week_range(nov30, dec6), "Nov 30 – Dec 6");
    }

    #[test]
    fn insights_compute_peak_hour_streak_and_completion() {
        let monday = days_from_civil(2026, 12, 21);
        let log = VecDeque::from([
            make_play("Hit", "Band", monday, 22, 180_000, false),
            make_play("Hit", "Band", monday + 1, 22, 180_000, false),
            make_play("Other", "Band", monday + 2, 14, 120_000, false),
            make_play("Skipped", "Band", monday + 2, 14, 10_000, true),
        ]);
        let stats = Stats::build(&log, Period::PastWeek(monday), monday + 6);
        assert_eq!(stats.insights.len(), 4);
        assert_eq!(stats.insights[0].kind, InsightKind::TopObsession);
        assert!(stats.insights[0].detail.contains("Hit"));
        assert_eq!(stats.insights[1].kind, InsightKind::PeakHour);
        assert!(stats.insights[1].headline.starts_with("22:00"));
        assert_eq!(stats.insights[2].kind, InsightKind::Streak);
        assert!(stats.insights[2].detail.contains("3/7"));
        assert!(stats.insights[2].detail.contains("3d"));
        assert_eq!(stats.insights[3].kind, InsightKind::Variety);
        assert!(stats.insights[3].headline.starts_with("75%"));
    }
}
