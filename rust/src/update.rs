//! App-Update aus der oeffentlichen Vorlage (wie in v1.2.0).
//!
//! Holt ein veroeffentlichtes Release und schreibt ALLE Dateien aus dem
//! Hauptordner der Vorlage als EINEN Commit in die eigene Kopie. Unterordner
//! (also alle Inhalte in 01_ bis 05_) werden nie angefasst. Die Quelle ist
//! fest verdrahtet, die Vorlage wird ohne Token gelesen, nichts passiert ohne
//! Klick. Auf die Platte kommt das Update beim naechsten Start per git pull.

use crate::fs::Backend;
use crate::gh::{public_json, GhError};
use crate::state::{Ctx, APP_VERSION};
use crate::util::{ls_get_json, ls_set_json, now_ms};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const SOURCE_REPO: &str = "n-sig/ausbildungs-cockpit";
const CHECK_KEY: &str = "cockpit_update_check_v1"; // gleicher Schluessel wie v1
const CHECK_INTERVAL_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct CheckInfo {
    #[serde(default)]
    at: f64,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    notes: String,
}

fn parse_version(v: &str) -> Option<[u32; 3]> {
    let v = v.trim().trim_start_matches('v');
    let mut it = v.split('.');
    let a = it.next()?.parse().ok()?;
    let b = it.next()?.parse().ok()?;
    let c = it.next()?.parse().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some([a, b, c])
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

pub fn is_source_repo(repo: &str) -> bool {
    repo.eq_ignore_ascii_case(SOURCE_REPO)
}

pub fn release_notes() -> String {
    ls_get_json::<CheckInfo>(CHECK_KEY).map(|c| c.notes).unwrap_or_default()
}

/// Beim Start: letztes Ergebnis zeigen, hoechstens einmal am Tag neu fragen.
pub fn quiet_check(ctx: Ctx) {
    let last: Option<CheckInfo> = ls_get_json(CHECK_KEY);
    if let Some(l) = &last {
        if is_newer(&l.tag, APP_VERSION) {
            ctx.update_tag.set(Some(l.tag.clone()));
        }
    }
    let due = last.map(|l| !(now_ms() - l.at >= 0.0 && now_ms() - l.at < CHECK_INTERVAL_MS)).unwrap_or(true);
    if due {
        spawn_local(async move {
            let _ = check(ctx).await;
        });
    }
}

pub async fn check(ctx: Ctx) -> Result<Option<String>, GhError> {
    let res = public_json(SOURCE_REPO, "releases/latest").await;
    let mut info: CheckInfo = ls_get_json(CHECK_KEY).unwrap_or_default();
    info.at = now_ms();
    match res {
        Ok(r) => {
            let tag = r["tag_name"].as_str().unwrap_or("").to_string();
            if parse_version(&tag).is_none() {
                ls_set_json(CHECK_KEY, &info);
                return Err(GhError::Other(0, "Unbekanntes Versionsformat in der Vorlage".into()));
            }
            info.tag = tag.clone();
            info.notes = r["body"].as_str().unwrap_or("").chars().take(6000).collect();
            ls_set_json(CHECK_KEY, &info);
            if is_newer(&tag, APP_VERSION) {
                ctx.update_tag.set(Some(tag.clone()));
                Ok(Some(tag))
            } else {
                ctx.update_tag.set(None);
                Ok(None)
            }
        }
        Err(e) => {
            ls_set_json(CHECK_KEY, &info);
            Err(e)
        }
    }
}

struct RootFile {
    path: String,
    mode: String,
    content_b64: String,
}

async fn template_root_files(tag: &str) -> Result<Vec<RootFile>, String> {
    let tree = public_json(SOURCE_REPO, &format!("git/trees/{}", js_sys::encode_uri_component(tag)))
        .await
        .map_err(|e| format!("Vorlage: {}", e.text()))?;
    let mut files = vec![];
    let entries = tree["tree"].as_array().cloned().unwrap_or_default();
    for e in entries {
        let (Some(path), Some(kind), Some(sha)) = (e["path"].as_str(), e["type"].as_str(), e["sha"].as_str()) else {
            continue;
        };
        let mode = e["mode"].as_str().unwrap_or("100644");
        if kind != "blob" || mode == "120000" || path.contains('/') || path.is_empty() || sha.len() != 40 {
            continue;
        }
        let blob = public_json(SOURCE_REPO, &format!("git/blobs/{}", sha)).await.map_err(|e| format!("Vorlage: {}", e.text()))?;
        if blob["encoding"].as_str() != Some("base64") {
            return Err(format!("Unerwartetes Format bei {}", path));
        }
        let content: String = blob["content"].as_str().unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
        files.push(RootFile {
            path: path.to_string(),
            mode: if mode == "100755" { "100755".into() } else { "100644".into() },
            content_b64: content,
        });
    }
    if !files.iter().any(|f| f.path == "dropzone.html") {
        return Err("Die Vorlage enthält keine dropzone.html. Update abgebrochen.".into());
    }
    Ok(files)
}

/// Fuehrt das Update aus. Rueckgabe: Text fuer die Anzeige.
pub async fn run(ctx: Ctx, tag: String) -> Result<String, String> {
    let Some(Backend::Gh { gh, branch }) = ctx.be() else {
        return Err("Updates gibt es nur mit verbundenem GitHub-Repository.".into());
    };
    if is_source_repo(&gh.repo) {
        return Err("Das hier ist die Vorlage selbst. Updates kommen über neue Releases.".into());
    }
    let version = tag.trim_start_matches('v').to_string();
    let files = template_root_files(&tag).await?;
    let own = |e: GhError| match e {
        GhError::Auth | GhError::Forbidden => "Dein Token darf nicht in deine Kopie schreiben. Er braucht „Contents: Read and write“.".to_string(),
        other => other.text(),
    };
    let mut entries = vec![];
    for f in &files {
        let b = gh.json("POST", "/git/blobs", Some(json!({ "content": f.content_b64, "encoding": "base64" }))).await.map_err(own)?;
        entries.push(json!({ "path": f.path, "mode": f.mode, "type": "blob", "sha": b["sha"] }));
    }
    let br = crate::gh::enc_path(&branch);
    for attempt in 0..2 {
        let r = gh.json("GET", &format!("/git/ref/heads/{}", br), None).await.map_err(own)?;
        let head_sha = r["object"]["sha"].as_str().unwrap_or("").to_string();
        let head = gh.json("GET", &format!("/git/commits/{}", head_sha), None).await.map_err(own)?;
        let base_tree = head["tree"]["sha"].as_str().unwrap_or("").to_string();
        let tree = gh
            .json("POST", "/git/trees", Some(json!({ "base_tree": base_tree, "tree": entries })))
            .await
            .map_err(own)?;
        if tree["sha"].as_str() == Some(base_tree.as_str()) {
            ctx.update_tag.set(None);
            return Ok(format!(
                "Deine Kopie hat Version {} schon. Schließe das Cockpit und starte es über das Desktop-Icon neu, dann wird sie geladen.",
                version
            ));
        }
        let commit = gh
            .json(
                "POST",
                "/git/commits",
                Some(json!({ "message": format!("Update Cockpit auf Version {}", version), "tree": tree["sha"], "parents": [head_sha] })),
            )
            .await
            .map_err(own)?;
        match gh
            .json("PATCH", &format!("/git/refs/heads/{}", br), Some(json!({ "sha": commit["sha"], "force": false })))
            .await
        {
            Ok(_) => {
                ctx.update_tag.set(None);
                return Ok(format!(
                    "Version {} ist in deiner Kopie. Schließe das Cockpit und starte es über das Desktop-Icon neu, dann wird sie geladen. Deine anderen Geräte holen sie sich beim nächsten Start.",
                    version
                ));
            }
            Err(GhError::Conflict) if attempt == 0 => continue,
            Err(e) => return Err(own(e)),
        }
    }
    Err("Deine Kopie hat sich während des Updates verändert. Bitte noch einmal versuchen.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(is_newer("v2.0.1", "2.0.0"));
        assert!(is_newer("v10.0.0", "9.9.9"));
        assert!(!is_newer("v2.0.0", "2.0.0"));
        assert!(!is_newer("v1.2.0", "2.0.0"));
        assert!(!is_newer("vx", "2.0.0"));
    }
}
