//! Raf's own updates, as Konrul's are: the latest release on GitHub (kasimtmc/Raf), and one of its files downloaded
//! with its SHA-256 checked against the release's SHA256SUMS. Which file a copy takes, and what is done with it (the
//! AppImage replaced, the package installed, the APK handed to Android's installer), is the app's.
//!
//! Blocking: called off the UI thread.

use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/kasimtmc/Raf/releases/latest";

/// A release newer than the running Raf.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Its version ("0.2.0": the tag without its "v").
    pub version: String,
    /// Its notes (Markdown) and its page.
    pub notes: String,
    pub page: String,
    pub assets: Vec<Asset>,
}

/// A file of a release.
#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

impl Release {
    /// Its file whose name ends with `ending`.
    pub fn asset(&self, ending: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name.ends_with(ending))
    }

    /// Its SHA256SUMS.
    pub fn sums(&self) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == "SHA256SUMS")
    }
}

/// What went wrong, for the app to say in its words.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// GitHub (or the file's server) couldn't be reached.
    Network(String),
    /// It answered with this HTTP status.
    Http(u16),
    /// The release has no SHA256SUMS, or it doesn't name the file.
    NoSum,
    /// The file came down, but its SHA-256 isn't the one SHA256SUMS gives.
    Corrupt,
    /// Stopped by the user.
    Cancelled,
    /// The file couldn't be written.
    Disk(String),
}

fn client() -> Result<reqwest::blocking::Client, Error> {
    // (rustls with ring, as Konrul's)
    static PROVIDER: Once = Once::new();
    PROVIDER.call_once(|| {
        // (ring, as Konrul's: rustls 0.23.48 deprecated it for having no post-quantum key exchange, which aws-lc-rs
        // has, a C library that is heavier to build for Android)
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
    let builder = reqwest::blocking::Client::builder()
        .user_agent(concat!("Raf/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        // (a stalled connection fails instead of hanging; a whole download may take longer)
        .timeout(None::<Duration>);
    // On Android reqwest's platform verifier would want JNI set up: the system's own certificate store is read.
    #[cfg(target_os = "android")]
    let builder = builder.tls_certs_only(android_roots()?);
    builder.build().map_err(|e| Error::Network(e.to_string()))
}

/// The certificate authorities Android trusts: the Conscrypt APEX's store (Android 14 and later, updated with the
/// system), else the older system one.
#[cfg(target_os = "android")]
fn android_roots() -> Result<Vec<reqwest::Certificate>, Error> {
    for dir in ["/apex/com.android.conscrypt/cacerts", "/system/etc/security/cacerts"] {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let roots: Vec<_> = entries
            .flatten()
            .filter_map(|e| std::fs::read(e.path()).ok())
            .filter_map(|pem| reqwest::Certificate::from_pem(&pem).ok())
            .collect();
        if !roots.is_empty() {
            return Ok(roots);
        }
    }
    Err(Error::Network("no certificate authorities on this device".into()))
}

fn network(e: reqwest::Error) -> Error {
    match e.status() {
        Some(status) => Error::Http(status.as_u16()),
        None => Error::Network(e.to_string()),
    }
}

/// `candidate` newer than `current`: their numbers compared one by one, a suffix ("-beta.1") left out.
pub fn newer(candidate: &str, current: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.split(['-', '+']).next().unwrap_or_default().split('.').map(|p| p.parse().unwrap_or(0)).collect()
    };
    let (a, b) = (parts(candidate), parts(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// The latest published release, when it is newer than `current`.
pub fn check(current: &str) -> Result<Option<Release>, Error> {
    let response = client()?
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(network)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None); // (no release published yet)
    }
    if !response.status().is_success() {
        return Err(Error::Http(response.status().as_u16()));
    }
    let body = response.text().map_err(network)?;
    Ok(release_of(&body).filter(|r| newer(&r.version, current)))
}

/// GitHub's answer for a release, read; none for a draft, a pre-release or one without a tag.
fn release_of(body: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_owned();
    if version.is_empty() || v["draft"] == true || v["prerelease"] == true {
        return None;
    }
    let text = |a: &serde_json::Value, k: &str| a[k].as_str().unwrap_or_default().to_owned();
    let assets = v["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| Asset { name: text(a, "name"), url: text(a, "browser_download_url"), size: a["size"].as_u64().unwrap_or(0) })
        .collect();
    Some(Release { version, notes: text(&v, "body"), page: text(&v, "html_url"), assets })
}

/// The SHA-256 SHA256SUMS's `list` gives for `name`.
fn sum_in(list: &str, name: &str) -> Option<String> {
    list.lines()
        .filter_map(|l| l.split_once(char::is_whitespace))
        .find(|(_, file)| file.trim().trim_start_matches('*') == name)
        .map(|(sum, _)| sum.trim().to_ascii_lowercase())
}

/// `asset` of `release` downloaded into `dir` (written under a `.part` name until it is whole and checked), its
/// path; `progress` is told how much came of how much, and `stop` stops it.
pub fn download(
    release: &Release,
    asset: &Asset,
    dir: &Path,
    progress: impl Fn(u64, u64),
    stop: &AtomicBool,
) -> Result<PathBuf, Error> {
    let name = Path::new(&asset.name).file_name().and_then(|n| n.to_str()).filter(|n| !n.is_empty()).ok_or(Error::NoSum)?;
    let http = client()?;
    let sums = release.sums().ok_or(Error::NoSum)?;
    let list = http.get(&sums.url).send().and_then(|r| r.error_for_status()).and_then(|r| r.text()).map_err(network)?;
    let expected = sum_in(&list, name).ok_or(Error::NoSum)?;
    std::fs::create_dir_all(dir).map_err(|e| Error::Disk(e.to_string()))?;
    let mut response = http.get(&asset.url).send().and_then(|r| r.error_for_status()).map_err(network)?;
    let total = response.content_length().unwrap_or(asset.size);
    let part = dir.join(format!("{name}.part"));
    let mut file = std::fs::File::create(&part).map_err(|e| Error::Disk(e.to_string()))?;
    let mut hash = Sha256::new();
    let (mut done, mut buffer) = (0u64, vec![0u8; 256 * 1024]);
    progress(0, total);
    loop {
        if stop.load(Ordering::Relaxed) {
            drop(file);
            let _ = std::fs::remove_file(&part);
            return Err(Error::Cancelled);
        }
        let read = response.read(&mut buffer).map_err(|e| Error::Network(e.to_string()))?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
        file.write_all(&buffer[..read]).map_err(|e| Error::Disk(e.to_string()))?;
        done += read as u64;
        progress(done, total.max(done));
    }
    file.flush().map_err(|e| Error::Disk(e.to_string()))?;
    drop(file);
    let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if digest != expected {
        let _ = std::fs::remove_file(&part);
        return Err(Error::Corrupt);
    }
    let target = dir.join(name);
    std::fs::rename(&part, &target).map_err(|e| Error::Disk(e.to_string()))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_by_their_numbers() {
        assert!(newer("0.1.1", "0.1.0"));
        assert!(newer("0.10.0", "0.9.9"));
        assert!(newer("1.0", "0.99.1"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("0.0.9", "0.1.0"));
        assert!(!newer("0.1.0-beta.1", "0.1.0"));
    }

    #[test]
    fn a_release_is_read_from_githubs_answer() {
        let body = r#"{"tag_name":"v0.2.0","draft":false,"prerelease":false,"body":"Notes","html_url":"https://github.com/kasimtmc/Raf/releases/tag/v0.2.0",
            "assets":[{"name":"raf-0.2.0-linux-x86_64.deb","browser_download_url":"https://x/raf-0.2.0-linux-x86_64.deb","size":10},
                      {"name":"SHA256SUMS","browser_download_url":"https://x/SHA256SUMS","size":1}]}"#;
        let r = release_of(body).unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.asset("-linux-x86_64.deb").unwrap().size, 10);
        assert!(r.sums().is_some());
        assert!(release_of(&body.replace(r#""prerelease":false"#, r#""prerelease":true"#)).is_none());
        assert!(release_of(&body.replace(r#""draft":false"#, r#""draft":true"#)).is_none());
    }

    #[test]
    fn a_files_sum_is_found_in_sha256sums() {
        let list = "ABC123  raf-0.2.0-linux-x86_64.deb\ndef456 *raf-0.2.0-android-arm64.apk\n";
        assert_eq!(sum_in(list, "raf-0.2.0-linux-x86_64.deb").as_deref(), Some("abc123"));
        assert_eq!(sum_in(list, "raf-0.2.0-android-arm64.apk").as_deref(), Some("def456"));
        assert_eq!(sum_in(list, "raf-0.2.0-linux-x86_64.rpm"), None);
    }
}
