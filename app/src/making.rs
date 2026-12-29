//! What a folder's menu makes in it and what an entry's menu renames: a new folder, an empty file (a text file is one
//! named `.txt`), a link to a file or a folder; an entry's new name, and whether a name typed can be one.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Why a name typed can't be an entry's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameProblem {
    Empty,
    /// It has a `/` (or a NUL), or is `.` or `..`.
    NotAName,
    /// Something in the folder has it already.
    Taken,
}

/// Whether `name` can be a new entry's in `dir` (`was`: the entry renamed, which may keep its name or change only
/// its letters' case).
pub fn check_name(dir: &Path, name: &str, was: Option<&Path>) -> Result<(), NameProblem> {
    if name.trim().is_empty() {
        return Err(NameProblem::Empty);
    }
    if name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err(NameProblem::NotAName);
    }
    let path = dir.join(name);
    if was == Some(path.as_path()) {
        return Ok(());
    }
    match fs::symlink_metadata(&path) {
        // (the entry itself, under its name in another case on a disk that ignores case)
        Ok(_) if was.is_some_and(|w| same_entry(w, &path)) => Ok(()),
        Ok(_) => Err(NameProblem::Taken),
        Err(_) => Ok(()),
    }
}

#[cfg(unix)]
fn same_entry(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::symlink_metadata(a), fs::symlink_metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_entry(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// `name` in `dir` if nothing has it, else the first free "name (2)" of it.
pub fn free_in(dir: &Path, name: &str) -> String {
    let path = dir.join(name);
    if fs::symlink_metadata(&path).is_err() {
        return name.to_string();
    }
    raf_ops::free_name(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| name.to_string())
}

/// How much of `name` is picked when it is given to be changed: a file's name without its extension (`.tar.gz`-like
/// ones whole), a folder's all of it; in bytes.
pub fn stem_len(name: &str, is_dir: bool) -> usize {
    if is_dir {
        return name.len();
    }
    let lower = name.to_lowercase();
    for double in [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst"] {
        if lower.ends_with(double) && name.len() > double.len() {
            return name.len() - double.len();
        }
    }
    match name.rfind('.') {
        Some(dot) if dot > 0 => dot,
        _ => name.len(),
    }
}

/// A new folder `name` in `dir`.
pub fn new_folder(dir: &Path, name: &str) -> io::Result<PathBuf> {
    let path = dir.join(name);
    fs::create_dir(&path)?;
    Ok(path)
}

/// A new empty file `name` in `dir` (none there of that name).
pub fn new_file(dir: &Path, name: &str) -> io::Result<PathBuf> {
    let path = dir.join(name);
    fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
    Ok(path)
}

/// A link in `dir` to `target`, under its name (the first free one).
#[cfg(unix)]
pub fn new_link(dir: &Path, target: &Path) -> io::Result<PathBuf> {
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "link".to_string());
    let path = dir.join(free_in(dir, &name));
    std::os::unix::fs::symlink(target, &path)?;
    Ok(path)
}

/// `path` given the name `name` in its folder (asked of [`check_name`] first): where it is now.
pub fn rename(path: &Path, name: &str) -> io::Result<PathBuf> {
    let dir = path.parent().ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    if let Err(problem) = check_name(dir, name, Some(path)) {
        let kind = if problem == NameProblem::Taken { io::ErrorKind::AlreadyExists } else { io::ErrorKind::InvalidInput };
        return Err(io::Error::from(kind));
    }
    let to = dir.join(name);
    if to != path {
        fs::rename(path, &to)?;
    }
    Ok(to)
}

/// An archive's name for `sources` (without its extension): one entry's own (a file's without its extension), more
/// than one's the folder they are in, or "Archive".
pub fn archive_stem(sources: &[PathBuf], fallback: &str) -> String {
    let name = match sources {
        [one] => one.file_name().map(|n| {
            let name = n.to_string_lossy().into_owned();
            let is_dir = fs::symlink_metadata(one).is_ok_and(|m| m.is_dir());
            name[..stem_len(&name, is_dir)].to_string()
        }),
        [first, ..] => first.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()),
        [] => None,
    };
    name.filter(|n| !n.is_empty()).unwrap_or_else(|| fallback.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Scratch {
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let n = COUNT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("raf-making-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Scratch(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_name_is_checked_before_it_is_given() {
        let s = Scratch::new();
        let a = new_file(&s.0, "a.txt").unwrap();
        assert_eq!(check_name(&s.0, "  ", None), Err(NameProblem::Empty));
        assert_eq!(check_name(&s.0, "x/y", None), Err(NameProblem::NotAName));
        assert_eq!(check_name(&s.0, "..", None), Err(NameProblem::NotAName));
        assert_eq!(check_name(&s.0, "a.txt", None), Err(NameProblem::Taken));
        assert_eq!(check_name(&s.0, "a.txt", Some(&a)), Ok(()));
        assert_eq!(check_name(&s.0, "b.txt", Some(&a)), Ok(()));
    }

    #[test]
    fn new_entries_take_free_names_and_renames_keep_others() {
        let s = Scratch::new();
        let name = free_in(&s.0, "Yeni klasör");
        assert_eq!(name, "Yeni klasör");
        new_folder(&s.0, &name).unwrap();
        assert_eq!(free_in(&s.0, "Yeni klasör"), "Yeni klasör (2)");
        new_file(&s.0, "not.txt").unwrap();
        assert_eq!(free_in(&s.0, "not.txt"), "not (2).txt");
        assert!(new_file(&s.0, "not.txt").is_err());
        let b = new_file(&s.0, "b.txt").unwrap();
        assert_eq!(rename(&b, "not.txt").unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(rename(&b, "c.txt").unwrap(), s.0.join("c.txt"));
        assert!(s.0.join("c.txt").exists() && !b.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_leads_to_its_target() {
        let s = Scratch::new();
        let target = new_folder(&s.0, "hedef").unwrap();
        let link = new_link(&s.0, &target).unwrap();
        assert_eq!(link, s.0.join("hedef (2)"));
        assert_eq!(fs::read_link(&link).unwrap(), target);
    }

    #[test]
    fn a_files_stem_is_picked_without_its_extension() {
        assert_eq!(stem_len("rapor.pdf", false), 5);
        assert_eq!(stem_len("yedek.tar.gz", false), 5);
        assert_eq!(stem_len(".bashrc", false), 7);
        assert_eq!(stem_len("klasör.v2", true), "klasör.v2".len());
        assert_eq!(archive_stem(&[PathBuf::from("/x/rapor.pdf")], "Arşiv"), "rapor");
        assert_eq!(archive_stem(&[PathBuf::from("/x/Belgeler/a"), PathBuf::from("/x/Belgeler/b")], "Arşiv"), "Belgeler");
    }
}
