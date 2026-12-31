//! Raf's file operations: copying and moving files, folders and links into a folder ([`run`]), telling an
//! [`Observer`] how far along they are, asking it what to do when a name is taken or something can't be done, and
//! stopping when it says so; the trash ([`trash`]). Plain paths for now (the phone's storage with all files access,
//! the desktop's disks); archives and other locations come later.
//!
//! - A move within one file system is a rename; across file systems it is a copy, the source removed once its copy
//!   is whole.
//! - A file is written under a hidden name beside where it goes and given its name only when whole, so a copy cut
//!   short (cancelled, failed) leaves nothing half written behind; its permissions and modification time follow it.
//! - A link is copied as a link, not as what it leads to.
//! - Copying an entry into the folder it is in keeps both ("name (2)"); moving it there does nothing.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Copying or moving; compressing into an archive, or unpacking archives (`raf-archive` runs those).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Copy,
    Move,
    /// Into a zip.
    Zip,
    /// Into a tar compressed with gzip.
    TarGz,
    /// Into a tar compressed with xz.
    TarXz,
    /// Into a tar compressed with Zstandard.
    TarZst,
    /// Archives unpacked into a folder.
    Extract,
}

impl Kind {
    /// Whether it makes an archive.
    pub fn compresses(self) -> bool {
        matches!(self, Kind::Zip | Kind::TarGz | Kind::TarXz | Kind::TarZst)
    }

    /// The archive's extension, for those that make one.
    pub fn extension(self) -> Option<&'static str> {
        match self {
            Kind::Zip => Some(".zip"),
            Kind::TarGz => Some(".tar.gz"),
            Kind::TarXz => Some(".tar.xz"),
            Kind::TarZst => Some(".tar.zst"),
            _ => None,
        }
    }
}

/// An operation: entries copied or moved into a folder, compressed into an archive, or archives unpacked into a
/// folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub kind: Kind,
    pub sources: Vec<PathBuf>,
    /// The folder they go into; a compression's archive, its whole path.
    pub target: PathBuf,
}

/// How far an operation is: entries (files, folders, links) and bytes done of all, and the entry it is at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub items_done: u64,
    pub items_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current: Option<PathBuf>,
}

/// A name taken where an entry goes: the entry, what is there already, and whether both are folders (then they
/// can be merged).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub source: PathBuf,
    pub existing: PathBuf,
    pub folders: bool,
}

/// What to do with a name taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// What is there goes, the entry takes its place.
    Replace,
    /// The entry stays where it is.
    Skip,
    /// The entry goes under a free name ("name (2)").
    KeepBoth,
    /// (folders) The entry's contents go into the folder there, each name taken asked about in its turn.
    Merge,
}

/// An [`Answer`], and whether it is the answer to every conflict of its kind (files, folders) from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    pub answer: Answer,
    pub for_all: bool,
}

/// What to do when an entry can't be read or written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorAnswer {
    Retry,
    /// Leave it, go on with the others.
    Skip,
    /// Stop the operation.
    Abort,
}

/// What an operation tells and asks while it runs (on the thread that runs it).
pub trait Observer {
    /// How far it is: after each entry, and as a file's bytes are written.
    fn progress(&self, _progress: &Progress) {}
    /// What to do with a name taken.
    fn conflict(&self, conflict: &Conflict) -> Decision;
    /// What to do with an entry that can't be read or written.
    fn error(&self, _path: &Path, _error: &io::Error) -> ErrorAnswer {
        ErrorAnswer::Abort
    }
    /// Whether to stop; asked between entries and between a file's pieces.
    fn cancelled(&self) -> bool {
        false
    }
}

/// How an operation ended short.
#[derive(Debug)]
pub enum Failure {
    /// The observer stopped it.
    Cancelled,
    /// A folder copied or moved into itself or a folder in it.
    IntoItself(PathBuf),
    /// An entry couldn't be read or written, and the observer said to stop.
    Io { path: PathBuf, error: io::Error },
}

/// What an operation did: where each entry it was given went (those skipped aside), and how many entries it
/// skipped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub placed: Vec<PathBuf>,
    pub skipped: u64,
}

/// Runs `job`, telling and asking `observer` (module docs).
pub fn run(job: &Job, observer: &dyn Observer) -> Result<Report, Failure> {
    Runner::new(job, observer, true).run()
}

/// How big the read and written pieces of a file are.
const PIECE: usize = 1 << 20;

struct Runner<'a> {
    job: &'a Job,
    observer: &'a dyn Observer,
    /// Moves try a rename first (tests turn it off to take the copy's way).
    rename_first: bool,
    progress: Progress,
    files_answer: Option<Answer>,
    folders_answer: Option<Answer>,
    report: Report,
}

/// An entry's place in the operation: done, or skipped (what it counted counted done anyway).
enum Outcome {
    Placed(PathBuf),
    Skipped,
}

impl<'a> Runner<'a> {
    fn new(job: &'a Job, observer: &'a dyn Observer, rename_first: bool) -> Runner<'a> {
        Runner {
            job,
            observer,
            rename_first,
            progress: Progress::default(),
            files_answer: None,
            folders_answer: None,
            report: Report::default(),
        }
    }

    fn run(mut self) -> Result<Report, Failure> {
        for source in &self.job.sources {
            if self.job.target.starts_with(source) && fs::symlink_metadata(source).is_ok_and(|m| m.is_dir()) {
                return Err(Failure::IntoItself(source.clone()));
            }
        }
        for source in &self.job.sources {
            let (items, bytes) = measure(source);
            self.progress.items_total += items;
            self.progress.bytes_total += bytes;
        }
        self.observer.progress(&self.progress);
        for source in self.job.sources.clone() {
            if self.job.kind == Kind::Move && source.parent() == Some(self.job.target.as_path()) {
                // (moved where it is: nothing to do)
                self.count_done(&source);
                self.report.placed.push(source);
                continue;
            }
            match self.entry(&source, &self.job.target.clone())? {
                Outcome::Placed(path) => self.report.placed.push(path),
                Outcome::Skipped => self.report.skipped += 1,
            }
        }
        self.progress.current = None;
        self.observer.progress(&self.progress);
        Ok(self.report)
    }

    /// Copies or moves `source` into the folder `into`.
    fn entry(&mut self, source: &Path, into: &Path) -> Result<Outcome, Failure> {
        self.stop_if_cancelled()?;
        let Some(name) = source.file_name() else {
            return Ok(Outcome::Skipped);
        };
        let mut dest = into.join(name);
        if self.job.kind == Kind::Copy && dest == source {
            dest = free_name(&dest);
        }
        self.progress.current = Some(source.to_path_buf());
        self.observer.progress(&self.progress);
        let meta = loop {
            match fs::symlink_metadata(source) {
                Ok(meta) => break meta,
                Err(error) => match self.ask_error(source, error)? {
                    true => continue,
                    false => return Ok(self.skip(source)),
                },
            }
        };
        let mut merge = false;
        if let Ok(existing) = fs::symlink_metadata(&dest) {
            let folders = meta.is_dir() && existing.is_dir();
            let answer = self.answer(&Conflict { source: source.to_path_buf(), existing: dest.clone(), folders });
            // (stopped while asking: the answer doesn't count)
            self.stop_if_cancelled()?;
            match answer {
                Answer::Skip => return Ok(self.skip(source)),
                Answer::KeepBoth => dest = free_name(&dest),
                Answer::Merge if folders => merge = true,
                Answer::Replace | Answer::Merge => {
                    let removed = if existing.is_dir() { fs::remove_dir_all(&dest) } else { fs::remove_file(&dest) };
                    if let Err(error) = removed {
                        return self.failed(&dest, error, source);
                    }
                }
            }
        }
        if self.job.kind == Kind::Move && self.rename_first && !merge {
            // (measured before: once renamed it isn't there)
            let (items, bytes) = measure(source);
            match fs::rename(source, &dest) {
                Ok(()) => {
                    self.progress.items_done += items;
                    self.progress.bytes_done += bytes;
                    self.observer.progress(&self.progress);
                    return Ok(Outcome::Placed(dest));
                }
                Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {}
                Err(error) => return self.failed(source, error, source),
            }
        }
        let copied = if meta.file_type().is_symlink() {
            match fs::read_link(source).and_then(|to| make_link(&to, &dest)) {
                Ok(()) => true,
                Err(error) => return self.failed(source, error, source),
            }
        } else if meta.is_dir() {
            return self.folder(source, &dest, merge, &meta);
        } else {
            self.copy_file(source, &dest, &meta)?
        };
        if !copied {
            self.progress.items_done += 1;
            self.observer.progress(&self.progress);
            return Ok(Outcome::Skipped);
        }
        if self.job.kind == Kind::Move {
            let _ = fs::remove_file(source);
        }
        self.progress.items_done += 1;
        self.observer.progress(&self.progress);
        Ok(Outcome::Placed(dest))
    }

    /// A folder: made (or the one there, merging), its entries each in turn, its permissions; moving, the source
    /// removed if all of it went.
    fn folder(&mut self, source: &Path, dest: &Path, merge: bool, meta: &fs::Metadata) -> Result<Outcome, Failure> {
        if !merge && let Err(error) = fs::create_dir(dest) {
            return self.failed(dest, error, source);
        }
        self.progress.items_done += 1;
        let children = loop {
            match fs::read_dir(source) {
                Ok(entries) => break entries.filter_map(Result::ok).map(|e| e.path()).collect::<Vec<_>>(),
                Err(error) => {
                    if !self.ask_error(source, error)? {
                        // (what it holds counted done: it is left as it is)
                        let (items, bytes) = measure(source);
                        self.progress.items_done += items.saturating_sub(1);
                        self.progress.bytes_done += bytes;
                        break Vec::new();
                    }
                }
            }
        };
        for child in children {
            if let Outcome::Skipped = self.entry(&child, dest)? {
                self.report.skipped += 1;
            }
        }
        let _ = fs::set_permissions(dest, meta.permissions());
        if self.job.kind == Kind::Move {
            // (not empty when something in it was skipped: it stays)
            let _ = fs::remove_dir(source);
        }
        self.observer.progress(&self.progress);
        Ok(Outcome::Placed(dest.to_path_buf()))
    }

    /// A file's bytes written under a hidden name beside `dest`, then given its name, its permissions and
    /// modification time; false when it couldn't be and the observer said to skip it.
    fn copy_file(&mut self, source: &Path, dest: &Path, meta: &fs::Metadata) -> Result<bool, Failure> {
        let part = part_name(dest);
        let start = self.progress.bytes_done;
        loop {
            let written = self.write_file(source, &part).and_then(|()| {
                fs::rename(&part, dest).map_err(|error| Failure::Io { path: dest.to_path_buf(), error })
            });
            match written {
                Ok(()) => break,
                Err(Failure::Io { path, error }) => {
                    let _ = fs::remove_file(&part);
                    self.progress.bytes_done = start;
                    if !self.ask_error(&path, error)? {
                        self.progress.bytes_done = start + meta.len();
                        return Ok(false);
                    }
                }
                Err(other) => {
                    let _ = fs::remove_file(&part);
                    return Err(other);
                }
            }
        }
        // (the time first: a read-only file can't be opened to set it once its permissions are)
        if let Ok(modified) = meta.modified()
            && let Ok(file) = File::options().write(true).open(dest)
        {
            let _ = file.set_modified(modified);
        }
        let _ = fs::set_permissions(dest, meta.permissions());
        Ok(true)
    }

    fn write_file(&mut self, source: &Path, part: &Path) -> Result<(), Failure> {
        let mut from = File::open(source).map_err(io_at(source))?;
        let mut to = File::create(part).map_err(io_at(part))?;
        let mut piece = vec![0u8; PIECE];
        loop {
            self.stop_if_cancelled()?;
            let read = from.read(&mut piece).map_err(io_at(source))?;
            if read == 0 {
                break;
            }
            to.write_all(&piece[..read]).map_err(io_at(part))?;
            self.progress.bytes_done += read as u64;
            self.observer.progress(&self.progress);
        }
        to.sync_all().map_err(io_at(part))
    }

    /// The answer to a conflict: the one given for all of its kind, or the observer's.
    fn answer(&mut self, conflict: &Conflict) -> Answer {
        let remembered = if conflict.folders { self.folders_answer } else { self.files_answer };
        if let Some(answer) = remembered {
            return answer;
        }
        let decision = self.observer.conflict(conflict);
        if decision.for_all {
            *(if conflict.folders { &mut self.folders_answer } else { &mut self.files_answer }) = Some(decision.answer);
        }
        decision.answer
    }

    /// The observer asked about an error: true to try again, false to skip; stopping is a failure.
    fn ask_error(&self, path: &Path, error: io::Error) -> Result<bool, Failure> {
        let answer = self.observer.error(path, &error);
        self.stop_if_cancelled()?;
        match answer {
            ErrorAnswer::Retry => Ok(true),
            ErrorAnswer::Skip => Ok(false),
            ErrorAnswer::Abort => Err(Failure::Io { path: path.to_path_buf(), error }),
        }
    }

    /// An entry that couldn't be placed: stopped, or skipped as the observer says (no retrying a step that was
    /// half done).
    fn failed(&mut self, path: &Path, error: io::Error, source: &Path) -> Result<Outcome, Failure> {
        let answer = self.observer.error(path, &error);
        self.stop_if_cancelled()?;
        match answer {
            ErrorAnswer::Abort => Err(Failure::Io { path: path.to_path_buf(), error }),
            ErrorAnswer::Retry | ErrorAnswer::Skip => Ok(self.skip(source)),
        }
    }

    fn skip(&mut self, source: &Path) -> Outcome {
        self.count_done(source);
        Outcome::Skipped
    }

    fn count_done(&mut self, source: &Path) {
        let (items, bytes) = measure(source);
        self.progress.items_done += items;
        self.progress.bytes_done += bytes;
        self.observer.progress(&self.progress);
    }

    fn stop_if_cancelled(&self) -> Result<(), Failure> {
        if self.observer.cancelled() { Err(Failure::Cancelled) } else { Ok(()) }
    }
}

/// An I/O error at `path` as a failure (for `map_err`).
fn io_at(path: &Path) -> impl FnOnce(io::Error) -> Failure + '_ {
    move |error| Failure::Io { path: path.to_path_buf(), error }
}

/// How many entries `path` is (itself and, a folder, all in it) and how many bytes its files are; links not
/// followed.
pub fn measure(path: &Path) -> (u64, u64) {
    let Ok(meta) = fs::symlink_metadata(path) else { return (0, 0) };
    if !meta.is_dir() {
        return (1, if meta.is_file() { meta.len() } else { 0 });
    }
    let mut total = (1, 0);
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        let (items, bytes) = measure(&entry.path());
        total.0 += items;
        total.1 += bytes;
    }
    total
}

/// The first free name for `path` in its folder: "name (2).ext", "name (3).ext"… (a folder's, or a dot file's,
/// numbered at its end; a `.tar.gz`-like name's before both of its extensions).
pub fn free_name(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let is_dir = fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
    let (stem, ext) = split_name(&name, is_dir);
    (2..)
        .map(|n| path.with_file_name(format!("{stem} ({n}){ext}")))
        .find(|candidate| fs::symlink_metadata(candidate).is_err())
        .expect("a free name")
}

/// A name's stem and its extension with its dot ("" for a folder, a dot file, a name without one).
fn split_name(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    let lower = name.to_lowercase();
    for double in [".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst"] {
        if lower.ends_with(double) && name.len() > double.len() {
            return name.split_at(name.len() - double.len());
        }
    }
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

/// Where a file is written before it is whole: a hidden name beside `dest`.
fn part_name(dest: &Path) -> PathBuf {
    let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    dest.with_file_name(format!(".{name}.raf-part"))
}

#[cfg(unix)]
fn make_link(to: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(to, at)
}

#[cfg(windows)]
fn make_link(to: &Path, at: &Path) -> io::Result<()> {
    let resolved = at.parent().map_or_else(|| to.to_path_buf(), |p| p.join(to));
    if resolved.is_dir() { std::os::windows::fs::symlink_dir(to, at) } else { std::os::windows::fs::symlink_file(to, at) }
}

#[cfg(not(any(unix, windows)))]
fn make_link(_to: &Path, _at: &Path) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

#[cfg(test)]
mod tests;
pub mod trash;
