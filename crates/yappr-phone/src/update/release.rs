//! Getting a version from the project's GitHub releases. Android sees nothing
//! of it before its signature was checked against the key built into this app.
//!
//! Nothing is sent but the request itself: no version, no name, no number.

use super::{Problem, news};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fmt::Display,
    fs,
    io::{self, Read, Write},
    net::ToSocketAddrs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use yappr_link::files::{private_dir, write_private};

/// As on the desktop. GitHub leads on from there if the project has moved.
const LIST: &str = "https://api.github.com/repos/johannSo/yappr/releases";
const FILES: &str = "https://github.com/johannSo/yappr/releases/download";
const KEY: &str = include_str!("../../../../assets/release-key.pub");

/// The newest one may have no APK yet, so a few more are asked for.
const LOOKED_AT: u32 = 10;
/// Android copies the app once more and unpacks some of it.
const COPIES: u64 = 3;
/// Several times what it has today. More can't be right.
const LARGEST: u64 = 500 << 20;

/// Set from another thread to stop a download.
#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// A newer version that can be had.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub version: Version,
    pub news: Vec<String>,
    pub size: u64,
}

/// A file that is signed for its version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Genuine {
    pub file: PathBuf,
    /// In small hex letters. What is handed to Android has to have the same.
    pub sha256: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NoList {
    /// GitHub certainly wasn't asked.
    Unreached,
    Failed,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NoFile {
    Stopped,
    Problem(Problem),
}

impl From<Problem> for NoFile {
    fn from(problem: Problem) -> Self {
        Self::Problem(problem)
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    /// Nobody but the project's owner gets to see these, but it costs nothing.
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    /// Anything but "uploaded" isn't complete yet.
    #[serde(default)]
    state: Option<String>,
}

pub fn file_name(version: &Version) -> String {
    format!("yappr-{version}-android.apk")
}

fn signature_name(version: &Version) -> String {
    format!("{}.minisig", file_name(version))
}

/// What the signature has to vouch for. Without it, an old APK could be passed
/// off as a new version.
pub fn trusted_comment(version: &Version) -> String {
    format!("yappr {version} android")
}

fn parse_key(text: &str) -> Option<PublicKey> {
    let line = text.lines().map(str::trim).find(|l| l.starts_with("RW"))?;
    PublicKey::from_base64(line).ok()
}

fn agent(https_only: bool) -> ureq::Agent {
    // The certificates that browsers trust. Ones that someone added to the
    // phone don't count.
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(yappr_link::tls::provider())
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        // Also where GitHub leads on to.
        .https_only(https_only)
        .user_agent("yappr")
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Whether there is an address for the computer in this URL.
fn is_known(url: &str) -> bool {
    let url: Option<ureq::http::Uri> = url.parse().ok();
    url.as_ref()
        .and_then(|url| url.host())
        .is_some_and(|host| (host, 443).to_socket_addrs().is_ok())
}

/// Whether nobody can have received the request.
fn unreached(e: &ureq::Error) -> bool {
    use ureq::{Error, Timeout};
    match e {
        Error::HostNotFound | Error::ConnectionFailed => true,
        Error::Timeout(when) => matches!(when, Timeout::Resolve | Timeout::Connect),
        Error::Io(e) => matches!(
            e.kind(),
            io::ErrorKind::ConnectionRefused
                | io::ErrorKind::NetworkUnreachable
                | io::ErrorKind::HostUnreachable
                | io::ErrorKind::NetworkDown
                // Android doesn't let this app into the network.
                | io::ErrorKind::PermissionDenied
        ),
        _ => false,
    }
}

/// Where versions come from, and whose signature counts.
#[derive(Clone)]
pub struct Source {
    agent: ureq::Agent,
    list: String,
    files: String,
    key: PublicKey,
    /// Bytes that are free in a folder.
    free: fn(&Path) -> u64,
}

impl Source {
    /// The project's own releases. A finished app knows no other source.
    /// `None` without a key.
    pub fn official() -> Option<Self> {
        Some(Self {
            agent: agent(true),
            list: LIST.to_owned(),
            files: FILES.to_owned(),
            key: parse_key(KEY)?,
            free: free_space,
        })
    }

    /// A pretended GitHub, only for tests and apps built for them.
    #[cfg(debug_assertions)]
    pub fn pretended(address: &str, key: &str, free: Option<fn(&Path) -> u64>) -> Option<Self> {
        Some(Self {
            agent: agent(false),
            list: format!("{address}/releases"),
            files: format!("{address}/download"),
            key: parse_key(key)?,
            free: free.unwrap_or(free_space),
        })
    }

    /// The highest finished version above `installed` that has a signed APK.
    ///
    /// The APK is added to a release later than the rest, and those before
    /// this could be checked have no signature. Both are passed over.
    pub fn newest(&self, installed: &Version) -> Result<Option<Offer>, NoList> {
        // Without a network not even the name is found. A request that fails
        // because of it looks like one that broke off.
        if !is_known(&self.list) {
            log::info!("can't ask for a new version: no network");
            return Err(NoList::Unreached);
        }
        let url = format!("{}?per_page={LOOKED_AT}", self.list);
        let request = self
            .agent
            .get(&url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28");
        let response = request.call().map_err(|e| {
            log::info!("can't ask for a new version: {e}");
            if unreached(&e) {
                NoList::Unreached
            } else {
                NoList::Failed
            }
        })?;
        let failed = |e: &dyn Display| {
            log::info!("can't read what versions there are: {e}");
            NoList::Failed
        };
        // 403 and 429 mean that too many phones behind one address asked. It
        // is over in an hour, and the next question comes a day later.
        let status = response.status().as_u16();
        if status != 200 {
            return Err(failed(&format!("GitHub answered {status}")));
        }
        let mut body = Vec::new();
        let mut reader = response.into_body().into_reader().take(4 << 20);
        reader.read_to_end(&mut body).map_err(|e| failed(&e))?;
        let releases: Vec<Release> = serde_json::from_slice(&body).map_err(|e| failed(&e))?;
        Ok(releases
            .iter()
            .filter_map(offer)
            .filter(|o| o.version > *installed)
            .max_by(|a, b| a.version.cmp(&b.version)))
    }

    /// Whether the file is here. It is still checked before it's used.
    pub fn is_here(offer: &Offer, dir: &Path) -> bool {
        dir.join(file_name(&offer.version)).is_file()
            && dir.join(signature_name(&offer.version)).is_file()
    }

    /// Puts the signed APK into `dir`, or takes the one that is there.
    /// `progress` is told how many percent have arrived.
    pub fn get(
        &self,
        offer: &Offer,
        dir: &Path,
        stop: &Stop,
        progress: &mut dyn FnMut(u32),
    ) -> Result<Genuine, NoFile> {
        let version = &offer.version;
        let file = dir.join(file_name(version));
        let kept = dir.join(signature_name(version));
        if Self::is_here(offer, dir) {
            let genuine = fs::read(&kept)
                .map_err(unsaved)
                .and_then(|text| self.check(version, &text, &file));
            if let Ok(sha256) = genuine {
                return Ok(Genuine { file, sha256 });
            }
        }
        // Whatever else is there is of no use any more.
        let _ = fs::remove_dir_all(dir);

        // A small file, so a missing one shows before the large download.
        let signature = self.small(version)?;
        self.signature(version, &signature)?;
        private_dir(dir).map_err(unsaved)?;
        if (self.free)(dir) < offer.size.saturating_mul(COPIES) {
            return Err(Problem::Space.into());
        }
        // A stopped one may still be writing for a moment.
        let part = dir.join(format!("{:p}.part", Arc::as_ptr(&stop.0)));
        let result = self
            .large(offer, &part, stop, progress)
            .and_then(|()| Ok(self.check(version, &signature, &part)?))
            .and_then(|sha256| {
                if stop.is_stopped() {
                    return Err(NoFile::Stopped);
                }
                write_private(&kept, &signature).map_err(unsaved)?;
                fs::rename(&part, &file).map_err(unsaved)?;
                Ok(Genuine { file, sha256 })
            });
        if result.is_err() {
            let _ = fs::remove_file(&part);
        }
        result
    }

    fn call(&self, version: &Version, name: &str) -> Result<ureq::Body, Problem> {
        let url = format!("{}/v{version}/{name}", self.files);
        let response = self.agent.get(&url).call().map_err(|e| {
            log::info!("{name}: {e}");
            Problem::Offline
        })?;
        match response.status().as_u16() {
            200 => Ok(response.into_body()),
            status => {
                log::info!("{name}: answered {status}");
                Err(match status {
                    404 | 410 => Problem::Gone,
                    _ => Problem::Busy,
                })
            }
        }
    }

    fn small(&self, version: &Version) -> Result<Vec<u8>, Problem> {
        let body = self.call(version, &signature_name(version))?;
        let mut bytes = Vec::new();
        let mut reader = body.into_reader().take(16 << 10);
        reader.read_to_end(&mut bytes).map_err(|e| {
            log::info!("the signature: {e}");
            Problem::Offline
        })?;
        Ok(bytes)
    }

    fn large(
        &self,
        offer: &Offer,
        part: &Path,
        stop: &Stop,
        progress: &mut dyn FnMut(u32),
    ) -> Result<(), NoFile> {
        let mut body = self
            .call(&offer.version, &file_name(&offer.version))?
            .into_reader();
        let mut out = fs::File::create(part).map_err(unsaved)?;
        let mut buffer = vec![0; 128 << 10];
        let mut have = 0;
        let mut told = u32::MAX;
        loop {
            if stop.is_stopped() {
                return Err(NoFile::Stopped);
            }
            let n = body.read(&mut buffer).map_err(|e| {
                log::info!("the download broke off: {e}");
                Problem::Offline
            })?;
            if n == 0 {
                break;
            }
            have += n as u64;
            if have > offer.size {
                break;
            }
            out.write_all(&buffer[..n]).map_err(unsaved)?;
            let percent = (have * 100 / offer.size) as u32;
            if percent != told {
                told = percent;
                progress(percent);
            }
        }
        if have != offer.size {
            log::warn!("{have} bytes came instead of {}", offer.size);
            return Err(Problem::Damaged.into());
        }
        out.sync_all().map_err(unsaved)?;
        Ok(())
    }

    /// Reads a signature and what it says about itself.
    fn signature(&self, version: &Version, text: &[u8]) -> Result<Signature, Problem> {
        let signature = std::str::from_utf8(text)
            .ok()
            .and_then(|t| Signature::decode(t).ok());
        match signature {
            Some(s) if s.trusted_comment() == trusted_comment(version) => Ok(s),
            Some(_) => {
                log::error!("the signature is for something else");
                Err(Problem::NotGenuine)
            }
            None => {
                log::error!("the signature can't be read");
                Err(Problem::NotGenuine)
            }
        }
    }

    /// Whether `file` is what the project signed as `version`. The checksum is
    /// taken from the same bytes.
    fn check(&self, version: &Version, signature: &[u8], file: &Path) -> Result<String, Problem> {
        let signature = self.signature(version, signature)?;
        let refused = |e: minisign_verify::Error| {
            log::error!("the update isn't signed with this project's key: {e}");
            Problem::NotGenuine
        };
        let mut check = self.key.verify_stream(&signature).map_err(refused)?;
        let mut hash = Sha256::new();
        let mut file = fs::File::open(file).map_err(unsaved)?;
        let mut buffer = vec![0; 1 << 20];
        loop {
            match file.read(&mut buffer).map_err(unsaved)? {
                0 => break,
                n => {
                    check.update(&buffer[..n]);
                    hash.update(&buffer[..n]);
                }
            }
        }
        // This covers the trusted comment as well.
        check.finalize().map_err(refused)?;
        Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
    }
}

fn offer(release: &Release) -> Option<Offer> {
    let tag = &release.tag_name;
    let version: Version = tag.strip_prefix('v').unwrap_or(tag).parse().ok()?;
    if release.draft || release.prerelease || !version.pre.is_empty() || !version.build.is_empty() {
        return None;
    }
    let size = |name: String| {
        let complete = |a: &&Asset| a.state.as_deref().is_none_or(|s| s == "uploaded");
        let mut assets = release.assets.iter().filter(complete);
        assets.find(|a| a.name == name).map(|a| a.size)
    };
    size(signature_name(&version))?;
    let size = size(file_name(&version)).filter(|s| (1..=LARGEST).contains(s))?;
    let news = news::short(release.body.as_deref().unwrap_or_default());
    Some(Offer {
        version,
        news,
        size,
    })
}

fn unsaved(e: impl Into<anyhow::Error>) -> Problem {
    let e = e.into();
    log::warn!("the update can't be saved: {e:#}");
    let mut kinds = e
        .chain()
        .filter_map(|c| c.downcast_ref::<io::Error>())
        .map(io::Error::kind);
    if kinds.any(|k| matches!(k, io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded)) {
        Problem::Space
    } else {
        Problem::Storage
    }
}

fn free_space(path: &Path) -> u64 {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return u64::MAX;
    };
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: a valid C string and room for the answer.
    if unsafe { libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return u64::MAX;
    }
    // SAFETY: filled in, since the call succeeded.
    let stat = unsafe { stat.assume_init() };
    // With 32 bits these are smaller numbers.
    #[allow(clippy::unnecessary_cast)]
    let (blocks, size) = (stat.f_bavail as u64, stat.f_frsize as u64);
    blocks * size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_app_knows_only_the_project() {
        let source = Source::official().expect("there is a key");
        assert!(source.agent.config().https_only());
        assert!(
            source
                .list
                .starts_with("https://api.github.com/repos/johannSo/yappr/")
        );
        assert!(
            source
                .files
                .starts_with("https://github.com/johannSo/yappr/releases/")
        );
    }

    #[test]
    fn nothing_goes_over_plain_http() {
        let official = agent(true).get("http://127.0.0.1:1/x").call();
        assert!(matches!(official, Err(ureq::Error::RequireHttpsOnly(_))));
    }

    #[test]
    fn names_say_what_is_inside() {
        let version = "1.2.3".parse().unwrap();
        assert_eq!(file_name(&version), "yappr-1.2.3-android.apk");
        assert_eq!(signature_name(&version), "yappr-1.2.3-android.apk.minisig");
        assert_eq!(trusted_comment(&version), "yappr 1.2.3 android");
    }
}
