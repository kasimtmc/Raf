//! Names compared as people read them: runs of digits by their value ("file2" before "file10"), letters without
//! case ("apple" before "Banana"), and only then exactly, so different names never compare equal.

use std::cmp::Ordering;

/// Compares two names in natural order.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let (m, n) = (digits(&mut x), digits(&mut y));
                let (m_trim, n_trim) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let by_value = m_trim.len().cmp(&n_trim.len()).then_with(|| m_trim.cmp(n_trim));
                if by_value != Ordering::Equal {
                    return by_value;
                }
            }
            (Some(c), Some(d)) => {
                let by_letter = fold(c).cmp(&fold(d));
                if by_letter != Ordering::Equal {
                    return by_letter;
                }
                x.next();
                y.next();
            }
        }
    }
}

fn digits(chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut run = String::new();
    while let Some(c) = chars.peek().copied().filter(char::is_ascii_digit) {
        run.push(c);
        chars.next();
    }
    run
}

/// A letter without its case (the first of its lowercase forms).
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        v.sort_by(|a, b| natural_cmp(a, b));
        v
    }

    #[test]
    fn numbers_by_value() {
        assert_eq!(sorted(&["file10", "file2", "file1"]), ["file1", "file2", "file10"]);
        assert_eq!(sorted(&["v1.10", "v1.9", "v1.09"]), ["v1.09", "v1.9", "v1.10"]);
    }

    #[test]
    fn case_ignored_but_never_equal() {
        assert_eq!(sorted(&["Banana", "apple", "Apple"]), ["Apple", "apple", "Banana"]);
        assert_ne!(natural_cmp("a", "A"), Ordering::Equal);
        assert_eq!(natural_cmp("same", "same"), Ordering::Equal);
    }

    #[test]
    fn turkish_letters_fold_too() {
        assert_eq!(fold('Ş'), 'ş');
        assert_eq!(sorted(&["şal", "Şeker", "Şa"]), ["Şa", "şal", "Şeker"]);
    }

    #[test]
    fn a_prefix_comes_first() {
        assert_eq!(sorted(&["abc", "ab"]), ["ab", "abc"]);
    }
}
