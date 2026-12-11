//! Dateiablage: entweder das eigene GitHub-Repository oder - in der Demo -
//! ein kleiner Speicher im Browser. Der Rest der App kennt nur `Backend`.

pub use crate::gh::Change;
use crate::gh::{Gh, GhError, GhResult};
use crate::util::{b64_decode, b64_encode, hash_str, ls_get_json, ls_set_json};
use std::cell::RefCell;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct FileEntry {
    pub path: String,
    pub sha: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Backend {
    Gh { gh: Gh, branch: String },
    Local,
}

const DEMO_KEY: &str = "cockpit2_demo_files";

thread_local! {
    static LOCAL: RefCell<Option<BTreeMap<String, Vec<u8>>>> = const { RefCell::new(None) };
}

fn with_local<R>(f: impl FnOnce(&mut BTreeMap<String, Vec<u8>>) -> R) -> R {
    LOCAL.with(|cell| {
        let mut opt = cell.borrow_mut();
        if opt.is_none() {
            let stored: BTreeMap<String, String> = ls_get_json(DEMO_KEY).unwrap_or_default();
            let map = stored.into_iter().filter_map(|(k, v)| b64_decode(&v).map(|b| (k, b))).collect();
            *opt = Some(map);
        }
        f(opt.as_mut().unwrap())
    })
}

/// Demo-Speicher sichern. false: passt nicht in den Speicher des Browsers (etwa 5 Mio. Zeichen,
/// Dateien als base64). Wer schreibt, nimmt seine Aenderung dann zurueck (`GhError::Full`): Bliebe
/// sie im Arbeitsspeicher, scheiterte danach jedes Speichern und ging beim Neuladen verloren.
fn persist_local() -> bool {
    // ohne localStorage (im Browser gesperrt) bleibt die Demo nur bis zum Neuladen, wie bisher
    if !crate::util::has_storage() {
        return true;
    }
    with_local(|m| {
        let stored: BTreeMap<String, String> = m.iter().map(|(k, v)| (k.clone(), b64_encode(v))).collect();
        ls_set_json(DEMO_KEY, &stored)
    })
}

fn local_sha(b: &[u8]) -> String {
    hash_str(&b64_encode(b))
}

/// Demo-Speicher mit Beispieldateien fuellen, falls leer.
pub fn seed_local(files: Vec<(String, Vec<u8>)>, force: bool) {
    with_local(|m| {
        if force {
            m.clear();
        }
        if m.is_empty() {
            for (p, b) in files {
                m.insert(p, b);
            }
        }
    });
    // passt es nicht, kommen die Beispiele beim naechsten Start wieder
    let _ = persist_local();
}

/// Neue Beispieldateien auch in einen schon gefuellten Demo-Speicher legen, einmal je `flag`.
/// Vorhandene Dateien bleiben, wie sie sind.
pub fn seed_local_once(flag: &str, files: Vec<(String, Vec<u8>)>) {
    if crate::util::ls_get(flag).is_some() {
        return;
    }
    with_local(|m| {
        for (p, b) in files {
            m.entry(p).or_insert(b);
        }
    });
    if persist_local() {
        crate::util::ls_set(flag, "1");
    }
}

impl Backend {
    pub fn is_demo(&self) -> bool {
        matches!(self, Backend::Local)
    }

    pub async fn list(&self) -> GhResult<Vec<FileEntry>> {
        match self {
            Backend::Gh { gh, branch } => Ok(gh
                .tree(branch)
                .await?
                .into_iter()
                .map(|t| FileEntry { path: t.path, sha: t.sha, size: t.size })
                .collect()),
            Backend::Local => Ok(with_local(|m| {
                m.iter().map(|(p, b)| FileEntry { path: p.clone(), sha: local_sha(b), size: b.len() as u64 }).collect()
            })),
        }
    }

    pub async fn read(&self, path: &str) -> GhResult<Option<(Vec<u8>, String)>> {
        match self {
            Backend::Gh { gh, .. } => gh.read(path).await,
            Backend::Local => Ok(with_local(|m| m.get(path).map(|b| (b.clone(), local_sha(b))))),
        }
    }

    /// Inhalt ueber die sha aus der Dateiliste (schneller, auch fuer grosse Dateien).
    pub async fn read_entry(&self, e: &FileEntry) -> GhResult<Vec<u8>> {
        match self {
            Backend::Gh { gh, .. } => gh.blob(&e.sha).await,
            Backend::Local => with_local(|m| m.get(&e.path).cloned()).ok_or(GhError::NotFound),
        }
    }

    pub async fn write(&self, path: &str, bytes: &[u8], sha: Option<&str>, message: &str) -> GhResult<String> {
        match self {
            Backend::Gh { gh, .. } => gh.write(path, bytes, sha, message).await,
            Backend::Local => {
                let before = with_local(|m| {
                    let cur = m.get(path).map(|b| local_sha(b));
                    if cur.as_deref() != sha {
                        return Err(GhError::Conflict);
                    }
                    Ok(m.insert(path.to_string(), bytes.to_vec()))
                })?;
                if persist_local() {
                    return Ok(local_sha(bytes));
                }
                with_local(|m| match before {
                    Some(b) => m.insert(path.to_string(), b),
                    None => m.remove(path),
                });
                Err(GhError::Full)
            }
        }
    }

    /// Mehrere Aenderungen auf einmal (auf GitHub als ein Commit).
    pub async fn commit(&self, changes: &[Change], expect: &[(String, Option<String>)], message: &str) -> GhResult<()> {
        match self {
            Backend::Gh { gh, branch } => gh.commit_changes(branch, changes, expect, message).await,
            Backend::Local => {
                let snapshot = with_local(|m| m.clone());
                let res = with_local(|m| {
                    for (p, s) in expect {
                        let ok = match s {
                            Some(s) => m.get(p).map(|b| local_sha(b)).as_deref() == Some(s.as_str()),
                            None => {
                                let dir = format!("{}/", p);
                                !m.contains_key(p) && !m.keys().any(|k| k.starts_with(&dir))
                            }
                        };
                        if !ok {
                            return Err(GhError::Conflict);
                        }
                    }
                    // erst alles lesen, dann schreiben: Keep darf auf eine Datei zeigen, die geloescht wird
                    let mut puts = vec![];
                    for c in changes {
                        match c {
                            Change::Put { path, bytes } => puts.push((path.clone(), bytes.clone())),
                            Change::Keep { path, sha } => {
                                let b = m.values().find(|b| &local_sha(b) == sha).cloned().ok_or(GhError::NotFound)?;
                                puts.push((path.clone(), b));
                            }
                            Change::Delete { .. } => {}
                        }
                    }
                    for c in changes {
                        if let Change::Delete { path } = c {
                            m.remove(path);
                        }
                    }
                    for (p, b) in puts {
                        m.insert(p, b);
                    }
                    Ok(())
                });
                if res.is_ok() && !persist_local() {
                    with_local(|m| *m = snapshot);
                    return Err(GhError::Full);
                }
                res
            }
        }
    }

    pub async fn delete(&self, path: &str, sha: &str, message: &str) -> GhResult<()> {
        match self {
            Backend::Gh { gh, .. } => gh.delete(path, sha, message).await,
            Backend::Local => {
                let res = with_local(|m| {
                    if m.get(path).map(|b| local_sha(b)).as_deref() != Some(sha) {
                        return Err(GhError::Conflict);
                    }
                    m.remove(path);
                    Ok(())
                });
                // kleiner als vorher: passt wieder
                let _ = persist_local();
                res
            }
        }
    }
}
