//! Connection history, `servers.json` version 1 (design B2.7).

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{logger, server_url};

pub const FILE_VERSION: u64 = 1;
pub const MAX_REMOTES: usize = 20;

/// Where the shell connects: the local server or a remote origin.
///
/// On the wire (IPC and snapshots) this is `{ "kind": "local" }` or
/// `{ "kind": "remote", "url": "<origin>" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "TargetWire", into = "TargetWire")]
pub enum Target {
    Local,
    Remote(String),
}

#[derive(Serialize, Deserialize)]
struct TargetWire {
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

impl From<Target> for TargetWire {
    fn from(target: Target) -> Self {
        match target {
            Target::Local => TargetWire { kind: "local".into(), url: None },
            Target::Remote(url) => TargetWire { kind: "remote".into(), url: Some(url) },
        }
    }
}

impl TryFrom<TargetWire> for Target {
    type Error = String;

    fn try_from(wire: TargetWire) -> Result<Self, Self::Error> {
        match (wire.kind.as_str(), wire.url) {
            ("local", _) => Ok(Target::Local),
            ("remote", Some(url)) => Ok(Target::Remote(url)),
            _ => Err("unknown target".to_string()),
        }
    }
}

/// One saved connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub target: Target,
    pub last_connected_ms: u64,
}

/// The saved connections. Entries are kept oldest first; the file lives at `path`
/// (an in-memory history has none and never touches the disk).
#[derive(Debug, Clone, Default)]
pub struct History {
    path: Option<PathBuf>,
    entries: Vec<Entry>,
}

#[derive(Serialize)]
struct FileOut {
    version: u64,
    entries: Vec<EntryOut>,
}

#[derive(Serialize)]
struct EntryOut {
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(rename = "lastConnectedMs")]
    last_connected_ms: u64,
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

impl History {
    /// A history that is never saved.
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Loads `path` (the `servers.json` file). Missing file: empty. Unparseable JSON or an
    /// unknown version: the file is renamed to `servers.json.invalid` and the history is empty.
    /// Remote entries are re-normalized and invalid ones dropped (invariant I5).
    pub fn load(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let mut history = History { path: Some(path.clone()), entries: Vec::new() };
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == ErrorKind::NotFound => return history,
            Err(err) if err.kind() == ErrorKind::InvalidData => {
                quarantine(&path, "not valid UTF-8");
                return history;
            }
            Err(err) => {
                logger::warn(format!("could not read servers.json: {err}"));
                return history;
            }
        };
        let value: Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            Err(err) => {
                quarantine(&path, &format!("bad JSON: {err}"));
                return history;
            }
        };
        let entries = match (value.get("version").and_then(Value::as_u64), value.get("entries")) {
            (Some(FILE_VERSION), Some(Value::Array(entries))) => entries,
            (Some(FILE_VERSION), _) => {
                quarantine(&path, "entries is not an array");
                return history;
            }
            (version, _) => {
                quarantine(&path, &format!("unsupported version {version:?}"));
                return history;
            }
        };
        for raw in entries {
            match parse_entry(raw) {
                Some(entry) => history.insert(entry),
                None => logger::warn("dropped an invalid servers.json entry"),
            }
        }
        history.entries.sort_by_key(|entry| entry.last_connected_ms);
        history.enforce_cap();
        history
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// All entries, oldest first.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The most recently connected entry. Ties go to the one recorded last.
    pub fn last(&self) -> Option<Target> {
        self.entries
            .iter()
            .max_by_key(|entry| entry.last_connected_ms)
            .map(|entry| entry.target.clone())
    }

    pub fn has_local(&self) -> bool {
        self.entries.iter().any(|entry| entry.target == Target::Local)
    }

    /// Remote origins, newest first.
    pub fn remotes(&self) -> Vec<String> {
        let mut remotes: Vec<&Entry> = self
            .entries
            .iter()
            .rev()
            .filter(|entry| matches!(entry.target, Target::Remote(_)))
            .collect();
        remotes.sort_by(|a, b| b.last_connected_ms.cmp(&a.last_connected_ms));
        remotes
            .into_iter()
            .filter_map(|entry| match &entry.target {
                Target::Remote(url) => Some(url.clone()),
                Target::Local => None,
            })
            .collect()
    }

    /// Upserts `target` with `now_ms`, keeps one local entry and at most 20 remotes (oldest
    /// dropped), then saves. A remote that does not normalize is ignored.
    pub fn record(&mut self, target: &Target, now_ms: u64) {
        let target = match target {
            Target::Local => Target::Local,
            Target::Remote(url) => match server_url::normalize(url) {
                Ok(origin) => Target::Remote(origin),
                Err(_) => {
                    logger::warn("not recording an invalid server address");
                    return;
                }
            },
        };
        self.entries.retain(|entry| entry.target != target);
        self.entries.push(Entry { target, last_connected_ms: now_ms });
        self.entries.sort_by_key(|entry| entry.last_connected_ms);
        self.enforce_cap();
        self.save();
    }

    /// Removes a remote entry by origin. Returns whether one was removed. The local entry is
    /// not removable.
    pub fn remove(&mut self, origin: &str) -> bool {
        let key = server_url::normalize(origin).unwrap_or_else(|_| origin.to_string());
        let before = self.entries.len();
        self.entries
            .retain(|entry| !matches!(&entry.target, Target::Remote(url) if *url == key));
        let removed = self.entries.len() != before;
        if removed {
            self.save();
        }
        removed
    }

    fn insert(&mut self, entry: Entry) {
        match self.entries.iter_mut().find(|existing| existing.target == entry.target) {
            Some(existing) => {
                if entry.last_connected_ms >= existing.last_connected_ms {
                    existing.last_connected_ms = entry.last_connected_ms;
                }
            }
            None => self.entries.push(entry),
        }
    }

    fn enforce_cap(&mut self) {
        let remote_count = self
            .entries
            .iter()
            .filter(|entry| matches!(entry.target, Target::Remote(_)))
            .count();
        let mut excess = remote_count.saturating_sub(MAX_REMOTES);
        if excess == 0 {
            return;
        }
        // Entries are oldest first, so the first remotes are the oldest.
        self.entries.retain(|entry| {
            if excess > 0 && matches!(entry.target, Target::Remote(_)) {
                excess -= 1;
                false
            } else {
                true
            }
        });
    }

    /// Atomic save: write `servers.json.tmp`, then rename over `servers.json`. IO errors are
    /// logged and swallowed; the in-memory state is kept.
    fn save(&self) {
        let Some(path) = &self.path else { return };
        let out = FileOut {
            version: FILE_VERSION,
            entries: self
                .entries
                .iter()
                .map(|entry| match &entry.target {
                    Target::Local => EntryOut {
                        kind: "local",
                        url: None,
                        last_connected_ms: entry.last_connected_ms,
                    },
                    Target::Remote(url) => EntryOut {
                        kind: "remote",
                        url: Some(url.clone()),
                        last_connected_ms: entry.last_connected_ms,
                    },
                })
                .collect(),
        };
        let result = (|| -> std::io::Result<()> {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let json = serde_json::to_string_pretty(&out).map_err(std::io::Error::other)?;
            let tmp = sibling(path, ".tmp");
            fs::write(&tmp, json)?;
            fs::rename(&tmp, path)
        })();
        if let Err(err) = result {
            logger::error(format!("could not save servers.json: {err}"));
        }
    }
}

fn parse_entry(raw: &Value) -> Option<Entry> {
    let last_connected_ms = raw.get("lastConnectedMs")?.as_u64()?;
    match raw.get("kind")?.as_str()? {
        "local" => Some(Entry { target: Target::Local, last_connected_ms }),
        "remote" => {
            let origin = server_url::normalize(raw.get("url")?.as_str()?).ok()?;
            Some(Entry { target: Target::Remote(origin), last_connected_ms })
        }
        _ => None,
    }
}

fn quarantine(path: &Path, why: &str) {
    let invalid = sibling(path, ".invalid");
    match fs::rename(path, &invalid) {
        Ok(()) => logger::warn(format!("servers.json ignored ({why}); moved to servers.json.invalid")),
        Err(err) => logger::warn(format!("servers.json ignored ({why}); could not rename it: {err}")),
    }
}
