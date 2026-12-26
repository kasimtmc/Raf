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

#[cfg(test)]
mod tests {
    use super::*;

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
