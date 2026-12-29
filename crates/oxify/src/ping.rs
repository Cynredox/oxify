//! Counts installs without knowing them: once a day an empty request tells the server to add one. It
//! says only whether this is also the first one this month, and the first one ever.

use oxify_core::user_data;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Set when a release is built. Without it nothing is ever sent.
const URL: Option<&str> = option_env!("OXIFY_PING_URL");
static OFF: AtomicBool = AtomicBool::new(false);

pub fn set_off(off: bool) {
    OFF.store(off, Ordering::Relaxed)
}

pub fn start() {
    let Some(url) = URL.filter(|url| !url.is_empty()) else { return };
    std::thread::spawn(move || loop {
        // A moment for the settings and the network.
        std::thread::sleep(Duration::from_secs(30));
        if !OFF.load(Ordering::Relaxed) {
            send(url);
        }
        std::thread::sleep(Duration::from_secs(3600));
    });
}

fn send(url: &str) {
    let file = user_data::data_dir().join("last-ping");
    let last: Option<u64> = std::fs::read_to_string(&file).ok().and_then(|s| s.trim().parse().ok());
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else { return };
    let today = now.as_secs() / 86_400;
    let Some((month, new)) = due(last, today) else { return };
    let Ok(client) = crate::updater::http_client(15) else { return };
    let url = format!("{url}?month={}&new={}", u8::from(month), u8::from(new));
    // Not remembered when it fails, so it is tried again in an hour.
    if client.post(url).body("").send().and_then(|a| a.error_for_status()).is_ok() {
        let _ = std::fs::write(file, today.to_string());
    }
}

/// Whether a ping is due today, and if so whether it is the first of the month and the first ever.
fn due(last: Option<u64>, today: u64) -> Option<(bool, bool)> {
    match last {
        Some(last) if last >= today => None,
        Some(last) => Some((month_of(last) != month_of(today), false)),
        None => Some((true, true)),
    }
}

/// Year and month of a day counted from 1970-01-01.
fn month_of(day: u64) -> (u64, u64) {
    let z = day + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + u64::from(month <= 2), month)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_ping_a_day() {
        assert_eq!(due(None, 20_000), Some((true, true)));
        assert_eq!(due(Some(20_000), 20_000), None);
        // 2026-12-30, 2026-12-31 and 2027-01-01.
        assert_eq!(due(Some(20_817), 20_818), Some((false, false)));
        assert_eq!(due(Some(20_818), 20_819), Some((true, false)));
        assert_eq!((month_of(0), month_of(20_819)), ((1970, 1), (2027, 1)));
    }
}
