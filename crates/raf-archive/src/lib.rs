//! Raf's archives: files and folders compressed into a zip or a tar.gz ([`compress`]), telling an [`Observer`] how
//! far along they are, asking it what to do with an entry that can't be read, and stopping when it says so.
//!
//! - The archive is written under a hidden name beside where it goes and given its name only when whole, so one cut
//!   short (cancelled, failed) leaves nothing half written behind. A name taken by then is not replaced: the archive
//!   takes the first free one ("name (2).zip").
//! - Each entry goes in under its name and the folders it is in from the entry given (a folder with all it holds);
//!   its permissions and modification time go with it, a link as a link (not what it leads to).
//! - Written with pure Rust crates (zip, tar, flate2) until KompozR's own archive library comes (its stage 21).

use raf_ops::{ErrorAnswer, Failure, Job, Kind, Observer, Progress, Report};
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// How big the read pieces of a file are.
const PIECE: usize = 1 << 20;

/// Compresses `job`'s sources into the archive `job.target` (module docs). A job that isn't a compression does
/// nothing.
pub fn compress(job: &Job, observer: &dyn Observer) -> Result<Report, Failure> {
    if !job.kind.compresses() {
        return Ok(Report::default());
    }
    let mut packer = Packer { observer, progress: Progress::default(), report: Report::default() };
    let items = packer.gather(&job.sources)?;
    packer.progress.items_total = items.len() as u64;
    packer.progress.bytes_total = items.iter().filter(|i| i.meta.is_file()).map(|i| i.meta.len()).sum();
    observer.progress(&packer.progress);
    let name = job.target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let part = Part(job.target.with_file_name(format!(".{name}.raf-part")));
    let file = File::create(&part.0).map_err(|error| Failure::Io { path: job.target.clone(), error })?;
    let written = match job.kind {
        Kind::Zip => packer.zip(file, &items),
        _ => packer.tar_gz(file, &items),
    };
    written.map_err(|failure| match failure {
        Failure::Io { error, path } if path.as_os_str().is_empty() => Failure::Io { path: job.target.clone(), error },
        other => other,
    })?;
    // (a name taken meanwhile: kept, the archive under a free one)
    let target = if fs::symlink_metadata(&job.target).is_ok() { raf_ops::free_name(&job.target) } else { job.target.clone() };
    fs::rename(&part.0, &target).map_err(|error| Failure::Io { path: target.clone(), error })?;
    std::mem::forget(part);
    packer.progress.current = None;
    observer.progress(&packer.progress);
    packer.report.placed.push(target);
    Ok(packer.report)
}

/// The archive being written, removed if it isn't finished.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// An entry going into the archive: where it is, its name in it (parted by `/`, a folder's without one at its end),
/// and what it is.
struct Item {
    path: PathBuf,
    name: String,
    meta: Metadata,
}

struct Packer<'a> {
    observer: &'a dyn Observer,
    progress: Progress,
    report: Report,
}

/// A write to the archive that failed: told for the archive's path (filled in by [`compress`]).
fn archive_error(error: io::Error) -> Failure {
    Failure::Io { path: PathBuf::new(), error }
}

fn zip_error(error: zip::result::ZipError) -> Failure {
    match error {
        zip::result::ZipError::Io(error) => archive_error(error),
        other => archive_error(io::Error::other(other)),
    }
}

impl Packer<'_> {
    fn stop_if_cancelled(&self) -> Result<(), Failure> {
        if self.observer.cancelled() { Err(Failure::Cancelled) } else { Ok(()) }
    }

    /// What to do with `path`, which can't be read: true to try again, false to leave it.
    fn ask_error(&mut self, path: &Path, error: io::Error) -> Result<bool, Failure> {
        match self.observer.error(path, &error) {
            ErrorAnswer::Retry => Ok(true),
            ErrorAnswer::Skip => {
                self.report.skipped += 1;
                Ok(false)
            }
            ErrorAnswer::Abort => Err(Failure::Io { path: path.to_path_buf(), error }),
        }
    }

    /// Every entry of `sources`, a folder before what it holds (in name order).
    fn gather(&mut self, sources: &[PathBuf]) -> Result<Vec<Item>, Failure> {
        let mut items = Vec::new();
        for source in sources {
            let Some(name) = source.file_name() else { continue };
            self.walk(source, name.to_string_lossy().into_owned(), &mut items)?;
        }
        Ok(items)
    }

    fn walk(&mut self, path: &Path, name: String, items: &mut Vec<Item>) -> Result<(), Failure> {
        self.stop_if_cancelled()?;
        let meta = loop {
            match fs::symlink_metadata(path) {
                Ok(meta) => break meta,
                Err(error) => {
                    if !self.ask_error(path, error)? {
                        return Ok(());
                    }
                }
            }
        };
        let dir = meta.is_dir();
        items.push(Item { path: path.to_path_buf(), name: name.clone(), meta });
        if !dir {
            return Ok(());
        }
        let mut inside = loop {
            match fs::read_dir(path).and_then(|list| list.map(|e| e.map(|e| e.file_name())).collect::<io::Result<Vec<_>>>()) {
                Ok(names) => break names,
                Err(error) => {
                    if !self.ask_error(path, error)? {
                        return Ok(());
                    }
                }
            }
        };
        inside.sort();
        for child in inside {
            let child_name = format!("{name}/{}", child.to_string_lossy());
            self.walk(&path.join(&child), child_name, items)?;
        }
        Ok(())
    }

    /// `item` as it starts: the entry it is at told.
    fn begin(&mut self, item: &Item) -> Result<(), Failure> {
        self.stop_if_cancelled()?;
        self.progress.current = Some(item.path.clone());
        self.observer.progress(&self.progress);
        Ok(())
    }

    fn done(&mut self) {
        self.progress.items_done += 1;
        self.observer.progress(&self.progress);
    }

    /// A file opened to be read; none when it is left (what it would have counted counted done).
    fn open(&mut self, item: &Item) -> Result<Option<File>, Failure> {
        loop {
            match File::open(&item.path) {
                Ok(file) => return Ok(Some(file)),
                Err(error) => {
                    if !self.ask_error(&item.path, error)? {
                        self.progress.bytes_done += item.meta.len();
                        self.done();
                        return Ok(None);
                    }
                }
            }
        }
    }

    /// `file`'s bytes written to `out` piece by piece, each piece told, stopping when asked to.
    fn pour(&mut self, item: &Item, mut file: File, out: &mut dyn Write) -> Result<(), Failure> {
        let mut piece = vec![0u8; PIECE];
        loop {
            self.stop_if_cancelled()?;
            let read = file.read(&mut piece).map_err(|error| Failure::Io { path: item.path.clone(), error })?;
            if read == 0 {
                return Ok(());
            }
            out.write_all(&piece[..read]).map_err(archive_error)?;
            self.progress.bytes_done += read as u64;
            self.observer.progress(&self.progress);
        }
    }

    fn zip(&mut self, file: File, items: &[Item]) -> Result<(), Failure> {
        use zip::write::SimpleFileOptions;
        let mut zip = zip::ZipWriter::new(io::BufWriter::new(file));
        for item in items {
            self.begin(item)?;
            let options = SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .unix_permissions(mode_of(&item.meta))
                .last_modified_time(dos_time(item.meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            if item.meta.is_dir() {
                zip.add_directory(format!("{}/", item.name), options).map_err(zip_error)?;
            } else if item.meta.is_symlink() {
                let to = fs::read_link(&item.path).map_err(|error| Failure::Io { path: item.path.clone(), error })?;
                zip.add_symlink(item.name.clone(), to.to_string_lossy(), options).map_err(zip_error)?;
            } else if item.meta.is_file() {
                let Some(file) = self.open(item)? else { continue };
                let options = options.large_file(item.meta.len() >= u32::MAX as u64);
                zip.start_file(item.name.clone(), options).map_err(zip_error)?;
                self.pour(item, file, &mut zip)?;
            } else {
                // (a device, a pipe, a socket: not something an archive holds)
                self.report.skipped += 1;
            }
            self.done();
        }
        let out = zip.finish().map_err(zip_error)?;
        out.into_inner().map_err(|e| archive_error(e.into_error()))?.sync_all().map_err(archive_error)
    }

    fn tar_gz(&mut self, file: File, items: &[Item]) -> Result<(), Failure> {
        let gz = flate2::write::GzEncoder::new(io::BufWriter::new(file), flate2::Compression::default());
        let mut tar = tar::Builder::new(gz);
        tar.follow_symlinks(false);
        for item in items {
            self.begin(item)?;
            let mut header = tar::Header::new_gnu();
            header.set_metadata_in_mode(&item.meta, tar::HeaderMode::Complete);
            if item.meta.is_dir() {
                header.set_size(0);
                tar.append_data(&mut header, format!("{}/", item.name), io::empty()).map_err(archive_error)?;
            } else if item.meta.is_symlink() {
                let to = fs::read_link(&item.path).map_err(|error| Failure::Io { path: item.path.clone(), error })?;
                header.set_size(0);
                tar.append_link(&mut header, &item.name, &to).map_err(archive_error)?;
            } else if item.meta.is_file() {
                let Some(file) = self.open(item)? else { continue };
                // (the size the header says, read as it is: a file grown meanwhile cut there, one shrunk an error)
                let size = item.meta.len();
                header.set_size(size);
                let mut reader = Counting { packer: self, item, file: file.take(size), failed: None };
                let added = tar.append_data(&mut header, &item.name, &mut reader);
                let failed = reader.failed.take();
                if let Some(failure) = failed {
                    return Err(failure);
                }
                added.map_err(archive_error)?;
            } else {
                self.report.skipped += 1;
            }
            self.done();
        }
        let gz = tar.into_inner().map_err(archive_error)?;
        let out = gz.finish().map_err(archive_error)?;
        out.into_inner().map_err(|e| archive_error(e.into_error()))?.sync_all().map_err(archive_error)
    }
}

/// A file read into a tar: each piece told, a cancel or a read's error kept (the tar sees an error and stops).
struct Counting<'p, 'a, 'i> {
    packer: &'p mut Packer<'a>,
    item: &'i Item,
    file: io::Take<File>,
    failed: Option<Failure>,
}

impl Read for Counting<'_, '_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.packer.observer.cancelled() {
            self.failed = Some(Failure::Cancelled);
            return Err(io::Error::other("cancelled"));
        }
        match self.file.read(buf) {
            Ok(read) => {
                self.packer.progress.bytes_done += read as u64;
                self.packer.observer.progress(&self.packer.progress);
                Ok(read)
            }
            Err(error) => {
                let kind = error.kind();
                self.failed = Some(Failure::Io { path: self.item.path.clone(), error });
                Err(io::Error::from(kind))
            }
        }
    }
}

/// An entry's permissions as the archive keeps them.
#[cfg(unix)]
fn mode_of(meta: &Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o7777
}

#[cfg(not(unix))]
fn mode_of(meta: &Metadata) -> u32 {
    if meta.is_dir() { 0o755 } else { 0o644 }
}

/// A time as a zip keeps it (its date and time in UTC, at two seconds; 1980 to 2107).
fn dos_time(time: SystemTime) -> zip::DateTime {
    let secs = time.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (year, month, day) = civil(days);
    let year = year.clamp(1980, 2107) as u16;
    zip::DateTime::from_date_and_time(year, month, day, (rest / 3600) as u8, (rest % 3600 / 60) as u8, (rest % 60) as u8)
        .unwrap_or_default()
}

/// The date `days` after 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests;
