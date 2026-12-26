use jiff::{Timestamp, civil::Date};

pub fn count(value: u64) -> String {
    let digits = value.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

pub fn bytes(value: f64) -> String {
    const UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
    if value.abs() < 1024.0 {
        return format!("{value:.0} B");
    }
    let mut scaled = value / 1024.0;
    let mut unit = 0;
    while scaled.abs() >= 1024.0 && unit < UNITS.len() - 1 {
        scaled /= 1024.0;
        unit += 1;
    }
    format!("{scaled:.1} {}", UNITS[unit])
}

pub fn rate(value: f64) -> String {
    format!("{}/s", bytes(value))
}

pub fn bytes_down_up(down: f64, up: f64) -> (String, String) {
    const UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
    let max = down.max(up);
    if max < 1024.0 {
        return (format!("{down:.1}"), format!("{up:.1} B/s"));
    }
    let mut scaled_max = max / 1024.0;
    let mut unit = 0;
    while scaled_max >= 1024.0 && unit < UNITS.len() - 1 {
        scaled_max /= 1024.0;
        unit += 1;
    }
    let divisor = 1024.0_f64.powi((unit + 1) as i32);
    let down_scaled = down / divisor;
    let up_scaled = up / divisor;
    (
        format!("{down_scaled:.1}"),
        format!("{up_scaled:.1} {}/s", UNITS[unit]),
    )
}

pub fn percent(value: f64) -> String {
    format!("{value:.1}%")
}

pub fn duration(seconds: u64) -> String {
    let (days, hours, minutes) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60);
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

pub fn date(seconds: u64) -> String {
    Timestamp::from_second(seconds as i64)
        .unwrap_or_default()
        .strftime("%Y-%m-%d")
        .to_string()
}

pub fn day(text: &str) -> Option<String> {
    let date: Date = text.get(..10)?.parse().ok()?;
    Some(date.strftime("%a %-d %b").to_string())
}

pub fn epoch(text: &str) -> Option<u64> {
    let instant: Timestamp = text.parse().ok()?;
    u64::try_from(instant.as_second()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_group_their_thousands() {
        assert_eq!("0", count(0));
        assert_eq!("999", count(999));
        assert_eq!("16,803", count(16803));
        assert_eq!("1,234,567", count(1234567));
    }

    #[test]
    fn sizes_use_binary_units() {
        assert_eq!("0 B", bytes(0.0));
        assert_eq!("512 B", bytes(512.0));
        assert_eq!("1.5 KiB", bytes(1536.0));
        assert_eq!("41.1 KiB", bytes(42060.0));
        assert_eq!("2.0 GiB", bytes(2_147_483_648.0));
        assert_eq!("-1.0 MiB", bytes(-1_048_576.0));
        assert_eq!("41.1 KiB/s", rate(42060.0));
    }

    #[test]
    fn percents_keep_one_decimal() {
        assert_eq!("6.4%", percent(6.4));
        assert_eq!("76.6%", percent(76.56));
        assert_eq!("100.0%", percent(100.0));
    }

    #[test]
    fn durations_show_their_two_largest_units() {
        assert_eq!("0m", duration(0));
        assert_eq!("45m", duration(45 * 60 + 12));
        assert_eq!("14h 43m", duration(52994));
        assert_eq!("3d 4h", duration(3 * 86400 + 4 * 3600 + 59));
    }

    #[test]
    fn instants_read_rfc3339_with_any_offset() {
        assert_eq!(Some(0), epoch("1970-01-01T00:00:00Z"));
        assert_eq!(Some(1_795_335_977), epoch("2026-11-22T08:26:17.955548255Z"));
        assert_eq!(Some(1_795_314_701), epoch("2026-11-22T03:31:41.565+01:00"));
        assert_eq!(Some(1_709_210_096), epoch("2024-02-29T12:34:56Z"));
        assert_eq!(None, epoch("yesterday"));
    }

    #[test]
    fn days_read_and_write_calendar_dates() {
        assert_eq!(Some("Sun 22 Nov".to_string()), day("2026-11-22"));
        assert_eq!(Some("Thu 1 Jan".to_string()), day("1970-01-01T00:00:00Z"));
        assert_eq!(Some("Thu 29 Feb".to_string()), day("2024-02-29"));
        assert_eq!(None, day("soon"));
        assert_eq!("2026-11-22", date(1_795_350_000));
        assert_eq!("2024-03-01", date(1_709_251_200));
    }
}
