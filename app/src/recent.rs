//! The files used lately, as the desktop's apps keep them for each other: the freedesktop.org recent files list
//! (`recently-used.xbel` in the user's data folder, what GTK's and KDE's apps write), read without changing it.

use std::path::{Path, PathBuf};

/// A file or folder used lately, and when (as the list writes it: `2026-12-11T15:00:06.274000Z`, UTC).
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub path: PathBuf,
    pub when: String,
}

/// The list's file: `$XDG_DATA_HOME/recently-used.xbel`, or `~/.local/share/recently-used.xbel`.
pub fn list_file() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(data.join("recently-used.xbel"))
}

/// What was used lately that is still there, the latest first (none when there is no list).
pub fn list() -> Vec<Recent> {
    let Some(text) = list_file().and_then(|f| std::fs::read_to_string(f).ok()) else { return Vec::new() };
    read(&text).into_iter().filter(|r| std::fs::symlink_metadata(&r.path).is_ok()).collect()
}

/// The local files of a list's text, the latest first, each once.
pub fn read(text: &str) -> Vec<Recent> {
    let mut found: Vec<Recent> = Vec::new();
    let mut rest = text;
    // (each `<bookmark ` element's start tag: its href and when it was last used; `<bookmark:…>` ones are its
    // metadata)
    while let Some(at) = rest.find("<bookmark ") {
        rest = &rest[at + "<bookmark ".len()..];
        let tag = &rest[..rest.find('>').unwrap_or(rest.len())];
        let Some(href) = attribute(tag, "href") else { continue };
        let Some(path) = file_path(&href) else { continue };
        let when = attribute(tag, "modified").or_else(|| attribute(tag, "visited")).unwrap_or_default();
        match found.iter_mut().find(|r| r.path == path) {
            Some(known) if known.when < when => known.when = when,
            Some(_) => {}
            None => found.push(Recent { path, when }),
        }
    }
    found.sort_by(|a, b| b.when.cmp(&a.when));
    found
}

/// An attribute's value in a start tag, its entities read.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let mut at = 0;
    while let Some(found) = tag[at..].find(name) {
        let start = at + found;
        let before_ok = start == 0 || tag.as_bytes()[start - 1].is_ascii_whitespace();
        let after = &tag[start + name.len()..];
        if before_ok && let Some(value) = after.strip_prefix("=\"") {
            return value.find('"').map(|end| unescape(&value[..end]));
        }
        at = start + name.len();
    }
    None
}

fn unescape(text: &str) -> String {
    text.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// A `file://` URI's path (`file:///home/…`, `file://localhost/home/…`); none for another kind of URI.
fn file_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(byte) = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
    }
    #[cfg(not(unix))]
    {
        Some(PathBuf::from(String::from_utf8_lossy(&out).into_owned()))
    }
}

/// Whether `path` is the recent files' place (not a folder: a tab showing it lists the files used lately).
pub fn is_place(path: &Path) -> bool {
    path == Path::new(PLACE)
}

/// The path a tab is at while it shows the files used lately.
pub const PLACE: &str = "raf:recent";

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0" xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks">
  <bookmark href="file:///home/ali/Belgeler/Rapor%20son.pdf" added="2026-05-29T21:54:34Z" modified="2026-12-11T15:00:06.274000Z" visited="2026-12-11T15:00:06Z">
    <info><metadata owner="http://freedesktop.org"><bookmark:applications>
      <bookmark:application name="okular" exec="okular %u" modified="2026-12-11T15:00:06Z" count="2"/>
    </bookmark:applications></metadata></info>
  </bookmark>
  <bookmark href="https://example.org/x" modified="2026-12-20T10:00:00Z"/>
  <bookmark href="file:///home/ali/M%C3%BCzik/a&amp;b.mp3" modified="2026-12-24T09:30:00Z"/>
  <bookmark href="file://localhost/home/ali/notlar.txt" visited="2026-12-01T08:00:00Z"/>
</xbel>"#;

    #[test]
    fn local_files_are_read_the_latest_first() {
        let read = read(LIST);
        let paths: Vec<_> = read.iter().map(|r| r.path.to_str().unwrap()).collect();
        assert_eq!(paths, ["/home/ali/Müzik/a&b.mp3", "/home/ali/Belgeler/Rapor son.pdf", "/home/ali/notlar.txt"]);
        assert_eq!(read[1].when, "2026-12-11T15:00:06.274000Z", "the bookmark's own time, not an application's");
        assert_eq!(read[2].when, "2026-12-01T08:00:00Z", "visited when there is no modified");
    }

    #[test]
    fn a_file_listed_twice_is_shown_once_at_its_latest() {
        let text = r#"<bookmark href="file:///a" modified="2026-01-01T00:00:00Z"/><bookmark href="file:///a" modified="2026-02-01T00:00:00Z"/>"#;
        assert_eq!(read(text), [Recent { path: PathBuf::from("/a"), when: "2026-02-01T00:00:00Z".into() }]);
    }

    #[test]
    fn nothing_is_read_from_text_that_is_not_a_list() {
        assert!(read("").is_empty());
        assert!(read("<bookmark href=\"file:///a").is_empty(), "a tag cut short");
    }
}
