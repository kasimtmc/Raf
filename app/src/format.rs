//! Values as the rows show them.

/// A size in bytes as people read it: "512 B", "1.5 KB", "23 MB" (powers of 1024, one decimal under 10).
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value < 10.0 {
        format!("{:.1} {}", (value * 10.0).floor() / 10.0, UNITS[unit])
    } else {
        format!("{} {}", value.floor() as u64, UNITS[unit])
    }
}

/// A moment as the user's language writes a short date and time ("26.12.2026 14:32" in Turkish), in the local zone.
pub fn date(when: std::time::SystemTime) -> String {
    use kompoz::kt::DateFormat;
    DateFormat::date_time_instance(DateFormat::SHORT, DateFormat::SHORT).format(when)
}

/// A moment as the trash's info writes it: `2026-12-26T14:32:05`, the local time.
pub fn trash_date(when: std::time::SystemTime) -> String {
    kompoz::kt::SimpleDateFormat::new("yyyy-MM-dd'T'HH:mm:ss").format(when)
}

/// A trash info's date (`2026-12-26T14:32:05`) as the user's language writes a short date and time; none for one
/// not written so.
pub fn trash_date_shown(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let digits = [0..4, 5..7, 8..10, 11..13, 14..16, 17..19].into_iter().all(|r| b.get(r).is_some_and(|d| d.iter().all(u8::is_ascii_digit)));
    if b.len() != 19 || !digits || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    use kompoz::kt::{DateFormat, SimpleDateFormat};
    let date = SimpleDateFormat::new("yyyy-MM-dd'T'HH:mm:ss").parse(text);
    Some(DateFormat::date_time_instance(DateFormat::SHORT, DateFormat::SHORT).format(date))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trash_date_not_written_as_the_specification_says_is_not_shown() {
        assert_eq!(trash_date_shown("dün"), None);
        assert_eq!(trash_date_shown("2026-12-26 14:32:05"), None);
        assert_eq!(trash_date_shown("2026-12-26T14:32"), None);
    }

    #[test]
    fn sizes() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1024), "1.0 KB");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(10 * 1024), "10 KB");
        assert_eq!(size(23 * 1024 * 1024 + 5), "23 MB");
        assert_eq!(size(u64::MAX), "16384 PB");
    }
}
