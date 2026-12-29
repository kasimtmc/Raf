use super::*;
use raf_ops::{Conflict, Decision};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder of its own under the system's temporary folder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("raf-archive-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Scratch(path)
    }

    fn file(&self, rel: &str, text: &str) -> PathBuf {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    /// The names in the folder (the hidden ones too).
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// An observer that stops once `stop_after` progresses were told (never: none).
#[derive(Default)]
struct Watch {
    told: Cell<u32>,
    stop_after: Option<u32>,
    last: std::cell::RefCell<Progress>,
}

impl Observer for Watch {
    fn progress(&self, progress: &Progress) {
        self.told.set(self.told.get() + 1);
        *self.last.borrow_mut() = progress.clone();
    }
    fn conflict(&self, _: &Conflict) -> Decision {
        unreachable!("an archive asks nothing of names taken")
    }
    fn cancelled(&self) -> bool {
        self.stop_after.is_some_and(|n| self.told.get() >= n)
    }
}

/// A folder `docs` with a file, a folder in it with another, and an empty folder; and a file beside it.
fn sample(s: &Scratch) -> Vec<PathBuf> {
    s.file("docs/a.txt", "first");
    s.file("docs/inner/b.txt", "second one");
    fs::create_dir_all(s.0.join("docs/empty")).unwrap();
    let c = s.file("c.txt", "third");
    vec![s.0.join("docs"), c]
}

fn zip_contents(path: &Path) -> BTreeMap<String, String> {
    let mut zip = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
    let mut found = BTreeMap::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        found.insert(entry.name().unwrap().to_string(), text);
    }
    found
}

fn tar_contents(path: &Path) -> BTreeMap<String, String> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(File::open(path).unwrap()));
    let mut found = BTreeMap::new();
    for entry in tar.entries().unwrap() {
        let mut entry = entry.unwrap();
        let name = entry.path().unwrap().to_string_lossy().into_owned();
        let mut text = String::new();
        entry.read_to_string(&mut text).unwrap();
        // (a folder's name kept with its slash, as the zip's)
        let name = if entry.header().entry_type().is_dir() && !name.ends_with('/') { format!("{name}/") } else { name };
        found.insert(name, text);
    }
    found
}

fn expected() -> BTreeMap<String, String> {
    [("docs/", ""), ("docs/a.txt", "first"), ("docs/empty/", ""), ("docs/inner/", ""), ("docs/inner/b.txt", "second one"), ("c.txt", "third")]
        .into_iter()
        .map(|(n, t)| (n.to_string(), t.to_string()))
        .collect()
}

#[test]
fn folders_and_files_go_into_a_zip_with_their_names_and_contents() {
    let s = Scratch::new();
    let sources = sample(&s);
    let target = s.0.join("docs.zip");
    let watch = Watch::default();
    let report = compress(&Job { kind: Kind::Zip, sources, target: target.clone() }, &watch).unwrap();
    assert_eq!(report.placed, vec![target.clone()]);
    assert_eq!(zip_contents(&target), expected());
    let last = watch.last.borrow().clone();
    assert_eq!((last.items_done, last.items_total, last.bytes_done, last.bytes_total), (6, 6, 20, 20));
}

#[test]
fn folders_and_files_go_into_a_tar_gz_with_their_names_and_contents() {
    let s = Scratch::new();
    let sources = sample(&s);
    let target = s.0.join("docs.tar.gz");
    compress(&Job { kind: Kind::TarGz, sources, target: target.clone() }, &Watch::default()).unwrap();
    assert_eq!(tar_contents(&target), expected());
}

#[cfg(unix)]
#[test]
fn a_link_goes_in_as_a_link() {
    let s = Scratch::new();
    s.file("dir/a.txt", "first");
    std::os::unix::fs::symlink("a.txt", s.0.join("dir/to-a")).unwrap();
    let target = s.0.join("dir.tar.gz");
    compress(&Job { kind: Kind::TarGz, sources: vec![s.0.join("dir")], target: target.clone() }, &Watch::default()).unwrap();
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(File::open(&target).unwrap()));
    let link = tar.entries().unwrap().map(|e| e.unwrap()).find(|e| e.path().unwrap().ends_with("to-a")).unwrap();
    assert!(link.header().entry_type().is_symlink());
    assert_eq!(link.link_name().unwrap().unwrap(), Path::new("a.txt"));
}

#[test]
fn a_cancelled_archive_leaves_nothing_behind() {
    let s = Scratch::new();
    let sources = sample(&s);
    let before = s.names();
    let watch = Watch { stop_after: Some(3), ..Watch::default() };
    let ended = compress(&Job { kind: Kind::Zip, sources, target: s.0.join("docs.zip") }, &watch);
    assert!(matches!(ended, Err(Failure::Cancelled)));
    assert_eq!(s.names(), before);
}

#[test]
fn a_name_taken_is_kept_and_the_archive_takes_a_free_one() {
    let s = Scratch::new();
    let sources = sample(&s);
    let taken = s.file("docs.zip", "something else");
    let report = compress(&Job { kind: Kind::Zip, sources, target: taken.clone() }, &Watch::default()).unwrap();
    assert_eq!(report.placed, vec![s.0.join("docs (2).zip")]);
    assert_eq!(fs::read_to_string(&taken).unwrap(), "something else");
}

#[test]
fn days_are_dates() {
    assert_eq!(civil(0), (1970, 1, 1));
    assert_eq!(civil(11_016), (2000, 2, 29));
    assert_eq!(civil(20_817), (2026, 12, 30));
}
