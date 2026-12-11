//! Anlagen am Thema der Woche: Kacheln unter dem Text, „Anlage hinzufügen“ (aus den Notizen oder
//! vom PC), Ziehen auf die Themenkarte und Strg+V eines Bildes. Die Logik steht in `crate::attach`.
//!
//! Hochgeladen wird nacheinander (GitHub legt je Datei einen Commit an, gleichzeitige Commits auf
//! denselben Zweig scheitern gern). Der Link kommt erst nach dem erfolgreichen Hochladen ins
//! Thema; bis dahin steht eine Kachel „Lädt hoch …“ da, bei einem Fehler mit „Erneut versuchen“.

use crate::attach::{self, Att};
use crate::gh::GhError;
use crate::material::{self, Only};
use crate::state::*;
use crate::ui::icons::Icon;
use crate::ui::material::{want_thumb, Load};
use crate::ui::menu::{Item, MoreMenu};
use crate::ui::modal::{Modal, ModalHead};
use crate::ui::notes::{fmt_size, folder_label, Kind, NoteItem};
use crate::util::de_short;
use crate::week::day_date;
use chrono::{Datelike, NaiveDate, Timelike};
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use wasm_bindgen::JsCast;

/// So viele Zeilen im Fenster „Anlage aus Notizen“ laden ihr Vorschaubild von selbst
const AUTO_THUMBS: usize = 16;
/// Hoechstens so viele Dateien unter „Alle, neueste zuerst“ (der Rest ueber die Suche)
const MAX_PICK: usize = 80;

// ---------------------------------------------------------------------------
// Hochladen vom PC
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum UpState {
    Waiting,
    Loading,
    Failed(String),
    Offline,
}

#[derive(Clone, Debug, PartialEq)]
struct Up {
    id: u32,
    /// Woche, an die die Datei kommt
    key: String,
    name: String,
    /// mit Strg+V eingefuegt (ohne Namen: „Screenshot“)
    pasted: bool,
    /// Vorschau aus der Datei selbst (object URL), nur bei Bildern
    preview: Option<String>,
    state: UpState,
}

thread_local! {
    // Arc-Signale gehoeren keiner Komponente: die Liste bleibt beim Wochenwechsel erhalten
    static UPS: ArcRwSignal<Vec<Up>> = ArcRwSignal::new(vec![]);
    static LIVE: ArcRwSignal<String> = ArcRwSignal::new(String::new());
    /// Ziehen einer Datei irgendwo ueber der Seite (Themenkarte zeigt, wohin)
    static PAGE_DRAG: ArcRwSignal<bool> = ArcRwSignal::new(false);
    static FILES: RefCell<HashMap<u32, web_sys::File>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u32> = const { Cell::new(0) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static DRAG_TIMER: RefCell<Option<TimeoutHandle>> = const { RefCell::new(None) };
}

fn ups() -> ArcRwSignal<Vec<Up>> {
    UPS.with(|u| u.clone())
}

/// Ansage fuer Screenreader (role=status unter den Kacheln)
fn say(text: impl Into<String>) {
    LIVE.with(|l| l.set(text.into()));
}

fn set_state(id: u32, st: UpState) {
    ups().update(|v| {
        if let Some(u) = v.iter_mut().find(|u| u.id == id) {
            u.state = st;
        }
    });
}

/// Dateien ans Thema der Woche `key` haengen (Knopf, Ziehen, Strg+V = `pasted`)
pub fn attach_files(ctx: Ctx, key: &str, files: Vec<web_sys::File>, pasted: bool) {
    let (max, max_text) = crate::ui::notes::upload_limit(ctx);
    let mut n = 0;
    for f in files {
        let name = f.name();
        if f.size() > max {
            ctx.toast("error", format!("„{}“ ist zu groß zum Anhängen (höchstens {}).", name, max_text));
            continue;
        }
        let id = NEXT.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        let preview = if f.type_().starts_with("image/") { web_sys::Url::create_object_url_with_blob(&f).ok() } else { None };
        FILES.with(|m| m.borrow_mut().insert(id, f));
        let name = if name.trim().is_empty() { "Bild".to_string() } else { name };
        ups().update(|v| v.push(Up { id, key: key.to_string(), name, pasted, preview, state: UpState::Waiting }));
        n += 1;
    }
    if n > 0 {
        say(if n == 1 { "1 Datei wird hochgeladen.".to_string() } else { format!("{} Dateien werden hochgeladen.", n) });
        pump(ctx);
    }
}

fn pump(ctx: Ctx) {
    if BUSY.with(|b| b.get()) {
        return;
    }
    let Some(id) = ups().with_untracked(|v| v.iter().find(|u| u.state == UpState::Waiting).map(|u| u.id)) else { return };
    BUSY.with(|b| b.set(true));
    spawn_local(async move {
        upload_one(ctx, id).await;
        BUSY.with(|b| b.set(false));
        pump(ctx);
    });
}

/// Tag fuer den Dateinamen: heute, wenn heute in der Woche liegt, sonst ihr Freitag
fn upload_day(y: i32, kw: u32) -> NaiveDate {
    let t = crate::util::today();
    let mon = day_date(y, kw, 0);
    if t >= mon && t <= day_date(y, kw, 6) {
        t
    } else {
        day_date(y, kw, 4)
    }
}

async fn upload_one(ctx: Ctx, id: u32) {
    let Some(up) = ups().with_untracked(|v| v.iter().find(|u| u.id == id).cloned()) else { return };
    let Some(file) = FILES.with(|m| m.borrow().get(&id).cloned()) else { return };
    set_state(id, UpState::Loading);
    let Some((y, kw)) = split_key(&up.key) else { return };
    ctx.ensure_week(y, kw).await;
    let week = ctx.weeks.with_untracked(|m| m.get(&up.key).filter(|s| s.loaded).map(|s| (s.path.clone(), s.week.topic_text.clone())));
    let Some((wpath, text)) = week else {
        set_state(id, if ctx.sync.get_untracked() == SyncState::Offline { UpState::Offline } else { UpState::Failed("Die Woche ließ sich nicht laden.".into()) });
        return;
    };
    let day = upload_day(y, kw);
    let (folder, fname, _) = attach::upload_target(&file.name(), &file.type_(), day, &text, up.pasted);
    let Some(bytes) = crate::ui::widgets::file_bytes(&file).await else {
        set_state(id, UpState::Failed("Die Datei ließ sich nicht lesen.".into()));
        return;
    };
    // gleicher Name inzwischen von einem anderen Geraet: create_file nimmt den naechsten freien
    match ctx.create_file(folder, &fname, &bytes, &format!("Anlage KW {}: {}", kw, fname)).await {
        Ok((path, sha)) => {
            if let Some(u) = &up.preview {
                crate::ui::widgets::remember_blob(&sha, u);
            }
            let mut title = String::new();
            ctx.edit_week(&up.key, |w| {
                // Titel erst jetzt: gezaehlte Namen („Screenshot 2 vom …“) nach dem aktuellen Stand
                title = attach::upload_target(&file.name(), &file.type_(), day, &w.topic_text, up.pasted).2;
                w.topic_text = attach::add(&w.topic_text, vec![Att::new(&title, &path, &wpath)]);
            });
            ups().update(|v| v.retain(|u| u.id != id));
            FILES.with(|m| m.borrow_mut().remove(&id));
            say(format!("„{}“ hochgeladen und an KW {} angehängt.", title, kw));
        }
        Err(GhError::Network) => {
            set_state(id, UpState::Offline);
            say(format!("„{}“ wurde nicht hochgeladen: keine Verbindung.", up.name));
        }
        Err(e) => {
            let why = match e {
                GhError::Conflict => "Auf GitHub hat sich gleichzeitig zu viel geändert. Versuch es gleich noch einmal.".to_string(),
                e => e.text(),
            };
            set_state(id, UpState::Failed(why));
            say(format!("„{}“ wurde nicht hochgeladen.", up.name));
        }
    }
}

fn retry(ctx: Ctx, id: u32) {
    set_state(id, UpState::Waiting);
    pump(ctx);
}

fn discard(id: u32) {
    let mut gone = None;
    ups().update(|v| {
        if let Some(i) = v.iter().position(|u| u.id == id) {
            gone = Some(v.remove(i));
        }
    });
    FILES.with(|m| m.borrow_mut().remove(&id));
    if let Some(u) = gone.and_then(|g| g.preview) {
        let _ = web_sys::Url::revoke_object_url(&u);
    }
}

// ---------------------------------------------------------------------------
// Ziehen und Einfuegen
// ---------------------------------------------------------------------------

/// Zieht jemand Dateien (nicht Text)?
pub fn has_files(ev: &web_sys::DragEvent) -> bool {
    ev.data_transfer().map(|d| d.types().iter().any(|t| t.as_string().as_deref() == Some("Files"))).unwrap_or(false)
}

/// Dateien aus einem Drop
pub fn dropped_files(ev: &web_sys::DragEvent) -> Vec<web_sys::File> {
    let Some(list) = ev.data_transfer().and_then(|d| d.files()) else { return vec![] };
    (0..list.length()).filter_map(|i| list.get(i)).collect()
}

/// Waehrend gezogen wird, kommt alle ~50 ms ein dragover. Bleibt er aus, ist das Ziehen vorbei
/// (losgelassen, abgebrochen, Fenster verlassen).
pub fn page_drag_tick() {
    let sig = PAGE_DRAG.with(|s| s.clone());
    if !sig.get_untracked() {
        sig.set(true);
    }
    DRAG_TIMER.with(|t| {
        if let Some(h) = t.borrow_mut().take() {
            h.clear();
        }
        let s2 = sig.clone();
        *t.borrow_mut() = set_timeout_with_handle(move || s2.set(false), std::time::Duration::from_millis(200)).ok();
    });
}

pub fn page_drag_end() {
    PAGE_DRAG.with(|s| s.set(false));
}

/// Wird gerade eine Datei ueber die Seite gezogen?
pub fn page_drag() -> ArcRwSignal<bool> {
    PAGE_DRAG.with(|s| s.clone())
}

/// Bild aus der Zwischenablage, wenn nicht zugleich Text darin ist (Word und Excel legen zum
/// Text ein Bild dazu – das soll als Text ins Feld)
pub fn pasted_image(ev: &web_sys::ClipboardEvent) -> Option<web_sys::File> {
    let text = ev.clipboard_data().and_then(|d| d.get_data("text/plain").ok()).unwrap_or_default();
    if !text.trim().is_empty() {
        return None;
    }
    crate::ui::widgets::clipboard_image(ev)
}

// ---------------------------------------------------------------------------
// Kacheln
// ---------------------------------------------------------------------------

fn coarse() -> bool {
    crate::util::window().match_media("(pointer: coarse)").ok().flatten().map(|m| m.matches()).unwrap_or(false)
}

/// Datei aus den Notizen oeffnen (Reiter Notizen)
fn open_in_notes(ctx: Ctx, path: String) {
    crate::ui::notes::open_path(path.clone());
    if crate::ui::notes::current_path().as_deref() == Some(path.as_str()) {
        ctx.tab.set(Tab::Notizen);
        crate::util::window().scroll_to_with_x_and_y(0.0, 0.0);
    }
}

/// Anlagen unter dem Thema der Woche
#[component]
pub fn TopicAtts(key: String, text: Memo<String>) -> impl IntoView {
    let ctx = ctx();
    let ks = StoredValue::new(key.clone());
    let wpath = Memo::new(move |_| ctx.weeks.with(|m| m.get(&ks.get_value()).map(|s| s.path.clone()).unwrap_or_default()));
    let atts = Memo::new(move |_| attach::atts(&text.get()));
    let all_ups = ups();
    let k2 = key.clone();
    let pending = Memo::new(move |_| all_ups.with(|v| v.iter().filter(|u| u.key == k2).cloned().collect::<Vec<_>>()));
    let live = LIVE.with(|l| l.clone());
    // Some(None): hinzufuegen, Some(Some(i)): Anlage i ersetzen („Neu wählen“)
    let picker = RwSignal::new(None::<Option<usize>>);
    let file_input = NodeRef::<html::Input>::new();
    let list = NodeRef::<html::Ul>::new();
    let touch = coarse();
    let count = move || atts.with(Vec::len) + pending.with(Vec::len);
    let kw = split_key(&key).map(|(_, k)| k).unwrap_or(0);
    let hid = format!("att-h-{}", key);

    let items = Callback::new(move |_: ()| {
        let from_pc = Item::new(if touch { "Foto oder Datei" } else { "Vom PC …" }, "file", move || {
            if let Some(i) = file_input.get_untracked() {
                i.click();
            }
        });
        let from_notes = Item::new(if touch { "Aus Notizen" } else { "Aus Notizen …" }, "image", move || picker.set(Some(None)));
        // am Handy kommt das Foto zuerst
        if touch {
            vec![from_pc, from_notes]
        } else {
            vec![from_notes, from_pc]
        }
    });
    let close_picker = Callback::new(move |_: ()| picker.set(None));

    // Nach dem Entfernen: Fokus auf die Kachel an derselben Stelle, sonst auf „Anlage hinzufügen“
    let refocus = move |idx: usize| {
        request_animation_frame(move || {
            // inzwischen eine andere Woche: die Kacheln sind schon entsorgt
            let Some(ul) = list.try_get_untracked().flatten() else { return };
            let lis = ul.children();
            let target = lis
                .item(idx as u32)
                .or_else(|| idx.checked_sub(1).and_then(|i| lis.item(i as u32)))
                .and_then(|li| li.query_selector("button").ok().flatten())
                .or_else(|| ul.parent_element().and_then(|p| p.query_selector(".att-add").ok().flatten()))
                .and_then(|b| b.dyn_into::<web_sys::HtmlElement>().ok());
            if let Some(b) = target {
                let _ = b.focus();
            }
        });
    };

    let remove = Callback::new(move |att: Att| {
        let k = ks.get_value();
        let mut gone = None;
        ctx.edit_week(&k, |w| {
            if let Some(i) = attach::atts(&w.topic_text).iter().position(|x| *x == att) {
                if let Some((t, g)) = attach::remove_at(&w.topic_text, i) {
                    w.topic_text = t;
                    gone = Some((i, g));
                }
            }
        });
        let Some((i, g)) = gone else { return };
        refocus(i);
        let title = g.title();
        // „bleibt in den Notizen“ stimmt nur fuer eine vorhandene Datei, nicht fuer Links
        // (auch gesperrte) und nicht, wenn die Datei fehlt
        let kept = g.path(&wpath.get_untracked()).is_some_and(|p| ctx.path_exists(&p));
        let msg = if kept {
            format!("„{}“ hängt nicht mehr an. Die Datei bleibt in den Notizen.", title)
        } else {
            format!("„{}“ hängt nicht mehr an.", title)
        };
        ctx.toast_undo("info", msg, move || {
            ctx.edit_week(&k, |w| w.topic_text = attach::insert_at(&w.topic_text, i, g.clone()));
        });
    });
    // nach „Neu wählen“: Der Knopf ist mit der alten Kachel weg, der Fokus geht an die neue
    let replaced = Callback::new(move |i: usize| refocus(i));
    let renew = Callback::new(move |att: Att| {
        let idx = atts.with_untracked(|v| v.iter().position(|x| *x == att));
        if let Some(i) = idx {
            picker.set(Some(Some(i)));
        }
    });

    let empty_hint = if touch {
        "Fotos, PDFs oder Notizen über „Anlage hinzufügen“ anhängen."
    } else {
        "Bilder, PDFs oder Notizen anhängen: hierher ziehen, ein Bild mit Strg+V einfügen oder über „Anlage hinzufügen“."
    };
    let k3 = key.clone();
    view! {
        <div class="atts">
            <div class="att-head">
                <h4 class="att-h" id=hid.clone()>"Anlagen"
                    {move || (count() > 0).then(|| view! { <span class="att-n">{count()}</span> })}
                </h4>
                <MoreMenu label="Anlage hinzufügen" text="Anlage hinzufügen" icon="paperclip" class="att-add" items=items/>
                <input type="file" multiple=true class="att-file" tabindex="-1" aria-hidden="true" node_ref=file_input
                    on:change=move |ev| {
                        let input: web_sys::HtmlInputElement = event_target(&ev);
                        let files: Vec<web_sys::File> = input.files().map(|l| (0..l.length()).filter_map(|i| l.get(i)).collect()).unwrap_or_default();
                        input.set_value("");
                        attach_files(ctx, &ks.get_value(), files, false);
                    }/>
            </div>
            {move || (count() == 0).then(|| view! { <p class="att-empty">{empty_hint}</p> })}
            <ul class="att-tiles" aria-labelledby=hid node_ref=list>
                <For each=move || atts.get() key=|a: &Att| format!("{}|{}", a.label, a.target)
                    children=move |a: Att| view! { <AttTile att=a wpath=wpath remove=remove renew=renew/> }/>
                <For each=move || pending.get() key=|u: &Up| (u.id, format!("{:?}", u.state))
                    children=move |u: Up| view! { <UpTile up=u/> }/>
            </ul>
            <p class="sr-only" role="status" aria-live="polite">{move || live.get()}</p>
        </div>
        {move || picker.get().map(|replace| view! { <AttPicker key=k3.clone() kw=kw replace=replace close=close_picker replaced=replaced/> })}
    }
}

/// Art und Groesse unter dem Titel: „PNG · 240 KB“
fn meta_of(att: &Att, size: Option<u64>) -> String {
    let what = match att.kind() {
        Kind::Image | Kind::Pdf | Kind::Other if !att.ext().is_empty() => att.ext().to_uppercase(),
        _ => att.kind_label(),
    };
    match size.map(fmt_size).filter(|s| !s.is_empty()) {
        Some(s) => format!("{} · {}", what, s),
        None => what,
    }
}

#[component]
fn AttTile(att: Att, wpath: Memo<String>, remove: Callback<Att>, renew: Callback<Att>) -> impl IntoView {
    let ctx = ctx();
    let path = att.path(&wpath.get_untracked());
    let p2 = path.clone();
    let entry = Memo::new(move |_| {
        let p = p2.as_deref()?;
        ctx.files.with(|f| f.iter().find(|e| e.path == p).or_else(|| f.iter().find(|e| e.path.eq_ignore_ascii_case(p))).cloned())
    });
    let web = att.is_web();
    // Link mit fremdem Schema (javascript:, search-ms:, file:, //host …): nie oeffnen, wie in den Notizen
    let blocked = att.is_link() && !web;
    let link = att.is_link();
    let missing = Memo::new(move |_| !link && ctx.files_loaded.get() && entry.with(Option::is_none));
    let kind = att.kind();
    let thumb = RwSignal::new(Load::Idle);
    if kind == Kind::Image {
        Effect::new(move |_| {
            if let Some(e) = entry.get() {
                if thumb.get_untracked() == Load::Idle {
                    want_thumb(ctx, e.path.clone(), &e.sha, thumb, true);
                }
            }
        });
    }
    let icon = match kind {
        _ if blocked => "alert-triangle",
        _ if web => "external-link",
        Kind::Image => "image",
        Kind::Text => "file-text",
        _ => "file",
    };
    let a = StoredValue::new(att.clone());
    let title = StoredValue::new(att.title());
    let type_label = StoredValue::new(if link { "Link".to_string() } else { att.kind_label() });
    let where_ = StoredValue::new(path.clone().unwrap_or_else(|| att.dest().to_string()));
    let open = move |_| {
        if web {
            // dieselbe Pruefung wie bei Links in Notizen: nur http(s) und mailto:
            let dir = wpath.with_untracked(|p| p.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default());
            if let crate::md::LinkTarget::Web(u) = crate::md::link_target(&dir, &a.with_value(|a| a.dest().to_string())) {
                let _ = crate::util::window().open_with_url_and_target_and_features(&u, "_blank", "noopener");
            }
        } else if let Some(e) = entry.get_untracked() {
            open_in_notes(ctx, e.path);
        }
    };
    let preview = move || {
        if missing.get() {
            return view! { <span class="att-prev"><Icon name="alert-triangle"/><span class="att-type">"Fehlt"</span></span> }.into_any();
        }
        match thumb.get() {
            Load::Ready(u) => view! {
                <span class="att-prev img"><img src=u alt="" decoding="async" on:error=move |_| thumb.set(Load::Failed)/></span>
            }
            .into_any(),
            Load::Waiting => view! { <span class="att-prev"><span class="mat-ph"></span></span> }.into_any(),
            _ => view! {
                <span class="att-prev"><Icon name=icon/>{(kind != Kind::Image).then(|| view! { <span class="att-type">{type_label.get_value()}</span> })}</span>
            }
            .into_any(),
        }
    };
    let meta = move || {
        if missing.get() {
            "Datei fehlt".to_string()
        } else if blocked {
            "Gesperrter Link".to_string()
        } else if web {
            let d = a.with_value(|a| a.dest().to_string());
            d.split("://").nth(1).unwrap_or(&d).split('/').next().unwrap_or("").to_string()
        } else {
            a.with_value(|att| meta_of(att, entry.with(|e| e.as_ref().map(|e| e.size))))
        }
    };
    view! {
        <li class="att-tile" class:missing=move || missing.get() class:blocked=blocked>
            {move || if blocked {
                view! {
                    <div class="att-open" title=format!("Das Cockpit öffnet diesen Link nicht: {}", where_.get_value())>
                        {preview}
                        <span class="att-name">{title.get_value()}</span>
                        <span class="att-meta">{meta}</span>
                    </div>
                    <button type="button" class="att-x" aria-label=format!("Anlage „{}“ entfernen", title.get_value()) title="Entfernen"
                        on:click=move |_| remove.run(a.get_value())>
                        <Icon name="x"/>
                    </button>
                }
                .into_any()
            } else if missing.get() {
                view! {
                    <div class="att-open" title=format!("Nicht mehr in den Notizen: {}", where_.get_value())>
                        {preview}
                        <span class="att-name">{title.get_value()}</span>
                        <span class="att-meta">{meta}</span>
                    </div>
                    <div class="att-acts">
                        <button type="button" class="btn small" on:click=move |_| renew.run(a.get_value())
                            aria-label=format!("Für „{}“ eine andere Datei wählen", title.get_value())>"Neu wählen"</button>
                        <button type="button" class="btn small" on:click=move |_| remove.run(a.get_value())
                            aria-label=format!("Anlage „{}“ entfernen", title.get_value())>"Entfernen"</button>
                    </div>
                }
                .into_any()
            } else {
                view! {
                    <button type="button" class="att-open" on:click=open
                        aria-label=format!("{} öffnen ({})", title.get_value(), if web { "Link" } else { "in den Notizen" })
                        title=where_.get_value()>
                        {preview}
                        <span class="att-name">{title.get_value()}</span>
                        <span class="att-meta">{meta}</span>
                    </button>
                    <button type="button" class="att-x" aria-label=format!("Anlage „{}“ entfernen", title.get_value()) title="Entfernen"
                        on:click=move |_| remove.run(a.get_value())>
                        <Icon name="x"/>
                    </button>
                }
                .into_any()
            }}
        </li>
    }
}

#[component]
fn UpTile(up: Up) -> impl IntoView {
    let ctx = ctx();
    let id = up.id;
    let image = up.preview.is_some();
    let (meta, bad) = match &up.state {
        UpState::Waiting => ("Wartet …".to_string(), false),
        UpState::Loading => ("Lädt hoch …".to_string(), false),
        UpState::Offline => ("Keine Verbindung, nicht hochgeladen".to_string(), true),
        UpState::Failed(m) => (format!("Nicht hochgeladen: {}", m), true),
    };
    let busy = matches!(up.state, UpState::Waiting | UpState::Loading);
    view! {
        <li class="att-tile up" class:failed=bad aria-busy=busy.to_string()>
            <div class="att-open">
                <span class="att-prev" class:img=image>
                    {match up.preview.clone() {
                        Some(u) => view! { <img src=u alt=""/> }.into_any(),
                        None => view! { <Icon name="file"/> }.into_any(),
                    }}
                    {busy.then(|| view! { <span class="att-bar"><i></i></span> })}
                </span>
                <span class="att-name">{up.name.clone()}</span>
                <span class="att-meta">{meta}</span>
            </div>
            {bad.then(|| view! {
                <div class="att-acts">
                    <button type="button" class="btn small" on:click=move |_| retry(ctx, id)>"Erneut versuchen"</button>
                    <button type="button" class="btn small" on:click=move |_| discard(id)>"Verwerfen"</button>
                </div>
            })}
        </li>
    }
}

// ---------------------------------------------------------------------------
// Fenster „Anlage aus Notizen“
// ---------------------------------------------------------------------------

/// „7.–13.12.“ bzw. „28.12.–3.1.“
fn range(mon: NaiveDate, sun: NaiveDate) -> String {
    if mon.month() == sun.month() {
        format!("{}.–{}.{}.", mon.day(), sun.day(), sun.month())
    } else {
        format!("{}.{}.–{}.{}.", mon.day(), mon.month(), sun.day(), sun.month())
    }
}

fn kind_word(k: Kind) -> &'static str {
    match k {
        Kind::Image => "Bild",
        Kind::Pdf => "PDF",
        Kind::Text => "Notiz",
        Kind::Audio => "Audio",
        Kind::Other => "Datei",
    }
}

#[component]
fn AttPicker(key: String, kw: u32, replace: Option<usize>, close: Callback<()>, replaced: Callback<usize>) -> impl IntoView {
    let ctx = ctx();
    let (y, _) = split_key(&key).unwrap_or((2026, kw));
    let mon = day_date(y, kw, 0);
    let ks = StoredValue::new(key);
    let query = RwSignal::new(String::new());
    let only = RwSignal::new(Only::All);
    let selected = RwSignal::new(Vec::<String>::new());
    let items = Memo::new(move |_| ctx.files.with(|f| material::items(f)));
    let lists = Memo::new(move |_| {
        let q = query.get();
        let o = only.get();
        items.with(|v| material::picker(v, mon, &q, o, MAX_PICK))
    });
    let searching = move || material::has_words(&query.get());
    // schon angehaengte Dateien (auch von Hand verlinkte)
    let linked = Memo::new(move |_| {
        ctx.weeks.with(|m| m.get(&ks.get_value()).map(|s| attach::linked(&s.week.topic_text, &s.path)).unwrap_or_default())
    });
    let body = NodeRef::<html::Div>::new();
    let touch = coarse();

    let commit = move || {
        let sel = selected.get_untracked();
        if sel.is_empty() {
            return;
        }
        let k = ks.get_value();
        let Some(wpath) = ctx.weeks.with_untracked(|m| m.get(&k).filter(|s| s.loaded).map(|s| s.path.clone())) else {
            ctx.toast("error", "Die Woche ist noch nicht geladen.");
            return;
        };
        let chosen: Vec<NoteItem> = items.with_untracked(|v| sel.iter().filter_map(|p| v.iter().find(|i| &i.path == p).cloned()).collect());
        let mut names = vec![];
        ctx.edit_week(&k, |w| {
            for i in &chosen {
                let a = attach::att_for(i, &wpath, &w.topic_text);
                names.push(a.title());
                w.topic_text = match replace {
                    Some(idx) => attach::replace_at(&w.topic_text, idx, a),
                    None => attach::add(&w.topic_text, vec![a]),
                };
                if replace.is_some() {
                    break;
                }
            }
        });
        say(match (replace, names.len()) {
            (Some(_), _) => format!("Anlage ersetzt durch „{}“.", names.join("")),
            (None, 1) => format!("„{}“ an KW {} angehängt.", names[0], kw),
            (None, n) => format!("{} Anlagen an KW {} angehängt.", n, kw),
        });
        close.run(());
        if let Some(i) = replace {
            replaced.run(i);
        }
    };

    // ↑↓ zwischen den Zeilen, Enter uebernimmt (Leertaste kreuzt an, wie bei jedem Kaestchen)
    let boxes = move || -> Vec<web_sys::HtmlElement> {
        let Some(b) = body.get_untracked() else { return vec![] };
        let Ok(l) = b.query_selector_all("input.pick-box:not(:disabled)") else { return vec![] };
        (0..l.length()).filter_map(|i| l.item(i)).filter_map(|n| n.dyn_into().ok()).collect()
    };
    let on_key = move |ev: web_sys::KeyboardEvent| {
        let k = ev.key();
        if k == "Enter" && !super::composing(&ev) {
            ev.prevent_default();
            commit();
            return;
        }
        if k != "ArrowDown" && k != "ArrowUp" {
            return;
        }
        let all = boxes();
        if all.is_empty() {
            return;
        }
        ev.prevent_default();
        let active = crate::util::document().active_element();
        let cur = all.iter().position(|e| active.as_ref().map(|a| a.is_same_node(Some(e.as_ref()))).unwrap_or(false));
        let next = match (k.as_str(), cur) {
            ("ArrowDown", Some(c)) => (c + 1).min(all.len() - 1),
            ("ArrowDown", None) => 0,
            (_, Some(0)) | (_, None) => {
                // ganz oben: zurueck ins Suchfeld
                if let Some(s) = body
                    .get_untracked()
                    .and_then(|b| b.closest("dialog").ok().flatten())
                    .and_then(|d| d.query_selector("input[type=search]").ok().flatten())
                    .and_then(|s| s.dyn_into::<web_sys::HtmlElement>().ok())
                {
                    let _ = s.focus();
                }
                return;
            }
            (_, Some(c)) => c - 1,
        };
        let _ = all[next].focus();
        all[next].scroll_into_view_with_bool(false);
    };

    let toggle = move |path: String, on: bool| {
        selected.update(|s| {
            s.retain(|p| *p != path);
            if on {
                if replace.is_some() {
                    s.clear();
                }
                s.push(path);
            }
        });
    };

    let row = move |i: NoteItem, rank: usize| {
        let p = i.path.clone();
        let p2 = p.clone();
        let p3 = p.clone();
        let attached = Memo::new(move |_| linked.with(|l| l.contains(&p.to_lowercase())));
        let checked = Memo::new(move |_| selected.with(|s| s.contains(&p2)));
        let thumb = RwSignal::new(Load::Idle);
        if i.kind == Kind::Image && rank < AUTO_THUMBS {
            want_thumb(ctx, i.path.clone(), &i.sha, thumb, true);
        }
        let icon = match i.kind {
            Kind::Image => "image",
            Kind::Text => "file-text",
            _ => "file",
        };
        let mut meta = vec![];
        match (i.date, i.time) {
            (Some(d), Some(t)) => meta.push(format!("{} {:02}:{:02}", de_short(d), t.hour(), t.minute())),
            (Some(d), None) => meta.push(de_short(d)),
            _ => {}
        }
        meta.push(kind_word(i.kind).to_string());
        meta.push(folder_label(&i.top));
        let size = fmt_size(i.size);
        if !size.is_empty() {
            meta.push(size);
        }
        let id = format!("pick-{}", crate::util::hash_str(&i.path));
        view! {
            <li>
                <label class="pick-row" class:on=move || checked.get() class:done=move || attached.get()>
                    <input type="checkbox" class="pick-box" aria-describedby=format!("{}-m", id)
                        prop:checked=move || checked.get() || attached.get() disabled=move || attached.get()
                        on:change=move |ev| toggle(p3.clone(), event_target_checked(&ev))/>
                    <span class="pick-thumb">
                        {move || match thumb.get() {
                            Load::Ready(u) => view! { <img src=u alt="" decoding="async"/> }.into_any(),
                            _ => view! { <Icon name=icon/> }.into_any(),
                        }}
                    </span>
                    <span class="pick-main">
                        <span class="pick-title">{i.title.clone()}</span>
                        <span class="pick-meta" id=format!("{}-m", id)>{meta.join(" · ")}</span>
                    </span>
                    {move || attached.get().then(|| view! { <span class="pick-tag">"angehängt"</span> })}
                </label>
            </li>
        }
    };
    let sec_title = format!("Aus KW {} ({})", kw, range(mon, day_date(y, kw, 6)));
    let n_sel = move || selected.with(Vec::len);
    let title = if replace.is_some() { "Datei neu wählen" } else { "Anlage aus Notizen" };

    view! {
        <Modal class="pick" labelledby="pick-title" on_close=close focus_self=touch>
            <ModalHead id="pick-title" title=title on_close=close>
                <div class="pick-tools">
                    <span class="pick-search">
                        <Icon name="search"/>
                        <input type="search" class="search" autofocus=!touch aria-label="Notizen durchsuchen" placeholder="Suchen …" autocomplete="off"
                            prop:value=move || query.get() on:input=move |ev| query.set(event_target_value(&ev))
                            on:keydown=move |ev: web_sys::KeyboardEvent| {
                                match ev.key().as_str() {
                                    // Escape leert erst die Suche, ein zweites schliesst das Fenster
                                    "Escape" if !query.with_untracked(|q| q.is_empty()) => {
                                        ev.prevent_default();
                                        ev.stop_propagation();
                                        query.set(String::new());
                                    }
                                    "ArrowDown" => {
                                        if let Some(b) = boxes().into_iter().next() {
                                            ev.prevent_default();
                                            let _ = b.focus();
                                        }
                                    }
                                    "Enter" if !super::composing(&ev) => {
                                        ev.prevent_default();
                                        commit();
                                    }
                                    _ => {}
                                }
                            }/>
                    </span>
                    <span class="pick-chips" role="group" aria-label="Art">
                        {Only::ALL.iter().map(|(o, label)| {
                            let o = *o;
                            view! {
                                <button type="button" class="chip" class:active=move || only.get() == o aria-pressed=move || (only.get() == o).to_string()
                                    on:click=move |_| only.set(o)>{*label}</button>
                            }
                        }).collect_view()}
                    </span>
                </div>
            </ModalHead>
            <div class="dlg-body pick-body" node_ref=body on:keydown=on_key>
                {move || {
                    let (week, rest, total) = lists.get();
                    let search = searching();
                    let n_week = week.len();
                    view! {
                        {(!search && !week.is_empty()).then(|| view! {
                            <h3 class="mat-sec">{sec_title.clone()}</h3>
                            <ul class="pick-list">{week.into_iter().enumerate().map(|(r, i)| row(i, r)).collect_view()}</ul>
                        })}
                        {(!rest.is_empty()).then(|| view! {
                            {(!search).then(|| view! { <h3 class="mat-sec">"Alle, neueste zuerst"</h3> })}
                            <ul class="pick-list">{rest.into_iter().enumerate().map(|(r, i)| row(i, n_week + r)).collect_view()}</ul>
                        })}
                        {(total > MAX_PICK).then(|| view! {
                            <p class="mat-empty">{format!("{} weitere – grenz die Liste über die Suche ein.", total - MAX_PICK)}</p>
                        })}
                        {(total == 0 && n_week == 0).then(|| view! {
                            <p class="mat-empty">{if search {
                                "Nichts gefunden. Probier ein anderes Wort, ein Datum wie „10.12.“ oder einen Ordner wie „Bilder“."
                            } else {
                                "In den Notizen liegt noch nichts dieser Art."
                            }}</p>
                        })}
                    }
                }}
            </div>
            <footer class="dlg-foot pick-foot">
                <span class="muted small" role="status" aria-live="polite">{move || match n_sel() {
                    0 => if replace.is_some() { "Wähl eine Datei aus.".to_string() } else { "Nichts ausgewählt".to_string() },
                    n => format!("{} ausgewählt", n),
                }}</span>
                <span class="pick-acts">
                    <button class="btn ghost" type="button" on:click=move |_| close.run(())>"Abbrechen"</button>
                    <button class="btn primary" type="button" disabled=move || n_sel() == 0 on:click=move |_| commit()>
                        {move || match (replace.is_some(), n_sel()) {
                            (true, _) => "Ersetzen".to_string(),
                            (false, 0) | (false, 1) => "Anlage hinzufügen".to_string(),
                            (false, n) => format!("{} Anlagen hinzufügen", n),
                        }}
                    </button>
                </span>
            </footer>
        </Modal>
    }
}
