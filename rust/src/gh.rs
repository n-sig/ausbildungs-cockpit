//! GitHub-REST-Client (nur das Noetigste) ueber fetch.
//! Der Token geht ausschliesslich an api.github.com und nur fuer das eigene
//! Repository. Anfragen an die Vorlage (App-Update) laufen ohne Token.

use crate::util::{b64_decode, b64_encode};
use serde::Deserialize;
use serde_json::{json, Value};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

pub const API: &str = "https://api.github.com";

#[derive(Clone, Debug, PartialEq)]
pub enum GhError {
    /// 401: Token falsch oder abgelaufen
    Auth,
    /// 403 ohne Rate-Limit: Token darf das nicht
    Forbidden,
    RateLimit,
    NotFound,
    /// 409/422: Datei hat sich inzwischen geaendert (sha passt nicht)
    Conflict,
    Network,
    /// Demo: der Speicher im Browser ist voll, es wurde nichts geschrieben
    Full,
    Other(u16, String),
}

impl GhError {
    pub fn text(&self) -> String {
        match self {
            GhError::Auth => "Dein Token ist ungültig oder abgelaufen. Trage in den Einstellungen (Zahnrad oben rechts) einen neuen ein.".into(),
            GhError::Forbidden => "Dein Token darf das nicht. Er braucht „Contents: Read and write“ für dein Repository.".into(),
            GhError::RateLimit => "GitHub bremst gerade (zu viele Anfragen). In ein paar Minuten klappt es wieder.".into(),
            GhError::NotFound => "Nicht gefunden. Stimmen Repository-Name und Token-Zugriff?".into(),
            GhError::Conflict => "Die Datei wurde inzwischen woanders geändert.".into(),
            GhError::Network => "Keine Verbindung zu GitHub.".into(),
            GhError::Full => "Der Demo-Speicher im Browser ist voll. Lösch eine große Datei in den Notizen oder setz die Demo zurück.".into(),
            GhError::Other(s, m) => format!("GitHub antwortete mit {}: {}", s, m),
        }
    }
}

pub type GhResult<T> = Result<T, GhError>;

pub struct Resp {
    pub status: u16,
    pub body: String,
    pub ratelimit_remaining: Option<String>,
}

pub async fn fetch(method: &str, url: &str, token: Option<&str>, body: Option<String>) -> GhResult<Resp> {
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    init.set_cache(web_sys::RequestCache::NoStore);
    let headers = web_sys::Headers::new().map_err(|_| GhError::Network)?;
    let _ = headers.set("Accept", "application/vnd.github+json");
    let _ = headers.set("X-GitHub-Api-Version", "2022-11-28");
    if let Some(t) = token {
        let _ = headers.set("Authorization", &format!("Bearer {}", t));
    }
    if let Some(b) = &body {
        let _ = headers.set("Content-Type", "application/json");
        init.set_body(&JsValue::from_str(b));
    }
    init.set_headers(&headers);
    let req = web_sys::Request::new_with_str_and_init(url, &init).map_err(|_| GhError::Network)?;
    let win = crate::util::window();
    let resp_val = JsFuture::from(win.fetch_with_request(&req)).await.map_err(|_| GhError::Network)?;
    let resp: web_sys::Response = resp_val.dyn_into().map_err(|_| GhError::Network)?;
    let status = resp.status();
    let rl = resp.headers().get("x-ratelimit-remaining").ok().flatten();
    let text = match resp.text() {
        Ok(p) => JsFuture::from(p).await.ok().and_then(|v| v.as_string()).unwrap_or_default(),
        Err(_) => String::new(),
    };
    Ok(Resp { status, body: text, ratelimit_remaining: rl })
}

fn check(r: Resp) -> GhResult<String> {
    match r.status {
        200..=299 => Ok(r.body),
        401 => Err(GhError::Auth),
        403 | 429 if r.ratelimit_remaining.as_deref() == Some("0") || r.status == 429 => Err(GhError::RateLimit),
        403 => Err(GhError::Forbidden),
        404 => Err(GhError::NotFound),
        409 | 422 => Err(GhError::Conflict),
        s => {
            let msg = serde_json::from_str::<Value>(&r.body)
                .ok()
                .and_then(|v| v.get("message").and_then(|m| m.as_str()).map(String::from))
                .unwrap_or_default();
            Err(GhError::Other(s, msg))
        }
    }
}

pub fn enc_path(path: &str) -> String {
    path.split('/')
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .map(|s| String::from(js_sys::encode_uri_component(s)))
        .collect::<Vec<_>>()
        .join("/")
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TreeItem {
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub sha: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gh {
    pub token: String,
    pub repo: String,
}

pub struct RepoInfo {
    pub default_branch: String,
    pub can_push: bool,
    pub private: bool,
}

impl Gh {
    fn url(&self, rest: &str) -> String {
        format!("{}/repos/{}{}", API, self.repo, rest)
    }

    async fn call(&self, method: &str, rest: &str, body: Option<Value>) -> GhResult<String> {
        let r = fetch(method, &self.url(rest), Some(&self.token), body.map(|b| b.to_string())).await?;
        check(r)
    }

    pub async fn repo_info(&self) -> GhResult<RepoInfo> {
        let body = self.call("GET", "", None).await?;
        let v: Value = serde_json::from_str(&body).map_err(|_| GhError::Other(0, "Antwort unlesbar".into()))?;
        Ok(RepoInfo {
            default_branch: v["default_branch"].as_str().unwrap_or("main").to_string(),
            can_push: v["permissions"]["push"].as_bool().unwrap_or(false),
            private: v["private"].as_bool().unwrap_or(false),
        })
    }

    /// Alle Dateien des Standard-Branches in einem Aufruf.
    pub async fn tree(&self, branch: &str) -> GhResult<Vec<TreeItem>> {
        let body = self.call("GET", &format!("/git/trees/{}?recursive=1", enc_path(branch)), None).await;
        let body = match body {
            Ok(b) => b,
            // Leeres Repository ohne Commit
            Err(GhError::Conflict) => return Ok(vec![]),
            Err(e) => return Err(e),
        };
        let v: Value = serde_json::from_str(&body).map_err(|_| GhError::Other(0, "Baum unlesbar".into()))?;
        let items: Vec<TreeItem> = serde_json::from_value(v["tree"].clone()).unwrap_or_default();
        Ok(items.into_iter().filter(|i| i.kind == "blob").collect())
    }

    /// Dateiinhalt ueber die Blob-API (auch > 1 MB).
    pub async fn blob(&self, sha: &str) -> GhResult<Vec<u8>> {
        let body = self.call("GET", &format!("/git/blobs/{}", sha), None).await?;
        let v: Value = serde_json::from_str(&body).map_err(|_| GhError::Other(0, "Blob unlesbar".into()))?;
        b64_decode(v["content"].as_str().unwrap_or("")).ok_or(GhError::Other(0, "Blob nicht dekodierbar".into()))
    }

    /// Datei lesen: (Inhalt, sha). Ok(None), wenn es sie nicht gibt.
    pub async fn read(&self, path: &str) -> GhResult<Option<(Vec<u8>, String)>> {
        let body = match self.call("GET", &format!("/contents/{}", enc_path(path)), None).await {
            Ok(b) => b,
            Err(GhError::NotFound) => return Ok(None),
            Err(e) => return Err(e),
        };
        let v: Value = serde_json::from_str(&body).map_err(|_| GhError::Other(0, "Datei unlesbar".into()))?;
        let sha = v["sha"].as_str().unwrap_or("").to_string();
        if v["type"].as_str() != Some("file") {
            return Ok(None);
        }
        let content = v["content"].as_str().unwrap_or("");
        if content.is_empty() && v["size"].as_u64().unwrap_or(0) > 0 {
            // > 1 MB: Inhalt kommt nur ueber die Blob-API
            return Ok(Some((self.blob(&sha).await?, sha)));
        }
        let bytes = b64_decode(content).ok_or(GhError::Other(0, "Datei nicht dekodierbar".into()))?;
        Ok(Some((bytes, sha)))
    }

    /// Anlegen (sha = None) oder ueberschreiben. Gibt die neue sha zurueck.
    pub async fn write(&self, path: &str, bytes: &[u8], sha: Option<&str>, message: &str) -> GhResult<String> {
        let mut body = json!({ "message": message, "content": b64_encode(bytes) });
        if let Some(s) = sha {
            body["sha"] = json!(s);
        }
        let resp = self.call("PUT", &format!("/contents/{}", enc_path(path)), Some(body)).await?;
        let v: Value = serde_json::from_str(&resp).unwrap_or(Value::Null);
        Ok(v["content"]["sha"].as_str().unwrap_or("").to_string())
    }

    pub async fn delete(&self, path: &str, sha: &str, message: &str) -> GhResult<()> {
        let body = json!({ "message": message, "sha": sha });
        self.call("DELETE", &format!("/contents/{}", enc_path(path)), Some(body)).await?;
        Ok(())
    }

    pub async fn json(&self, method: &str, rest: &str, body: Option<Value>) -> GhResult<Value> {
        let r = self.call(method, rest, body).await?;
        serde_json::from_str(&r).map_err(|_| GhError::Other(0, "Antwort unlesbar".into()))
    }

    /// sha einer Datei in einem bestimmten Commit (None = gibt es dort nicht).
    /// sha einer Datei in einem bestimmten Commit; ein Ordner zaehlt als belegt ("tree").
    async fn sha_at(&self, path: &str, commit: &str) -> GhResult<Option<String>> {
        match self.call("GET", &format!("/contents/{}?ref={}", enc_path(path), commit), None).await {
            Ok(b) => {
                let v: Value = serde_json::from_str(&b).map_err(|_| GhError::Other(0, "Datei unlesbar".into()))?;
                if v.is_array() {
                    return Ok(Some("tree".into()));
                }
                Ok(v["sha"].as_str().map(String::from))
            }
            Err(GhError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Stimmen die Erwartungen im Baum dieses Commits? Ein Abruf fuer alle Pfade.
    async fn expectations_hold(&self, head: &str, tree: &str, expect: &[(String, Option<String>)]) -> GhResult<bool> {
        if expect.is_empty() {
            return Ok(true);
        }
        let t = self.json("GET", &format!("/git/trees/{}?recursive=1", tree), None).await?;
        if t["truncated"].as_bool().unwrap_or(false) {
            // sehr grosses Repo: einzeln nachsehen
            for (p, s) in expect {
                if self.sha_at(p, head).await? != *s {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        let items = t["tree"].as_array().cloned().unwrap_or_default();
        let mut map = std::collections::HashMap::new();
        for it in &items {
            if let Some(p) = it["path"].as_str() {
                map.insert(p.to_string(), it["sha"].as_str().unwrap_or("").to_string());
            }
        }
        Ok(expect.iter().all(|(p, s)| match s {
            Some(s) => map.get(p) == Some(s),
            // muss frei sein: keine Datei und kein Ordner dieses Namens
            None => {
                let dir = format!("{}/", p);
                !map.contains_key(p) && !map.keys().any(|k| k.starts_with(&dir))
            }
        }))
    }

    /// Mehrere Aenderungen als EIN Commit (Umbenennen, Verschieben, Links anpassen).
    /// `expect`: (Pfad, Some(sha)) muss genau so da sein, (Pfad, None) muss frei sein.
    /// Stimmt etwas nicht, wird nichts geschrieben (Conflict).
    pub async fn commit_changes(&self, branch: &str, changes: &[Change], expect: &[(String, Option<String>)], message: &str) -> GhResult<()> {
        let mut entries = vec![];
        for c in changes {
            entries.push(match c {
                Change::Put { path, bytes } => {
                    let b = self.json("POST", "/git/blobs", Some(json!({ "content": b64_encode(bytes), "encoding": "base64" }))).await?;
                    json!({ "path": path, "mode": "100644", "type": "blob", "sha": b["sha"] })
                }
                Change::Keep { path, sha } => json!({ "path": path, "mode": "100644", "type": "blob", "sha": sha }),
                Change::Delete { path } => json!({ "path": path, "mode": "100644", "type": "blob", "sha": Value::Null }),
            });
        }
        let br = enc_path(branch);
        for attempt in 0..3 {
            let r = self.json("GET", &format!("/git/ref/heads/{}", br), None).await?;
            let head = r["object"]["sha"].as_str().unwrap_or("").to_string();
            let c = self.json("GET", &format!("/git/commits/{}", head), None).await?;
            let base = c["tree"]["sha"].as_str().unwrap_or("").to_string();
            if !self.expectations_hold(&head, &base, expect).await? {
                return Err(GhError::Conflict);
            }
            let tree = self
                .json("POST", "/git/trees", Some(json!({ "base_tree": base, "tree": entries })))
                .await?;
            let commit = self
                .json("POST", "/git/commits", Some(json!({ "message": message, "tree": tree["sha"], "parents": [head] })))
                .await?;
            match self
                .json("PATCH", &format!("/git/refs/heads/{}", br), Some(json!({ "sha": commit["sha"], "force": false })))
                .await
            {
                Ok(_) => return Ok(()),
                Err(GhError::Conflict) if attempt < 2 => continue,
                Err(e) => return Err(e),
            }
        }
        Err(GhError::Conflict)
    }
}

/// Eine Aenderung fuer `commit_changes`.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// Datei mit diesem Inhalt schreiben
    Put { path: String, bytes: Vec<u8> },
    /// vorhandenen Inhalt (Blob) unter diesem Pfad ablegen - ohne ihn herunterzuladen
    Keep { path: String, sha: String },
    Delete { path: String },
}

/// Anfrage an ein fremdes, oeffentliches Repository ohne Token (App-Update).
pub async fn public_json(repo: &str, rest: &str) -> GhResult<Value> {
    let r = fetch("GET", &format!("{}/repos/{}/{}", API, repo, rest), None, None).await?;
    let body = check(r)?;
    serde_json::from_str(&body).map_err(|_| GhError::Other(0, "Antwort unlesbar".into()))
}

pub fn valid_repo(s: &str) -> bool {
    let s = s.trim();
    let Some((o, r)) = s.split_once('/') else { return false };
    !o.is_empty()
        && !r.is_empty()
        && o.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && r.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

pub fn valid_token(s: &str) -> bool {
    let s = s.trim();
    !s.is_empty() && s.len() <= 255 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Nimmt auch eine komplette GitHub-URL entgegen.
pub fn normalize_repo(s: &str) -> String {
    let mut t = s.trim().trim_end_matches('/').trim_end_matches(".git").to_string();
    for p in ["https://github.com/", "http://github.com/", "github.com/"] {
        if let Some(r) = t.strip_prefix(p) {
            t = r.to_string();
        }
    }
    let parts: Vec<&str> = t.split('/').collect();
    if parts.len() >= 2 {
        format!("{}/{}", parts[0], parts[1])
    } else {
        t
    }
}
