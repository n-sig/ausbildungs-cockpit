//! Einmalige Uebernahme aus Version 1.
//!
//! Quellen: alter Browser-Speicher (gleicher Origin localhost:8137) und
//! `01_Berichtsheft/.draft_active.json` im Repository. Nichts wird geloescht:
//! v1-Schluessel und -Dateien bleiben unangetastet liegen.

use crate::state::{Ctx, Shared};
use crate::util::{ls_get, ls_get_json, ls_set};
use crate::week::*;
use leptos::prelude::*;
use serde_json::Value;
use std::collections::BTreeMap;

fn flag_key(repo: &str) -> String {
    format!("cockpit2_migrated:{}", repo)
}

fn v1_profession(cfg: &Value) -> Option<String> {
    let custom = cfg.get("profession").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if !custom.is_empty() {
        return Some(custom);
    }
    match cfg.get("beruf").and_then(|v| v.as_str()) {
        Some("fisi") => Some("Fachinformatiker/-in für Systemintegration".into()),
        Some("fiae") => Some("Fachinformatiker/-in für Anwendungsentwicklung".into()),
        _ => None,
    }
}

fn v1_targets(worktime: &Value) -> Option<[f64; 5]> {
    let log = worktime.get("weekLog")?;
    let mut t = [0.0; 5];
    for (i, d) in DAY_KEYS.iter().enumerate() {
        let v = log.get(d)?.get("target")?.as_f64()?;
        if !(0.0..=24.0).contains(&v) {
            return None;
        }
        t[i] = v;
    }
    Some(t)
}

/// Wochen aus einem v1-Planer-Objekt (`{ weeks: { "2026_43": {...} } }`).
fn collect_weeks(planner: &Value, into: &mut BTreeMap<String, Vec<Value>>) {
    if let Some(weeks) = planner.get("weeks").and_then(|w| w.as_object()) {
        for (k, v) in weeks {
            if let Some((y, kw)) = crate::state::split_key(k) {
                if (2000..=2100).contains(&y) && (1..=53).contains(&kw) {
                    into.entry(week_key(y, kw)).or_default().push(v.clone());
                }
            }
        }
    }
}

pub async fn run(ctx: Ctx) {
    let repo = ctx.repo.get_untracked();
    if repo.is_empty() || ls_get(&flag_key(&repo)).is_some() {
        return;
    }
    let Some(be) = ctx.be() else { return };

    let cfg: Value = ls_get_json("cockpit_cfg_v5").unwrap_or(Value::Null);
    let v1_repo_matches = cfg
        .get("repo")
        .and_then(|r| r.as_str())
        .map(|r| r.eq_ignore_ascii_case(&repo))
        .unwrap_or(false);

    // Draft-Datei von v1 (Auto-Sync) einmal lesen
    // (Lesefehler: abbrechen, beim naechsten Start nochmal versuchen)
    let draft: Option<Value> = match be.read("01_Berichtsheft/.draft_active.json").await {
        Ok(Some((bytes, _))) => serde_json::from_slice(&bytes).ok(),
        Ok(None) => None,
        Err(_) => return,
    };

    // 1. Einstellungen, falls es noch keine gemeinsame Datei gibt
    if ctx.shared_sha.get_untracked().is_none() {
        let mut s = Shared::default();
        if v1_repo_matches {
            if let Some(p) = v1_profession(&cfg) {
                s.profession = p;
            }
            if let Some(c) = cfg.get("betrieb").and_then(|v| v.as_str()) {
                s.company = c.to_string();
            }
            if let Some(d) = cfg.get("startDate").and_then(|v| v.as_str()) {
                if crate::util::parse_iso_date(d).is_some() {
                    s.start = d.to_string();
                }
            }
            let wt: Value = ls_get_json("cockpit_worktime_v5").unwrap_or(Value::Null);
            if let Some(t) = v1_targets(&wt) {
                s.targets = t;
            }
        }
        // Draft-Datei aus dem Repository kennt die Einstellungen auch
        if let Some(d) = &draft {
            {
                if let Some(c) = d.get("cfg") {
                    if !v1_repo_matches {
                        if let Some(p) = v1_profession(c) {
                            s.profession = p;
                        }
                        if let Some(b) = c.get("betrieb").and_then(|v| v.as_str()) {
                            s.company = b.to_string();
                        }
                        if let Some(sd) = c.get("startDate").and_then(|v| v.as_str()) {
                            if crate::util::parse_iso_date(sd).is_some() {
                                s.start = sd.to_string();
                            }
                        }
                    }
                }
                if let Some(t) = d.get("worktime").and_then(v1_targets) {
                    s.targets = t;
                }
            }
        }
        ctx.shared.set(s);
        ctx.edit_shared(|_| {});
    }

    // 2. Wochen sammeln: Browser (nur wenn er zu diesem Repository gehoerte) + Draft-Datei
    let mut sources: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if v1_repo_matches {
        if let Some(p) = ls_get_json::<Value>("cockpit_planner_v5") {
            collect_weeks(&p, &mut sources);
        }
    }
    if let Some(p) = draft.as_ref().and_then(|d| d.get("planner")) {
        collect_weeks(p, &mut sources);
    }

    let targets = ctx.shared.with_untracked(|s| s.targets);
    let index = ctx.week_index();
    let start = ctx.start_date();
    let mut imported = 0;
    let mut failed = false;
    for (key, values) in sources {
        let Some((y, kw)) = crate::state::split_key(&key) else { continue };
        let mut v1_week: Option<Week> = None;
        let mut all_archived = true;
        for v in &values {
            if !v.get("archived").and_then(|a| a.as_bool()).unwrap_or(false) {
                all_archived = false;
            }
            let w = from_v1_value(v, y, kw, &targets);
            v1_week = Some(match v1_week {
                Some(prev) => merge(&prev, &w),
                None => w,
            });
        }
        let Some(v1_week) = v1_week else { continue };
        if v1_week.is_blank() {
            continue;
        }
        let existing = index.get(&key).cloned();
        if existing.is_some() && all_archived {
            continue; // abgelegte Woche: die Datei ist die Wahrheit
        }
        let (path, sha, base) = match existing {
            Some((p, _)) => match be.read(&p).await {
                Ok(Some((bytes, s))) => {
                    let text = String::from_utf8_lossy(&bytes);
                    // schon mit Version 2 gespeichert (z. B. auf einem anderen Geraet
                    // uebernommen): die Datei ist die Wahrheit, sonst kaemen dort
                    // geloeschte Eintraege zurueck
                    if text.contains("<!-- COCKPIT_V2_B64:") {
                        continue;
                    }
                    let w = parse_markdown(&text, y, kw, &targets);
                    (p, Some(s), Some(w))
                }
                Ok(None) => (p, None, None),
                Err(e) => {
                    failed = true;
                    ctx.report(&e);
                    break;
                }
            },
            None => (week_path(start, y, kw), None, None),
        };
        let mut merged = match &base {
            Some(b) => merge(b, &v1_week),
            None => v1_week.clone(),
        };
        merged.updated = crate::util::now_iso();
        let unchanged = base.as_ref().map(|b| {
            b.entry_count() == merged.entry_count() && b.topic_title == merged.topic_title && b.topic_text == merged.topic_text
        });
        if unchanged == Some(true) {
            continue;
        }
        let (name, prof, comp) = ctx.shared.with_untracked(|s| (s.name.clone(), s.profession.clone(), s.company.clone()));
        let meta = Meta { name: &name, profession: &prof, company: &comp, start };
        let md = to_markdown(&merged, &meta);
        let msg = format!("Übernahme aus Version 1: KW {} ({})", kw, y);
        match be.write(&path, md.as_bytes(), sha.as_deref(), &msg).await {
            Ok(new_sha) => {
                imported += 1;
                ctx.files.update(|f| {
                    if let Some(e) = f.iter_mut().find(|e| e.path == path) {
                        e.sha = new_sha.clone();
                    } else {
                        f.push(crate::fs::FileEntry { path: path.clone(), sha: new_sha.clone(), size: 0 });
                    }
                });
            }
            Err(e) => {
                failed = true;
                ctx.report(&e);
                break;
            }
        }
    }
    if !failed {
        ls_set(&flag_key(&repo), &crate::util::now_iso());
        if imported > 0 {
            ctx.toast(
                "success",
                format!("{} {} aus Version 1 übernommen. Deine alten Daten bleiben zusätzlich erhalten.", imported, if imported == 1 { "Woche" } else { "Wochen" }),
            );
        }
    }
}
