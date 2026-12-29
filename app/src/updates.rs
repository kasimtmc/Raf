//! Raf's own updates, as Konrul's: its latest release on GitHub looked for 20 s after it starts and twice a day (or
//! by hand), shown on Settings' card; "Update" downloads the release's file for this kind of copy (checked against
//! its SHA256SUMS, `raf-update`) and puts it in place:
//!
//! - Android: handed to Android's package installer (Raf's own `UpdateProvider`, which asks the user to confirm);
//! - an AppImage: written beside the running one, then renamed over it;
//! - Arch's package, the .deb, the .rpm: installed by pacman, apt (dpkg) or dnf (zypper, rpm) through pkexec;
//! - the .tar.gz: copied over the folder it was put in (`~/.local`, or `/usr/local` through pkexec).
//!
//! A Flatpak is updated by Flatpak, a copy built from the source tree from its release page: their card offers that
//! page only. After an install on a computer the card offers a restart (a file manager may be copying files).

use kompoz::prelude::*;
use raf_update::{Error, Release};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// How soon after starting, and how often, Raf looks for a release by itself.
pub const FIRST_CHECK_MS: u64 = 20_000;
pub const CHECK_EVERY_MS: u64 = 12 * 3600 * 1000;

/// The running Raf's version (`RAF_UPDATE_FROM`, on a computer: as if it were that one, to try an update).
pub fn current() -> String {
    std::env::var("RAF_UPDATE_FROM").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}

/// How this copy was installed, so which release file updates it and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The release's APK.
    Android,
    /// An AppImage, at its path.
    AppImage(PathBuf),
    Flatpak,
    /// Arch's package (raf-bin), the .deb, the .rpm: under /usr.
    Pacman,
    Deb,
    Rpm,
    /// The .tar.gz put in a folder (`~/.local` or `/usr/local`: its `bin`, `lib`, `share`).
    Tar(PathBuf),
    /// Built from the source tree (or installed in a way Raf can't tell): its release page only.
    Source,
}

impl Kind {
    /// This copy's kind.
    pub fn here() -> Kind {
        if cfg!(target_os = "android") {
            return Kind::Android;
        }
        let exe = std::env::current_exe().ok().and_then(|e| std::fs::canonicalize(&e).ok()).unwrap_or_default();
        let env = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let home = env("HOME").map(PathBuf::from);
        kind_of(&exe, &env, home.as_deref(), &|what| match what {
            Record::Pacman => std::fs::read_dir("/var/lib/pacman/local")
                .map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("raf-bin-")))
                .unwrap_or(false),
            Record::Deb => Path::new("/var/lib/dpkg/info/raf.list").exists(),
            Record::Rpm => run(&["rpm", "-q", "--quiet", "raf"]) == Some(0),
        })
    }

    /// The end of the release file's name this kind takes (the names KompozR's packager gives them).
    pub fn ending(&self) -> Option<&'static str> {
        Some(match self {
            Kind::Android => "-android-arm64.apk",
            Kind::AppImage(_) => "-linux-x86_64.AppImage",
            Kind::Pacman => "-x86_64.pkg.tar.zst",
            Kind::Deb => "-linux-x86_64.deb",
            Kind::Rpm => "-linux-x86_64.rpm",
            Kind::Tar(_) => "-linux-x86_64.tar.gz",
            Kind::Flatpak | Kind::Source => return None,
        })
    }

    /// What starts the new Raf after an install on a computer.
    fn launcher(&self) -> Option<PathBuf> {
        match self {
            Kind::AppImage(image) => Some(image.clone()),
            Kind::Pacman | Kind::Deb | Kind::Rpm => Some(PathBuf::from("/usr/bin/raf")),
            Kind::Tar(prefix) => Some(prefix.join("bin/raf")),
            _ => None,
        }
    }
}

/// A package manager's record of an installed `raf` Raf looks for.
#[derive(Clone, Copy)]
enum Record {
    Pacman,
    Deb,
    Rpm,
}

/// The kind of a copy whose program is `exe` (its real path), in an environment `env` gives, `has` telling
/// whether a package manager has a record of it.
fn kind_of(exe: &Path, env: &dyn Fn(&str) -> Option<String>, home: Option<&Path>, has: &dyn Fn(Record) -> bool) -> Kind {
    if env("FLATPAK_ID").is_some() {
        return Kind::Flatpak;
    }
    if let Some(image) = env("APPIMAGE") {
        return Kind::AppImage(PathBuf::from(image));
    }
    if exe.starts_with("/usr/lib/raf") {
        for (record, kind) in [(Record::Pacman, Kind::Pacman), (Record::Deb, Kind::Deb), (Record::Rpm, Kind::Rpm)] {
            if has(record) {
                return kind;
            }
        }
        return Kind::Source;
    }
    let local = home.map(|h| h.join(".local"));
    for prefix in local.into_iter().chain([PathBuf::from("/usr/local")]) {
        if exe.starts_with(prefix.join("lib/raf")) {
            return Kind::Tar(prefix);
        }
    }
    Kind::Source
}

/// What went wrong, for the card to say.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    Network,
    Http(u16),
    NoSum,
    Corrupt,
    Cancelled,
    Disk(String),
    /// The release has no file for this copy.
    NoFile,
    NoPkexec,
    /// The installer (or pkexec) ended with this code.
    Refused(i32),
    /// Android: Raf isn't allowed to install apps yet (its settings page was opened).
    Allow,
    /// Android's installer said this.
    Android(String),
}

impl From<Error> for Problem {
    fn from(e: Error) -> Problem {
        match e {
            Error::Network(_) => Problem::Network,
            Error::Http(code) => Problem::Http(code),
            Error::NoSum => Problem::NoSum,
            Error::Corrupt => Problem::Corrupt,
            Error::Cancelled => Problem::Cancelled,
            Error::Disk(e) => Problem::Disk(e),
        }
    }
}

/// Where the updates stand.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    Installing,
    /// Installed on a computer: a restart opens it.
    Installed,
    /// Handed to Android's installer, which asks the user.
    Confirm,
    CheckFailed(Problem),
    Failed(Problem),
}

/// The card's state: the status and the release found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    pub status: Status,
    pub release: Option<Release>,
}

thread_local! {
    static STATE: MutableState<Update> = mutable_state_of(Update::default());
    static BUSY: RefCell<bool> = const { RefCell::new(false) };
}

/// How much of the file came down, of how much; whether to stop.
static DONE: AtomicU64 = AtomicU64::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);
static STOP: AtomicBool = AtomicBool::new(false);

/// The state, as the card reads it.
pub fn state() -> MutableState<Update> {
    STATE.with(|s| s.clone())
}

/// How much of the download came, of how much.
pub fn progress() -> (u64, u64) {
    (DONE.load(Ordering::Relaxed), TOTAL.load(Ordering::Relaxed))
}

/// Stops the download.
pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
}

fn set(change: impl FnOnce(&mut Update)) {
    let state = state();
    let mut now = state.peek();
    change(&mut now);
    state.set(now);
}

/// The busy flag taken (none while something else checks or updates).
fn take() -> bool {
    BUSY.with(|b| !b.replace(true))
}

fn give() {
    BUSY.with(|b| *b.borrow_mut() = false);
}

/// Looks for a release: by hand (`quiet` false) the card shows it checking and what went wrong; by itself it keeps a
/// release already found and says nothing of a failure.
pub async fn check(quiet: bool) {
    // (nothing to look for once a release is installed, or while Android's installer asks)
    if matches!(state().peek().status, Status::Installed | Status::Confirm) || !take() {
        return;
    }
    let found = state().peek().status == Status::Available;
    if !quiet || !found {
        set(|u| u.status = Status::Checking);
    }
    let version = current();
    let answer = with_context_background(Dispatchers::IO, move || async move { raf_update::check(&version) }).await;
    set(|u| match answer {
        Ok(Some(release)) => {
            u.release = Some(release);
            u.status = Status::Available;
        }
        Ok(None) => u.status = Status::Current,
        Err(_) if quiet => u.status = if found { Status::Available } else { Status::Idle },
        Err(e) => u.status = Status::CheckFailed(e.into()),
    });
    give();
}

/// Downloads the release's file for this copy and installs it; `conflict` and `failed` are what Android's installer
/// says when the installed Raf has another key, or when it fails (`%1$s` its words).
pub async fn update(conflict: String, failed: String) {
    let Some(release) = state().peek().release else { return };
    if !take() {
        return;
    }
    let kind = Kind::here();
    let Some(asset) = kind.ending().and_then(|e| release.asset(e)).cloned() else {
        set(|u| u.status = Status::Failed(Problem::NoFile));
        give();
        return;
    };
    let Some(dir) = crate::thumbs::cache_folder().map(|c| c.join("updates")) else {
        set(|u| u.status = Status::Failed(Problem::Disk("no cache folder".into())));
        give();
        return;
    };
    DONE.store(0, Ordering::Relaxed);
    TOTAL.store(asset.size, Ordering::Relaxed);
    STOP.store(false, Ordering::Relaxed);
    set(|u| u.status = Status::Downloading);
    let texts = Texts { conflict, failed };
    let done = with_context_background(Dispatchers::IO, move || async move {
        // (what an earlier update left)
        let _ = std::fs::remove_dir_all(&dir);
        let file = raf_update::download(
            &release,
            &asset,
            &dir,
            |done, total| {
                DONE.store(done, Ordering::Relaxed);
                TOTAL.store(total, Ordering::Relaxed);
            },
            &STOP,
        )?;
        install(&kind, &file, &texts)
    })
    .await;
    set(|u| {
        u.status = match done {
            Ok(()) if cfg!(target_os = "android") => Status::Confirm,
            Ok(()) => Status::Installed,
            Err(Problem::Cancelled) => Status::Available,
            Err(p) => Status::Failed(p),
        }
    });
    give();
}

/// Starts the new Raf as this one ends (a computer's, after an install).
pub fn restart() {
    let Some(launcher) = Kind::here().launcher() else { return };
    let wait = format!("while kill -0 {} 2>/dev/null; do sleep 0.2; done; exec \"$0\"", std::process::id());
    if std::process::Command::new("sh").arg("-c").arg(wait).arg(&launcher).spawn().is_ok() {
        std::process::exit(0);
    }
}

/// The words Android's installer says, from Raf's texts (its receiver has none of its own).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct Texts {
    conflict: String,
    failed: String,
}

fn run(argv: &[&str]) -> Option<i32> {
    std::process::Command::new(argv[0]).args(&argv[1..]).status().ok().and_then(|s| s.code())
}

fn has_program(name: &str) -> bool {
    run(&["sh", "-c", &format!("command -v {name} >/dev/null")]) == Some(0)
}

/// `argv` run (through pkexec when `root`), its exit code as a problem when it isn't 0.
fn privileged(root: bool, argv: &[&str]) -> Result<(), Problem> {
    let mut all = Vec::with_capacity(argv.len() + 1);
    if root {
        if !has_program("pkexec") {
            return Err(Problem::NoPkexec);
        }
        all.push("pkexec");
    }
    all.extend_from_slice(argv);
    match run(&all) {
        Some(0) => Ok(()),
        code => Err(Problem::Refused(code.unwrap_or(-1))),
    }
}

/// `file`, downloaded and checked, put in place for `kind`.
#[cfg_attr(not(target_os = "android"), allow(unused_variables))]
fn install(kind: &Kind, file: &Path, texts: &Texts) -> Result<(), Problem> {
    let path = file.to_string_lossy().to_string();
    match kind {
        #[cfg(target_os = "android")]
        Kind::Android => android_install(&path, texts),
        Kind::AppImage(image) => {
            // Beside it first, then renamed over it (the running one keeps its open file).
            let next = image.with_file_name(format!(".{}.new", image.file_name().unwrap_or_default().to_string_lossy()));
            let disk = |e: std::io::Error| Problem::Disk(e.to_string());
            std::fs::copy(file, &next).map_err(disk)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o755)).map_err(disk)?;
            }
            std::fs::rename(&next, image).map_err(disk)
        }
        Kind::Pacman => privileged(true, &["pacman", "-U", "--noconfirm", &path]),
        Kind::Deb if has_program("apt-get") => privileged(true, &["apt-get", "install", "-y", "--allow-downgrades", &path]),
        Kind::Deb => privileged(true, &["dpkg", "-i", &path]),
        Kind::Rpm if has_program("dnf") => privileged(true, &["dnf", "install", "-y", &path]),
        Kind::Rpm if has_program("zypper") => privileged(true, &["zypper", "--non-interactive", "install", "--allow-unsigned-rpm", &path]),
        Kind::Rpm => privileged(true, &["rpm", "-U", "--replacepkgs", &path]),
        Kind::Tar(prefix) => {
            // Unpacked beside the download, then its bin, lib and share copied over the folder (each file removed
            // first: the running program can't be written over).
            let unpacked = file.with_extension("unpacked");
            let _ = std::fs::remove_dir_all(&unpacked);
            std::fs::create_dir_all(&unpacked).map_err(|e| Problem::Disk(e.to_string()))?;
            privileged(false, &["tar", "-xzf", &path, "-C", &unpacked.to_string_lossy(), "--strip-components=1"])?;
            let (bin, lib, share) = (unpacked.join("bin"), unpacked.join("lib"), unpacked.join("share"));
            let root = !std::env::var_os("HOME").is_some_and(|h| prefix.starts_with(h));
            privileged(root, &[
                "cp",
                "-a",
                "--remove-destination",
                &bin.to_string_lossy(),
                &lib.to_string_lossy(),
                &share.to_string_lossy(),
                &prefix.to_string_lossy(),
            ])
        }
        _ => Err(Problem::NoFile),
    }
}

/// The APK handed to Android's package installer through Raf's own provider (UpdateProvider.kt): "" when the
/// installer took it, "allow" when Raf may not install apps yet (the page that allows it opened), else what failed.
#[cfg(target_os = "android")]
fn android_install(path: &str, texts: &Texts) -> Result<(), Problem> {
    use kompoz::ui::content_resolver::ContentResolver;
    let extras = Bundle::new();
    extras.put_string("conflict", Some(texts.conflict.clone()));
    extras.put_string("failed", Some(texts.failed.clone()));
    let answer = ContentResolver::default()
        .try_call_authority("com.plyg.raf.updates", "install", Some(path), Some(&extras))
        .map_err(|e| Problem::Android(e.to_string()))?
        .and_then(|b| b.get_string("result"))
        .unwrap_or_else(|| "no answer".to_string());
    match answer.as_str() {
        "" => Ok(()),
        "allow" => Err(Problem::Allow),
        _ => Err(Problem::Android(answer)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(exe: &str, vars: &[(&str, &str)], records: &[&str]) -> Kind {
        let vars: Vec<(String, String)> = vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let env = move |name: &str| vars.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
        let records: Vec<String> = records.iter().map(|r| r.to_string()).collect();
        let has = move |r: Record| {
            let name = match r {
                Record::Pacman => "pacman",
                Record::Deb => "deb",
                Record::Rpm => "rpm",
            };
            records.iter().any(|r| r == name)
        };
        kind_of(Path::new(exe), &env, Some(Path::new("/home/k")), &has)
    }

    #[test]
    fn a_copys_kind_is_told_by_where_it_is() {
        assert_eq!(kind("/app/bin/raf", &[("FLATPAK_ID", "com.plyg.raf")], &[]), Kind::Flatpak);
        assert_eq!(
            kind("/tmp/.mount_raf/usr/lib/raf/raf", &[("APPIMAGE", "/home/k/Raf.AppImage")], &[]),
            Kind::AppImage(PathBuf::from("/home/k/Raf.AppImage"))
        );
        assert_eq!(kind("/usr/lib/raf/raf", &[], &["pacman", "deb"]), Kind::Pacman);
        assert_eq!(kind("/usr/lib/raf/raf", &[], &["deb"]), Kind::Deb);
        assert_eq!(kind("/usr/lib/raf/raf", &[], &["rpm"]), Kind::Rpm);
        assert_eq!(kind("/usr/lib/raf/raf", &[], &[]), Kind::Source);
        assert_eq!(kind("/home/k/.local/lib/raf/raf", &[], &[]), Kind::Tar(PathBuf::from("/home/k/.local")));
        assert_eq!(kind("/usr/local/lib/raf/raf", &[], &[]), Kind::Tar(PathBuf::from("/usr/local")));
        assert_eq!(kind("/home/k/src/Raf/target/debug/raf", &[], &["pacman"]), Kind::Source);
    }

    #[test]
    fn each_kind_takes_its_own_file() {
        let names = [
            "raf-0.2.0-android-arm64.apk",
            "raf-0.2.0-linux-x86_64.AppImage",
            "raf-0.2.0-linux-x86_64.AppImage.zsync",
            "raf-bin-0.2.0-1-x86_64.pkg.tar.zst",
            "raf-0.2.0-linux-x86_64.deb",
            "raf-0.2.0-linux-x86_64.rpm",
            "raf-0.2.0-linux-x86_64.tar.gz",
            "raf-0.2.0-linux-x86_64.flatpak",
        ];
        let release = Release {
            version: "0.2.0".into(),
            notes: String::new(),
            page: String::new(),
            assets: names.iter().map(|n| raf_update::Asset { name: n.to_string(), url: String::new(), size: 0 }).collect(),
        };
        let take = |k: Kind| release.asset(k.ending().unwrap()).map(|a| a.name.clone());
        assert_eq!(take(Kind::Android).as_deref(), Some("raf-0.2.0-android-arm64.apk"));
        assert_eq!(take(Kind::AppImage(PathBuf::new())).as_deref(), Some("raf-0.2.0-linux-x86_64.AppImage"));
        assert_eq!(take(Kind::Pacman).as_deref(), Some("raf-bin-0.2.0-1-x86_64.pkg.tar.zst"));
        assert_eq!(take(Kind::Deb).as_deref(), Some("raf-0.2.0-linux-x86_64.deb"));
        assert_eq!(take(Kind::Rpm).as_deref(), Some("raf-0.2.0-linux-x86_64.rpm"));
        assert_eq!(take(Kind::Tar(PathBuf::new())).as_deref(), Some("raf-0.2.0-linux-x86_64.tar.gz"));
        assert_eq!(Kind::Flatpak.ending(), None);
        assert_eq!(Kind::Source.ending(), None);
    }
}
