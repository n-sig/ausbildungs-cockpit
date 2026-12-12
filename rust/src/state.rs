//! Zentraler Zustand der App und alles, was Daten laedt und speichert.
//!
//! Prinzip: Das Repository ist die Wahrheit. Jede Woche ist eine Datei, jede
//! Notiz ist eine Datei. Im Browser liegen nur Token/Repository und noch nicht
//! hochgeladene Aenderungen (damit beim Offline-Arbeiten nichts verloren geht).

use crate::fs::{Backend, FileEntry};
use crate::gh::{Gh, GhError};
use crate::learn::Progress;
use crate::util::*;
use crate::week::*;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Duration;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const AUTH_KEY: &str = "cockpit2_auth";
pub const PENDING_KEY: &str = "cockpit2_pending";
pub const THEME_KEY: &str = "cockpit2_theme";
pub const SHARED_PATH: &str = "01_Berichtsheft/.cockpit.json";
/// Eigene Vorlage fuer den Copilot-Prompt (reiner Text, UTF-8, LF). Eine eigene Datei statt eines
/// Felds in .cockpit.json: Versionen bis 2.1.0 verwerfen dort unbekannte Felder beim Speichern.
/// Alle Versionen lesen in 01_Berichtsheft nur Wochendateien (KWnn…) und .cockpit.json, die
/// Notizen lassen den Ordner ganz aus. Fehlt die Datei oder ist sie leer, gilt der Standard.
pub const PROMPT_PATH: &str = "01_Berichtsheft/.copilot_prompt.md";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Auth {
    pub repo: String,
    pub token: String,
}

fn def_prof() -> String {
    "Fachinformatiker/-in für Systemintegration".into()
}
fn def_start() -> String {
    // Beginn des aktuellen Ausbildungsjahres als sinnvolle Vorgabe
    let t = today();
    let y = if chrono::Datelike::month(&t) >= 8 { chrono::Datelike::year(&t) } else { chrono::Datelike::year(&t) - 1 };
    format!("{}-09-01", y)
}
fn def_targets() -> [f64; 5] {
    [8.0, 8.0, 8.0, 8.0, 8.0]
}

/// Liegt als `01_Berichtsheft/.cockpit.json` im Repository: gilt fuer alle Geraete.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "def_prof")]
    pub profession: String,
    #[serde(default)]
    pub company: String,
    #[serde(default = "def_start")]
    pub start: String,
    #[serde(default = "def_targets")]
    pub targets: [f64; 5],
    /// Woche -> "fertig" (fuer die Uebersicht, ohne jede Datei zu laden)
    #[serde(default)]
    pub weeks: BTreeMap<String, String>,
    #[serde(default)]
    pub learn: Progress,
    #[serde(default)]
    pub updated: String,
}

impl Default for Shared {
    fn default() -> Self {
        Shared {
            app: "Ausbildungs-Cockpit".into(),
            name: String::new(),
            profession: def_prof(),
            company: String::new(),
            start: def_start(),
            targets: def_targets(),
            weeks: BTreeMap::new(),
            learn: Progress::default(),
            updated: String::new(),
        }
    }
}

impl Shared {
    pub fn start_date(&self) -> chrono::NaiveDate {
        parse_start(&self.start)
    }
    /// Dreiwege-Zusammenfuehrung: `base` ist der zuletzt geladene Stand im Repo.
    /// Was hier seitdem geaendert wurde, gewinnt; alles andere kommt aus `theirs`.
    pub fn merge3(base: &Shared, mine: &Shared, theirs: &Shared) -> Shared {
        let mut out = theirs.clone();
        if mine.name != base.name {
            out.name = mine.name.clone();
        }
        if mine.profession != base.profession {
            out.profession = mine.profession.clone();
        }
        if mine.company != base.company {
            out.company = mine.company.clone();
        }
        if mine.start != base.start {
            out.start = mine.start.clone();
        }
        if mine.targets != base.targets {
            out.targets = mine.targets;
        }
        // "fertig"-Liste: lokal gesetzte und lokal entfernte Wochen anwenden
        for (k, v) in &mine.weeks {
            if base.weeks.get(k) != Some(v) {
                out.weeks.insert(k.clone(), v.clone());
            }
        }
        for k in base.weeks.keys() {
            if !mine.weeks.contains_key(k) {
                out.weeks.remove(k);
            }
        }
        let mut learn = mine.learn.clone();
        learn.merge_from(&theirs.learn);
        out.learn = learn;
        if out.app.is_empty() {
            out.app = "Ausbildungs-Cockpit".into();
        }
        out.updated = now_iso();
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Woche,
    Notizen,
    Lernen,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Boot,
    Setup(String),
    /// Beim Start keine Verbindung: Token bleibt, es wird nachgefragt
    Offline,
    Ready,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SyncState {
    Ok,
    Saving,
    Pending,
    Offline,
    Error(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub week: Week,
    pub path: String,
    pub sha: Option<String>,
    pub dirty: bool,
    pub loaded: bool,
    pub rev: u32,
}

/// Eine Woche, deren Verweis beim Umbenennen einer Notiz mitgeht (siehe `move_file`)
struct WeekFix {
    key: String,
    path: String,
    /// erwartete sha der Datei (None: noch nicht im Repository)
    sha: Option<String>,
    week: Week,
    /// Stand des Slots beim Lesen: hat sich nichts geaendert, gilt `week`
    rev: u32,
    /// im Commit mitschreiben (sonst nur im Speicher umstellen)
    commit: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: u32,
    pub text: String,
    pub kind: &'static str,
    /// Meldung mit Knopf „Rückgängig“ (die Aktion liegt in `Ctx::undo_fns`)
    pub undo: bool,
}

/// Eigene Vorlage fuer den Copilot-Prompt, wie zuletzt aus `PROMPT_PATH` gelesen
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PromptTpl {
    /// eigene Vorlage; None: Standard (keine Datei, leer oder gleich dem Standard)
    pub text: Option<String>,
    /// sha der gelesenen Datei (None: keine Datei)
    pub sha: Option<String>,
    /// Datei da, aber nicht lesbar (offline): bis zum naechsten Versuch gilt der Standard
    pub failed: bool,
}

/// Rueckgaengig-Aktion einer Meldung
type UndoFn = std::sync::Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct PendingWeek {
    week: Week,
    path: String,
    sha: Option<String>,
}

#[derive(Clone, Copy)]
pub struct Ctx {
    pub phase: RwSignal<Phase>,
    pub tab: RwSignal<Tab>,
    pub demo: RwSignal<bool>,
    pub repo: RwSignal<String>,
    pub shared: RwSignal<Shared>,
    pub shared_sha: RwSignal<Option<String>>,
    pub shared_dirty: RwSignal<bool>,
    pub files: RwSignal<Vec<FileEntry>>,
    pub files_loaded: RwSignal<bool>,
    pub weeks: RwSignal<BTreeMap<String, Slot>>,
    pub sel: RwSignal<(i32, u32)>,
    pub sync: RwSignal<SyncState>,
    pub toasts: RwSignal<Vec<Toast>>,
    pub settings_open: RwSignal<bool>,
    /// Zahl der offenen Fenster (ui::modal): Meldungen stehen dann im Fenster
    pub modals: RwSignal<u32>,
    pub update_tag: RwSignal<Option<String>>,
    /// Vorlage fuer den Copilot-Prompt (Import-Fenster)
    pub prompt_tpl: RwSignal<PromptTpl>,
    pub backend: StoredValue<Option<Backend>>,
    saving: StoredValue<bool>,
    save_timer: StoredValue<Option<TimeoutHandle>>,
    shared_timer: StoredValue<Option<TimeoutHandle>>,
    /// Zuletzt aus dem Repo gelesener/geschriebener Stand von .cockpit.json
    /// (None = unbekannt, z. B. Lesefehler beim Start)
    shared_base: StoredValue<Option<Shared>>,
    toast_seq: StoredValue<u32>,
    /// Rueckgaengig-Aktionen der offenen Meldungen (nach Meldungs-id)
    undo_fns: StoredValue<Vec<(u32, UndoFn)>>,
    /// Umbenannte Notizen dieser Sitzung (alt, neu): Beim Zusammenfuehren mit dem Stand auf
    /// GitHub werden alte Links auch dort umgestellt, sonst kaeme der alte Link als „Fehlt“ zurueck.
    renames: StoredValue<Vec<(String, String)>>,
}

pub fn ctx() -> Ctx {
    expect_context::<Ctx>()
}

impl Ctx {
    pub fn new() -> Ctx {
        let (y, kw) = iso_today_key();
        Ctx {
            phase: RwSignal::new(Phase::Boot),
            tab: RwSignal::new(Tab::Woche),
            demo: RwSignal::new(false),
            repo: RwSignal::new(String::new()),
            shared: RwSignal::new(Shared::default()),
            shared_sha: RwSignal::new(None),
            shared_dirty: RwSignal::new(false),
            files: RwSignal::new(vec![]),
            files_loaded: RwSignal::new(false),
            weeks: RwSignal::new(BTreeMap::new()),
            sel: RwSignal::new((y, kw)),
            sync: RwSignal::new(SyncState::Ok),
            toasts: RwSignal::new(vec![]),
            settings_open: RwSignal::new(false),
            modals: RwSignal::new(0),
            update_tag: RwSignal::new(None),
            prompt_tpl: RwSignal::new(PromptTpl::default()),
            backend: StoredValue::new(None),
            saving: StoredValue::new(false),
            save_timer: StoredValue::new(None),
            shared_timer: StoredValue::new(None),
            shared_base: StoredValue::new(None),
            toast_seq: StoredValue::new(0),
            undo_fns: StoredValue::new(vec![]),
            renames: StoredValue::new(vec![]),
        }
    }

    pub fn be(&self) -> Option<Backend> {
        self.backend.get_value()
    }

    // -----------------------------------------------------------------------
    // Meldungen
    // -----------------------------------------------------------------------

    pub fn toast(&self, kind: &'static str, text: impl Into<String>) {
        self.push_toast(kind, text.into(), None);
    }

    /// Meldung mit „Rückgängig“ (8 s, Strg+Z ausserhalb von Feldern nimmt die letzte zurueck).
    /// Statt vorher zu fragen: sofort ausfuehren und hier zuruecknehmen lassen.
    pub fn toast_undo(&self, kind: &'static str, text: impl Into<String>, undo: impl Fn() + Send + Sync + 'static) {
        self.push_toast(kind, text.into(), Some(std::sync::Arc::new(undo)));
    }

    fn push_toast(&self, kind: &'static str, text: String, undo: Option<UndoFn>) {
        let id = self.toast_seq.get_value() + 1;
        self.toast_seq.set_value(id);
        let has_undo = undo.is_some();
        if let Some(f) = undo {
            self.undo_fns.update_value(|v| v.push((id, f)));
        }
        let mut dropped = vec![];
        self.toasts.update(|t| {
            t.push(Toast { id, text, kind, undo: has_undo });
            while t.len() > 4 {
                dropped.push(t.remove(0).id);
            }
        });
        for old in dropped {
            self.undo_fns.update_value(|v| v.retain(|(i, _)| *i != old));
        }
        let ctx = *self;
        let ms = if has_undo { 8000 } else if kind == "error" { 9000 } else { 4500 };
        set_timeout(move || ctx.dismiss_toast(id), Duration::from_millis(ms));
    }

    /// Meldung schliessen (Klick, Zeit abgelaufen); ihr Rueckgaengig verfaellt
    pub fn dismiss_toast(&self, id: u32) {
        let _ = self.toasts.try_update(|t| t.retain(|x| x.id != id));
        let _ = self.undo_fns.try_update_value(|v| v.retain(|(i, _)| *i != id));
    }

    /// „Rückgängig“ einer Meldung ausfuehren (nur einmal)
    pub fn run_undo(&self, id: u32) -> bool {
        let f = self.undo_fns.try_update_value(|v| v.iter().position(|(i, _)| *i == id).map(|p| v.remove(p).1)).flatten();
        self.dismiss_toast(id);
        match f {
            Some(f) => {
                f();
                true
            }
            None => false,
        }
    }

    /// Strg+Z: die juengste Meldung mit „Rückgängig“
    pub fn undo_last(&self) -> bool {
        match self.undo_fns.with_value(|v| v.last().map(|(i, _)| *i)) {
            Some(id) => self.run_undo(id),
            None => false,
        }
    }

    pub fn report(&self, e: &GhError) {
        match e {
            GhError::Network => self.sync.set(SyncState::Offline),
            GhError::Auth => {
                self.sync.set(SyncState::Error(e.text()));
                self.toast("error", e.text());
            }
            _ => self.toast("error", e.text()),
        }
    }

    // -----------------------------------------------------------------------
    // Start
    // -----------------------------------------------------------------------

    pub fn boot(&self) {
        let ctx = *self;
        let href = String::from(crate::util::window().location().href().unwrap_or_default());
        let host = String::from(crate::util::window().location().hostname().unwrap_or_default());
        if href.contains("?demo") || href.contains("&demo") || host.ends_with("github.io") {
            ctx.start_demo(false);
            return;
        }
        match load_auth() {
            Some(a) => spawn_local(async move { ctx.connect(a, false).await }),
            None => ctx.phase.set(Phase::Setup(String::new())),
        }
    }

    /// Nach einem Start ohne Verbindung erneut verbinden.
    pub fn retry_connect(&self) {
        let ctx = *self;
        if let Some(a) = load_auth() {
            ctx.phase.set(Phase::Boot);
            spawn_local(async move { ctx.connect(a, false).await });
        } else {
            ctx.phase.set(Phase::Setup(String::new()));
        }
    }

    pub fn start_demo(&self, reset: bool) {
        crate::fs::seed_local(crate::demo::files(), reset);
        // Material vom Handy-Bot auch in einer Demo, die schon vor dieser Funktion gefuellt war
        crate::fs::seed_local_once("cockpit2_demo_material", crate::demo::material());
        self.demo.set(true);
        self.repo.set("demo/ausbildung".into());
        self.backend.set_value(Some(Backend::Local));
        self.weeks.set(BTreeMap::new());
        let ctx = *self;
        spawn_local(async move {
            ctx.load_all().await;
            ctx.phase.set(Phase::Ready);
        });
    }

    /// Mit Repository verbinden. `fresh`: aus dem Einrichtungsdialog.
    pub async fn connect(&self, auth: Auth, fresh: bool) {
        if self.repo.get_untracked() != auth.repo {
            self.reset_repo_state();
        }
        let gh = Gh { token: auth.token.clone(), repo: auth.repo.clone() };
        match gh.repo_info().await {
            Ok(info) => {
                if !info.can_push {
                    self.phase.set(Phase::Setup(
                        "Dein Token kann das Repository lesen, aber nicht schreiben. Stell beim Token „Contents: Read and write“ ein.".into(),
                    ));
                    return;
                }
                if fresh && !info.private {
                    self.toast("warn", "Achtung: Dein Repository ist öffentlich. Für dein Berichtsheft besser auf „Private“ stellen.");
                }
                save_auth(&auth);
                self.repo.set(auth.repo.clone());
                self.backend.set_value(Some(Backend::Gh { gh, branch: info.default_branch }));
                self.load_all().await;
                self.phase.set(Phase::Ready);
                crate::update::quiet_check(*self);
            }
            Err(GhError::Network) if !fresh => self.phase.set(Phase::Offline),
            Err(GhError::Network) => {
                self.phase.set(Phase::Setup("Keine Verbindung zu GitHub. Prüfe die Internetverbindung und versuche es erneut.".into()));
            }
            Err(e) => self.phase.set(Phase::Setup(e.text())),
        }
    }

    /// Dateiliste, gemeinsame Einstellungen, Migration aus v1, aktuelle Woche.
    pub async fn load_all(&self) {
        let Some(be) = self.be() else { return };
        // ungespeicherte Wochen vom letzten Mal zuerst zurueckholen
        self.restore_pending();
        match be.list().await {
            Ok(list) => {
                self.files.set(list);
                self.files_loaded.set(true);
            }
            Err(e) => {
                self.report(&e);
                return;
            }
        }
        // gemeinsame Einstellungen
        let shared_ok = match be.read(SHARED_PATH).await {
            Ok(Some((bytes, sha))) => {
                self.shared_sha.set(Some(sha));
                match serde_json::from_slice::<Shared>(&bytes) {
                    Ok(s) => {
                        self.shared.set(s.clone());
                        self.shared_base.set_value(Some(s));
                        true
                    }
                    Err(_) => false,
                }
            }
            Ok(None) => {
                self.shared_sha.set(None);
                self.shared.set(Shared::default());
                self.shared_base.set_value(Some(Shared::default()));
                true
            }
            Err(e) => {
                self.report(&e);
                false
            }
        };
        // Migration nur, wenn sicher ist, ob es schon Einstellungen gibt
        if !be.is_demo() && shared_ok {
            crate::migrate::run(*self).await;
        }
        let (y, kw) = self.sel.get_untracked();
        self.ensure_week(y, kw).await;
        let (py, pk) = prev_week(y, kw);
        self.ensure_week(py, pk).await;
        if self.weeks.with_untracked(|m| m.values().any(|s| s.dirty)) {
            self.schedule_save(10);
        }
    }

    /// Dateiliste neu holen (Aktualisieren-Knopf, Rueckkehr ins Fenster).
    pub async fn refresh(&self) {
        let Some(be) = self.be() else { return };
        match be.list().await {
            Ok(list) => {
                self.files.set(list);
                if self.sync.get_untracked() == SyncState::Offline {
                    self.sync.set(SyncState::Ok);
                    self.schedule_save(10);
                }
            }
            Err(e) => {
                self.report(&e);
                return;
            }
        }
        // Einstellungen/Lernstand von anderen Geraeten
        let remote_shared = self.files.with_untracked(|f| f.iter().find(|e| e.path == SHARED_PATH).map(|e| e.sha.clone()));
        if remote_shared.is_some() && remote_shared != self.shared_sha.get_untracked() && !self.shared_dirty.get_untracked() {
            if let Ok(Some((bytes, sha))) = be.read(SHARED_PATH).await {
                if let Ok(s) = serde_json::from_slice::<Shared>(&bytes) {
                    if !self.shared_dirty.get_untracked() {
                        self.shared.set(s.clone());
                        self.shared_base.set_value(Some(s));
                        self.shared_sha.set(Some(sha));
                    }
                }
            }
        }
        // geaenderte Wochen neu laden (andere Geraete), eigene Aenderungen behalten
        let index = self.week_index();
        let loaded: Vec<(String, Option<String>, bool)> =
            self.weeks.with_untracked(|m| m.iter().map(|(k, s)| (k.clone(), s.sha.clone(), s.dirty)).collect());
        for (key, sha, dirty) in loaded {
            if dirty {
                continue;
            }
            if let Some((_, remote_sha)) = index.get(&key) {
                if Some(remote_sha) != sha.as_ref() {
                    if let Some((y, kw)) = split_key(&key) {
                        self.load_week(y, kw).await;
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Wochen
    // -----------------------------------------------------------------------

    pub fn start_date(&self) -> chrono::NaiveDate {
        self.shared.with_untracked(|s| s.start_date())
    }

    /// Woche -> (Pfad, sha) aus der Dateiliste
    pub fn week_index(&self) -> BTreeMap<String, (String, String)> {
        let start = self.start_date();
        self.files.with_untracked(|files| {
            let mut m = BTreeMap::new();
            for f in files {
                if let Some((y, kw)) = parse_week_path(&f.path, start) {
                    // bei Dubletten gewinnt die Datei mit Jahr im Namen
                    let key = week_key(y, kw);
                    let has_year = f.path.contains(&format!("_{}.md", y));
                    if has_year || !m.contains_key(&key) {
                        m.insert(key, (f.path.clone(), f.sha.clone()));
                    }
                }
            }
            m
        })
    }

    pub async fn ensure_week(&self, y: i32, kw: u32) {
        let key = week_key(y, kw);
        if self.weeks.with_untracked(|m| m.get(&key).map(|s| s.loaded).unwrap_or(false)) {
            return;
        }
        self.load_week(y, kw).await;
    }

    async fn load_week(&self, y: i32, kw: u32) {
        let Some(be) = self.be() else { return };
        let key = week_key(y, kw);
        let targets = self.shared.with_untracked(|s| s.targets);
        let start = self.start_date();
        let index = self.week_index();
        let (path, sha) = match index.get(&key) {
            Some((p, s)) => (p.clone(), Some(s.clone())),
            None => (week_path(start, y, kw), None),
        };
        let mut week = Week::empty(y, kw, &targets);
        let mut real_sha = None;
        if sha.is_some() {
            match be.read(&path).await {
                Ok(Some((bytes, s))) => {
                    week = parse_markdown(&String::from_utf8_lossy(&bytes), y, kw, &targets);
                    real_sha = Some(s);
                }
                Ok(None) => {}
                Err(e) => {
                    self.report(&e);
                    return;
                }
            }
        }
        // lokale Aenderungen (z. B. offline) werden unten mit dem neuen Stand vereint: Anlagen, die
        // nur sie haben und deren Datei es nicht mehr gibt, vorher bestimmen (wie in flush)
        let mine = self.weeks.with_untracked(|m| m.get(&key).filter(|s| s.dirty).map(|s| s.week.clone()));
        let mut dead: Vec<String> = vec![];
        if let Some(mine) = mine {
            let merged = merge(&mine, &week);
            let only = crate::attach::only_mine(&merged.topic_text, &week.topic_text, &path);
            if !only.is_empty() && self.fresh_list(&be, &mut None).await {
                dead = self.dead(&merged, &week, &path);
            }
        }
        self.weeks.update(|m| {
            let entry = m.entry(key.clone()).or_insert(Slot {
                week: week.clone(),
                path: path.clone(),
                sha: real_sha.clone(),
                dirty: false,
                loaded: true,
                rev: 0,
            });
            if entry.dirty {
                entry.week = merge(&entry.week, &week);
                if !dead.is_empty() {
                    entry.week.topic_text = crate::attach::drop_dead(&entry.week.topic_text, &week.topic_text, &path, |p| !dead.iter().any(|d| d == p));
                }
            } else {
                entry.week = week;
            }
            entry.path = path;
            entry.sha = real_sha;
            entry.loaded = true;
        });
    }

    pub fn select_week(&self, y: i32, kw: u32) {
        self.sel.set((y, kw));
        let ctx = *self;
        spawn_local(async move {
            ctx.ensure_week(y, kw).await;
            // Nachbarwochen vorladen: ← und → zeigen sie dann sofort (vorgeladen heisst nie geaendert)
            if ctx.sel.get_untracked() == (y, kw) {
                let (py, pk) = prev_week(y, kw);
                let (ny, nk) = next_week(y, kw);
                ctx.ensure_week(ny, nk).await;
                ctx.ensure_week(py, pk).await;
            }
        });
    }

    /// Aenderung an einer Woche: sofort sichtbar, nach kurzer Pause gespeichert.
    pub fn edit_week(&self, key: &str, f: impl FnOnce(&mut Week)) {
        let mut changed_status = None;
        self.weeks.update(|m| {
            if let Some(s) = m.get_mut(key) {
                let before = s.week.status;
                f(&mut s.week);
                // Anlagen als Gruppe ans Ende (ein aelteres Geraet hat evtl. darunter weitergeschrieben)
                s.week.topic_text = crate::attach::tidy(&s.week.topic_text);
                s.week.updated = now_iso();
                s.dirty = true;
                s.rev += 1;
                if s.week.status != before {
                    changed_status = Some(s.week.status);
                }
            }
        });
        if let Some(st) = changed_status {
            let k = key.to_string();
            self.edit_shared(|s| {
                if st == Status::Fertig {
                    s.weeks.insert(k, "fertig".into());
                } else {
                    s.weeks.remove(&k);
                }
            });
        }
        self.persist_pending();
        self.sync.set(SyncState::Pending);
        self.schedule_save(1500);
    }

    fn persist_pending(&self) {
        let pending: BTreeMap<String, PendingWeek> = self.weeks.with_untracked(|m| {
            m.iter()
                .filter(|(_, s)| s.dirty)
                .map(|(k, s)| (k.clone(), PendingWeek { week: s.week.clone(), path: s.path.clone(), sha: s.sha.clone() }))
                .collect()
        });
        let key = format!("{}:{}", PENDING_KEY, self.repo.get_untracked());
        if pending.is_empty() {
            ls_remove(&key);
        } else {
            ls_set_json(&key, &pending);
        }
    }

    fn restore_pending(&self) {
        let key = format!("{}:{}", PENDING_KEY, self.repo.get_untracked());
        let pending: BTreeMap<String, PendingWeek> = ls_get_json(&key).unwrap_or_default();
        if pending.is_empty() {
            return;
        }
        self.weeks.update(|m| {
            for (k, p) in pending {
                m.insert(k, Slot { week: p.week, path: p.path, sha: p.sha, dirty: true, loaded: false, rev: 1 });
            }
        });
        self.sync.set(SyncState::Pending);
    }

    pub fn schedule_save(&self, ms: u64) {
        if let Some(h) = self.save_timer.get_value() {
            h.clear();
        }
        let ctx = *self;
        let h = set_timeout_with_handle(move || spawn_local(async move { ctx.flush().await }), Duration::from_millis(ms)).ok();
        self.save_timer.set_value(h);
    }

    /// Dateiliste fuer dieses Speichern frisch laden, hoechstens einmal (`listed`: None = noch
    /// nicht versucht). false: Der Abruf ist gescheitert, die bekannte Liste kann veraltet sein.
    async fn fresh_list(&self, be: &Backend, listed: &mut Option<bool>) -> bool {
        if listed.is_none() {
            let ok = match be.list().await {
                Ok(list) => {
                    self.files.set(list);
                    true
                }
                Err(_) => false,
            };
            *listed = Some(ok);
        }
        *listed == Some(true)
    }

    /// Stand einer Woche von GitHub mit den Umbenennungen dieser Sitzung (vor dem Zusammenfuehren).
    /// Ein Paar (alt, neu) gilt nur, wenn es `alt` laut frischer Dateiliste nicht mehr gibt: Ein
    /// anderes Geraet kann unter dem frei gewordenen Namen eine neue Datei angelegt haben, dann
    /// meint sein Link diese Datei. Ohne frische Liste bleibt der Stand, wie er ist: Ein alter
    /// Link zeigt dann als „Fehlt“ (sichtbar, behebbar) statt einen neuen still umzubiegen.
    /// `alt` genau so geschrieben: Nach „foto.jpg“ → „Foto.jpg“ gibt es „foto.jpg“ nicht mehr
    /// (auf GitHub zwei Dateien), klein verglichen fände sich die umbenannte Datei selbst.
    async fn renamed(&self, be: &Backend, mut w: Week, path: &str, listed: &mut Option<bool>) -> Week {
        let renames = self.renames.get_value();
        if !renames.iter().any(|(old, _)| crate::attach::has(&w.topic_text, old, path)) {
            return w;
        }
        let fresh = self.fresh_list(be, listed).await;
        w.topic_text = crate::attach::rewrite_renamed(&w.topic_text, path, &renames, |p| fresh.then(|| self.file(p).is_some()));
        w
    }

    /// Nach dem Zusammenfuehren mit dem Stand `theirs` von GitHub: Anlagen, die nur der eigene
    /// Stand hat und deren Datei es laut frischer Dateiliste nicht mehr gibt, fallen weg (siehe
    /// attach::drop_dead). Ein Geraet mit aelterem Stand kennt eine Umbenennung auf einem anderen
    /// Geraet nicht und schriebe sonst den toten Link zurueck. Ohne frische Liste bleibt alles.
    async fn drop_dead(&self, be: &Backend, mut w: Week, theirs: &Week, path: &str, listed: &mut Option<bool>) -> Week {
        if crate::attach::only_mine(&w.topic_text, &theirs.topic_text, path).is_empty() || !self.fresh_list(be, listed).await {
            return w;
        }
        let dead = self.dead(&w, theirs, path);
        w.topic_text = crate::attach::drop_dead(&w.topic_text, &theirs.topic_text, path, |p| !dead.iter().any(|d| d == p));
        w
    }

    /// Anlagen nur im eigenen Stand `w`, deren Datei es laut Dateiliste nicht mehr gibt: genau so
    /// geschrieben wie in renamed(), sonst bliebe nach „foto.jpg“ → „Foto.jpg“ auf einem anderen
    /// Geraet der alte Link stehen (siehe attach::dead)
    fn dead(&self, w: &Week, theirs: &Week, path: &str) -> Vec<String> {
        crate::attach::dead(&w.topic_text, &theirs.topic_text, path, |p| self.file(p).is_some(), |p| self.path_exists(p))
    }

    /// Nach dem Zusammenfuehren: Verweist das Thema auf Dateien, die die Dateiliste nicht kennt
    /// (gerade auf dem anderen Geraet hochgeladen), die Liste neu laden. Sonst zeigen ihre Kacheln
    /// bis zum Neuladen „Fehlt“ mit „Entfernen“. Scheitert der Abruf, bleibt es dabei.
    async fn know_files(&self, be: &Backend, w: &Week, path: &str, listed: &mut Option<bool>) {
        if crate::attach::atts(&w.topic_text).iter().filter_map(|a| a.path(path)).any(|p| !self.path_exists(&p)) {
            self.fresh_list(be, listed).await;
        }
    }

    /// Alle geaenderten Wochen hochladen. Laeuft nie doppelt.
    pub async fn flush(&self) {
        if self.saving.get_value() {
            self.schedule_save(800);
            return;
        }
        let Some(be) = self.be() else { return };
        self.saving.set_value(true);
        self.sync.set(SyncState::Saving);
        let start = self.start_date();
        let (name, prof, comp) = self.shared.with_untracked(|s| (s.name.clone(), s.profession.clone(), s.company.clone()));
        let dirty: Vec<(String, Slot)> =
            self.weeks.with_untracked(|m| m.iter().filter(|(_, s)| s.dirty).map(|(k, s)| (k.clone(), s.clone())).collect());
        let mut failed: Option<GhError> = None;
        let mut listed = None;
        for (key, slot) in dirty {
            let meta = Meta { name: &name, profession: &prof, company: &comp, start };
            let mut week = slot.week.clone();
            let mut sha = slot.sha.clone();
            if !slot.loaded {
                // aus dem Offline-Speicher: erst mit dem aktuellen Stand abgleichen
                if let Ok(Some((bytes, s))) = be.read(&slot.path).await {
                    let targets = self.shared.with_untracked(|s| s.targets);
                    let remote = parse_markdown(&String::from_utf8_lossy(&bytes), week.year, week.kw, &targets);
                    let remote = self.renamed(&be, remote, &slot.path, &mut listed).await;
                    if Some(&s) != sha.as_ref() {
                        week = merge(&week, &remote);
                        week = self.drop_dead(&be, week, &remote, &slot.path, &mut listed).await;
                        self.know_files(&be, &week, &slot.path, &mut listed).await;
                    }
                    sha = Some(s);
                } else {
                    sha = None;
                }
            }
            let msg = format!("Berichtsheft KW {} ({})", week.kw, week.year);
            let mut result = be.write(&slot.path, to_markdown(&week, &meta).as_bytes(), sha.as_deref(), &msg).await;
            if result == Err(GhError::Conflict) {
                // Anderes Geraet war schneller: zusammenfuehren und erneut schreiben
                let targets = self.shared.with_untracked(|s| s.targets);
                match be.read(&slot.path).await {
                    Ok(Some((bytes, s))) => {
                        let remote = parse_markdown(&String::from_utf8_lossy(&bytes), week.year, week.kw, &targets);
                        let remote = self.renamed(&be, remote, &slot.path, &mut listed).await;
                        week = merge(&week, &remote);
                        week = self.drop_dead(&be, week, &remote, &slot.path, &mut listed).await;
                        self.know_files(&be, &week, &slot.path, &mut listed).await;
                        let meta = Meta { name: &name, profession: &prof, company: &comp, start };
                        result = be.write(&slot.path, to_markdown(&week, &meta).as_bytes(), Some(&s), &msg).await;
                        if result.is_ok() {
                            self.toast("info", format!("KW {} wurde auch auf einem anderen Gerät geändert. Beide Stände sind zusammengeführt.", week.kw));
                        }
                    }
                    Ok(None) => {
                        result = be.write(&slot.path, to_markdown(&week, &meta).as_bytes(), None, &msg).await;
                    }
                    Err(e) => result = Err(e),
                }
            }
            match result {
                Ok(new_sha) => {
                    let path = slot.path.clone();
                    self.weeks.update(|m| {
                        if let Some(s) = m.get_mut(&key) {
                            if s.rev == slot.rev {
                                s.dirty = false;
                                s.week = week.clone();
                            } else {
                                // waehrend des Speicherns weiter bearbeitet: nur neue Eintraege
                                // vom anderen Geraet dazunehmen, eigene Loeschungen bleiben
                                s.week = add_new_entries(&s.week, &slot.week, &week);
                            }
                            s.sha = Some(new_sha.clone());
                            s.loaded = true;
                        }
                    });
                    self.files.update(|f| upsert_file(f, &path, &new_sha));
                }
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        self.persist_pending();
        self.saving.set_value(false);
        match failed {
            None => {
                let still = self.weeks.with_untracked(|m| m.values().any(|s| s.dirty));
                self.sync.set(if still { SyncState::Pending } else { SyncState::Ok });
                if still {
                    self.schedule_save(1200);
                }
            }
            Some(GhError::Network) => {
                self.sync.set(SyncState::Offline);
                self.schedule_save(20_000);
            }
            Some(GhError::RateLimit) => {
                self.sync.set(SyncState::Error(GhError::RateLimit.text()));
                self.schedule_save(60_000);
            }
            Some(e) => {
                self.sync.set(SyncState::Error(e.text()));
                self.toast("error", format!("Speichern fehlgeschlagen: {}", e.text()));
            }
        }
        if self.shared_dirty.get_untracked() {
            self.save_shared().await;
        }
    }

    // -----------------------------------------------------------------------
    // Gemeinsame Einstellungen + Lernstand
    // -----------------------------------------------------------------------

    pub fn edit_shared(&self, f: impl FnOnce(&mut Shared)) {
        self.shared.update(|s| {
            f(s);
            s.updated = now_iso();
            if s.app.is_empty() {
                s.app = "Ausbildungs-Cockpit".into();
            }
        });
        self.shared_dirty.set(true);
        self.schedule_shared_save(4000);
    }

    pub async fn save_shared(&self) {
        let Some(be) = self.be() else { return };
        if !self.shared_dirty.get_untracked() {
            return;
        }
        self.shared_dirty.set(false);
        let msg = "Cockpit: Einstellungen und Lernstand";
        let mut sha = self.shared_sha.get_untracked();
        // Stand im Repo unbekannt (Lesefehler beim Start): erst holen und zusammenfuehren
        let mut need_merge = self.shared_base.with_value(|b| b.is_none());
        let mut res: Result<String, GhError> = Err(GhError::Conflict);
        for _ in 0..3 {
            if need_merge {
                match be.read(SHARED_PATH).await {
                    Ok(Some((bytes, remote_sha))) => {
                        if let Ok(remote) = serde_json::from_slice::<Shared>(&bytes) {
                            let base = self.shared_base.get_value().unwrap_or_default();
                            let merged = Shared::merge3(&base, &self.shared.get_untracked(), &remote);
                            self.shared.set(merged);
                        }
                        sha = Some(remote_sha);
                    }
                    Ok(None) => sha = None,
                    Err(e) => {
                        res = Err(e);
                        break;
                    }
                }
            }
            let data = self.shared.get_untracked();
            let body = serde_json::to_vec_pretty(&data).unwrap_or_default();
            res = be.write(SHARED_PATH, &body, sha.as_deref(), msg).await;
            match &res {
                Ok(_) => {
                    self.shared_base.set_value(Some(data));
                    break;
                }
                Err(GhError::Conflict) => need_merge = true,
                Err(_) => break,
            }
        }
        match res {
            Ok(sha) => {
                self.shared_sha.set(Some(sha.clone()));
                self.files.update(|f| upsert_file(f, SHARED_PATH, &sha));
            }
            Err(e) => {
                self.shared_dirty.set(true);
                if e == GhError::Network {
                    self.schedule_shared_save(20_000);
                } else {
                    self.toast("error", format!("Einstellungen nicht gespeichert: {}", e.text()));
                }
            }
        }
    }

    fn schedule_shared_save(&self, ms: u64) {
        if let Some(h) = self.shared_timer.get_value() {
            h.clear();
        }
        let ctx = *self;
        let h = set_timeout_with_handle(move || spawn_local(async move { ctx.save_shared().await }), Duration::from_millis(ms)).ok();
        self.shared_timer.set_value(h);
    }

    /// Lernaktivitaet fuer heute vermerken (Serie).
    pub fn mark_learned_today(&self) {
        let d = iso_date(today());
        if !self.shared.with_untracked(|s| s.learn.days.contains(&d)) {
            self.edit_shared(|s| {
                s.learn.days.insert(d);
            });
        }
    }

    // -----------------------------------------------------------------------
    // Vorlage fuer den Copilot-Prompt
    // -----------------------------------------------------------------------

    /// Eigene Vorlage lesen, wenn sich die Datei laut Dateiliste seit dem letzten Lesen geaendert
    /// hat (sonst sofort fertig). Fehlt sie, gilt der Standard. Ohne Meldung: Ist sie nicht lesbar,
    /// steht `failed`, und das Import-Fenster sagt es.
    pub async fn load_prompt_tpl(&self) {
        let entry = self.file(PROMPT_PATH);
        let (have, failed) = self.prompt_tpl.with_untracked(|t| (t.sha.clone(), t.failed));
        let Some(e) = entry else {
            if have.is_some() || failed {
                let _ = self.prompt_tpl.try_set(PromptTpl::default());
            }
            return;
        };
        if have.as_deref() == Some(e.sha.as_str()) && !failed {
            return;
        }
        let Some(be) = self.be() else { return };
        let res = be.read_entry(&e).await;
        // inzwischen gespeichert oder neu gelesen: dieser Stand ist veraltet
        if self.file(PROMPT_PATH).map(|f| f.sha).as_deref() != Some(e.sha.as_str()) {
            return;
        }
        match res {
            Ok(b) => {
                let _ = self.prompt_tpl.try_set(PromptTpl { text: crate::import::read_template(&b), sha: Some(e.sha), failed: false });
            }
            Err(err) => {
                if err == GhError::Network {
                    self.report(&err);
                }
                // eine schon geladene Fassung gilt weiter, beim naechsten Mal wird neu gelesen
                let _ = self.prompt_tpl.try_update(|t| t.failed = true);
            }
        }
    }

    /// Vorlage speichern; leer oder gleich dem Standard loescht die Datei (der alte Text bleibt im
    /// Verlauf auf GitHub). Hat ein anderes Geraet sie inzwischen geaendert, gewinnt dieser Text.
    /// Zurueck: true, wenn dabei ein anderer Stand als der zuletzt gelesene ersetzt wurde.
    pub async fn save_prompt_tpl(&self, text: &str) -> Result<bool, GhError> {
        let be = self.be().ok_or(GhError::Network)?;
        let body = crate::import::template_file(text);
        let msg = if body.is_empty() { "Cockpit: Standard-Vorlage für den Copilot-Prompt" } else { "Cockpit: Vorlage für den Copilot-Prompt" };
        // Ausgangsstand: die zuletzt gelesene Datei. Nicht lesbar gewesen: erst nachsehen (jeder
        // Versuch endet mit Erfolg, Fehler oder Konflikt, nach einem Konflikt wird neu gelesen).
        let (mut sha, mut known) = self.prompt_tpl.with_untracked(|t| (t.sha.clone(), !t.failed));
        let mut replaced = false;
        let mut last = GhError::Conflict;
        let fail = |e: GhError| {
            if matches!(e, GhError::Network | GhError::Auth) {
                self.report(&e);
            }
            e
        };
        for _ in 0..3 {
            let mut done = None;
            if !known {
                match be.read(PROMPT_PATH).await {
                    Ok(Some((cur, s))) => {
                        let cur = crate::import::template_file(&crate::import::decode_text(&cur));
                        // steht schon so da (anderes Geraet, gleicher Text): nichts zu schreiben
                        if cur == body {
                            done = Some(Some(s.clone()));
                        } else {
                            replaced = true;
                        }
                        sha = Some(s);
                    }
                    Ok(None) => sha = None,
                    Err(e) => return Err(fail(e)),
                }
            }
            let res = match (done, &sha, body.is_empty()) {
                (Some(s), _, _) => Ok(s),
                // Standard und keine Datei: nichts zu tun
                (None, None, true) => Ok(None),
                (None, Some(s), true) => match be.delete(PROMPT_PATH, s, msg).await {
                    Ok(()) | Err(GhError::NotFound) => Ok(None),
                    Err(e) => Err(e),
                },
                (None, s, false) => be.write(PROMPT_PATH, body.as_bytes(), s.as_deref(), msg).await.map(Some),
            };
            match res {
                Ok(new_sha) => {
                    let size = body.len() as u64;
                    let _ = self.files.try_update(|f| match &new_sha {
                        Some(s) => {
                            upsert_file(f, PROMPT_PATH, s);
                            if let Some(e) = f.iter_mut().find(|e| e.path == PROMPT_PATH) {
                                e.size = size;
                            }
                        }
                        None => f.retain(|e| e.path != PROMPT_PATH),
                    });
                    let text = crate::import::read_template(body.as_bytes());
                    let _ = self.prompt_tpl.try_set(PromptTpl { text, sha: new_sha, failed: false });
                    return Ok(replaced);
                }
                // anderes Geraet war schneller (geaendert oder geloescht): neu lesen, dann noch einmal
                Err(e @ (GhError::Conflict | GhError::NotFound)) => {
                    known = false;
                    last = e;
                }
                Err(e) => return Err(fail(e)),
            }
        }
        Err(last)
    }

    // -----------------------------------------------------------------------
    // Dateien (Notizen, Bilder, Uploads)
    // -----------------------------------------------------------------------

    pub fn file(&self, path: &str) -> Option<FileEntry> {
        self.files.with_untracked(|f| f.iter().find(|e| e.path == path).cloned())
    }

    pub fn path_exists(&self, path: &str) -> bool {
        let l = path.to_lowercase();
        self.files.with_untracked(|f| f.iter().any(|e| e.path.to_lowercase() == l))
    }

    /// Freien Dateinamen finden (name.ext, name-2.ext, ...)
    pub fn free_path(&self, folder: &str, name: &str) -> String {
        let (stem, ext) = match name.rfind('.') {
            Some(i) if i > 0 => (&name[..i], &name[i..]),
            _ => (name, ""),
        };
        let mut p = format!("{}/{}", folder, name);
        let mut n = 2;
        while self.path_exists(&p) {
            p = format!("{}/{}-{}{}", folder, stem, n, ext);
            n += 1;
        }
        p
    }

    pub async fn write_file(&self, path: &str, bytes: &[u8], msg: &str) -> Result<String, GhError> {
        let be = self.be().ok_or(GhError::Network)?;
        let sha = self.file(path).map(|f| f.sha);
        let r = be.write(path, bytes, sha.as_deref(), msg).await;
        match &r {
            Ok(new_sha) => {
                let size = bytes.len() as u64;
                self.files.update(|f| {
                    upsert_file(f, path, new_sha);
                    if let Some(e) = f.iter_mut().find(|e| e.path == path) {
                        e.size = size;
                    }
                });
            }
            Err(e) => self.report(e),
        }
        r
    }

    /// Neue Datei unter einem freien Namen anlegen. Hat ein anderes Geraet inzwischen eine Datei
    /// mit diesem Namen angelegt (GitHub meldet einen Konflikt), die Dateiliste neu laden und mit
    /// dem naechsten freien Namen noch einmal schreiben. Ohne Meldung: das zeigt der Aufrufer.
    /// Zurueck: (Pfad, sha).
    pub async fn create_file(&self, folder: &str, name: &str, bytes: &[u8], msg: &str) -> Result<(String, String), GhError> {
        let be = self.be().ok_or(GhError::Network)?;
        let mut tries = 0;
        loop {
            let path = self.free_path(folder, name);
            match be.write(&path, bytes, None, msg).await {
                Ok(sha) => {
                    let size = bytes.len() as u64;
                    self.files.update(|f| {
                        upsert_file(f, &path, &sha);
                        if let Some(e) = f.iter_mut().find(|e| e.path == path) {
                            e.size = size;
                        }
                    });
                    return Ok((path, sha));
                }
                Err(GhError::Conflict) if tries < 2 => {
                    tries += 1;
                    // mit der neuen Liste ist der Name belegt; sonst war es ein anderer Konflikt
                    // (gleichzeitiger Commit) und derselbe Name geht beim naechsten Versuch
                    match be.list().await {
                        Ok(list) => self.files.set(list),
                        Err(e) => return Err(e),
                    }
                }
                Err(e) => {
                    // offline und abgelaufener Token betreffen alles: in der Leiste zeigen
                    if matches!(e, GhError::Network | GhError::Auth) {
                        self.report(&e);
                    }
                    return Err(e);
                }
            }
        }
    }

    pub async fn delete_file(&self, path: &str, msg: &str) -> bool {
        let Some(be) = self.be() else { return false };
        let Some(f) = self.file(path) else { return false };
        match be.delete(path, &f.sha, msg).await {
            Ok(()) => {
                self.files.update(|list| list.retain(|e| e.path != path));
                // Platz frei (Demo-Speicher voll: „Lösch eine große Datei“): ungespeicherte
                // Wochen sichern und gleich wieder speichern, sonst versucht es niemand erneut
                if self.weeks.with_untracked(|m| m.values().any(|s| s.dirty)) {
                    self.persist_pending();
                    self.schedule_save(300);
                }
                true
            }
            Err(e) => {
                self.report(&e);
                false
            }
        }
    }

    pub async fn read_file(&self, path: &str) -> Option<Vec<u8>> {
        let be = self.be()?;
        let entry = self.file(path)?;
        match be.read_entry(&entry).await {
            Ok(b) => Some(b),
            Err(e) => {
                self.report(&e);
                None
            }
        }
    }

    /// Wie `read_file`, aber ohne Fehlermeldung (Vorschaubilder: ein Fehler zeigt nur ein
    /// Symbol, sonst gaebe es eine Meldung je Bild). Fehlt das Netz, zeigt die Leiste „offline“.
    pub async fn read_file_quiet(&self, path: &str) -> Option<Vec<u8>> {
        let be = self.be()?;
        let entry = self.file(path)?;
        match be.read_entry(&entry).await {
            Ok(b) => Some(b),
            Err(e) => {
                if e == GhError::Network {
                    self.report(&e);
                }
                None
            }
        }
    }

    /// Viele Dateien lesen, mehrere gleichzeitig. Zurueck: gelesene Dateien und die Zahl der
    /// Fehlschlaege. Inhalte bleiben nach sha im Zwischenspeicher (ein Blob aendert sich nie).
    pub async fn read_many(&self, entries: Vec<FileEntry>) -> (Vec<(FileEntry, Vec<u8>)>, usize) {
        use std::{
            cell::{Cell, RefCell},
            rc::Rc,
        };
        let Some(be) = self.be() else { return (vec![], entries.len()) };
        let mut out = vec![];
        let mut todo = vec![];
        for e in entries {
            match blob_cache_get(&e.sha) {
                Some(b) => out.push((e, b)),
                None => todo.push(e),
            }
        }
        let got: Rc<RefCell<Vec<(FileEntry, Vec<u8>)>>> = Rc::new(RefCell::new(vec![]));
        let failed = Rc::new(Cell::new(0usize));
        for chunk in todo.chunks(6) {
            let all = js_sys::Array::new();
            for e in chunk {
                let (be, e, got, failed) = (be.clone(), e.clone(), got.clone(), failed.clone());
                all.push(&wasm_bindgen_futures::future_to_promise(async move {
                    match be.read_entry(&e).await {
                        Ok(b) => got.borrow_mut().push((e, b)),
                        Err(_) => failed.set(failed.get() + 1),
                    }
                    Ok(wasm_bindgen::JsValue::UNDEFINED)
                }));
            }
            let _ = wasm_bindgen_futures::JsFuture::from(js_sys::Promise::all(&all)).await;
        }
        let fresh: Vec<(FileEntry, Vec<u8>)> = got.borrow_mut().drain(..).collect();
        for (e, b) in fresh {
            blob_cache_put(&e.sha, &b);
            out.push((e, b));
        }
        (out, failed.get())
    }

    /// Datei umbenennen oder verschieben - als EIN Commit, ohne sie herunterzuladen.
    /// Verweise auf die Datei in Markdown-Notizen werden mit angepasst, eine verschobene
    /// Notiz nimmt ihre eigenen relativen Verweise mit. Ok(Anzahl angepasster Notizen).
    /// Notiz umbenennen oder verschieben. Notizen und Wochen, die darauf verweisen (Anlagen im
    /// Thema), werden im selben Commit angepasst. Zurueck: Zahl der angepassten Notizen und Wochen.
    pub async fn move_file(&self, old: &str, new: &str, msg: &str) -> Result<(usize, usize), String> {
        // solange laeuft kein Speichern der Wochen (flush wartet), sonst stimmten die shas nicht
        let mut waited = 0;
        while self.saving.get_value() {
            if waited >= 15_000 {
                return Err("Gerade wird noch gespeichert. Versuch es gleich noch einmal.".into());
            }
            sleep(150).await;
            waited += 150;
        }
        self.saving.set_value(true);
        let r = self.move_file_locked(old, new, msg).await;
        self.saving.set_value(false);
        if self.weeks.with_untracked(|m| m.values().any(|s| s.dirty)) {
            self.schedule_save(300);
        }
        r
    }

    async fn move_file_locked(&self, old: &str, new: &str, msg: &str) -> Result<(usize, usize), String> {
        let be = self.be().ok_or_else(|| GhError::Network.text())?;
        let entry = self.file(old).ok_or("Die Datei gibt es nicht mehr. Lade die Seite neu.")?;
        if old == new {
            return Ok((0, 0));
        }
        // Ziel belegt? Auch Gross-/Kleinschreibung (Windows) und gleichnamige Ordner
        let (nl, nd) = (new.to_lowercase(), format!("{}/", new.to_lowercase()));
        let taken = self.files.with_untracked(|f| {
            f.iter().any(|e| {
                let l = e.path.to_lowercase();
                e.path != old && (l == nl || l.starts_with(&nd))
            })
        });
        if taken {
            return Err("Eine Datei mit diesem Namen gibt es dort schon.".into());
        }
        let is_md = |p: &str| p.to_lowercase().ends_with(".md");
        let candidates: Vec<FileEntry> = self.files.with_untracked(|f| {
            f.iter()
                .filter(|e| e.path != old && crate::ui::notes::is_note(&e.path) && e.size < 300_000 && is_md(&e.path))
                .cloned()
                .collect()
        });
        let mut moved = crate::fs::Change::Keep { path: new.to_string(), sha: entry.sha.clone() };
        if is_md(old) && entry.size < 300_000 {
            let (own, failed) = self.read_many(vec![entry.clone()]).await;
            if failed > 0 {
                return Err("Die Notiz ließ sich nicht lesen. Es wurde nichts geändert, versuch es gleich noch einmal.".into());
            }
            if let Some(t) = own.into_iter().next().and_then(|(_, b)| String::from_utf8(b).ok()).and_then(|t| crate::md::rebase_links(&t, old, new)) {
                moved = crate::fs::Change::Put { path: new.to_string(), bytes: t.into_bytes() };
            }
        }
        let mut changes = vec![moved, crate::fs::Change::Delete { path: old.to_string() }];
        // die Datei muss noch so da sein, das Ziel frei
        let mut expect = vec![(old.to_string(), Some(entry.sha.clone())), (new.to_string(), None)];
        let (read, failed) = self.read_many(candidates).await;
        if failed > 0 {
            return Err(format!(
                "{} ließ{} sich nicht prüfen. Es wurde nichts geändert, versuch es gleich noch einmal.",
                if failed == 1 { "Eine Notiz".to_string() } else { format!("{} Notizen", failed) },
                if failed == 1 { "" } else { "en" }
            ));
        }
        for (e, bytes) in read {
            let Ok(text) = String::from_utf8(bytes) else { continue };
            let dir = e.path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            if let Some(t) = crate::md::rewrite_links(&text, dir, old, new) {
                changes.push(crate::fs::Change::Put { path: e.path.clone(), bytes: t.into_bytes() });
                expect.push((e.path.clone(), Some(e.sha.clone())));
            }
        }
        let notes = changes.len() - 2;
        let fixes = self.weeks_linking(old, new).await?;
        let start = self.start_date();
        let (name, prof, comp) = self.shared.with_untracked(|s| (s.name.clone(), s.profession.clone(), s.company.clone()));
        let meta = Meta { name: &name, profession: &prof, company: &comp, start };
        for f in fixes.iter().filter(|f| f.commit) {
            changes.push(crate::fs::Change::Put { path: f.path.clone(), bytes: to_markdown(&f.week, &meta).into_bytes() });
            expect.push((f.path.clone(), f.sha.clone()));
        }
        match be.commit(&changes, &expect, msg).await {
            Ok(()) => {
                self.renames.update_value(|r| r.push((old.to_string(), new.to_string())));
                let list = be.list().await.ok();
                match &list {
                    Some(l) => self.files.set(l.clone()),
                    None => {
                        self.files.update(|f| {
                            if let Some(e) = f.iter_mut().find(|e| e.path == old) {
                                e.path = new.to_string();
                            }
                        });
                        // geaenderte Notizen haben neue shas: Liste spaeter neu laden
                        spawn_local({
                            let ctx = *self;
                            async move { ctx.refresh().await }
                        });
                    }
                }
                // geladene Wochen: neuer Stand; was inzwischen weiter bearbeitet wurde, bleibt
                // zu speichern (mit dem umgestellten Verweis)
                self.weeks.update(|m| {
                    for f in &fixes {
                        let Some(s) = m.get_mut(&f.key) else { continue };
                        if s.rev == f.rev {
                            s.week = f.week.clone();
                            if f.commit {
                                s.dirty = false;
                            }
                        } else if let Some(t) = crate::attach::rewrite(&s.week.topic_text, &s.path, old, new) {
                            s.week.topic_text = t;
                        }
                        if !f.commit {
                            // nur im Speicher umgestellt: wird mit der naechsten Speicherung geschrieben
                            s.dirty = true;
                            s.rev += 1;
                        } else {
                            // ohne neue Liste kennt das Cockpit die sha nicht: beim naechsten
                            // Speichern wird zusammengefuehrt
                            s.sha = list.as_ref().and_then(|l| l.iter().find(|e| e.path == f.path).map(|e| e.sha.clone()));
                        }
                    }
                });
                self.persist_pending();
                Ok((notes, fixes.iter().filter(|f| f.commit).count()))
            }
            Err(GhError::Conflict) => {
                spawn_local({
                    let ctx = *self;
                    async move { ctx.refresh().await }
                });
                Err("Die Datei, das Ziel oder eine Notiz oder Woche mit Verweis darauf wurde inzwischen woanders geändert. Die Liste ist neu geladen, versuch es noch einmal.".into())
            }
            Err(e) => Err(e.text()),
        }
    }

    /// Alle Wochen mit ihrem aktuellen Stand, fuer Verweis-Pruefungen beim Umbenennen und Loeschen
    /// einer Notiz. Geladene Wochen (auch mit ungespeicherten Aenderungen) kommen aus dem Speicher,
    /// die uebrigen aus den Dateien (gelesen wird ueber den Zwischenspeicher). Noch nicht
    /// abgeglichene (offline gespeicherte) und noch nicht hochgeladene Wochen haben `commit: false`.
    /// Err: Zahl der Wochendateien, die sich nicht lesen liessen.
    async fn all_weeks(&self) -> Result<Vec<WeekFix>, usize> {
        let index = self.week_index();
        let slots: BTreeMap<String, Slot> = self.weeks.get_untracked();
        let mut out = vec![];
        let mut to_read = vec![];
        for (key, (path, sha)) in &index {
            match slots.get(key) {
                // geladen und gleicher Stand oder lokal geaendert: was im Speicher steht, gilt
                Some(s) if s.loaded && s.path == *path && (s.dirty || s.sha.as_deref() == Some(sha.as_str())) => {
                    out.push(WeekFix { key: key.clone(), path: path.clone(), sha: s.sha.clone(), week: s.week.clone(), rev: s.rev, commit: true });
                }
                Some(s) if s.dirty => {}
                _ => {
                    if let Some(e) = self.file(path) {
                        to_read.push((key.clone(), e));
                    }
                }
            }
        }
        // nur lokal: noch nicht hochgeladene oder noch nicht abgeglichene Wochen
        for (key, s) in &slots {
            if s.dirty && !out.iter().any(|f| f.key == *key) {
                out.push(WeekFix { key: key.clone(), path: s.path.clone(), sha: s.sha.clone(), week: s.week.clone(), rev: s.rev, commit: false });
            }
        }
        let entries: Vec<FileEntry> = to_read.iter().map(|(_, e)| e.clone()).collect();
        let (read, failed) = self.read_many(entries).await;
        if failed > 0 {
            return Err(failed);
        }
        let targets = self.shared.with_untracked(|s| s.targets);
        for (e, bytes) in read {
            let Some((key, _)) = to_read.iter().find(|(_, f)| f.path == e.path) else { continue };
            let Some((y, kw)) = split_key(key) else { continue };
            let week = parse_markdown(&String::from_utf8_lossy(&bytes), y, kw, &targets);
            let rev = slots.get(key).map(|s| s.rev).unwrap_or(0);
            out.push(WeekFix { key: key.clone(), path: e.path.clone(), sha: Some(e.sha.clone()), week, rev, commit: true });
        }
        Ok(out)
    }

    /// Wochen, deren Thema auf `old` verweist, mit umgestelltem Verweis. Gelesen und neu
    /// geschrieben wird die ganze Woche (nie Textersatz in der Datei).
    async fn weeks_linking(&self, old: &str, new: &str) -> Result<Vec<WeekFix>, String> {
        let all = self.all_weeks().await.map_err(|failed| {
            format!(
                "{} ließ{} sich nicht prüfen. Es wurde nichts geändert, versuch es gleich noch einmal.",
                if failed == 1 { "Eine Woche".to_string() } else { format!("{} Wochen", failed) },
                if failed == 1 { "" } else { "en" }
            )
        })?;
        let mut out = vec![];
        for mut f in all {
            if let Some(t) = crate::attach::rewrite(&f.week.topic_text, &f.path, old, new) {
                f.week.topic_text = t;
                f.week.updated = now_iso();
                out.push(f);
            }
        }
        Ok(out)
    }

    /// An welchen Wochen haengt die Datei (Anlage oder Link im Thema)? None: nicht zu pruefen
    /// (Wochendateien nicht lesbar, z. B. offline).
    pub async fn weeks_linking_to(&self, path: &str) -> Option<Vec<(i32, u32)>> {
        let all = self.all_weeks().await.ok()?;
        let mut out: Vec<(i32, u32)> =
            all.iter().filter(|f| crate::attach::has(&f.week.topic_text, path, &f.path)).filter_map(|f| split_key(&f.key)).collect();
        out.sort();
        out.dedup();
        Some(out)
    }

    pub fn logout(&self) {
        ls_remove(AUTH_KEY);
        self.backend.set_value(None);
        self.reset_repo_state();
        self.phase.set(Phase::Setup(String::new()));
    }

    /// Alles vergessen, was zum bisherigen Repository gehoert (nicht den Offline-Speicher).
    fn reset_repo_state(&self) {
        for t in [self.save_timer, self.shared_timer] {
            if let Some(h) = t.get_value() {
                h.clear();
            }
            t.set_value(None);
        }
        self.weeks.set(BTreeMap::new());
        self.files.set(vec![]);
        self.files_loaded.set(false);
        self.shared.set(Shared::default());
        self.shared_sha.set(None);
        self.shared_dirty.set(false);
        self.shared_base.set_value(None);
        self.renames.set_value(vec![]);
        self.prompt_tpl.set(PromptTpl::default());
        self.sync.set(SyncState::Ok);
    }
}

pub fn split_key(key: &str) -> Option<(i32, u32)> {
    let (a, b) = key.split_once('_')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn upsert_file(list: &mut Vec<FileEntry>, path: &str, sha: &str) {
    if let Some(e) = list.iter_mut().find(|e| e.path == path) {
        e.sha = sha.to_string();
    } else {
        list.push(FileEntry { path: path.to_string(), sha: sha.to_string(), size: 0 });
    }
}

/// Zugangsdaten: zuerst v2, sonst aus Version 1 (gleicher Browser, gleicher Port).
pub fn load_auth() -> Option<Auth> {
    if let Some(a) = ls_get_json::<Auth>(AUTH_KEY) {
        if crate::gh::valid_repo(&a.repo) && crate::gh::valid_token(&a.token) {
            return Some(a);
        }
    }
    let v1: serde_json::Value = ls_get_json("cockpit_cfg_v5")?;
    let token = v1.get("token")?.as_str()?.trim().to_string();
    let repo = v1.get("repo")?.as_str()?.trim().to_string();
    (crate::gh::valid_repo(&repo) && crate::gh::valid_token(&token)).then_some(Auth { repo, token })
}

pub fn save_auth(a: &Auth) {
    ls_set_json(AUTH_KEY, a);
}

// Zwischenspeicher fuer Notiztexte nach sha (Umbenennen/Verschieben liest sonst jedes Mal alle Notizen)
thread_local! {
    static BLOBS: std::cell::RefCell<(usize, std::collections::HashMap<String, Vec<u8>>)> = Default::default();
}
const BLOB_CACHE_MAX: usize = 16_000_000;

fn blob_cache_get(sha: &str) -> Option<Vec<u8>> {
    BLOBS.with(|c| c.borrow().1.get(sha).cloned())
}

fn blob_cache_put(sha: &str, bytes: &[u8]) {
    if sha.is_empty() || bytes.len() > 300_000 {
        return;
    }
    BLOBS.with(|c| {
        let mut c = c.borrow_mut();
        if c.0 + bytes.len() > BLOB_CACHE_MAX {
            c.1.clear();
            c.0 = 0;
        }
        if c.1.insert(sha.to_string(), bytes.to_vec()).is_none() {
            c.0 += bytes.len();
        }
    });
}
