//! Human-readable rendering of sizes, speeds and durations.
//!
//! Sizes use decimal (SI) units, so `1 MB` is one million bytes. That matches
//! how network speeds and disk capacities are advertised.

use std::time::Duration;

const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];

/// Formats a byte count, for example `1.46 GB`.
pub fn bytes(value: u64) -> String {
    if value < 1000 {
        return format!("{value} B");
    }
    let mut scaled = value as f64;
    let mut unit = 0;
    while scaled >= 1000.0 && unit < UNITS.len() - 1 {
        scaled /= 1000.0;
        unit += 1;
    }
    // Rounding can push a value such as 999.96 over the edge of its unit.
    if round_to(scaled, decimals(scaled)) >= 1000.0 && unit < UNITS.len() - 1 {
        scaled /= 1000.0;
        unit += 1;
    }
    format!(
        "{scaled:.precision$} {}",
        UNITS[unit],
        precision = decimals(scaled)
    )
}

/// Formats a transfer rate given in bytes per second, for example `3.4 MB/s`.
pub fn speed(bytes_per_second: u64) -> String {
    format!("{}/s", bytes(bytes_per_second))
}

/// Formats a completion ratio between 0 and 1 as a percentage.
///
/// The result only reads `100%` when the fraction is exactly one, so a
/// download that is almost done never looks finished.
pub fn percent(fraction: f32) -> String {
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction >= 1.0 {
        return "100%".to_owned();
    }
    let value = (fraction * 1000.0).floor() / 10.0;
    if value >= 10.0 {
        // Truncated rather than rounded, or 99.9 would read as 100.
        format!("{:.0}%", value.floor())
    } else {
        format!("{value:.1}%")
    }
}

/// Formats a remaining time with at most two units, for example `1 h 5 min`.
pub fn duration(value: Duration) -> String {
    let seconds = value.as_secs();
    let (days, hours, minutes) = (
        seconds / 86_400,
        seconds % 86_400 / 3600,
        seconds % 3600 / 60,
    );
    if days > 365 {
        "over a year".to_owned()
    } else if days > 0 {
        join(days, "d", hours, "h")
    } else if hours > 0 {
        join(hours, "h", minutes, "min")
    } else if minutes > 0 {
        join(minutes, "min", seconds % 60, "s")
    } else {
        format!("{} s", seconds.max(1))
    }
}

/// Formats the share ratio of uploaded to downloaded bytes.
pub fn ratio(uploaded: u64, downloaded: u64) -> String {
    if downloaded == 0 {
        return "0.00".to_owned();
    }
    format!("{:.2}", uploaded as f64 / downloaded as f64)
}

fn join(major: u64, major_unit: &str, minor: u64, minor_unit: &str) -> String {
    if minor == 0 {
        format!("{major} {major_unit}")
    } else {
        format!("{major} {major_unit} {minor} {minor_unit}")
    }
}

fn decimals(scaled: f64) -> usize {
    if scaled >= 100.0 {
        0
    } else if scaled >= 10.0 {
        1
    } else {
        2
    }
}

fn round_to(value: f64, decimals: usize) -> f64 {
    let factor = 10f64.powi(decimals as i32);
    (value * factor).round() / factor
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_pick_a_readable_unit() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(999), "999 B");
        assert_eq!(bytes(1000), "1.00 KB");
        assert_eq!(bytes(1536), "1.54 KB");
        assert_eq!(bytes(25_300_000), "25.3 MB");
        assert_eq!(bytes(734_003_200), "734 MB");
        assert_eq!(bytes(4_700_000_000), "4.70 GB");
    }

    #[test]
    fn bytes_never_show_a_thousand_of_a_unit() {
        assert_eq!(bytes(999_999), "1.00 MB");
        assert_eq!(bytes(999_950_000), "1.00 GB");
    }

    #[test]
    fn bytes_cope_with_the_largest_value() {
        assert_eq!(bytes(u64::MAX), "18447 PB");
    }

    #[test]
    fn speed_appends_a_rate_suffix() {
        assert_eq!(speed(0), "0 B/s");
        assert_eq!(speed(3_400_000), "3.40 MB/s");
    }

    #[test]
    fn percent_only_reaches_a_hundred_when_complete() {
        assert_eq!(percent(0.0), "0.0%");
        assert_eq!(percent(0.0314), "3.1%");
        assert_eq!(percent(0.25), "25%");
        assert_eq!(percent(0.9999), "99%");
        assert_eq!(percent(1.0), "100%");
        assert_eq!(percent(7.0), "100%");
    }

    #[test]
    fn duration_uses_at_most_two_units() {
        assert_eq!(duration(Duration::from_secs(0)), "1 s");
        assert_eq!(duration(Duration::from_secs(45)), "45 s");
        assert_eq!(duration(Duration::from_secs(60)), "1 min");
        assert_eq!(duration(Duration::from_secs(754)), "12 min 34 s");
        assert_eq!(duration(Duration::from_secs(3900)), "1 h 5 min");
        assert_eq!(duration(Duration::from_secs(90_000)), "1 d 1 h");
        assert_eq!(duration(Duration::from_secs(400 * 86_400)), "over a year");
    }

    #[test]
    fn ratio_tolerates_nothing_downloaded() {
        assert_eq!(ratio(10, 0), "0.00");
        assert_eq!(ratio(150, 100), "1.50");
    }
}
