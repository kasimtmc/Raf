use super::*;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

/// A folder of its own under the system's temporary folder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("raf-ops-{}-{n}", std::process::id()));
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

    fn dir(&self, rel: &str) -> PathBuf {
        let path = self.0.join(rel);
        fs::create_dir_all(&path).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// An observer answering every conflict one way, keeping what it was told.
struct Answering {
    answer: Answer,
    for_all: bool,
    conflicts: RefCell<Vec<Conflict>>,
    last: RefCell<Progress>,
    /// Cancels once this many progress reports came (0: never).
    cancel_after: u32,
    reports: Cell<u32>,
}

impl Answering {
    fn new(answer: Answer) -> Answering {
        Answering {
            answer,
            for_all: false,
            conflicts: RefCell::new(Vec::new()),
            last: RefCell::new(Progress::default()),
            cancel_after: 0,
            reports: Cell::new(0),
        }
    }
}

impl Observer for Answering {
    fn progress(&self, progress: &Progress) {
        *self.last.borrow_mut() = progress.clone();
        self.reports.set(self.reports.get() + 1);
    }
    fn conflict(&self, conflict: &Conflict) -> Decision {
        self.conflicts.borrow_mut().push(conflict.clone());
        Decision { answer: self.answer, for_all: self.for_all }
    }
    fn cancelled(&self) -> bool {
        self.cancel_after > 0 && self.reports.get() >= self.cancel_after
    }
}

fn job(kind: Kind, sources: &[&PathBuf], target: &Path) -> Job {
    Job { kind, sources: sources.iter().map(|p| p.to_path_buf()).collect(), target: target.to_path_buf() }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn a_file_copied_keeps_its_bytes_and_time() {
    let s = Scratch::new();
    let a = s.file("a.txt", "merhaba");
    let old = SystemTime::now() - Duration::from_secs(86_400);
    File::options().write(true).open(&a).unwrap().set_modified(old).unwrap();
    let to = s.dir("to");
    let observer = Answering::new(Answer::Skip);
    let report = run(&job(Kind::Copy, &[&a], &to), &observer).unwrap();
    let copy = to.join("a.txt");
    assert_eq!(report.placed, std::slice::from_ref(&copy));
    assert_eq!(read(&copy), "merhaba");
    assert_eq!(fs::metadata(&copy).unwrap().modified().unwrap(), old);
    assert!(a.exists());
    let last = observer.last.borrow();
    assert_eq!((last.items_done, last.items_total, last.bytes_done, last.bytes_total), (1, 1, 7, 7));
}

#[test]
fn a_folder_copied_whole_its_links_as_links() {
    let s = Scratch::new();
    let src = s.dir("Belgeler");
    s.file("Belgeler/notlar.txt", "1");
    s.file("Belgeler/Faturalar/ocak.pdf", "22");
    #[cfg(unix)]
    std::os::unix::fs::symlink("notlar.txt", src.join("bağ")).unwrap();
    let to = s.dir("to");
    run(&job(Kind::Copy, &[&src], &to), &Answering::new(Answer::Skip)).unwrap();
    assert_eq!(read(&to.join("Belgeler/notlar.txt")), "1");
    assert_eq!(read(&to.join("Belgeler/Faturalar/ocak.pdf")), "22");
    #[cfg(unix)]
    assert_eq!(fs::read_link(to.join("Belgeler/bağ")).unwrap(), PathBuf::from("notlar.txt"));
    assert!(src.join("notlar.txt").exists());
}

#[test]
fn a_move_renames_and_across_disks_copies_then_removes() {
    for rename_first in [true, false] {
        let s = Scratch::new();
        let src = s.dir("Müzik");
        s.file("Müzik/Rock/şarkı.mp3", "abc");
        let one = s.file("tek.txt", "x");
        let to = s.dir("to");
        let observer = Answering::new(Answer::Skip);
        let report = Runner::new(&job(Kind::Move, &[&src, &one], &to), &observer, rename_first).run().unwrap();
        assert_eq!(report.placed, [to.join("Müzik"), to.join("tek.txt")]);
        assert_eq!(read(&to.join("Müzik/Rock/şarkı.mp3")), "abc");
        assert_eq!(read(&to.join("tek.txt")), "x");
        assert!(!src.exists() && !one.exists(), "rename_first {rename_first}");
        let last = observer.last.borrow();
        assert_eq!((last.items_done, last.items_total), (4, 4));
    }
}

#[test]
fn copied_into_its_own_folder_both_are_kept_moved_there_nothing_happens() {
    let s = Scratch::new();
    let a = s.file("a.txt", "1");
    let report = run(&job(Kind::Copy, &[&a], &s.0), &Answering::new(Answer::Skip)).unwrap();
    assert_eq!(report.placed, [s.0.join("a (2).txt")]);
    let report = run(&job(Kind::Move, &[&a], &s.0), &Answering::new(Answer::Skip)).unwrap();
    assert_eq!(report.placed, std::slice::from_ref(&a));
    assert!(a.exists());
}

#[test]
fn a_folder_into_itself_is_refused() {
    let s = Scratch::new();
    let src = s.dir("A");
    let inner = s.dir("A/B");
    for target in [&src, &inner] {
        for kind in [Kind::Copy, Kind::Move] {
            assert!(matches!(run(&job(kind, &[&src], target), &Answering::new(Answer::Skip)), Err(Failure::IntoItself(_))));
        }
    }
}

#[test]
fn conflicts_skip_replace_or_keep_both() {
    let s = Scratch::new();
    let a = s.file("a.txt", "new");
    let to = s.dir("to");
    let there = s.file("to/a.txt", "old");
    let observer = Answering::new(Answer::Skip);
    let report = run(&job(Kind::Move, &[&a], &to), &observer).unwrap();
    assert_eq!((report.skipped, read(&there), a.exists()), (1, "old".into(), true));
    assert_eq!(observer.conflicts.borrow()[0], Conflict { source: a.clone(), existing: there.clone(), folders: false });
    run(&job(Kind::Copy, &[&a], &to), &Answering::new(Answer::KeepBoth)).unwrap();
    assert_eq!(read(&to.join("a (2).txt")), "new");
    run(&job(Kind::Move, &[&a], &to), &Answering::new(Answer::Replace)).unwrap();
    assert_eq!(read(&there), "new");
    assert!(!a.exists());
}

#[test]
fn folders_merge_each_name_asked_once_for_all() {
    let s = Scratch::new();
    let src = s.dir("src/Belgeler");
    s.file("src/Belgeler/a.txt", "yeni a");
    s.file("src/Belgeler/b.txt", "yeni b");
    s.file("src/Belgeler/c.txt", "c");
    let to = s.dir("to");
    s.file("to/Belgeler/a.txt", "eski a");
    s.file("to/Belgeler/b.txt", "eski b");
    // (Merge for the folders; for the files, Merge is Replace)
    let mut observer = Answering::new(Answer::Merge);
    observer.for_all = true;
    run(&job(Kind::Copy, &[&src], &to), &observer).unwrap();
    assert_eq!(read(&to.join("Belgeler/a.txt")), "yeni a");
    assert_eq!(read(&to.join("Belgeler/b.txt")), "yeni b");
    assert_eq!(read(&to.join("Belgeler/c.txt")), "c");
    let asked = observer.conflicts.borrow();
    assert_eq!(asked.iter().map(|c| c.folders).collect::<Vec<_>>(), [true, false], "once a folder, once for all files");
}

#[test]
fn a_move_merging_leaves_what_was_skipped() {
    let s = Scratch::new();
    let src = s.dir("src/Belgeler");
    s.file("src/Belgeler/a.txt", "yeni");
    s.file("src/Belgeler/c.txt", "c");
    let to = s.dir("to");
    s.file("to/Belgeler/a.txt", "eski");
    struct MergeThenSkip;
    impl Observer for MergeThenSkip {
        fn conflict(&self, c: &Conflict) -> Decision {
            Decision { answer: if c.folders { Answer::Merge } else { Answer::Skip }, for_all: false }
        }
    }
    run(&job(Kind::Move, &[&src], &to), &MergeThenSkip).unwrap();
    assert_eq!(read(&to.join("Belgeler/a.txt")), "eski");
    assert_eq!(read(&to.join("Belgeler/c.txt")), "c");
    assert!(src.join("a.txt").exists(), "the skipped file stays, and its folder with it");
    assert!(!src.join("c.txt").exists());
}

#[test]
fn cancelled_midway_nothing_half_written_stays() {
    let s = Scratch::new();
    let big = s.0.join("büyük.bin");
    fs::write(&big, vec![7u8; PIECE * 3]).unwrap();
    let to = s.dir("to");
    let mut observer = Answering::new(Answer::Skip);
    // (the first report is the totals, the second the first piece)
    observer.cancel_after = 2;
    assert!(matches!(run(&job(Kind::Copy, &[&big], &to), &observer), Err(Failure::Cancelled)));
    assert_eq!(fs::read_dir(&to).unwrap().count(), 0);
}

#[test]
fn a_file_that_cant_be_read_is_skipped_when_asked() {
    let s = Scratch::new();
    let missing = s.0.join("yok.txt");
    let there = s.file("var.txt", "1");
    let to = s.dir("to");
    struct SkipErrors;
    impl Observer for SkipErrors {
        fn conflict(&self, _: &Conflict) -> Decision {
            Decision { answer: Answer::Skip, for_all: true }
        }
        fn error(&self, _: &Path, _: &io::Error) -> ErrorAnswer {
            ErrorAnswer::Skip
        }
    }
    let report = run(&job(Kind::Move, &[&missing, &there], &to), &SkipErrors).unwrap();
    assert_eq!((report.placed, report.skipped), (vec![to.join("var.txt")], 1));
    let aborting = Answering::new(Answer::Skip);
    assert!(matches!(run(&job(Kind::Copy, &[&missing], &to), &aborting), Err(Failure::Io { .. })));
}

#[test]
fn free_names() {
    let s = Scratch::new();
    s.file("a.txt", "");
    s.file("a (2).txt", "");
    s.file("x.tar.gz", "");
    s.file(".bashrc", "");
    s.dir("Belgeler.d");
    let name = |n: &str| free_name(&s.0.join(n)).file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(name("a.txt"), "a (3).txt");
    assert_eq!(name("x.tar.gz"), "x (2).tar.gz");
    assert_eq!(name(".bashrc"), ".bashrc (2)");
    assert_eq!(name("Belgeler.d"), "Belgeler.d (2)");
}
