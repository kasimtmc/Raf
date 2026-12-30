//! What an entry looks like in a list: a picture of what it holds where one can be made (a picture's own, a video's
//! frame, a song's cover, a PDF's first page), else its type's icon in its type's colour. The pictures are made a few
//! at a time, small, and kept: the last few hundred in memory, all of them on disk in Raf's cache folder
//! (`~/.cache/com.plyg.raf/thumbs` on Linux, the least recently used going first past its size), a JPEG each (a PNG
//! where it is see-through), by path, size and time changed — what shows them at once the next time, after a restart
//! too. Where none could be made an empty file is kept, so it isn't tried again until the file changes (not for a
//! video: the system's decoders may change).

use kompoz::coroutines::with_background;
use kompoz::file_icons::FileType;
use kompoz::prelude::*;
use raf_vfs::{Entry, Kind};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use kompoz::graphics::{CompressFormat, ExifOrientationPolicy};
use kompoz::platform::image_loader::DiskCache;
use kompoz::ui::platform::ImageRequestSize;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::SystemTime;

/// What picture an entry can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thumb {
    /// A picture: itself.
    Picture,
    /// A video: a frame from its first second.
    Video,
    /// A song: the cover in its tags.
    Cover,
    /// A PDF: its first page.
    Pdf,
    /// A picture on a device of Konrul's: the small one Konrul makes there.
    Remote,
    /// None: its icon.
    None,
}

/// The kind of file an entry is, as its icon and colour say (by its name; a folder, or a link to one, a folder).
pub fn type_of(entry: &Entry) -> FileType {
    match entry.kind {
        _ if entry.is_dir_like() => FileType::Folder,
        Kind::Other => FileType::Unknown,
        _ => FileType::of_file_name(&entry.name),
    }
}

/// The pictures the platform's image loader reads (a vector picture, SVG, is drawn as its icon).
const PICTURES: [&str; 9] = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "heic", "heif", "avif"];

/// The videos and songs whose picture Konrul makes on their device (`files.thumb`'s).
const REMOTE_MEDIA: [&str; 28] = [
    "mp4", "mkv", "webm", "mov", "avi", "m4v", "3gp", "wmv", "flv", "ts", "mts", "m2ts", "mpg", "mpeg", // videos
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "aac", "wav", "wma", "alac", "aiff", "aif", "ape", "wv", // songs
];

/// Whether a device's file is a video or a song Konrul makes a picture of.
pub fn is_remote_media(entry: &Entry) -> bool {
    matches!(type_of(entry), FileType::Video | FileType::Audio) && entry.extension().is_some_and(|e| REMOTE_MEDIA.contains(&e.as_str()))
}

/// What picture `entry` can have.
pub fn thumb_of(entry: &Entry) -> Thumb {
    if entry.kind != Kind::File {
        return Thumb::None;
    }
    // (a device's file is read through Konrul, not by its path: a picture's, a video's frame and a song's cover,
    // which Konrul makes small there)
    if crate::konrul::is_remote(&entry.path) {
        let picture = type_of(entry) == FileType::Image && entry.extension().is_some_and(|e| PICTURES.contains(&e.as_str()));
        return if picture || is_remote_media(entry) { Thumb::Remote } else { Thumb::None };
    }
    match type_of(entry) {
        FileType::Image if entry.extension().is_some_and(|e| PICTURES.contains(&e.as_str())) => Thumb::Picture,
        FileType::Video => Thumb::Video,
        FileType::Audio => Thumb::Cover,
        FileType::Pdf => Thumb::Pdf,
        _ => Thumb::None,
    }
}

/// An entry's icon (coolicons'): a link to a file its link's, else its type's.
pub fn icon_of(entry: &Entry) -> ImageVector {
    if let Kind::Link { to_dir: false } = entry.kind {
        return crate::icons::link();
    }
    use crate::icons as i;
    match type_of(entry) {
        FileType::Folder => i::folder(),
        FileType::Image => i::image_file(),
        FileType::Video => i::video(),
        FileType::Audio => i::audio(),
        FileType::Pdf => i::pdf(),
        FileType::Archive => i::archive(),
        FileType::Code => i::code(),
        FileType::Text => i::text(),
        FileType::Document => i::document(),
        FileType::Spreadsheet => i::spreadsheet(),
        FileType::Presentation => i::presentation(),
        FileType::Ebook => i::book(),
        FileType::Apk => i::android(),
        FileType::Font => i::font(),
        FileType::Executable => i::terminal(),
        FileType::DiskImage => i::hard_drive(),
        FileType::Calendar => i::calendar(),
        FileType::Contact => i::contacts(),
        FileType::Email => i::mail(),
        FileType::Subtitles => i::captions(),
        FileType::Database => i::database(),
        FileType::Model => i::box_3d(),
        FileType::Key => i::key(),
        FileType::Unknown => i::file(),
    }
}

/// The colour of a type's icon, a light theme's or a dark one's (a folder's is the theme's own: none here).
pub fn tint_of(kind: FileType, dark: bool) -> Option<Color> {
    let (light, night): (u32, u32) = match kind {
        FileType::Folder | FileType::Unknown => return None,
        FileType::Image => (0xFF7C4DFF, 0xFFB9A2FF),
        FileType::Video => (0xFFE0395F, 0xFFFF8FA8),
        FileType::Audio => (0xFFEF6C00, 0xFFFFB870),
        FileType::Pdf => (0xFFD32F2F, 0xFFFF8A80),
        FileType::Archive => (0xFF8D6E63, 0xFFD2B4A6),
        FileType::Code => (0xFF00897B, 0xFF64D8CB),
        FileType::Text => (0xFF546E7A, 0xFFA7BCC7),
        FileType::Document => (0xFF1E6FD9, 0xFF8DB8FF),
        FileType::Spreadsheet => (0xFF2E7D32, 0xFF81C784),
        FileType::Presentation => (0xFFE65100, 0xFFFFAB66),
        FileType::Ebook => (0xFF795548, 0xFFC4A99D),
        FileType::Apk => (0xFF2E9E5E, 0xFF7EE2A8),
        FileType::Font => (0xFF5E35B1, 0xFFB39DDB),
        FileType::Executable => (0xFF455A64, 0xFFB0BEC5),
        FileType::DiskImage => (0xFF8E24AA, 0xFFD69BE3),
        FileType::Calendar => (0xFFC2185B, 0xFFF48FB1),
        FileType::Contact => (0xFF0277BD, 0xFF81D4FA),
        FileType::Email => (0xFF1565C0, 0xFF90CAF9),
        FileType::Subtitles => (0xFF00838F, 0xFF80DEEA),
        FileType::Database => (0xFF6D4C41, 0xFFBCAAA4),
        FileType::Model => (0xFFAD1457, 0xFFF06292),
        FileType::Key => (0xFFB28704, 0xFFFFE082),
    };
    Some(Color::from_argb(if dark { night } else { light }))
}

/// A picture made of what a file holds, small.
pub type Made = ImageBitmap;

/// What a picture is kept by: the file, and when it last changed (a changed file's made again).
pub type Key = (PathBuf, Option<SystemTime>);

/// How many pictures are kept in memory (the oldest let go first), how many are made at a time, how much the disk
/// keeps.
const KEPT: usize = 240;
const AT_ONCE: usize = 3;
const ON_DISK: u64 = 256 * 1024 * 1024;

/// The pictures kept in memory (none where none could be made) and the order they came in.
type Kept = (HashMap<Key, Option<Made>>, VecDeque<Key>);

thread_local! {
    /// The pictures made, none where none could be (not tried again), and their order.
    static MADE: RefCell<Kept> = RefCell::new((HashMap::new(), VecDeque::new()));
    /// How many are being made now.
    static MAKING: Cell<usize> = const { Cell::new(0) };
}

/// Raf's own cache folder: on Linux `$XDG_CACHE_HOME/com.plyg.raf` (`~/.cache/com.plyg.raf`), beside its settings'
/// `~/.config/com.plyg.raf`; on a phone the app's cache, which the system clears with it; elsewhere the system's.
pub(crate) fn cache_folder() -> Option<PathBuf> {
    let id = kompoz::app_id!();
    if cfg!(target_os = "linux") {
        let var = |v: &str| std::env::var_os(v).filter(|s| !s.is_empty()).map(PathBuf::from);
        return var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache"))).map(|c| c.join(id));
    }
    kompoz::platform::system::app_cache_directory(id)
}

/// The disk the pictures are kept on: Raf's cache folder's `thumbs` (none where there is no cache).
fn disk() -> Option<&'static DiskCache> {
    static DISK: OnceLock<Option<DiskCache>> = OnceLock::new();
    DISK.get_or_init(|| cache_folder().map(|d| DiskCache::new(d.join("thumbs"), ON_DISK))).as_ref()
}

/// A picture's name on the disk: the file, how big, when it changed.
fn disk_key(key: &Key, size: i32) -> String {
    let when = key.1.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    format!("{}\0{size}\0{when}", key.0.display())
}

/// The picture kept in memory for `key`: none if none was made yet; `Some(None)` where none could be.
pub fn kept(key: &Key) -> Option<Option<Made>> {
    MADE.with(|m| m.borrow().0.get(key).cloned())
}

fn keep(key: Key, made: Option<Made>) {
    MADE.with(|m| {
        let (map, order) = &mut *m.borrow_mut();
        if map.insert(key.clone(), made).is_none() {
            order.push_back(key);
        }
        while order.len() > KEPT {
            if let Some(old) = order.pop_front() {
                map.remove(&old);
            }
        }
    });
}

/// A picture file's bytes decoded to fit in `size` × `size`, turned upright as its EXIF says.
fn decoded(bytes: &[u8], size: i32) -> Option<ImageBitmap> {
    let request = ImageRequestSize {
        width: size,
        height: size,
        exif_orientation: ExifOrientationPolicy::RespectPerformant,
        jpeg_dct_scaling: true,
        ..ImageRequestSize::default()
    };
    kompoz::platform::image_loader::decode(bytes, request)
}

/// A place among the [`AT_ONCE`] pictures being made, given back as it is dropped: also where what waits for the
/// picture is gone before it is made (its card scrolled out of the grid, its future dropped midway), which would
/// otherwise keep the place for good and, after [`AT_ONCE`] such, leave every later picture waiting.
struct Making;

impl Making {
    /// A place, as soon as fewer than [`AT_ONCE`] pictures are being made.
    async fn take() -> Making {
        while MAKING.get() >= AT_ONCE {
            kompoz::coroutines::delay_ms(40).await;
        }
        MAKING.set(MAKING.get() + 1);
        Making
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        MAKING.set(MAKING.get().saturating_sub(1));
    }
}

/// `bitmap` as a file's bytes: a JPEG, a PNG where it is see-through.
fn encoded(bitmap: &ImageBitmap) -> Option<Vec<u8>> {
    if bitmap.has_alpha() {
        bitmap.encode_to_byte_array(CompressFormat::PNG, 100)
    } else {
        bitmap.encode_to_byte_array(CompressFormat::JPEG, 85)
    }
}

/// Makes the picture of `entry` (`thumb` says which), about `size` px on its longer side (read from the disk where
/// it was made before), and keeps it; waits while [`AT_ONCE`] others are being made.
pub async fn make(entry: Entry, thumb: Thumb, size: i32) -> Option<Made> {
    let key: Key = (entry.path.clone(), entry.modified);
    let _place = Making::take().await;
    let name = disk_key(&key, size);
    let path = entry.path.clone();
    // (from the disk: `Some(None)` where it was tried before and none could be made)
    let on_disk = {
        let name = name.clone();
        with_background(move || disk()?.get(&name).map(|bytes| if bytes.is_empty() { None } else { decoded(&bytes, size) }))
            .await
    };
    // (a device's picture Konrul couldn't be asked for now, offline or slow: not kept as none, so asked again)
    let mut passing = false;
    let made = match on_disk {
        Some(made) => made,
        None => {
            let made = match thumb {
                Thumb::Remote => {
                    let media = is_remote_media(&entry);
                    let answer = with_background(move || crate::konrul::thumb(&path, size, media)).await;
                    passing = matches!(&answer, Err(code) if code != "no_thumb" && code != "not_a_picture");
                    let bytes = answer.ok();
                    with_background(move || decoded(&bytes?, size)).await
                }
                Thumb::Video => {
                    let uri = path.to_string_lossy().into_owned();
                    named_args!(kompoz::media_player::load_video_thumbnail(uri, 1000, max_size = size)).await
                }
                Thumb::Picture => with_background(move || decoded(&std::fs::read(&path).ok()?, size)).await,
                Thumb::Cover => with_background(move || {
                    let tags = kompoz::audio_tags::AudioTags::read(&path).ok()?;
                    decoded(&tags.front_cover()?.data, size)
                })
                .await,
                Thumb::Pdf => with_background(move || {
                    let document = kompoz::pdf::PdfRenderer::open(&path.to_string_lossy()).ok()?;
                    let page = document.open_page(0).ok()?;
                    // (fitted in `size` × `size`, its shape kept)
                    let width = if page.width() >= page.height() {
                        size
                    } else {
                        (size as f32 * page.width() / page.height().max(1.0)).round() as i32
                    };
                    let (width, height) = page.size_at_width(width.max(1));
                    page.render(width, height, kompoz::pdf::PdfRenderMode::ForDisplay).ok()
                })
                .await,
                Thumb::None => None,
            };
            // (a video none could be made of not kept as such: what decodes it is the system's, which may get it)
            let kept = made.clone();
            if kept.is_some() || (thumb != Thumb::Video && !passing) {
                with_background(move || {
                    if let Some(disk) = disk() {
                        disk.put(&name, &kept.as_ref().and_then(encoded).unwrap_or_default());
                    }
                })
                .await;
            }
            made
        }
    };
    if !passing {
        keep(key, made.clone());
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Entry {
        Entry { name: name.to_string(), path: PathBuf::from(name), kind: Kind::File, size: 0, modified: None, created: None, hidden: false }
    }

    #[test]
    fn a_place_is_given_back_when_its_making_is_dropped_midway() {
        // (a card scrolled away while its picture is made: its future dropped, the place among AT_ONCE freed)
        let making = async {
            let _place = Making::take().await;
            std::future::pending::<()>().await;
        };
        let mut making = Box::pin(making);
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(making.as_mut().poll(&mut context).is_pending());
        assert_eq!(MAKING.get(), 1);
        drop(making);
        assert_eq!(MAKING.get(), 0);
    }

    #[test]
    fn what_picture_each_kind_of_file_has() {
        assert_eq!(thumb_of(&file("deniz.JPG")), Thumb::Picture);
        assert_eq!(thumb_of(&file("çizim.svg")), Thumb::None);
        assert_eq!(thumb_of(&file("tatil.mp4")), Thumb::Video);
        assert_eq!(thumb_of(&file("şarkı.flac")), Thumb::Cover);
        assert_eq!(thumb_of(&file("Sinfonia #20.flac")), Thumb::Cover);
        assert_eq!(thumb_of(&file("ne?.pdf")), Thumb::Pdf);
        assert_eq!(thumb_of(&file("kılavuz.pdf")), Thumb::Pdf);
        assert_eq!(thumb_of(&file("notlar.txt")), Thumb::None);
        let remote = |name: &str| Entry { path: crate::konrul::device_path("d").join(name), ..file(name) };
        assert_eq!(thumb_of(&remote("deniz.jpg")), Thumb::Remote);
        assert_eq!(thumb_of(&remote("tatil.mp4")), Thumb::Remote);
        assert_eq!(thumb_of(&remote("şarkı.flac")), Thumb::Remote);
        assert_eq!(thumb_of(&remote("kılavuz.pdf")), Thumb::None);
        let folder = Entry { kind: Kind::Dir, ..file("Belgeler") };
        assert_eq!(thumb_of(&folder), Thumb::None);
        assert_eq!(type_of(&folder), FileType::Folder);
    }

    #[test]
    fn each_type_but_a_folder_has_its_colour_in_both_themes() {
        for kind in FileType::entries() {
            let none = matches!(kind, FileType::Folder | FileType::Unknown);
            assert_eq!(tint_of(*kind, false).is_none(), none, "{kind:?}");
            assert_eq!(tint_of(*kind, true).is_none(), none, "{kind:?}");
        }
    }

    #[test]
    fn a_picture_on_disk_is_named_by_its_file_size_and_time() {
        let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(5);
        let key: Key = (PathBuf::from("/a/b.jpg"), Some(at));
        assert_eq!(disk_key(&key, 256), "/a/b.jpg\u{0}256\u{0}5000000000");
        assert_ne!(disk_key(&key, 256), disk_key(&(key.0.clone(), None), 256));
        assert_ne!(disk_key(&key, 256), disk_key(&key, 128));
    }

    #[test]
    fn the_oldest_pictures_are_let_go_first() {
        for n in 0..KEPT + 5 {
            keep((PathBuf::from(format!("{n}")), None), None);
        }
        assert!(kept(&(PathBuf::from("0"), None)).is_none());
        assert_eq!(kept(&(PathBuf::from(format!("{}", KEPT + 4)), None)).map(|m| m.is_none()), Some(true));
    }
}
