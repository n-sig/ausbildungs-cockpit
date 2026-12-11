//! Notizen: alles aus 02_ bis 05_ (und eigenen Ordnern). Inbox vom Handy-Bot,
//! Mitschriften aus Betrieb und Schule, Bilder. Jede Notiz ist eine Datei.

use crate::state::*;
use crate::ui::icons::Icon;
use crate::ui::widgets::{clipboard_image, file_bytes, repo_blob_url, Markdown};
use crate::util::*;
use crate::week::{week_key, DAY_NAMES};
use chrono::Datelike;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::cell::RefCell;
use std::collections::HashMap;

pub const INBOX: &str = "05_Transfer_Inbox";
pub const ASSETS: &str = "04_Assets_Screenshots";

/// (Ordner, Name)
pub const FOLDERS: [(&str, &str); 4] = [
    (INBOX, "Inbox"),
    ("03_Betrieb_Notizen", "Betrieb"),
    ("02_Berufsschule", "Schule"),
    (ASSETS, "Bilder"),
];
/// Ordner im Hauptverzeichnis, die keine Notizen enthalten
const SKIP_TOP: [&str; 9] = ["01_Berichtsheft", "rust", "src", "docs", "demo", "target", "node_modules", "dist", "assets"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Text,
    Image,
    Audio,
    Pdf,
    Other,
}

pub fn kind_of(path: &str) -> Kind {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "md" | "txt" | "csv" | "log" | "json" | "py" | "yml" | "yaml" | "ini" | "conf" | "cfg" | "sh" | "ps1" | "bat" | "xml" => Kind::Text,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" => Kind::Image,
        "ogg" | "oga" | "opus" | "mp3" | "m4a" | "wav" | "webm" => Kind::Audio,
        "pdf" => Kind::Pdf,
        _ => Kind::Other,
    }
}

/// Kurzer Hinweis auf den Dateityp; Textnotizen brauchen keinen.
fn kind_label(k: Kind) -> Option<&'static str> {
    match k {
        Kind::Text => None,
        Kind::Image => Some("Bild"),
        Kind::Audio => Some("Audio"),
        Kind::Pdf => Some("PDF"),
        Kind::Other => Some("Datei"),
    }
}

fn editable(path: &str) -> bool {
    let l = path.to_lowercase();
    l.ends_with(".md") || l.ends_with(".txt")
}

pub fn is_note(path: &str) -> bool {
    let Some((top, rest)) = path.split_once('/') else { return false };
    if top.starts_with('.') || SKIP_TOP.iter().any(|s| s.eq_ignore_ascii_case(top)) {
        return false;
    }
    if rest.split('/').any(|p| p.starts_with('.') || p.is_empty()) {
        return false;
    }
    true
}

pub fn folder_label(top: &str) -> String {
    FOLDERS.iter().find(|f| f.0 == top).map(|f| f.1.to_string()).unwrap_or_else(|| top.to_string())
}

/// Datum (und Uhrzeit) aus dem Dateinamen, z. B. 2026-03-01_0930_titel.md
fn date_in(name: &str) -> Option<(chrono::NaiveDate, String, usize, usize)> {
    let b = name.as_bytes();
    if b.len() < 10 {
        return None;
    }
    let d = |c: u8| c.is_ascii_digit();
    for i in 0..=b.len() - 10 {
        let w = &b[i..i + 10];
        if d(w[0]) && d(w[1]) && d(w[2]) && d(w[3]) && w[4] == b'-' && d(w[5]) && d(w[6]) && w[7] == b'-' && d(w[8]) && d(w[9]) {
            let s = std::str::from_utf8(w).ok()?;
            let date = parse_iso_date(s)?;
            let mut end = i + 10;
            let mut time = String::new();
            if end < b.len() && (b[end] == b'_' || b[end] == b'-' || b[end] == b'T') {
                let mut j = end + 1;
                while j < b.len() && d(b[j]) && j - end <= 6 {
                    j += 1;
                }
                // nur eine Uhrzeit, wenn danach _ oder das Ende des Namens (ohne Endung) kommt:
                // "2026-12-09_2024 Netzplan" und "2026-12-09_2024.12 Monatsbericht" bleiben Name
                if j - end - 1 >= 4 && (j == b.len() || b[j] == b'_') {
                    time = String::from_utf8_lossy(&b[end + 1..j]).to_string();
                    end = j;
                }
            }
            return Some((date, format!("{} {:0<6}", s, time), i, end));
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
pub struct NoteItem {
    pub path: String,
    pub sha: String,
    pub size: u64,
    pub kind: Kind,
    pub top: String,
    pub title: String,
    pub date: Option<chrono::NaiveDate>,
    /// Uhrzeit aus dem Dateinamen (HHMM oder HHMMSS hinter dem Datum)
    pub time: Option<chrono::NaiveTime>,
    sort: String,
}

/// Sieht das wie eine Dateiendung aus? 1-8 Buchstaben/Ziffern, mindestens ein Buchstabe
/// (drawio, pcapng ja; "Kapitel 2.1" nein).
pub fn is_ext(e: &str) -> bool {
    (1..=8).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()) && e.chars().any(|c| c.is_ascii_alphabetic())
}

/// "name.ext" -> ("name", "ext")
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 && is_ext(&name[i + 1..]) => (&name[..i], &name[i + 1..]),
        _ => (name, ""),
    }
}

/// Dateinamen vom Handy-Bot und vom Cockpit beginnen mit einem Kennwort: img_, voice_, screenshot_ ...
fn auto_label(stem: &str) -> Option<&'static str> {
    let l = stem.to_lowercase();
    let (word, _) = l.split_once('_')?;
    // nur das Muster von Bot und Cockpit: Kennwort_Datum (Image_Backup_Strategie bleibt ein Name)
    if !matches!(date_in(stem), Some((_, _, a, _)) if a == word.len() + 1) {
        return None;
    }
    match word {
        "img" | "image" | "photo" | "foto" => Some("Foto"),
        "voice" | "audio" => Some("Sprachnotiz"),
        "note" | "text" => Some("Notiz"),
        "doc" | "file" | "datei" => Some("Dokument"),
        "screenshot" => Some("Screenshot"),
        _ => None,
    }
}

/// Lesbarer Name ohne Datum: (Kennwort wie "Foto", Rest). Unterstriche werden Leerzeichen,
/// Bindestriche nur bei Namen ohne Leerzeichen (vlan-einrichten -> vlan einrichten).
fn name_words(stem: &str) -> (Option<&'static str>, String) {
    let label = auto_label(stem);
    let title = match date_in(stem) {
        Some((_, _, a, b)) => format!("{}_{}", &stem[..a], &stem[b..]),
        None => stem.to_string(),
    };
    let t = if title.contains(' ') { title.replace('_', " ") } else { title.replace(['_', '-'], " ") };
    let mut words: Vec<&str> = t.split_whitespace().collect();
    if label.is_some() && !words.is_empty() {
        words.remove(0);
        // Zufallsteil vom Handy-Bot (img_..._7cff.jpg): steht er allein, oder hat er einen Buchstaben a-f.
        // Reine Ziffern hinter einem Namen (Zeugnis_2025) sind Teil des Namens.
        let hex = |w: &str| w.len() == 4 && w.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
        if words.last().map(|w| hex(w) && (words.len() == 1 || w.chars().any(|c| c.is_ascii_alphabetic()))).unwrap_or(false) {
            words.pop();
        }
    }
    (label, words.join(" "))
}

/// Fuer das Umbenennen: (fester Teil mit Datum und Uhrzeit, Vorschlag, Endung).
pub fn rename_parts(name: &str) -> (String, String, String) {
    let (stem, ext) = split_ext(name);
    let prefix = date_in(stem).map(|(_, _, a, b)| stem[a..b].to_string()).unwrap_or_default();
    let (label, rest) = name_words(stem);
    let suggestion = if rest.is_empty() { label.unwrap_or("Notiz").to_string() } else { rest };
    (prefix, suggestion, ext.to_string())
}

/// Neuer Dateiname aus der Eingabe. Datum/Uhrzeit vorne und die Endung bleiben.
pub fn renamed(name: &str, input: &str) -> Result<String, String> {
    let (prefix, _, ext) = rename_parts(name);
    let mut clean = String::new();
    for c in input.chars() {
        let bad = c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '#' | '%');
        let c = if bad || c.is_whitespace() { ' ' } else { c };
        if c == ' ' && (clean.is_empty() || clean.ends_with(' ')) {
            continue;
        }
        clean.push(c);
        if clean.chars().count() >= 80 {
            break;
        }
    }
    let mut clean = clean.trim_end_matches([' ', '.']).trim_start_matches(['.', ' ', '-', '_']).to_string();
    // mitgetippte Endung nicht verdoppeln (Notiz.md -> Notiz.md, nicht Notiz.md.md)
    let dot_ext = format!(".{}", ext);
    if !ext.is_empty() && clean.len() > dot_ext.len() && clean.is_char_boundary(clean.len() - dot_ext.len()) && clean[clean.len() - dot_ext.len()..].eq_ignore_ascii_case(&dot_ext) {
        clean = clean[..clean.len() - dot_ext.len()].trim_end_matches([' ', '.']).to_string();
    }
    if clean.is_empty() {
        return Err("Gib einen Namen ein.".into());
    }
    let base = clean.split('.').next().unwrap_or("").trim().to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&base.as_str())
        || ((base.starts_with("COM") || base.starts_with("LPT")) && base.len() == 4 && base.as_bytes()[3].is_ascii_digit());
    if prefix.is_empty() && reserved {
        return Err(format!("„{}“ ist unter Windows als Dateiname verboten.", clean));
    }
    let join = |c: &str| {
        let stem = if prefix.is_empty() { c.to_string() } else { format!("{}_{}", prefix, c) };
        if ext.is_empty() { stem } else { format!("{}.{}", stem, ext) }
    };
    let out = join(&clean);
    // Ziffern direkt hinter dem Datum wuerden sonst als Uhrzeit gelesen ("2024_Netzplan")
    if !prefix.is_empty() && rename_parts(&out).0 != prefix {
        let n = clean.bytes().take_while(|b| b.is_ascii_digit()).count();
        if n >= clean.len() {
            return Err("Nur Ziffern hinter dem Datum würden als Uhrzeit gelesen. Ergänze ein Wort.".into());
        }
        let mut c = clean.clone();
        c.replace_range(n..n + 1, " ");
        let out = join(c.trim_end());
        if rename_parts(&out).0 != prefix {
            return Err("Nur Ziffern hinter dem Datum würden als Uhrzeit gelesen. Ergänze ein Wort.".into());
        }
        return Ok(out);
    }
    Ok(out)
}

/// "0942" oder "094213" -> 09:42 (bzw. 09:42:13)
fn clock(t: &str) -> Option<chrono::NaiveTime> {
    let n = |a: usize| t.get(a..a + 2).and_then(|s| s.parse::<u32>().ok());
    match t.len() {
        4 => chrono::NaiveTime::from_hms_opt(n(0)?, n(2)?, 0),
        6 => chrono::NaiveTime::from_hms_opt(n(0)?, n(2)?, n(4)?),
        _ => None,
    }
}

impl NoteItem {
    pub(crate) fn from(e: &crate::fs::FileEntry) -> NoteItem {
        let top = e.path.split('/').next().unwrap_or("").to_string();
        let name = e.path.rsplit('/').next().unwrap_or("");
        let (stem, _) = split_ext(name);
        let (date, time, sort) = match date_in(stem) {
            // Uhrzeit: die Ziffern zwischen Datum + Trennzeichen und dem Ende des Treffers
            Some((d, s, a, b)) => (Some(d), stem.get(a + 11..b).and_then(clock), s),
            None => (None, None, String::new()),
        };
        let (label, rest) = name_words(stem);
        let mut title = match (label, rest.is_empty()) {
            (Some(l), true) => l.to_string(),
            (Some(l), false) => format!("{}: {}", l, rest),
            (None, _) => rest,
        };
        if title.is_empty() {
            title = match kind_of(&e.path) {
                Kind::Image => "Bild".into(),
                Kind::Audio => "Sprachnotiz".into(),
                _ => "Notiz".into(),
            };
        }
        NoteItem { path: e.path.clone(), sha: e.sha.clone(), size: e.size, kind: kind_of(&e.path), top, title, date, time, sort }
    }
}

pub(crate) fn fmt_size(b: u64) -> String {
    if b == 0 {
        String::new()
    } else if b < 1024 {
        format!("{} B", b)
    } else if b < 1024 * 1024 {
        format!("{} KB", b / 1024)
    } else {
        format!("{:.1} MB", b as f64 / 1048576.0).replace('.', ",")
    }
}

// ---------------------------------------------------------------------------
// Von aussen eine Notiz oeffnen (z. B. nach Strg + V)
// ---------------------------------------------------------------------------

thread_local! {
    static OPEN: RefCell<Option<RwSignal<Option<String>>>> = const { RefCell::new(None) };
    static PENDING_OPEN: RefCell<Option<String>> = const { RefCell::new(None) };
    static UNSAVED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Wird gerade eine Notiz bearbeitet, die noch nicht gespeichert ist?
pub fn has_unsaved() -> bool {
    UNSAVED.with(|u| u.get())
}

/// Vor dem Wechsel zu einer anderen Notiz: ungespeicherte Aenderungen verwerfen?
fn may_leave() -> bool {
    !has_unsaved() || confirm("Deine Änderungen an der Notiz sind noch nicht gespeichert. Trotzdem wechseln und die Änderungen verwerfen?")
}

fn select(sig: RwSignal<Option<String>>, path: Option<String>) {
    if sig.get_untracked() != path && may_leave() {
        UNSAVED.with(|u| u.set(false));
        crate::ui::widgets::keep_anchor_only_for(path.as_deref());
        sig.set(path);
    }
}

/// Welche Datei ist in den Notizen gerade offen?
pub fn current_path() -> Option<String> {
    OPEN.with(|o| *o.borrow()).and_then(|s| s.try_get_untracked().flatten())
}

pub fn open_path(path: String) {
    let sig = OPEN.with(|o| *o.borrow());
    match sig {
        Some(s) => select(s, Some(path)),
        None => PENDING_OPEN.with(|p| *p.borrow_mut() = Some(path)),
    }
}

// ---------------------------------------------------------------------------
// Hochladen
// ---------------------------------------------------------------------------

pub(crate) fn ext_from_mime(m: &str) -> String {
    match m {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "application/pdf" => "pdf",
        "text/plain" => "txt",
        "text/markdown" => "md",
        _ => "bin",
    }
    .into()
}

/// Groesste Datei zum Hochladen: 25 MB, in der Demo 2 MB (dort liegt alles im Speicher des Browsers)
pub fn upload_limit(ctx: Ctx) -> (f64, &'static str) {
    if ctx.demo.get_untracked() {
        (crate::attach::MAX_BYTES_DEMO, "2 MB in der Demo")
    } else {
        (crate::attach::MAX_BYTES, "25 MB")
    }
}

/// Datei hochladen. `prefix` gesetzt (z. B. "screenshot") => Name aus Zeitstempel.
pub async fn upload_file(ctx: Ctx, file: web_sys::File, folder: &str, prefix: Option<&str>) -> Option<String> {
    let (max, max_text) = upload_limit(ctx);
    if file.size() > max {
        ctx.toast("error", format!("„{}“ ist zu groß (höchstens {}).", file.name(), max_text));
        return None;
    }
    let bytes = file_bytes(&file).await?;
    let orig = file.name();
    let (stem, ext) = match orig.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && is_ext(e) => (s.to_string(), e.to_lowercase()),
        _ => (orig.clone(), ext_from_mime(&file.type_())),
    };
    let name = match prefix {
        Some(p) => format!("{}_{}.{}", p, file_stamp(), ext),
        None => format!("{}_{}.{}", &file_stamp()[..10], slug(&stem), ext),
    };
    let path = ctx.free_path(folder, &name);
    match ctx.write_file(&path, &bytes, &format!("Upload: {}", name)).await {
        Ok(_) => Some(path),
        Err(crate::gh::GhError::Network) => {
            ctx.toast("error", "Keine Verbindung zu GitHub. Upload fehlgeschlagen.");
            None
        }
        Err(_) => None,
    }
}

fn upload_list(ctx: Ctx, files: web_sys::FileList, text_folder: String, after: impl Fn(String) + 'static) {
    let mut list = vec![];
    for i in 0..files.length() {
        if let Some(f) = files.get(i) {
            list.push(f);
        }
    }
    if list.is_empty() {
        return;
    }
    spawn_local(async move {
        let mut last = None;
        let mut n = 0;
        for f in list {
            let folder = if f.type_().starts_with("image/") { ASSETS.to_string() } else { text_folder.clone() };
            if let Some(p) = upload_file(ctx, f, &folder, None).await {
                n += 1;
                last = Some(p);
            }
        }
        if n > 0 {
            ctx.toast("success", if n == 1 { "Datei hochgeladen.".to_string() } else { format!("{} Dateien hochgeladen.", n) });
        }
        if let Some(p) = last {
            after(p);
        }
    });
}

// ---------------------------------------------------------------------------
// Ansicht
// ---------------------------------------------------------------------------

#[component]
pub fn NotesView() -> impl IntoView {
    let ctx = ctx();
    let filter = RwSignal::new("all".to_string());
    let query = RwSignal::new(String::new());
    let selected = RwSignal::new(None::<String>);
    let edit_new = RwSignal::new(false);
    let texts: RwSignal<HashMap<String, (String, String)>> = RwSignal::new(HashMap::new());
    let creating = RwSignal::new(false);
    let indexing = RwSignal::new(false);
    OPEN.with(|o| *o.borrow_mut() = Some(selected));
    if let Some(p) = PENDING_OPEN.with(|p| p.borrow_mut().take()) {
        selected.set(Some(p));
    }

    let items = Memo::new(move |_| {
        ctx.files.with(|f| {
            let mut v: Vec<NoteItem> = f.iter().filter(|e| is_note(&e.path)).map(NoteItem::from).collect();
            v.sort_by(|a, b| b.sort.cmp(&a.sort).then_with(|| a.path.cmp(&b.path)));
            v
        })
    });
    let extra_tops = Memo::new(move |_| {
        let mut t: Vec<String> = items.with(|v| v.iter().map(|i| i.top.clone()).filter(|t| !FOLDERS.iter().any(|f| f.0 == t)).collect());
        t.sort();
        t.dedup();
        t
    });
    let inbox_count = Memo::new(move |_| items.with(|v| v.iter().filter(|i| i.top == INBOX).count()));

    let shown = Memo::new(move |_| {
        let f = filter.get();
        let q = query.get().trim().to_lowercase();
        let t = texts.get();
        items.with(|v| {
            v.iter()
                .filter(|i| match f.as_str() {
                    "all" => true,
                    "images" => i.kind == Kind::Image,
                    top => i.top == top,
                })
                .filter(|i| {
                    q.is_empty()
                        || i.path.to_lowercase().contains(&q)
                        || i.title.to_lowercase().contains(&q)
                        || t.get(&i.path).map(|(_, txt)| txt.to_lowercase().contains(&q)).unwrap_or(false)
                })
                .cloned()
                .collect::<Vec<_>>()
        })
    });

    // Volltextsuche: Textnotizen bei Bedarf einmal laden
    Effect::new(move |_| {
        if query.get().trim().chars().count() < 3 || indexing.get_untracked() {
            return;
        }
        let todo: Vec<NoteItem> = items.with_untracked(|v| {
            texts.with_untracked(|t| {
                v.iter()
                    .filter(|i| i.kind == Kind::Text && i.size < 300_000 && t.get(&i.path).map(|(s, _)| s != &i.sha).unwrap_or(true))
                    .take(300)
                    .cloned()
                    .collect()
            })
        });
        if todo.is_empty() {
            return;
        }
        indexing.set(true);
        spawn_local(async move {
            for i in todo {
                if let Some(b) = ctx.read_file(&i.path).await {
                    let txt = String::from_utf8_lossy(&b).to_string();
                    let _ = texts.try_update(|t| t.insert(i.path.clone(), (i.sha.clone(), txt)));
                }
            }
            let _ = indexing.try_set(false);
        });
    });

    // Neue Notiz
    let new_title = RwSignal::new(String::new());
    let new_folder = RwSignal::new("03_Betrieb_Notizen".to_string());
    let create = move || {
        let title = new_title.get_untracked().trim().to_string();
        if title.is_empty() {
            ctx.toast("warn", "Gib der Notiz einen Titel.");
            return;
        }
        let folder = new_folder.get_untracked();
        let name = format!("{}_{}.md", &file_stamp()[..15], slug(&title));
        let path = ctx.free_path(&folder, &name);
        let body = format!("# {}\n\n", title);
        spawn_local(async move {
            if ctx.write_file(&path, body.as_bytes(), &format!("Neue Notiz: {}", title)).await.is_ok() {
                new_title.set(String::new());
                creating.set(false);
                edit_new.set(true);
                select(selected, Some(path));
            }
        });
    };

    let file_input = NodeRef::<html::Input>::new();
    let text_folder = move || {
        let f = filter.get_untracked();
        if f == "all" || f == "images" || f == ASSETS {
            INBOX.to_string()
        } else {
            f
        }
    };
    let on_files = move |files: web_sys::FileList| {
        upload_list(ctx, files, text_folder(), move |p| select(selected, Some(p)));
    };
    let drag = RwSignal::new(false);

    let chip = move |key: String, label: String| {
        let k = key.clone();
        view! {
            <button class="chip" class:active=move || filter.get() == k on:click=move |_| filter.set(key.clone())>{label}</button>
        }
    };

    view! {
        <div
            class="notes"
            class:dragging=move || drag.get()
            on:dragover=move |ev: web_sys::DragEvent| { ev.prevent_default(); drag.set(true); }
            on:dragleave=move |_| drag.set(false)
            on:drop=move |ev: web_sys::DragEvent| {
                ev.prevent_default();
                drag.set(false);
                if let Some(files) = ev.data_transfer().and_then(|d| d.files()) {
                    on_files(files);
                }
            }
        >
            <aside class="notes-list card">
                <div class="notes-tools">
                    <input class="search" type="search" placeholder="Suchen …"
                        prop:value=move || query.get() on:input=move |ev| query.set(event_target_value(&ev))/>
                    <button class="btn small primary" on:click=move |_| creating.update(|c| *c = !*c)><Icon name="plus"/>"Notiz"</button>
                    <button class="btn small" title="Dateien hochladen oder in diesen Bereich ziehen"
                        on:click=move |_| { if let Some(i) = file_input.get() { i.click(); } }>"Datei hochladen"</button>
                    <input type="file" multiple node_ref=file_input style="display:none"
                        on:change=move |ev| {
                            let input: web_sys::HtmlInputElement = event_target(&ev);
                            if let Some(files) = input.files() { on_files(files); }
                            input.set_value("");
                        }/>
                </div>
                <Show when=move || creating.get()>
                    <form class="new-note" on:submit=move |ev| { ev.prevent_default(); create(); }>
                        <input type="text" placeholder="Titel, z. B. VLAN einrichten" prop:value=move || new_title.get()
                            on:input=move |ev| new_title.set(event_target_value(&ev))/>
                        <select on:change=move |ev| new_folder.set(event_target_value(&ev))>
                            <option value="03_Betrieb_Notizen" selected=true>"Betrieb"</option>
                            <option value="02_Berufsschule">"Schule"</option>
                            <option value=INBOX>"Inbox"</option>
                        </select>
                        <button class="btn small primary" type="submit">"Anlegen"</button>
                    </form>
                </Show>
                <div class="chips">
                    {chip("all".into(), "Alle".into())}
                    {move || {
                        let n = inbox_count.get();
                        let k = INBOX.to_string();
                        let k2 = k.clone();
                        view! {
                            <button class="chip" class:active=move || filter.get() == k on:click=move |_| filter.set(k2.clone())>
                                "Inbox" {(n > 0).then(|| view! { <span class="badge">{n}</span> })}
                            </button>
                        }
                    }}
                    {chip("03_Betrieb_Notizen".into(), "Betrieb".into())}
                    {chip("02_Berufsschule".into(), "Schule".into())}
                    {chip("images".into(), "Bilder".into())}
                    {move || extra_tops.get().into_iter().map(|t| chip(t.clone(), t.clone())).collect_view()}
                </div>
                <Show when=move || indexing.get()>
                    <div class="muted small">"Durchsuche Notizen …"</div>
                </Show>
                <ul class="note-items">
                    <For
                        each=move || shown.get()
                        key=|i| format!("{}|{}", i.path, i.sha)
                        children=move |i| {
                            let p = i.path.clone();
                            let p2 = i.path.clone();
                            let show_folder = filter.get_untracked() == "all" || filter.get_untracked() == "images";
                            view! {
                                <li>
                                    <button class="note-item" class:active=move || selected.get().as_deref() == Some(p.as_str())
                                        on:click=move |_| select(selected, Some(p2.clone()))>
                                        <span class="ni-main">
                                            <span class="ni-title">{i.title.clone()}</span>
                                            <span class="ni-meta muted">
                                                {{
                                                    let mut parts: Vec<String> = vec![];
                                                    if let Some(d) = i.date { parts.push(de_date(d)); }
                                                    if let Some(k) = kind_label(i.kind) { parts.push(k.to_string()); }
                                                    if show_folder { parts.push(folder_label(&i.top)); }
                                                    parts.join(" · ")
                                                }}
                                            </span>
                                        </span>
                                    </button>
                                </li>
                            }
                        }
                    />
                </ul>
                {move || (shown.with(|v| v.is_empty())).then(|| view! {
                    <div class="empty">
                        {if items.with(|v| v.is_empty()) {
                            "Noch keine Notizen. Lege eine an, ziehe Dateien hierher oder schicke sie mit deinem Handy-Bot in die Inbox."
                        } else {
                            "Nichts gefunden."
                        }}
                    </div>
                })}
            </aside>
            <section class="note-view">
                {move || match selected.get() {
                    Some(p) if ctx.file(&p).is_some() => {
                        let start_edit = edit_new.get_untracked();
                        edit_new.set(false);
                        view! { <NoteDetail path=p selected=selected start_edit=start_edit texts=texts/> }.into_any()
                    }
                    _ => view! {
                        <div class="card empty-detail">
                            <h3>"Notizen"</h3>
                            <p>"Mitschriften aus der Schule, Anleitungen aus dem Betrieb, Screenshots und Dateien aus der Inbox deines Handy-Bots."</p>
                            <ul class="tips">
                                <li><strong>"Strg + V"</strong>" irgendwo im Cockpit: Screenshot hochladen"</li>
                                <li>"Dateien in diesen Bereich ziehen, um sie hochzuladen"</li>
                                <li>"Notizen sind Markdown: "<code>"# Überschrift"</code>", "<code>"**fett**"</code>", "<code>"- Liste"</code>", "<code>"```code```"</code></li>
                                <li>"„Ins Berichtsheft“ in einer Notiz: Eintrag für heute anlegen"</li>
                            </ul>
                        </div>
                    }.into_any(),
                }}
            </section>
        </div>
    }
}

#[component]
fn NoteDetail(
    path: String,
    selected: RwSignal<Option<String>>,
    start_edit: bool,
    texts: RwSignal<HashMap<String, (String, String)>>,
) -> impl IntoView {
    let ctx = ctx();
    let kind = kind_of(&path);
    let name = path.rsplit('/').next().unwrap_or("").to_string();
    let base = path.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
    let top = path.split('/').next().unwrap_or("").to_string();
    let content = RwSignal::new(None::<String>);
    let url = RwSignal::new(None::<String>);
    let editing = RwSignal::new(false);
    let draft = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let failed = RwSignal::new(false);
    let path_sv = StoredValue::new(path.clone());
    Effect::new(move |_| {
        let unsaved = editing.get() && draft.with(|d| content.with(|c| c.as_deref() != Some(d.as_str())));
        UNSAVED.with(|u| u.set(unsaved));
    });
    on_cleanup(|| UNSAVED.with(|u| u.set(false)));

    {
        let p = path.clone();
        spawn_local(async move {
            match kind {
                Kind::Text => match ctx.read_file(&p).await {
                    Some(b) => {
                        let t = String::from_utf8_lossy(&b).to_string();
                        if let Some(sha) = ctx.file(&p).map(|f| f.sha) {
                            let _ = texts.try_update(|m| m.insert(p.clone(), (sha, t.clone())));
                        }
                        if start_edit {
                            let _ = draft.try_set(t.clone());
                            let _ = editing.try_set(true);
                        }
                        let _ = content.try_set(Some(t));
                    }
                    None => {
                        let _ = failed.try_set(true);
                    }
                },
                Kind::Image | Kind::Audio | Kind::Pdf => match repo_blob_url(ctx, &p).await {
                    Some(u) => {
                        let _ = url.try_set(Some(u));
                    }
                    None => {
                        let _ = failed.try_set(true);
                    }
                },
                Kind::Other => {}
            }
        });
    }

    let save = move || {
        if busy.get_untracked() {
            return;
        }
        let text = draft.get_untracked();
        let p = path_sv.get_value();
        busy.set(true);
        spawn_local(async move {
            let n = p.rsplit('/').next().unwrap_or("").to_string();
            if ctx.write_file(&p, text.as_bytes(), &format!("Notiz: {}", n)).await.is_ok() {
                let _ = content.try_set(Some(text));
                let _ = editing.try_set(false);
                ctx.toast("success", "Notiz gespeichert.");
            }
            let _ = busy.try_set(false);
        });
    };

    let delete = move |_: web_sys::MouseEvent| {
        let p = path_sv.get_value();
        let n = p.rsplit('/').next().unwrap_or("").to_string();
        busy.set(true);
        spawn_local(async move {
            // haengt die Datei als Anlage an einer Woche? Dann sagen, wo der Link ins Leere fuehrt
            let weeks = ctx.weeks_linking_to(&p).await;
            let _ = busy.try_set(false);
            let warn = match weeks.as_deref() {
                Some([]) => String::new(),
                Some(w) => {
                    let kws: Vec<String> = w.iter().map(|(_, k)| format!("KW {}", k)).collect();
                    let list = match kws.split_last() {
                        Some((last, rest)) if !rest.is_empty() => format!("{} und {}", rest.join(", "), last),
                        _ => kws.join(""),
                    };
                    format!("\n\nHängt als Anlage an {}. Der Link dort führt danach ins Leere.", list)
                }
                None => "\n\nOb sie als Anlage an einer Woche hängt, ließ sich gerade nicht prüfen.".to_string(),
            };
            if !confirm(&format!("„{}“ löschen?{}\n\nIn der Versionsgeschichte deines Repositories bleibt sie trotzdem erhalten.", n, warn)) {
                return;
            }
            if ctx.delete_file(&p, &format!("Notiz gelöscht: {}", n)).await {
                selected.set(None);
                ctx.toast("info", "Gelöscht.");
            }
        });
    };

    let moved_toast = |what: String, (notes, weeks): (usize, usize)| {
        let mut parts = vec![];
        if notes > 0 {
            parts.push(if notes == 1 { "1 Notiz".to_string() } else { format!("{} Notizen", notes) });
        }
        if weeks > 0 {
            parts.push(if weeks == 1 { "1 Woche".to_string() } else { format!("{} Wochen", weeks) });
        }
        if parts.is_empty() {
            what
        } else {
            format!("{} {} mit Verweis darauf angepasst.", what, parts.join(" und "))
        }
    };
    let move_to = move |target: String| {
        if editing.get_untracked() || busy.get_untracked() {
            ctx.toast("warn", "Speichere oder verwirf zuerst deine Änderungen an der Notiz.");
            return;
        }
        let p = path_sv.get_value();
        let n = p.rsplit('/').next().unwrap_or("").to_string();
        let np = ctx.free_path(&target, &n);
        busy.set(true);
        spawn_local(async move {
            match ctx.move_file(&p, &np, &format!("Verschoben: {} → {}", n, target)).await {
                Ok(k) => {
                    // nur mitgehen, wenn die Notiz noch offen ist
                    if selected.get_untracked().as_deref() == Some(p.as_str()) {
                        selected.set(Some(np));
                    }
                    ctx.toast("success", moved_toast(format!("Verschoben nach {}.", folder_label(&target)), k));
                }
                Err(m) => ctx.toast("error", m),
            }
            let _ = busy.try_set(false);
        });
    };

    // Umbenennen: Datum/Uhrzeit vorne und die Endung bleiben, damit Sortierung und Vorschau stimmen
    let (rn_prefix, rn_suggestion, rn_ext) = rename_parts(&name);
    let renaming = RwSignal::new(false);
    let rename_to = RwSignal::new(String::new());
    let rn_input = NodeRef::<html::Input>::new();
    Effect::new(move |_| {
        if renaming.get() {
            if let Some(i) = rn_input.get() {
                // Wert vorher setzen, sonst markiert select() noch nichts
                i.set_value(&rename_to.get_untracked());
                let _ = i.focus();
                i.select();
            }
        }
    });
    let start_rename = {
        let s = rn_suggestion.clone();
        move || {
            if editing.get_untracked() || busy.get_untracked() {
                return;
            }
            rename_to.set(s.clone());
            renaming.set(true);
        }
    };
    let start_rename2 = start_rename.clone();
    let do_rename = {
        let name = name.clone();
        let base = base.clone();
        let s = rn_suggestion.clone();
        move || {
            if editing.get_untracked() {
                return;
            }
            let input = rename_to.get_untracked();
            if input.trim() == s.trim() || busy.get_untracked() {
                renaming.set(false);
                return;
            }
            let new_name = match renamed(&name, &input) {
                Ok(n) => n,
                Err(m) => {
                    ctx.toast("warn", m);
                    return;
                }
            };
            let p = path_sv.get_value();
            let np = if base.is_empty() { new_name.clone() } else { format!("{}/{}", base, new_name) };
            if np == p {
                renaming.set(false);
                return;
            }
            let msg = format!("Umbenannt: {} → {}", name, new_name);
            busy.set(true);
            spawn_local(async move {
                match ctx.move_file(&p, &np, &msg).await {
                    Ok(k) => {
                        if selected.get_untracked().as_deref() == Some(p.as_str()) {
                            selected.set(Some(np));
                        }
                        ctx.toast("success", moved_toast("Umbenannt.".to_string(), k));
                    }
                    Err(m) => {
                        ctx.toast("error", m);
                        let _ = busy.try_set(false);
                    }
                }
            });
        }
    };
    let do_rename2 = do_rename.clone();

    let download = move |_: web_sys::MouseEvent| {
        let p = path_sv.get_value();
        spawn_local(async move {
            if let Some(b) = ctx.read_file(&p).await {
                download(&b, mime_for(&p), p.rsplit('/').next().unwrap_or("datei"));
            }
        });
    };

    let ta = NodeRef::<html::Textarea>::new();
    let on_paste = move |ev: web_sys::ClipboardEvent| {
        let Some(file) = clipboard_image(&ev) else { return };
        ev.prevent_default();
        let depth = path_sv.get_value().matches('/').count();
        spawn_local(async move {
            if let Some(p) = upload_file(ctx, file, ASSETS, Some("screenshot")).await {
                let link = format!("![Screenshot]({}{})", "../".repeat(depth), crate::md::md_dest(&p));
                // waehrend des Hochladens eine andere Notiz gewaehlt: das Feld ist schon entsorgt
                if let Some(t) = ta.try_get_untracked().flatten() {
                    let v = t.value();
                    let pos = t.selection_start().ok().flatten().unwrap_or(0) as usize;
                    let units: Vec<u16> = v.encode_utf16().collect();
                    let pos = pos.min(units.len());
                    let mut out: Vec<u16> = units[..pos].to_vec();
                    out.extend(link.encode_utf16());
                    out.extend_from_slice(&units[pos..]);
                    let nv = String::from_utf16_lossy(&out);
                    t.set_value(&nv);
                    let _ = draft.try_set(nv);
                    ctx.toast("success", "Screenshot hochgeladen und eingefügt.");
                } else {
                    ctx.toast("warn", "Screenshot hochgeladen (Notizen → Bilder), aber nicht eingefügt: Die Notiz ist nicht mehr zum Bearbeiten offen.");
                }
            }
        });
    };

    let is_inbox = top == INBOX;
    let can_edit = editable(&path);
    // An die Woche haengen, die im Berichtsheft gewaehlt ist
    let attached = Memo::new(move |_| {
        let (y, k) = ctx.sel.get();
        let p = path_sv.get_value();
        ctx.weeks.with(|m| m.get(&week_key(y, k)).map(|s| crate::attach::has(&s.week.topic_text, &p, &s.path)).unwrap_or(false))
    });
    let attach_here = move |_: web_sys::MouseEvent| {
        let (y, k) = ctx.sel.get_untracked();
        if attached.get_untracked() {
            ctx.toast("info", format!("Hängt schon als Anlage an KW {}.", k));
            return;
        }
        let p = path_sv.get_value();
        spawn_local(async move {
            ctx.ensure_week(y, k).await;
            let key = week_key(y, k);
            let Some(wpath) = ctx.weeks.with_untracked(|m| m.get(&key).filter(|s| s.loaded).map(|s| s.path.clone())) else {
                ctx.toast("error", "Die Woche ließ sich nicht laden. Versuch es gleich noch einmal.");
                return;
            };
            let Some(item) = ctx.file(&p).map(|e| NoteItem::from(&e)) else { return };
            let mut added = None;
            ctx.edit_week(&key, |w| {
                let a = crate::attach::att_for(&item, &wpath, &w.topic_text);
                w.topic_text = crate::attach::add(&w.topic_text, vec![a.clone()]);
                added = Some(a);
            });
            let Some(a) = added else { return };
            ctx.toast_undo("success", format!("An KW {} angehängt: {}", k, a.title()), move || {
                ctx.edit_week(&key, |w| {
                    if let Some(i) = crate::attach::atts(&w.topic_text).iter().position(|x| *x == a) {
                        if let Some((t, _)) = crate::attach::remove_at(&w.topic_text, i) {
                            w.topic_text = t;
                        }
                    }
                });
            });
        });
    };

    let rel_link = {
        let p = path.clone();
        let t = name.clone();
        move |_: web_sys::MouseEvent| {
            copy_text(&format!("![{}](../{})", t.replace(['[', ']'], ""), crate::md::md_dest(&p)));
            ctx.toast("success", "Markdown-Link kopiert. In einer Notiz einfügen, um das Bild anzuzeigen.");
        }
    };
    let md_text = Signal::derive(move || content.get().unwrap_or_default());
    let is_md = name.to_lowercase().ends_with(".md");
    let target_options: Vec<(&'static str, &'static str)> = FOLDERS.iter().copied().filter(|f| f.0 != top && f.0 != ASSETS).collect();

    view! {
        <div class="card note-detail">
            <header class="nd-head">
                <div class="nd-name">
                    <div class="muted small">{folder_label(&top)} " · " {base.clone()} {ctx.file(&path).map(|f| fmt_size(f.size)).filter(|s| !s.is_empty()).map(|s| format!(" · {}", s))}</div>
                    {
                        let name = name.clone();
                        let (prefix, ext) = (rn_prefix.clone(), rn_ext.clone());
                        let start = start_rename2.clone();
                        let submit = do_rename2.clone();
                        move || if renaming.get() {
                            let submit = submit.clone();
                            view! {
                                <form class="rename" on:submit=move |ev| { ev.prevent_default(); submit(); }>
                                    {(!prefix.is_empty()).then(|| view! {
                                        <span class="rn-fix" title="Datum und Uhrzeit bleiben vorne im Namen, damit die Liste richtig sortiert ist.">{format!("{}_", prefix)}</span>
                                    })}
                                    <input class="rn-in" type="text" node_ref=rn_input aria-label="Neuer Name"
                                        prop:value=move || rename_to.get()
                                        on:input=move |ev| rename_to.set(event_target_value(&ev))
                                        on:keydown=move |ev: web_sys::KeyboardEvent| if ev.key() == "Escape" { renaming.set(false); }/>
                                    {(!ext.is_empty()).then(|| view! { <span class="rn-fix">{format!(".{}", ext)}</span> })}
                                    <button class="btn small primary" type="submit" disabled=move || busy.get()>
                                        {move || if busy.get() { "Benennt um …" } else { "Umbenennen" }}
                                    </button>
                                    <button class="btn small" type="button" disabled=move || busy.get() on:click=move |_| renaming.set(false)>"Abbrechen"</button>
                                </form>
                            }.into_any()
                        } else {
                            let start = start.clone();
                            view! {
                                <h3 class="nd-title" title="Klicken zum Umbenennen" on:click=move |_| start()>{name.clone()}</h3>
                            }.into_any()
                        }
                    }
                </div>
                <div class="nd-actions">
                    {move || (!renaming.get() && !editing.get()).then(|| {
                        let start = start_rename.clone();
                        view! {
                            <button class="btn small" title="Datei umbenennen" disabled=move || busy.get() on:click=move |_| start()>"Umbenennen"</button>
                        }
                    })}
                    {move || (can_edit && !editing.get() && !renaming.get()).then(|| view! {
                        <button class="btn small" on:click=move |_| {
                            draft.set(content.get_untracked().unwrap_or_default());
                            editing.set(true);
                        }>"Bearbeiten"</button>
                    })}
                    {(kind == Kind::Image).then(|| view! { <button class="btn small" on:click=rel_link.clone()>"Link kopieren"</button> })}
                    <button class="btn small" on:click=attach_here aria-disabled=move || attached.get().to_string()
                        title=move || if attached.get() { "Hängt schon am Thema dieser Woche" } else { "Als Anlage an das Thema der Woche hängen, die im Berichtsheft offen ist" }>
                        {move || {
                            let k = ctx.sel.get().1;
                            if attached.get() { format!("Hängt an KW {}", k) } else { format!("An KW {} anhängen", k) }
                        }}
                    </button>
                    <select class="btn small" title="In einen anderen Ordner verschieben"
                        disabled=move || busy.get() || editing.get() || renaming.get()
                        on:change=move |ev| {
                            let v = event_target_value(&ev);
                            // Auswahl wieder auf „Verschieben …“, auch wenn es nicht klappt
                            if let Some(t) = ev.target() {
                                let _ = js_sys::Reflect::set(&t, &"value".into(), &"".into());
                            }
                            if !v.is_empty() { move_to(v); }
                        }>
                        <option value="" selected=true>"Verschieben …"</option>
                        {target_options.iter().map(|f| view! { <option value=f.0>{f.1}</option> }).collect_view()}
                    </select>
                    <button class="btn small" on:click=download title="Datei herunterladen">"Herunterladen"</button>
                    <button class="btn small danger" on:click=delete title="Löschen">"Löschen"</button>
                </div>
            </header>
            {is_inbox.then(|| view! {
                <div class="alert info small">{if kind == Kind::Text {
                    "Diese Datei liegt in der Inbox. Mit „Verschieben“ einsortieren oder mit „Ins Berichtsheft“ übernehmen."
                } else {
                    "Diese Datei liegt in der Inbox. Mit „Verschieben“ einsortieren."
                }}</div>
            })}
            <Show when=move || failed.get()>
                <div class="alert error">"Die Datei konnte nicht geladen werden."</div>
            </Show>
            {move || match kind {
                Kind::Text => {
                    if editing.get() {
                        view! {
                            <div class="editor-wrap">
                                <textarea class="note-editor" node_ref=ta rows="18" prop:value=draft.get_untracked()
                                    on:input=move |ev| draft.set(event_target_value(&ev))
                                    on:paste=on_paste
                                    on:keydown=move |ev: web_sys::KeyboardEvent| {
                                        if (ev.ctrl_key() || ev.meta_key()) && ev.key().to_lowercase() == "s" { ev.prevent_default(); save(); }
                                    }></textarea>
                                <div class="row gap">
                                    <button class="btn primary" disabled=move || busy.get() on:click=move |_| save()>
                                        {move || if busy.get() { "Speichert …" } else { "Speichern (Strg + S)" }}
                                    </button>
                                    <button class="btn" on:click=move |_| editing.set(false)>"Abbrechen"</button>
                                    <span class="muted small">"Strg + V fügt einen Screenshot an der Cursorposition ein."</span>
                                </div>
                            </div>
                        }.into_any()
                    } else {
                        match content.get() {
                            None => view! { <div class="loading">"Lädt …"</div> }.into_any(),
                            Some(t) if is_md => {
                                let _ = t;
                                view! { <Markdown text=md_text base=base.clone()/> }.into_any()
                            }
                            Some(t) => view! { <pre class="plain">{t}</pre> }.into_any(),
                        }
                    }
                }
                Kind::Image => match url.get() {
                    Some(u) => view! { <img class="preview-img" src=u alt=name.clone()/> }.into_any(),
                    None => view! { <div class="loading">"Bild lädt …"</div> }.into_any(),
                },
                Kind::Audio => match url.get() {
                    Some(u) => view! { <audio controls=true src=u class="preview-audio"></audio> }.into_any(),
                    None => view! { <div class="loading">"Lädt …"</div> }.into_any(),
                },
                Kind::Pdf => match url.get() {
                    Some(u) => view! {
                        <p><button class="btn" on:click=move |_| open_url(&u)>"PDF öffnen"</button></p>
                    }.into_any(),
                    None => view! { <div class="loading">"Lädt …"</div> }.into_any(),
                },
                Kind::Other => view! { <p class="muted">"Für diesen Dateityp gibt es keine Vorschau. Lade sie herunter."</p> }.into_any(),
            }}
            {move || (kind == Kind::Text && !editing.get() && content.with(|c| c.is_some())).then(|| {
                let first = content.get_untracked().map(|c| first_line(&c)).unwrap_or_default();
                view! { <ToReport text=first/> }
            })}
        </div>
    }
}

/// Text fuer „Ins Berichtsheft“: die erste sinnvolle Zeile, Kopfzeilen des Handy-Bots zaehlen nicht.
pub fn first_line(text: &str) -> String {
    crate::material::meaningful_line(text, false)
}

/// Aus einer Notiz einen Eintrag im Berichtsheft machen. Ohne `target`: aktuelle Woche, Tag waehlbar.
/// Mit `target` (Jahr, KW, Tag 0-4): genau an diesem Tag, ohne Auswahl (Material-Fenster der Tageskarte).
/// Der Text folgt `text` (kann nachgeladen werden), bis man selbst tippt.
#[component]
pub fn ToReport(
    #[prop(into)] text: Signal<String>,
    #[prop(optional, into)] hours: Option<String>,
    #[prop(optional)] label: Option<&'static str>,
    #[prop(optional)] target: Option<(i32, u32, usize)>,
    /// aria-describedby fuer den Knopf (wenn viele gleich heissen, z. B. im Material-Fenster)
    #[prop(optional, into)]
    describedby: Option<String>,
) -> impl IntoView {
    let ctx = ctx();
    let open = RwSignal::new(false);
    let typed = RwSignal::new(None::<String>);
    let txt = move || typed.get().unwrap_or_else(|| text.get());
    let wd = today().weekday().num_days_from_monday() as usize;
    let day = RwSignal::new(target.map(|t| t.2).unwrap_or(wd).min(4));
    let hours = RwSignal::new(hours.unwrap_or_else(|| "1".to_string()));
    // ohne eigene Beschriftung: Buch-Symbol und „Ins Berichtsheft“
    let book = label.is_none();
    let label = label.unwrap_or("Ins Berichtsheft");
    let field = NodeRef::<html::Input>::new();
    let hours_in = NodeRef::<html::Input>::new();
    let hours_bad = RwSignal::new(false);
    let trigger = NodeRef::<html::Button>::new();
    // fester Tag: beim Oeffnen gleich ins Textfeld, beim Schliessen zurueck auf den Knopf
    let close = move || {
        let _ = open.try_set(false);
        if target.is_some() {
            request_animation_frame(move || {
                if let Some(b) = trigger.try_get_untracked().flatten() {
                    let _ = b.focus();
                }
            });
        }
    };
    Effect::new(move |_| {
        if target.is_some() && open.get() {
            // erst nach dem Zeichnen, dann steht der Vorschlag schon im Feld. Cursor ans Ende:
            // ein versehentlicher Tastendruck soll den Vorschlag nicht ersetzen.
            request_animation_frame(move || {
                if let Some(i) = field.try_get_untracked().flatten() {
                    let _ = i.focus();
                    let n = i.value().encode_utf16().count() as u32;
                    let _ = i.set_selection_range(n, n);
                }
            });
        }
    });
    let add = move || {
        let t = typed.get_untracked().unwrap_or_else(|| text.get_untracked()).trim().to_string();
        if t.is_empty() {
            if let Some(i) = field.try_get_untracked().flatten() {
                let _ = i.focus();
            }
            return;
        }
        let d = day.get_untracked();
        let raw = hours.get_untracked();
        // leer zaehlt als 1 h; nicht lesbare Stunden legen nichts an
        let Some(h) = (if raw.trim().is_empty() { Some(1.0) } else { parse_hours(&raw) }) else {
            hours_bad.set(true);
            ctx.toast("error", "Stunden als Zahl eingeben, z. B. 1,5 oder 1:30 (höchstens 24).");
            if let Some(i) = hours_in.try_get_untracked().flatten() {
                let _ = i.focus();
                i.select();
            }
            return;
        };
        spawn_local(async move {
            let (y, k) = match target {
                Some((y, k, _)) => (y, k),
                None => crate::week::iso_today_key(),
            };
            ctx.ensure_week(y, k).await;
            let key = week_key(y, k);
            if !ctx.weeks.with_untracked(|m| m.contains_key(&key)) {
                ctx.toast("error", if target.is_some() { format!("KW {} konnte nicht geladen werden.", k) } else { "Die aktuelle Woche konnte nicht geladen werden.".into() });
                return;
            }
            ctx.edit_week(&key, |w| w.days[d].entries.push(crate::week::Entry { id: new_id(), text: t, hours: h }));
            if target.is_some() {
                let _ = typed.try_set(None);
                close();
                ctx.toast("success", format!("Eingetragen: {}, {} (KW {}).", DAY_NAMES[d], de_short(crate::week::day_date(y, k, d)), k));
            } else {
                let _ = open.try_set(false);
                ctx.toast("success", format!("Im Berichtsheft eingetragen: KW {}, {}.", k, DAY_NAMES[d]));
            }
        });
    };
    view! {
        <div class="to-report">
            <Show when=move || open.get() fallback=move || view! {
                <button class="btn small" type="button" node_ref=trigger aria-describedby=describedby.clone() on:click=move |_| open.set(true)>
                    {book.then(|| view! { <Icon name="book"/> })}
                    {label}
                </button>
            }>
                <form class="to-report-form" on:submit=move |ev| { ev.prevent_default(); add(); }
                    on:keydown=move |ev: web_sys::KeyboardEvent| {
                        // im Material-Fenster schliesst Escape erst das Formular, nicht das Fenster
                        if target.is_some() && ev.key() == "Escape" {
                            ev.stop_propagation();
                            close();
                        }
                    }>
                    <input type="text" class="grow" node_ref=field aria-label="Text des Eintrags" placeholder="Was hast du gemacht?"
                        prop:value=txt on:input=move |ev| typed.set(Some(event_target_value(&ev)))/>
                    {target.is_none().then(|| view! {
                        <select aria-label="Tag" on:change=move |ev| day.set(event_target_value(&ev).parse().unwrap_or(0))>
                            {(0..5).map(|i| view! { <option value=i.to_string() selected=move || day.get() == i>{DAY_NAMES[i]}</option> }).collect_view()}
                        </select>
                    })}
                    <input class="h" type="text" inputmode="decimal" aria-label="Stunden" node_ref=hours_in
                        class:bad=move || hours_bad.get() aria-invalid=move || hours_bad.get().then_some("true")
                        prop:value=move || hours.get() on:input=move |ev| { hours.set(event_target_value(&ev)); hours_bad.set(false); }/>
                    <span>"h"</span>
                    <button class="btn small primary" type="submit">"Eintragen"</button>
                    {if target.is_some() {
                        view! { <button class="btn small" type="button" on:click=move |_| close()>"Abbrechen"</button> }.into_any()
                    } else {
                        view! { <button class="btn small icon-only" type="button" aria-label="Abbrechen" title="Abbrechen" on:click=move |_| open.set(false)><Icon name="x"/></button> }.into_any()
                    }}
                </form>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(path: &str) -> String {
        NoteItem::from(&crate::fs::FileEntry { path: path.into(), sha: "x".into(), size: 1 }).title
    }

    #[test]
    fn titel_aus_dateinamen() {
        assert_eq!(title("04_Assets_Screenshots/img_2026-10-14_085335_b38d.jpg"), "Foto");
        assert_eq!(title("05_Transfer_Inbox/voice_2026-10-26_101010_a1b2.ogg"), "Sprachnotiz");
        assert_eq!(title("02_Berufsschule/doc_2026-10-05_185154_Eintragung_11.12.2025_5541607.pdf"), "Dokument: Eintragung 11.12.2025 5541607");
        assert_eq!(title("04_Assets_Screenshots/screenshot_2026-12-09_143005.png"), "Screenshot");
        assert_eq!(title("03_Betrieb_Notizen/2026-12-09_143005_vlan-einrichten.md"), "vlan einrichten");
        assert_eq!(title("02_Berufsschule/LF02_IT-Technik/2.0.2 Zahlensysteme.md"), "2.0.2 Zahlensysteme");
        // selbst vergebene Namen bleiben, wie sie sind
        assert_eq!(title("04_Assets_Screenshots/2026-10-14_085335_Switch-Schrank Raum 2.jpg"), "Switch-Schrank Raum 2");
        assert_eq!(title("04_Assets_Screenshots/2026-10-14_085335_Foto Serverraum.jpg"), "Foto Serverraum");
        assert_eq!(title("03_Betrieb_Notizen/text-analyse.md"), "text analyse");
    }

    #[test]
    fn erste_zeile_ohne_bot_kopf() {
        // Notiz und Umschrift vom Handy-Bot: der Inhalt, nicht die Kopfzeilen
        assert_eq!(first_line("# 📝 Notiz vom 2026-12-11_120001\n\nElko C3 getauscht\n"), "Elko C3 getauscht");
        let voice = "# 🎙️ Sprachnotiz (2026-12-11_101502)\n\n**Dauer:** 12 Sekunden\n\n## Transkription\n> Durchgang gemessen, alles gut.\n";
        assert_eq!(first_line(voice), "Durchgang gemessen, alles gut.");
        // eigene Notizen wie bisher: die Überschrift
        assert_eq!(first_line("# VLAN einrichten\n\nMit dem Ausbilder geübt."), "VLAN einrichten");
        assert_eq!(first_line("\n- Patchkabel mitnehmen\n"), "Patchkabel mitnehmen");
        assert_eq!(first_line("ok\n"), "");
    }

    #[test]
    fn umbenennen() {
        let bot = "img_2026-10-14_085335_b38d.jpg";
        assert_eq!(rename_parts(bot), ("2026-10-14_085335".into(), "Foto".into(), "jpg".into()));
        assert_eq!(renamed(bot, "  Switch-Schrank   Raum 2 ").unwrap(), "2026-10-14_085335_Switch-Schrank Raum 2.jpg");
        assert_eq!(renamed(bot, "Server: Rack/1?").unwrap(), "2026-10-14_085335_Server Rack 1.jpg");
        assert!(renamed(bot, " ?? ").is_err());
        // ohne Datum: nur Name und Endung
        assert_eq!(rename_parts("2.0.2 Zahlensysteme.md"), ("".into(), "2.0.2 Zahlensysteme".into(), "md".into()));
        assert_eq!(renamed("2.0.2 Zahlensysteme.md", "Zahlensysteme...").unwrap(), "Zahlensysteme.md");
        assert!(renamed("a.md", "con").is_err());
        assert!(renamed("a.md", "COM3.txt").is_err());
        assert_eq!(renamed("img_2026-10-14_085335_b38d.jpg", "con").unwrap(), "2026-10-14_085335_con.jpg");
        assert_eq!(renamed("doc_2026-10-05_185154_x.pdf", ".versteckt").unwrap(), "2026-10-05_185154_versteckt.pdf");
        let long = "x".repeat(200);
        assert_eq!(renamed("a.md", &long).unwrap().chars().count(), 83);
        // was beim Umbenennen herauskommt, zeigt die Liste wieder lesbar an
        let n = renamed(bot, "Patchfeld beschriftet").unwrap();
        assert_eq!(title(&format!("04_Assets_Screenshots/{}", n)), "Patchfeld beschriftet");
        assert_eq!(rename_parts(&n).1, "Patchfeld beschriftet");
    }

    #[test]
    fn umbenennen_randfaelle() {
        // Jahreszahl hinter dem Namen bleibt, Zufallsteil mit Buchstaben faellt weg
        assert_eq!(title("05_Transfer_Inbox/doc_2026-10-05_185154_Zeugnis_2025.pdf"), "Dokument: Zeugnis 2025");
        assert_eq!(title("05_Transfer_Inbox/doc_2026-10-05_185154_Zeugnis_2025_a1b2.pdf"), "Dokument: Zeugnis 2025");
        assert_eq!(title("05_Transfer_Inbox/img_2026-10-14_085335_1234.jpg"), "Foto");
        assert_eq!(rename_parts("doc_2026-10-05_185154_Netzplan_2024.pdf").1, "Netzplan 2024");
        // Kennwort nur mit Zeitstempel dahinter
        assert_eq!(title("03_Betrieb_Notizen/Image_Backup_Strategie.md"), "Image Backup Strategie");
        assert_eq!(rename_parts("Image_Backup_Strategie.md").1, "Image Backup Strategie");
        // Ziffern am Namensanfang gehoeren nicht zur Uhrzeit
        let n = renamed("2026-12-09_netzplan.png", "2024 Netzplan").unwrap();
        assert_eq!(n, "2026-12-09_2024 Netzplan.png");
        assert_eq!(rename_parts(&n), ("2026-12-09".into(), "2024 Netzplan".into(), "png".into()));
        assert_eq!(rename_parts(&renamed("2026-12-09_x.png", "1000BASE-T Verkabelung").unwrap()).1, "1000BASE-T Verkabelung");
        let n = renamed("2026-12-09_x.png", "2024_Netzplan").unwrap();
        assert_eq!(n, "2026-12-09_2024 Netzplan.png");
        assert_eq!(rename_parts(&n).0, "2026-12-09");
        assert!(renamed("2026-12-09_x.png", "2024").is_err());
        assert!(renamed("2026-12-09_x.png", "2024_").is_err());
        assert!(renamed("2026-12-09_notiz", "2024_").is_err());
        assert_eq!(renamed("2026-12-09_x.png", "2024.12 Monatsbericht").unwrap(), "2026-12-09_2024.12 Monatsbericht.png");
        assert_eq!(rename_parts("2026-12-09_2024.12 Monatsbericht.png").1, "2024.12 Monatsbericht");
        assert_eq!(renamed("img_2026-10-14_085335_b38d.jpg", "2024_Rack").unwrap(), "2026-10-14_085335_2024_Rack.jpg");
        // lange Endungen bleiben, eine mitgetippte Endung wird nicht verdoppelt
        assert_eq!(renamed("Netzplan.drawio", "Netzplan Etage 2").unwrap(), "Netzplan Etage 2.drawio");
        assert_eq!(renamed("mitschnitt.pcapng", "Mitschnitt VLAN").unwrap(), "Mitschnitt VLAN.pcapng");
        assert_eq!(renamed("2.0.2 Zahlensysteme.md", "Zahlensysteme.md").unwrap(), "Zahlensysteme.md");
        assert_eq!(renamed("img_2026-10-14_085335_b38d.jpg", "Rack.JPG").unwrap(), "2026-10-14_085335_Rack.jpg");
        assert_eq!(rename_parts("Kapitel 2.1"), ("".into(), "Kapitel 2.1".into(), "".into()));
        assert_eq!(renamed("a.md", "Subnetting.MD").unwrap(), "Subnetting.md");
    }
}
