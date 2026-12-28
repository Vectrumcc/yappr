//! Getting a version from the project's GitHub releases. Nothing is unpacked
//! before its signature is checked against the key built into this program.

use super::install::Installed;
use crate::{
    download::{self, DownloadError, Stop},
    net::protocol::UpdateProblem,
    paths::private_dir,
    subprocess,
};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const RELEASES: &str = "https://api.github.com/repos/johannSo/yappr/releases";
const KEY: &str = include_str!("../../../../assets/release-key.pub");
/// Unpacked, a version takes about this many times its archive.
const UNPACKED: u64 = 5;

#[derive(Clone)]
pub struct Source {
    agent: ureq::Agent,
    releases: String,
    key: PublicKey,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
}

/// "x86_64-linux"
fn target() -> String {
    format!("{}-linux", std::env::consts::ARCH)
}

pub fn archive_name(version: &Version) -> String {
    format!("yappr-{version}-{}.tar.gz", target())
}

/// What the signature has to vouch for. Without it, an old archive could be
/// passed off as a new version.
pub fn trusted_comment(version: &Version) -> String {
    format!("yappr {version} {}", target())
}

fn parse_key(text: &str) -> Option<PublicKey> {
    let line = text.lines().map(str::trim).find(|l| l.starts_with("RW"))?;
    PublicKey::from_base64(line).ok()
}

impl Source {
    /// `None` until the project has a key.
    pub fn official() -> Option<Self> {
        Self::new(RELEASES, KEY)
    }

    pub fn new(releases: &str, key: &str) -> Option<Self> {
        Some(Self {
            agent: download::agent(),
            releases: releases.to_owned(),
            key: parse_key(key)?,
        })
    }

    fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, UpdateProblem> {
        let failed = |e: &dyn std::fmt::Display| {
            log::info!("{url}: {e}");
            UpdateProblem::Connection
        };
        let response = self.agent.get(url).call().map_err(|e| failed(&e))?;
        match response.status().as_u16() {
            200 => {}
            404 => return Err(UpdateProblem::Failed),
            status => return Err(failed(&format!("answered {status}"))),
        }
        let mut body = Vec::new();
        let mut reader = response.into_body().into_reader().take(limit + 1);
        reader.read_to_end(&mut body).map_err(|e| failed(&e))?;
        if body.len() as u64 > limit {
            return Err(UpdateProblem::Failed);
        }
        Ok(body)
    }

    fn release(&self, which: &str) -> Result<Release, UpdateProblem> {
        let body = self.get(&format!("{}/{which}", self.releases), 4 << 20)?;
        serde_json::from_slice(&body).map_err(|e| {
            log::warn!("the list of releases can't be read: {e}");
            UpdateProblem::Failed
        })
    }

    /// The newest finished release, if it has something for this computer.
    pub fn latest(&self) -> Result<Option<Version>, UpdateProblem> {
        let release = match self.release("latest") {
            // Nothing was released yet.
            Err(UpdateProblem::Failed) => return Ok(None),
            other => other?,
        };
        let version = release.tag_name.trim_start_matches('v').parse().ok();
        Ok(version.filter(|v: &Version| {
            let name = archive_name(v);
            v.pre.is_empty() && release.assets.iter().any(|a| a.name == name)
        }))
    }

    /// Gets exactly `version` and puts it beside the ones already here.
    pub fn install(
        &self,
        version: &Version,
        installed: &Installed,
        stop: &Stop,
        progress: &mut dyn FnMut(u32),
    ) -> Result<(), UpdateProblem> {
        if installed.version(version).is_dir() {
            return Ok(());
        }
        let release = self.release(&format!("tags/v{version}"))?;
        let name = archive_name(version);
        let asset = |name: &str| {
            let found = release.assets.iter().find(|a| a.name == name);
            found.ok_or_else(|| {
                log::warn!("version {version} has no {name}");
                UpdateProblem::Failed
            })
        };
        let archive = asset(&name)?;
        // A small file, so a missing one shows before the large download.
        let Ok(signature) = asset(&format!("{name}.minisig")) else {
            log::warn!("version {version} isn't signed");
            return Err(UpdateProblem::NotGenuine);
        };
        let signature = self.get(&signature.browser_download_url, 16 << 10)?;
        let signature = self.signature(version, &signature)?;

        let downloads = installed.downloads();
        private_dir(&downloads).map_err(problem)?;
        if download::free_space(&downloads) < archive.size.saturating_mul(1 + UNPACKED) {
            return Err(UpdateProblem::DiskFull);
        }
        let file = downloads.join(&name);
        let mut told = u32::MAX;
        let mut percent = |have: u64| {
            let percent = (have * 95 / archive.size.max(1)) as u32;
            if percent != told {
                told = percent;
                progress(percent);
            }
        };
        download::fetch_unchecked(
            &self.agent,
            &archive.browser_download_url,
            archive.size,
            &file,
            stop,
            &mut percent,
        )
        .map_err(|e| match e {
            DownloadError::DiskFull => UpdateProblem::DiskFull,
            DownloadError::Connection(_) => UpdateProblem::Connection,
            DownloadError::Damaged => UpdateProblem::NotGenuine,
            DownloadError::File(_) | DownloadError::Cancelled => {
                log::warn!("the update can't be downloaded: {e}");
                UpdateProblem::Failed
            }
        })?;
        progress(95);
        let result = self
            .verify(&file, &signature)
            .and_then(|()| unpack(&file, version, installed));
        let _ = fs::remove_file(&file);
        result
    }

    /// Reads a signature and what it says about itself.
    fn signature(&self, version: &Version, text: &[u8]) -> Result<Signature, UpdateProblem> {
        let signature = std::str::from_utf8(text)
            .ok()
            .and_then(|t| Signature::decode(t).ok());
        match signature {
            Some(s) if s.trusted_comment() == trusted_comment(version) => Ok(s),
            Some(s) => {
                log::error!(
                    "the signature is for something else: {}",
                    s.trusted_comment()
                );
                Err(UpdateProblem::NotGenuine)
            }
            None => {
                log::error!("the signature can't be read");
                Err(UpdateProblem::NotGenuine)
            }
        }
    }

    fn verify(&self, file: &Path, signature: &Signature) -> Result<(), UpdateProblem> {
        let refused = |e: minisign_verify::Error| {
            log::error!("the update isn't signed with this project's key: {e}");
            UpdateProblem::NotGenuine
        };
        let mut check = self.key.verify_stream(signature).map_err(refused)?;
        let mut file = fs::File::open(file).map_err(problem)?;
        let mut buffer = vec![0; 1 << 20];
        loop {
            match file.read(&mut buffer).map_err(problem)? {
                0 => break,
                n => check.update(&buffer[..n]),
            }
        }
        // This covers the trusted comment as well.
        check.finalize().map_err(refused)
    }
}

fn problem(e: impl Into<anyhow::Error>) -> UpdateProblem {
    let e = e.into();
    let full = e.chain().filter_map(|c| c.downcast_ref::<io::Error>());
    let full = full
        .map(io::Error::kind)
        .any(|k| matches!(k, io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded));
    log::warn!("the update can't be installed: {e:#}");
    if full {
        UpdateProblem::DiskFull
    } else {
        UpdateProblem::Failed
    }
}

/// The new version's folder appears only when it is complete.
fn unpack(file: &Path, version: &Version, installed: &Installed) -> Result<(), UpdateProblem> {
    let folder = installed.versions().join(".unpacking");
    let _ = fs::remove_dir_all(&folder);
    let result = unpack_into(file, version, &folder)
        .and_then(|inside| fs::rename(inside, installed.version(version)).map_err(problem));
    let _ = fs::remove_dir_all(&folder);
    // SAFETY: always safe to call. A power cut must not leave empty files.
    unsafe { libc::sync() };
    result
}

fn unpack_into(file: &Path, version: &Version, folder: &Path) -> Result<PathBuf, UpdateProblem> {
    fs::create_dir_all(folder).map_err(problem)?;
    let file = io::BufReader::new(fs::File::open(file).map_err(problem)?);
    tar::Archive::new(flate2::read::GzDecoder::new(file))
        .unpack(folder)
        .map_err(problem)?;
    let inside = folder.join(format!("yappr-{version}"));
    // Finds out about missing libraries while nothing has changed yet.
    let program = inside.join("yappr");
    let ask = || {
        let mut command = Command::new(&program);
        command.arg("--version");
        subprocess::run(command, None, Duration::from_secs(20))
    };
    let mut output = ask();
    // A helper started while the file was written holds it open for a moment.
    for _ in 0..40 {
        let busy = |e: &io::Error| e.kind() == io::ErrorKind::ExecutableFileBusy;
        if !output.as_ref().is_err_and(busy) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        output = ask();
    }
    let says = output.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    match says {
        Ok(says) if says == format!("yappr {version}") => Ok(inside),
        other => {
            log::error!("the new version doesn't run: {other:?}");
            Err(UpdateProblem::DidntStart)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_no_updater_without_a_key() {
        assert!(parse_key("# none yet\n").is_none());
        assert!(parse_key("untrusted comment: x\nRWnonsense\n").is_none());
        let key = "untrusted comment: minisign public key\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3\n";
        assert!(parse_key(key).is_some());
    }

    #[test]
    fn names_say_what_is_inside() {
        let version = "1.2.3".parse().unwrap();
        assert_eq!(archive_name(&version), "yappr-1.2.3-x86_64-linux.tar.gz");
        assert_eq!(trusted_comment(&version), "yappr 1.2.3 x86_64-linux");
    }
}
