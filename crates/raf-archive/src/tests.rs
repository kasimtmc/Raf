use super::*;
use kompoz_archive::EntryKind;
use std::fs;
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

/// An observer that stops once `stop_after` progresses were told (never: none), answering names taken `answer`.
struct Watch {
    told: Cell<u32>,
    stop_after: Option<u32>,
    last: std::cell::RefCell<Progress>,
    answer: Answer,
    asked: Cell<u32>,
}

impl Default for Watch {
    fn default() -> Watch {
        Watch { told: Cell::new(0), stop_after: None, last: Default::default(), answer: Answer::KeepBoth, asked: Cell::new(0) }
    }
}

impl Observer for Watch {
    fn progress(&self, progress: &Progress) {
        self.told.set(self.told.get() + 1);
        *self.last.borrow_mut() = progress.clone();
    }
    fn conflict(&self, _: &Conflict) -> Decision {
        self.asked.set(self.asked.get() + 1);
        Decision { answer: self.answer, for_all: false }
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

/// What an archive holds, read back by KompozR: each entry's name (a folder's with a slash) and a file's text.
fn contents(path: &Path) -> BTreeMap<String, String> {
    let archive = Archive::open(path).unwrap();
    archive
        .entries()
        .iter()
        .map(|e| match e.kind {
            EntryKind::Directory => (format!("{}/", e.path), String::new()),
            _ => (e.path.clone(), String::from_utf8(archive.read_file(&e.path).unwrap_or_default()).unwrap()),
        })
        .collect()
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
    assert_eq!(contents(&target), expected());
    let last = watch.last.borrow().clone();
    assert_eq!((last.items_done, last.items_total, last.bytes_done, last.bytes_total), (6, 6, 20, 20));
}

#[test]
fn folders_and_files_go_into_each_tar_with_their_names_and_contents() {
    for (kind, name) in [(Kind::TarGz, "docs.tar.gz"), (Kind::TarXz, "docs.tar.xz"), (Kind::TarZst, "docs.tar.zst")] {
        let s = Scratch::new();
        let sources = sample(&s);
        let target = s.0.join(name);
        compress(&Job { kind, sources, target: target.clone() }, &Watch::default()).unwrap();
        assert_eq!(contents(&target), expected(), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_goes_in_as_a_link() {
    let s = Scratch::new();
    s.file("dir/a.txt", "first");
    std::os::unix::fs::symlink("a.txt", s.0.join("dir/to-a")).unwrap();
    let target = s.0.join("dir.tar.gz");
    compress(&Job { kind: Kind::TarGz, sources: vec![s.0.join("dir")], target: target.clone() }, &Watch::default()).unwrap();
    let archive = Archive::open(&target).unwrap();
    assert_eq!(archive.entry("dir/to-a").unwrap().kind, EntryKind::Symlink("a.txt".into()));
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
fn an_archive_of_many_entries_unpacks_into_a_folder_named_after_it() {
    let s = Scratch::new();
    let sources = sample(&s);
    let archive = s.0.join("both.tar.gz");
    compress(&Job { kind: Kind::TarGz, sources, target: archive.clone() }, &Watch::default()).unwrap();
    let into = s.0.join("out");
    fs::create_dir_all(into.join("both")).unwrap();
    let report = extract(&Job { kind: Kind::Extract, sources: vec![archive], target: into.clone() }, &Watch::default()).unwrap();
    // ("both" taken: a free name)
    assert_eq!(report.placed, vec![into.join("both (2)")]);
    assert_eq!(fs::read_to_string(into.join("both (2)/docs/inner/b.txt")).unwrap(), "second one");
    assert_eq!(fs::read_to_string(into.join("both (2)/c.txt")).unwrap(), "third");
    assert!(into.join("both (2)/docs/empty").is_dir());
}

#[test]
fn an_archive_of_one_folder_unpacks_as_that_folder_a_name_taken_asked() {
    let s = Scratch::new();
    s.file("docs/a.txt", "first");
    let archive = s.0.join("docs.zip");
    compress(&Job { kind: Kind::Zip, sources: vec![s.0.join("docs")], target: archive.clone() }, &Watch::default()).unwrap();
    let into = s.0.join("out");
    let job = Job { kind: Kind::Extract, sources: vec![archive], target: into.clone() };
    let report = extract(&job, &Watch::default()).unwrap();
    assert_eq!(report.placed, vec![into.join("docs")]);
    assert_eq!(fs::read_to_string(into.join("docs/a.txt")).unwrap(), "first");
    let watch = Watch::default();
    let report = extract(&job, &watch).unwrap();
    assert_eq!((watch.asked.get(), report.placed), (1, vec![into.join("docs (2)")]));
}

#[test]
fn what_is_not_an_archive_is_asked_about_and_skipped() {
    let s = Scratch::new();
    let fake = s.file("fake.zip", "not a zip");
    let into = s.0.join("out");
    let skip = Skipper;
    let report = extract(&Job { kind: Kind::Extract, sources: vec![fake], target: into }, &skip).unwrap();
    assert_eq!((report.placed.len(), report.skipped), (0, 1));
}

struct Skipper;

impl Observer for Skipper {
    fn conflict(&self, _: &Conflict) -> Decision {
        Decision { answer: Answer::Skip, for_all: true }
    }
    fn error(&self, _: &Path, _: &io::Error) -> ErrorAnswer {
        ErrorAnswer::Skip
    }
}

#[test]
fn names_lose_their_archive_extension() {
    assert_eq!(stem_of(Path::new("/a/photos.TAR.GZ")), "photos");
    assert_eq!(stem_of(Path::new("/a/v1.2.zip")), "v1.2");
    assert_eq!(stem_of(Path::new("/a/x.tgz")), "x");
    assert!(is_archive(Path::new("a.tar.zst")) && !is_archive(Path::new("a.txt")));
}

#[test]
fn a_zip_of_local_dos_times_unpacks_at_those_times() {
    // (a zip written as Python and Windows write one: its times only in DOS's fields, the writer's local time)
    let s = Scratch::new();
    let file = s.file("a.txt", "first");
    let target = s.0.join("a.zip");
    compress(&Job { kind: Kind::Zip, sources: vec![file.clone()], target: target.clone() }, &Watch::default()).unwrap();
    let into = s.0.join("out");
    extract(&Job { kind: Kind::Extract, sources: vec![target], target: into.clone() }, &Watch::default()).unwrap();
    let time = |p: &Path| fs::metadata(p).unwrap().modified().unwrap();
    let apart = time(&file).duration_since(time(&into.join("a.txt"))).unwrap_or_else(|e| e.duration());
    assert!(apart.as_secs() <= 2, "{apart:?}");
}
