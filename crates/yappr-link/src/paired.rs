//! The computers this device may use, in a file that only this user can read.

use crate::{
    files::write_private,
    protocol::{About, Credentials, Kind},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system has random numbers");
    bytes
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub fn fingerprint(certificate: &[u8]) -> [u8; 32] {
    Sha256::digest(certificate).into()
}

/// A list kept in a JSON file that only this user can read.
pub struct Kept<T> {
    path: PathBuf,
    list: Mutex<Vec<T>>,
}

impl<T: Serialize + DeserializeOwned + Clone> Kept<T> {
    pub fn load(path: PathBuf) -> Result<Self> {
        let list = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .with_context(|| format!("{} is damaged", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e).with_context(|| format!("can't read {}", path.display())),
        };
        Ok(Self {
            path,
            list: Mutex::new(list),
        })
    }

    pub fn lock(&self) -> MutexGuard<'_, Vec<T>> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn change<R>(&self, f: impl FnOnce(&mut Vec<T>) -> R) -> Result<R> {
        let mut list = self.lock();
        let mut changed = list.clone();
        let result = f(&mut changed);
        write_private(&self.path, &serde_json::to_vec_pretty(&changed)?)?;
        *list = changed;
        Ok(result)
    }
}

/// Names come from other computers and end up on the screen.
pub fn clean(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    match name.trim() {
        "" => "computer".to_owned(),
        name => name.to_owned(),
    }
}

impl About {
    pub fn cleaned(self) -> Self {
        Self {
            name: clean(&self.name),
            kind: self.kind,
        }
    }
}

/// A computer this one may use.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    /// The one that worked last comes first.
    pub addresses: Vec<String>,
    /// SHA-256 of its certificate, in hexadecimal.
    pub fingerprint: String,
    pub credentials: Credentials,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Server({} {:?})", self.name, self.addresses)
    }
}

pub struct Servers(Kept<Server>);

impl Servers {
    pub fn load(dir: &Path) -> Result<Self> {
        Kept::load(dir.join("servers.json")).map(Self)
    }

    pub fn list(&self) -> Vec<Server> {
        self.0.lock().clone()
    }

    /// Adds one, or replaces it after pairing again.
    pub fn put(&self, server: Server) -> Result<()> {
        self.0
            .change(|list| match list.iter_mut().find(|s| s.id == server.id) {
                Some(known) => *known = server,
                None => list.push(server),
            })
    }

    /// Keeps what a connection learned about one, unless it was removed or
    /// paired again meanwhile.
    pub fn update(&self, server: Server) -> Result<()> {
        self.0.change(|list| {
            let same = |s: &&mut Server| s.id == server.id && s.credentials == server.credentials;
            if let Some(known) = list.iter_mut().find(same) {
                *known = server;
            }
        })
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        self.0.change(|list| list.retain(|s| s.id != id))
    }
}
