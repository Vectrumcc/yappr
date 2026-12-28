//! Times the way people say them.

use crate::net::identity::now;

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn local(time: i64) -> libc::tm {
    // SAFETY: an all-zero `tm` is valid, and both pointers live long enough.
    unsafe {
        let mut parts: libc::tm = std::mem::zeroed();
        libc::localtime_r(&time, &mut parts);
        parts
    }
}

/// "14:32"
pub fn time(at: i64) -> String {
    let t = local(at);
    format!("{:02}:{:02}", t.tm_hour, t.tm_min)
}

/// Noon of the same day, so that days can be counted whatever the clocks do.
fn noon(at: i64) -> i64 {
    let mut t = local(at);
    (t.tm_hour, t.tm_min, t.tm_sec, t.tm_isdst) = (12, 0, 0, -1);
    // SAFETY: a valid, exclusive pointer.
    unsafe { libc::mktime(&mut t) }
}

/// "Today", "Yesterday", "Monday", then "12 March".
pub fn day(at: i64) -> String {
    day_from(at, now())
}

fn day_from(at: i64, now: i64) -> String {
    let ago = ((noon(now) - noon(at)) as f64 / 86_400.).round() as i64;
    let t = local(at);
    match ago {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => DAYS[t.tm_wday as usize % 7].into(),
        _ if local(now).tm_year == t.tm_year => {
            format!("{} {}", t.tm_mday, MONTHS[t.tm_mon as usize % 12])
        }
        _ => format!(
            "{} {} {}",
            t.tm_mday,
            MONTHS[t.tm_mon as usize % 12],
            t.tm_year + 1900
        ),
    }
}

/// The time today, then "Yest", "Tue" and "12 Mar", for a narrow column.
pub fn short(at: i64) -> String {
    match day(at).as_str() {
        "Today" => time(at),
        "Yesterday" => "Yest".into(),
        long => match long.split_once(' ') {
            None => long[..3].into(),
            Some((day, month)) => format!("{day} {}", &month[..3]),
        },
    }
}

/// "9:42"
pub fn countdown(left: std::time::Duration) -> String {
    let seconds = left.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// "2 minutes ago"
pub fn ago(then: i64) -> String {
    let seconds = (now() - then).max(0);
    let count = |n: i64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match seconds {
        0..60 => "just now".to_owned(),
        60..3600 => count(seconds / 60, "minute"),
        3600..86400 => count(seconds / 3600, "hour"),
        _ => count(seconds / 86400, "day"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_have_names_for_a_week() {
        let day = 86_400;
        // A Wednesday, around noon anywhere in Europe.
        let now = 1_772_625_600;
        assert_eq!(day_from(now - 60, now), "Today");
        assert_eq!(day_from(now - day, now), "Yesterday");
        assert_eq!(day_from(now - 2 * day, now), "Monday");
        assert_eq!(day_from(now - 7 * day, now), "25 February");
        assert_eq!(day_from(now - 100 * day, now), "24 November 2025");
    }

    #[test]
    fn short_times() {
        assert_eq!(ago(now() - 125), "2 minutes ago");
        assert_eq!(ago(now() - 3700), "1 hour ago");
        assert_eq!(countdown(std::time::Duration::from_secs(582)), "9:42");
    }
}
