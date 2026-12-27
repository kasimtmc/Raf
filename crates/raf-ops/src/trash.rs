//! The trash as the freedesktop.org Trash specification has it (what GNOME's, KDE's and other file managers share):
//! the home trash (`$XDG_DATA_HOME/Trash`, `~/.local/share/Trash`) for what is on the home folder's file system, a
//! trash at the top of another file system (`.Trash/$uid`, or `.Trash-$uid`) for what is on that one, so putting
//! something in the trash is always a rename. A trash holds the entries under `files/` and, for each, a
//! `info/NAME.trashinfo` saying where it was and when it was put there.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// A trash folder: `files/` and `info/` in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Trash {
    pub dir: PathBuf,
    /// The top of the file system the trash is at, for a trash there: its entries' paths are kept relative to it.
    /// None for the home trash (paths kept whole).
    top: Option<PathBuf>,
}

/// An entry in a trash.
#[derive(Clone, Debug, PartialEq)]
pub struct Trashed {
    /// The trash it is in.
    pub trash: Trash,
    /// Its name in the trash (its file under `files/`, its info `info/NAME.trashinfo`).
    pub name: String,
    /// Where it was.
    pub original: PathBuf,
    /// When it was put there, as the info writes it (`2026-12-26T14:32:05`, the local time).
    pub deleted: String,
}

impl Trashed {
    /// The entry itself, under the trash's `files/`.
    pub fn file(&self) -> PathBuf {
        self.trash.dir.join("files").join(&self.name)
    }

    fn info(&self) -> PathBuf {
        info_of(&self.trash.dir, &self.name)
    }
}

impl Trash {
    /// The home trash: `$XDG_DATA_HOME/Trash`, or `~/.local/share/Trash`. Made when something is put in it.
    pub fn home() -> Option<Trash> {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
        Some(Trash::at(data.join("Trash")))
    }

    /// The home trash at `dir` (a test's own).
    pub fn at(dir: PathBuf) -> Trash {
        Trash { dir, top: None }
    }

    /// The `files/` folder: what a list of the trash shows.
    pub fn files(&self) -> PathBuf {
        self.dir.join("files")
    }
}

/// The trashes there are: `home`, and the ones at the tops of the file systems mounted at `mounts` that exist
/// (`.Trash/$uid`, `.Trash-$uid`).
pub fn trashes(home: &Trash, mounts: &[PathBuf]) -> Vec<Trash> {
    let mut all = vec![home.clone()];
    #[cfg(unix)]
    for top in mounts {
        for dir in top_trash_dirs(top) {
            if dir.join("files").is_dir() && !all.iter().any(|t| t.dir == dir) {
                all.push(Trash { dir, top: Some(top.clone()) });
            }
        }
    }
    #[cfg(not(unix))]
    let _ = mounts;
    all
}

/// Puts `path` in the trash for its file system (the home trash for the home folder's, the one at its top for
/// another's), its info saying it was there and put there `deleted` (`YYYY-MM-DDThh:mm:ss`, the local time); its
/// place in the trash.
pub fn move_to_trash(path: &Path, home: &Trash, deleted: &str) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    let trash = trash_for(&path, home)?;
    let files = trash.dir.join("files");
    let info = trash.dir.join("info");
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or_else(|| io::Error::other("no name"))?;
    let shown = match &trash.top {
        Some(top) => path.strip_prefix(top).unwrap_or(&path).to_path_buf(),
        None => path.clone(),
    };
    let is_dir = fs::symlink_metadata(&path)?.is_dir();
    let (stem, ext) = crate::split_name(&name, is_dir);
    // (the info made first, with a name no other has: two things of one name put in the trash at once never take
    // the same place)
    for n in 1.. {
        let candidate = if n == 1 { name.clone() } else { format!("{stem} ({n}){ext}") };
        let info_path = info_of(&trash.dir, &candidate);
        let target = files.join(&candidate);
        if fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&info_path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        file.write_all(format!("[Trash Info]\nPath={}\nDeletionDate={deleted}\n", encode(&shown)).as_bytes())?;
        drop(file);
        if let Err(e) = fs::rename(&path, &target) {
            let _ = fs::remove_file(&info_path);
            return Err(e);
        }
        return Ok(target);
    }
    unreachable!()
}

/// What is in `trashes`, each entry with where it was and when it was put there (an entry without its info, or an
/// info without its entry, left out); the latest first.
pub fn list(trashes: &[Trash]) -> Vec<Trashed> {
    let mut all = Vec::new();
    for trash in trashes {
        let Ok(items) = fs::read_dir(trash.dir.join("files")) else { continue };
        for item in items.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            let Ok(text) = fs::read_to_string(info_of(&trash.dir, &name)) else { continue };
            let Some((original, deleted)) = parse_info(&text) else { continue };
            let original = match &trash.top {
                Some(top) if original.is_relative() => top.join(original),
                _ => original,
            };
            all.push(Trashed { trash: trash.clone(), name, original, deleted });
        }
    }
    all.sort_by(|a, b| b.deleted.cmp(&a.deleted).then_with(|| a.name.cmp(&b.name)));
    all
}

/// The entry of `file` (a path under a trash's `files/`) in `trashes`, if it is one.
pub fn find(trashes: &[Trash], file: &Path) -> Option<Trashed> {
    list(trashes).into_iter().find(|t| t.file() == file)
}

/// Puts `item` back where it was (its folders made again if they are gone); fails with `AlreadyExists` when
/// something of its name is there now, leaving both as they are. Where it is.
pub fn restore(item: &Trashed) -> io::Result<PathBuf> {
    if fs::symlink_metadata(&item.original).is_ok() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, item.original.display().to_string()));
    }
    if let Some(parent) = item.original.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(item.file(), &item.original)?;
    let _ = fs::remove_file(item.info());
    Ok(item.original.clone())
}

/// Removes `item` for good, the entry and its info.
pub fn erase(item: &Trashed) -> io::Result<()> {
    let file = item.file();
    match fs::symlink_metadata(&file) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(&file)?,
        Ok(_) => fs::remove_file(&file)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    match fs::remove_file(item.info()) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn info_of(trash: &Path, name: &str) -> PathBuf {
    trash.join("info").join(format!("{name}.trashinfo"))
}

/// The trash for `path` (absolute): the home trash when it is on the home trash's file system, otherwise the one at
/// the top of its own.
fn trash_for(path: &Path, home: &Trash) -> io::Result<Trash> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let dev = fs::symlink_metadata(path)?.dev();
        // (the home trash's file system: of its folder, or the nearest folder above it that there is)
        let home_dev = home.dir.ancestors().find_map(|p| fs::metadata(p).ok()).map(|m| m.dev());
        if home_dev == Some(dev) {
            return Ok(home.clone());
        }
        let top = top_of(path, dev);
        for dir in top_trash_dirs(&top) {
            let usable = dir.join("files").is_dir() || fs::create_dir_all(&dir).is_ok();
            if usable {
                return Ok(Trash { dir, top: Some(top) });
            }
        }
        Err(io::Error::new(io::ErrorKind::PermissionDenied, format!("no trash on {}", top.display())))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(home.clone())
    }
}

/// The top of the file system `path` (of device `dev`) is on: its highest folder still on that device.
#[cfg(unix)]
fn top_of(path: &Path, dev: u64) -> PathBuf {
    use std::os::unix::fs::MetadataExt;
    let mut top = path.to_path_buf();
    for p in path.ancestors().skip(1) {
        match fs::metadata(p) {
            Ok(m) if m.dev() == dev => top = p.to_path_buf(),
            _ => break,
        }
    }
    top
}

/// A file system top's trash folders for this user, as the specification tries them: `.Trash/$uid` when `.Trash` is
/// the administrator's (a folder, not a link, sticky), then `.Trash-$uid`.
#[cfg(unix)]
fn top_trash_dirs(top: &Path) -> Vec<PathBuf> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let uid = fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0);
    let mut dirs = Vec::new();
    let shared = top.join(".Trash");
    if let Ok(m) = fs::symlink_metadata(&shared)
        && m.is_dir()
        && m.permissions().mode() & 0o1000 != 0
    {
        dirs.push(shared.join(uid.to_string()));
    }
    dirs.push(top.join(format!(".Trash-{uid}")));
    dirs
}

/// An info's `Path` and `DeletionDate`.
fn parse_info(text: &str) -> Option<(PathBuf, String)> {
    let mut lines = text.lines().map(str::trim);
    if lines.next()? != "[Trash Info]" {
        return None;
    }
    let (mut path, mut date) = (None, String::new());
    for line in lines {
        if let Some(value) = line.strip_prefix("Path=") {
            path = Some(decode(value));
        } else if let Some(value) = line.strip_prefix("DeletionDate=") {
            date = value.to_string();
        }
    }
    Some((PathBuf::from(path?), date))
}

/// A path as an info writes it: a URI's path, bytes other than letters, digits, `/` and `-_.~` as `%XX`.
fn encode(path: &Path) -> String {
    let mut out = String::new();
    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => out.push(*byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        // (the two after a % read as bytes: they may be the start of a letter written as it is, not hex)
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Some(byte) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("raf-trash-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn paths_are_kept_as_uris_write_them() {
        let path = Path::new("/home/ali/Ödev notları/a&b.txt");
        assert_eq!(encode(path), "/home/ali/%C3%96dev%20notlar%C4%B1/a%26b.txt");
        assert_eq!(decode(&encode(path)), path.to_str().unwrap());
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%ğx"), "%ğx", "not hex after it: kept as it is");
    }

    #[test]
    fn an_entry_goes_to_the_trash_and_back() {
        let dir = scratch();
        let home = Trash::at(dir.join("Trash"));
        let file = dir.join("not defteri.txt");
        fs::write(&file, "x").unwrap();
        let placed = move_to_trash(&file, &home, "2026-12-26T14:32:05").unwrap();
        assert!(!file.exists());
        assert_eq!(placed, dir.join("Trash/files/not defteri.txt"));
        let info = fs::read_to_string(dir.join("Trash/info/not defteri.txt.trashinfo")).unwrap();
        assert!(info.contains("Path=") && info.contains("not%20defteri.txt") && info.contains("DeletionDate=2026-12-26T14:32:05"));

        let items = list(std::slice::from_ref(&home));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].original, file);
        assert_eq!(restore(&items[0]).unwrap(), file);
        assert_eq!(fs::read_to_string(&file).unwrap(), "x");
        assert!(list(&[home]).is_empty(), "its info is gone too");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn two_of_one_name_take_two_places() {
        let dir = scratch();
        let home = Trash::at(dir.join("Trash"));
        for (folder, when) in [("a", "2026-12-26T10:00:00"), ("b", "2026-12-26T11:00:00")] {
            let file = dir.join(folder).join("rapor.txt");
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, folder).unwrap();
            move_to_trash(&file, &home, when).unwrap();
        }
        let items = list(&[home]);
        let names: Vec<_> = items.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["rapor (2).txt", "rapor.txt"], "the latest first");
        assert_eq!(items[0].original, dir.join("b/rapor.txt"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_taken_place_is_not_restored_over_and_erasing_removes_a_folder() {
        let dir = scratch();
        let home = Trash::at(dir.join("Trash"));
        let folder = dir.join("Proje");
        fs::create_dir_all(folder.join("src")).unwrap();
        fs::write(folder.join("src/main.rs"), "").unwrap();
        move_to_trash(&folder, &home, "2026-12-26T12:00:00").unwrap();
        fs::create_dir(&folder).unwrap();
        let item = list(std::slice::from_ref(&home)).remove(0);
        assert_eq!(restore(&item).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert!(item.file().join("src/main.rs").exists(), "left as it was");
        erase(&item).unwrap();
        assert!(!item.file().exists());
        assert!(list(&[home]).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_restored_entry_gets_its_folders_back() {
        let dir = scratch();
        let home = Trash::at(dir.join("Trash"));
        let file = dir.join("x/y/z.txt");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "z").unwrap();
        move_to_trash(&file, &home, "2026-12-26T12:00:00").unwrap();
        fs::remove_dir_all(dir.join("x")).unwrap();
        let item = list(&[home]).remove(0);
        restore(&item).unwrap();
        assert!(file.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
