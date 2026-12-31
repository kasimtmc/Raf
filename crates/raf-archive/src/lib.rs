//! Raf's archives, by KompozR's archive library (`kompoz-archive`): files and folders compressed into a zip, a
//! tar.gz, a tar.xz or a tar.zst ([`compress`]), and archives unpacked into a folder ([`extract`]), telling Raf's
//! [`Observer`] how far along they are, asking it what to do with a name taken or an entry that can't be read or
//! written, and stopping when it says so.
//!
//! - What is written goes under a hidden name beside where it goes (`.name.raf-part`) and is given its name only
//!   when whole, so one cut short (cancelled, failed) leaves nothing half written behind; a name taken by then is not
//!   replaced: it takes the first free one ("name (2).zip").
//! - An archive holding one entry at its top is unpacked beside it as that entry (a name taken asked about); one
//!   holding more, into a new folder named after it ("photos.zip": "photos", a free name where that is taken).
//! - KompozR checks every path and link of an archive (nothing written outside the folder) and refuses zip bombs.

use kompoz_archive::ops as k;
use kompoz_archive::{Archive, CreateOptions, ExtractOptions, Format, Limits};
use raf_ops::{Answer, Conflict, Decision, ErrorAnswer, Failure, Job, Kind, Observer, Progress, Report};
use std::io;
use std::path::{Path, PathBuf};

/// The suffix of what is being written's hidden name.
const PART: &str = "raf-part";

/// Whether `path` is an archive by its name that this build unpacks.
pub fn is_archive(path: &Path) -> bool {
    Format::for_name(path).is_some_and(Format::is_available)
}

/// Compresses `job`'s sources into the archive `job.target` (module docs). A job that isn't a compression does
/// nothing.
pub fn compress(job: &Job, observer: &dyn Observer) -> Result<Report, Failure> {
    let format = match job.kind {
        Kind::Zip => Format::Zip,
        Kind::TarGz => Format::TarGz,
        Kind::TarXz => Format::TarXz,
        Kind::TarZst => Format::TarZst,
        _ => return Ok(Report::default()),
    };
    let options = CreateOptions::default().with_part_suffix(PART.into());
    let report = kompoz_archive::create(&job.sources, &job.target, format, &options, &Told(observer))
        .map_err(|f| failure(f, &job.target))?;
    Ok(Report { placed: report.placed, skipped: report.skipped })
}

/// Unpacks each of `job`'s sources (archives) into the folder `job.target` (module docs). A job that isn't an
/// extraction does nothing.
pub fn extract(job: &Job, observer: &dyn Observer) -> Result<Report, Failure> {
    let mut report = Report::default();
    if job.kind != Kind::Extract {
        return Ok(report);
    }
    let told = Told(observer);
    let options = ExtractOptions::default().with_part_suffix(PART.into());
    for source in &job.sources {
        let archive = loop {
            match Archive::open_with(source, Limits::default(), &told) {
                Ok(archive) => break Some(archive),
                Err(k::Failure::Cancelled) => return Err(Failure::Cancelled),
                Err(k::Failure::Failed { error, .. }) => {
                    let error = io_error(&error);
                    match observer.error(source, &error) {
                        ErrorAnswer::Retry => continue,
                        ErrorAnswer::Skip => break None,
                        ErrorAnswer::Abort => return Err(Failure::Io { path: source.clone(), error }),
                    }
                }
            }
        };
        let Some(archive) = archive else {
            report.skipped += 1;
            continue;
        };
        let top: Vec<String> = archive.list("").iter().map(|e| e.path.clone()).collect();
        let done = if top.len() == 1 {
            archive.extract(&top, &job.target, &options, &told)
        } else {
            let folder = free(&job.target.join(stem_of(source)));
            archive.extract_all(&folder, &options, &told).map(|r| k::Report { placed: vec![folder.clone()], ..r })
        };
        let done = done.map_err(|f| failure(f, source))?;
        report.placed.extend(done.placed);
        report.skipped += done.skipped;
    }
    Ok(report)
}

/// `path` where nothing has that name; else the first free name beside it.
fn free(path: &Path) -> PathBuf {
    if std::fs::symlink_metadata(path).is_ok() { raf_ops::free_name(path) } else { path.to_path_buf() }
}

/// An archive's name without its archive extension ("photos.tar.gz": "photos").
fn stem_of(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lower = name.to_lowercase();
    let ext = Format::for_name(path).map(Format::extension).unwrap_or_default();
    let stem = if !ext.is_empty() && lower.ends_with(ext) && name.len() > ext.len() {
        &name[..name.len() - ext.len()]
    } else {
        name.rsplit_once('.').map(|(s, _)| s).filter(|s| !s.is_empty()).unwrap_or(&name)
    };
    stem.to_string()
}

fn io_error(error: &kompoz_archive::Error) -> io::Error {
    io::Error::other(error.to_string())
}

/// KompozR's failure as Raf's, told for `fallback` where it names no path.
fn failure(failure: k::Failure, fallback: &Path) -> Failure {
    match failure {
        k::Failure::Cancelled => Failure::Cancelled,
        k::Failure::Failed { path, error } => {
            let path = if path.as_os_str().is_empty() { fallback.to_path_buf() } else { path };
            Failure::Io { path, error: io_error(&error) }
        }
    }
}

/// Raf's observer as KompozR's.
struct Told<'a>(&'a dyn Observer);

impl k::Observer for Told<'_> {
    fn progress(&self, p: &k::Progress) {
        self.0.progress(&Progress {
            items_done: p.items_done,
            items_total: p.items_total,
            bytes_done: p.bytes_done,
            bytes_total: p.bytes_total,
            current: p.current.clone(),
        });
    }

    fn conflict(&self, c: &k::Conflict) -> k::Decision {
        let conflict = Conflict { source: c.source.clone(), existing: c.existing.clone(), folders: c.folders };
        let Decision { answer, for_all } = self.0.conflict(&conflict);
        let answer = match answer {
            Answer::Replace => k::Answer::Replace,
            Answer::Skip => k::Answer::Skip,
            Answer::KeepBoth => k::Answer::KeepBoth,
            Answer::Merge => k::Answer::Merge,
        };
        k::Decision { answer, for_all }
    }

    fn error(&self, path: &Path, error: &kompoz_archive::Error) -> k::ErrorAnswer {
        match self.0.error(path, &io_error(error)) {
            ErrorAnswer::Retry => k::ErrorAnswer::Retry,
            ErrorAnswer::Skip => k::ErrorAnswer::Skip,
            ErrorAnswer::Abort => k::ErrorAnswer::Abort,
        }
    }

    fn cancelled(&self) -> bool {
        self.0.cancelled()
    }
}

#[cfg(test)]
mod tests;
