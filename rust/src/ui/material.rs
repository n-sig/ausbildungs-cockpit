//! Material zu einem Tag im Berichtsheft: ein kleiner Knopf an der Tageskarte (nur wenn es
//! zu dem Tag Dateien gibt) oeffnet ein Fenster mit den Dateien des Tages, den nahen Tagen und
//! einer Suche. Aus jeder Datei wird mit einem Klick ein Eintrag an genau diesem Tag oder eine
//! Anlage im Thema der Woche. Die Logik steht in `crate::material`.

use crate::fs::FileEntry;
use crate::material::{self, MAX_DAY, MAX_HITS, MAX_LIST};
use crate::state::*;
use crate::ui::notes::{folder_label, Kind, NoteItem, ToReport};
use crate::ui::widgets::repo_blob_url_quiet;
use crate::week::{day_date, DAY_NAMES};
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};

/// Vorschaubilder laden sich nur fuer die ersten Zeilen von selbst …
const AUTO_THUMBS: usize = 16;
/// … und hoechstens so viele gleichzeitig.
const PARALLEL: usize = 3;
/// Zusammenfassungen nur fuer so viele Textnotizen des Tages nachladen.
const MAX_SUMMARIES: usize = 12;

// Schlichte Symbole (Linien in der Textfarbe), Groesse ueber font-size
const ICON_CLIP: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" focusable="false"><path d="M20.5 11.5l-8.4 8.4a5.4 5.4 0 0 1-7.6-7.6l8.4-8.4a3.6 3.6 0 0 1 5.1 5.1l-8.4 8.4a1.8 1.8 0 0 1-2.6-2.6l7.8-7.8"/></svg>"#;
const ICON_IMAGE: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" focusable="false"><rect x="3" y="4.5" width="18" height="15" rx="2"/><circle cx="8.5" cy="10" r="1.8"/><path d="M21 16l-5-5-9.5 8.5"/></svg>"#;
const ICON_MIC: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" focusable="false"><rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21"/></svg>"#;
const ICON_PLAY: &str = r#"<svg viewBox="0 0 24 24" fill="currentColor" focusable="false"><path d="M8 5.5v13l10.5-6.5z"/></svg>"#;
const ICON_TEXT: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" focusable="false"><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5M8.5 12.5h7M8.5 16.5h7"/></svg>"#;
const ICON_FILE: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" focusable="false"><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/></svg>"#;
const ICON_CLOSE: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" focusable="false"><path d="M6 6l12 12M18 6L6 18"/></svg>"#;

fn icon(svg: &'static str) -> impl IntoView {
    view! { <span class="ico" aria-hidden="true" inner_html=svg></span> }
}

// ---------------------------------------------------------------------------
// Vorschaubilder: hoechstens PARALLEL gleichzeitig, der Rest wartet
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq)]
enum Load {
    Idle,
    Waiting,
    Ready(String),
    Failed,
}

thread_local! {
    static QUEUE: RefCell<VecDeque<(String, RwSignal<Load>)>> = const { RefCell::new(VecDeque::new()) };
    static RUNNING: Cell<usize> = const { Cell::new(0) };
    /// Zusammenfassungen nach sha (ein Blob aendert sich nie)
    static SUMMARIES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    /// Vorschaubilder, die nicht zu laden waren (nach sha): beim naechsten Oeffnen nicht von selbst
    /// wieder anfragen
    static FAILED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// Vorschaubild anfordern. `auto`: von selbst (nicht, wenn es schon einmal nicht ging).
fn want_thumb(ctx: Ctx, path: String, sha: &str, sig: RwSignal<Load>, auto: bool) {
    if !matches!(sig.get_untracked(), Load::Idle | Load::Failed) {
        return;
    }
    if auto && FAILED.with(|f| f.borrow().contains(sha)) {
        sig.set(Load::Failed);
        return;
    }
    FAILED.with(|f| f.borrow_mut().remove(sha));
    sig.set(Load::Waiting);
    QUEUE.with(|q| q.borrow_mut().push_back((path, sig)));
    pump(ctx);
}

fn pump(ctx: Ctx) {
    while RUNNING.with(|r| r.get()) < PARALLEL {
        let Some((path, sig)) = QUEUE.with(|q| q.borrow_mut().pop_front()) else { return };
        // Zeile inzwischen weg (Fenster zu, andere Suche): nicht mehr laden
        if sig.try_get_untracked().is_none() {
            continue;
        }
        RUNNING.with(|r| r.set(r.get() + 1));
        spawn_local(async move {
            let url = repo_blob_url_quiet(ctx, &path).await;
            if url.is_none() {
                if let Some(e) = ctx.file(&path) {
                    FAILED.with(|f| f.borrow_mut().insert(e.sha));
                }
            }
            let _ = sig.try_set(url.map(Load::Ready).unwrap_or(Load::Failed));
            RUNNING.with(|r| r.set(r.get().saturating_sub(1)));
            pump(ctx);
        });
    }
}

/// Lag der Fokus auf einem Knopf, der gerade verschwunden ist (dann steht er auf body), auf `el`.
fn focus_if_lost(el: Option<web_sys::Element>) {
    let doc = crate::util::document();
    let lost = match (doc.active_element(), doc.body()) {
        (None, _) => true,
        (Some(a), Some(b)) => a.is_same_node(Some(b.as_ref())),
        _ => false,
    };
    if let (true, Some(e)) = (lost, el.and_then(|e| wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlElement>(e).ok())) {
        let _ = e.focus();
    }
}

fn is_plain_text(path: &str) -> bool {
    let l = path.to_lowercase();
    l.ends_with(".md") || l.ends_with(".txt")
}

// ---------------------------------------------------------------------------
// Knopf an der Tageskarte
// ---------------------------------------------------------------------------

/// Kleines Schildchen oben an der Tageskarte (per CSS auf die Kante gesetzt, damit sich die
/// Kopfzeile nicht verschiebt). Ohne Material zu diesem Tag: nichts.
#[component]
pub fn MaterialButton(key: String, idx: usize) -> impl IntoView {
    let ctx = ctx();
    let (y, kw) = split_key(&key).unwrap_or((2026, 1));
    let day = day_date(y, kw, idx);
    let count = Memo::new(move |_| ctx.files.with(|f| material::count_on(f, day)));
    let open = RwSignal::new(false);
    let btn = NodeRef::<html::Button>::new();
    let close = Callback::new(move |_: ()| {
        open.set(false);
        // Fokus zurueck auf den Knopf
        request_animation_frame(move || {
            if let Some(b) = btn.try_get_untracked().flatten() {
                let _ = b.focus();
            }
        });
    });
    view! {
        {move || {
            let n = count.get();
            (n > 0).then(|| {
                let label = material::button_label(day, n);
                view! {
                    <button class="mat-btn" type="button" node_ref=btn aria-haspopup="dialog" aria-expanded=move || open.get().to_string()
                        aria-label=label.clone() title=label on:click=move |_| open.set(true)>
                        {icon(ICON_CLIP)}
                        <span class="mat-n">{n}</span>
                    </button>
                }
            })
        }}
        <Show when=move || open.get()>
            <MaterialDialog key=key.clone() idx=idx close=close/>
        </Show>
    }
}

// ---------------------------------------------------------------------------
// Fenster
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Default)]
struct Lists {
    search: bool,
    on: Vec<NoteItem>,
    near: Vec<NoteItem>,
    /// alle Dateien des Tages (on ist bei sehr vielen gekuerzt)
    on_total: usize,
    hits: Vec<NoteItem>,
    total: usize,
}

#[component]
fn MaterialDialog(key: String, idx: usize, close: Callback<()>) -> impl IntoView {
    let ctx = ctx();
    let (y, kw) = split_key(&key).unwrap_or((2026, 1));
    let day = day_date(y, kw, idx);
    let query = RwSignal::new(String::new());
    let items = Memo::new(move |_| ctx.files.with(|f| material::items(f)));
    let summaries = RwSignal::new(SUMMARIES.with(|s| s.borrow().clone()));
    let lists = Memo::new(move |_| {
        let q = query.get();
        if material::has_words(&q) {
            let (hits, total) = items.with(|v| summaries.with(|s| material::search(v, day, &q, s, MAX_HITS)));
            Lists { search: true, hits, total, ..Default::default() }
        } else {
            let (on, near, on_total) = items.with(|v| material::day_and_near(v, day, MAX_DAY, MAX_LIST));
            Lists { on, near, on_total, ..Default::default() }
        }
    });
    let rank = move |path: &str| {
        lists.with(|l| l.on.iter().chain(&l.near).chain(&l.hits).position(|i| i.path == path).unwrap_or(usize::MAX))
    };

    // Zusammenfassungen fuer die Textnotizen dieses Tages (wenige, klein, einmal je Inhalt),
    // in der angezeigten Reihenfolge nach Uhrzeit
    {
        let todo: Vec<FileEntry> = lists.with_untracked(|l| {
            SUMMARIES.with(|s| {
                let s = s.borrow();
                l.on.iter()
                    .filter(|i| is_plain_text(&i.path) && i.size < 200_000 && !s.contains_key(&i.sha))
                    .take(MAX_SUMMARIES)
                    .map(|i| FileEntry { path: i.path.clone(), sha: i.sha.clone(), size: i.size })
                    .collect()
            })
        });
        if !todo.is_empty() {
            spawn_local(async move {
                let (got, _) = ctx.read_many(todo).await;
                SUMMARIES.with(|s| {
                    let mut s = s.borrow_mut();
                    for (e, b) in got {
                        s.insert(e.sha, material::summary_line(&String::from_utf8_lossy(&b)));
                    }
                });
                let _ = summaries.try_set(SUMMARIES.with(|s| s.borrow().clone()));
            });
        }
    }
    on_cleanup(|| QUEUE.with(|q| q.borrow_mut().clear()));

    let dialog = NodeRef::<html::Div>::new();
    let search = NodeRef::<html::Input>::new();
    // Escape schliesst; Fokus beim Oeffnen ins Suchfeld (am Handy aufs Fenster, sonst springt die Tastatur auf)
    let esc = window_event_listener(leptos::ev::keydown, move |ev| {
        if ev.key() == "Escape" {
            close.run(());
        }
    });
    on_cleanup(move || esc.remove());
    Effect::new(move |_| {
        let (Some(d), Some(s)) = (dialog.get(), search.get()) else { return };
        let touch = crate::util::window().match_media("(pointer: coarse)").ok().flatten().map(|m| m.matches()).unwrap_or(false);
        if touch {
            let _ = d.focus();
        } else {
            let _ = s.focus();
        }
    });
    // Tab bleibt im Fenster
    let trap = move |ev: web_sys::KeyboardEvent| {
        if ev.key() != "Tab" {
            return;
        }
        let Some(d) = dialog.try_get_untracked().flatten() else { return };
        let Ok(list) = d.query_selector_all("button:not([disabled]), input, select, textarea, audio[controls], [href]") else { return };
        let n = list.length();
        if n == 0 {
            return;
        }
        let (Some(first), Some(last)) = (list.item(0), list.item(n - 1)) else { return };
        let active: Option<wasm_bindgen::JsValue> = crate::util::document().active_element().map(Into::into);
        let is = |node: &web_sys::Node| active.as_ref() == Some(node.as_ref());
        let d_node: &web_sys::Node = d.as_ref();
        let target = if ev.shift_key() && (is(&first) || is(d_node)) {
            Some(last)
        } else if !ev.shift_key() && is(&last) {
            Some(first)
        } else {
            None
        };
        if let Some(t) = target.and_then(|t| wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlElement>(t).ok()) {
            ev.prevent_default();
            let _ = t.focus();
        }
    };

    let title = format!("Material für {}", material::day_title(day));
    let day_name = DAY_NAMES[idx.min(4)];
    let status = move || {
        lists.with(|l| {
            let files = |n: usize| if n == 1 { "1 Datei".to_string() } else { format!("{} Dateien", n) };
            if l.search {
                match l.total {
                    0 => "Keine Treffer".to_string(),
                    1 => "1 Treffer".to_string(),
                    n if n > l.hits.len() => format!("{} Treffer, die ersten {} angezeigt", n, l.hits.len()),
                    n => format!("{} Treffer", n),
                }
            } else if l.on_total > l.on.len() {
                // sehr voller Tag: sagen, dass es mehr gibt und wie man hinkommt
                format!("{} von {} Dateien am {} angezeigt, die übrigen findest du über die Suche (z. B. Uhrzeit „15:“)", l.on.len(), l.on_total, day_name)
            } else if l.near.is_empty() {
                format!("{} am {}", files(l.on.len()), day_name)
            } else {
                format!("{} am {} · {} an nahen Tagen", files(l.on.len()), day_name, l.near.len())
            }
        })
    };

    let k = StoredValue::new(key);
    let row = move |i: NoteItem| {
        let p = i.path.clone();
        let r = Signal::derive(move || rank(&p));
        view! { <MatRow item=i key=k.get_value() idx=idx rank=r summaries=summaries close=close/> }
    };
    let row_key = |i: &NoteItem| format!("{}|{}", i.path, i.sha);

    view! {
        <div class="modal-back mat-back" on:click=move |_| close.run(())>
            <div class="modal mat" role="dialog" aria-modal="true" aria-labelledby="mat-title" tabindex="-1" node_ref=dialog
                on:click=|ev| ev.stop_propagation() on:keydown=trap>
                <header class="mat-head">
                    <h2 id="mat-title">{title}</h2>
                    <button class="icon-btn mat-x" type="button" aria-label="Schließen" title="Schließen" on:click=move |_| close.run(())>
                        {icon(ICON_CLOSE)}
                    </button>
                </header>
                <div class="mat-search">
                    <input type="search" class="search" node_ref=search aria-label="Material durchsuchen" aria-describedby="mat-status"
                        placeholder="Suchen: Titel, Ordner, Datum, Uhrzeit" autocomplete="off"
                        prop:value=move || query.get() on:input=move |ev| query.set(event_target_value(&ev))
                        on:keydown=move |ev: web_sys::KeyboardEvent| {
                            // Escape leert erst die Suche, ein zweites schliesst das Fenster
                            if ev.key() == "Escape" && !query.with_untracked(|q| q.is_empty()) {
                                ev.prevent_default();
                                ev.stop_propagation();
                                query.set(String::new());
                            }
                        }/>
                </div>
                <div class="mat-body">
                    <Show when=move || !lists.with(|l| l.search)>
                        <h3 class="mat-sec">{material::day_title(day)}</h3>
                        <ul class="mat-list">
                            <For each=move || lists.with(|l| l.on.clone()) key=row_key children=row/>
                        </ul>
                        {move || lists.with(|l| l.on.is_empty()).then(|| view! {
                            <p class="mat-empty">"An diesem Tag liegt nichts in den Notizen."</p>
                        })}
                        <Show when=move || !lists.with(|l| l.near.is_empty())>
                            <h3 class="mat-sec">"Nahe Tage"</h3>
                            <ul class="mat-list">
                                <For each=move || lists.with(|l| l.near.clone()) key=row_key children=row/>
                            </ul>
                        </Show>
                    </Show>
                    <Show when=move || lists.with(|l| l.search)>
                        <ul class="mat-list">
                            <For each=move || lists.with(|l| l.hits.clone()) key=row_key children=row/>
                        </ul>
                        {move || lists.with(|l| l.total == 0).then(|| view! {
                            <p class="mat-empty">"Nichts gefunden. Probier ein anderes Wort, ein Datum wie „10.12.“ oder einen Ordner wie „Bilder“."</p>
                        })}
                    </Show>
                </div>
                <footer class="mat-foot">
                    <span id="mat-status" class="muted small" role="status" aria-live="polite">{status}</span>
                    <button class="btn" type="button" on:click=move |_| close.run(())>"Schließen"</button>
                </footer>
            </div>
        </div>
    }
}

// ---------------------------------------------------------------------------
// Eine Datei
// ---------------------------------------------------------------------------

#[component]
fn MatRow(
    item: NoteItem,
    key: String,
    idx: usize,
    rank: Signal<usize>,
    summaries: RwSignal<HashMap<String, String>>,
    close: Callback<()>,
) -> impl IntoView {
    let ctx = ctx();
    let (y, kw) = split_key(&key).unwrap_or((2026, 1));
    let day = day_date(y, kw, idx);
    let it = StoredValue::new(item.clone());
    let sha = item.sha.clone();
    let summary = Signal::derive(move || summaries.with(|m| m.get(&sha).filter(|s| !s.is_empty()).cloned()));
    let entry = Signal::derive(move || it.with_value(|i| material::entry_text(i, summary.get().as_deref())));

    // Anlage im Thema der Woche: schon da?
    let k = key.clone();
    let p = item.path.clone();
    let attached = Memo::new(move |_| {
        ctx.weeks.with(|m| m.get(&k).map(|s| material::has_attachment(&s.week.topic_text, &p, &s.path)).unwrap_or(false))
    });
    let k = key.clone();
    let attach = move |_| {
        let Some((wpath, topic)) = ctx.weeks.with_untracked(|m| m.get(&k).map(|s| (s.path.clone(), s.week.topic_text.clone()))) else {
            ctx.toast("error", "Die Woche ist noch nicht geladen.");
            return;
        };
        let i = it.get_value();
        if material::has_attachment(&topic, &i.path, &wpath) {
            ctx.toast("info", "Diese Datei hängt schon am Thema der Woche.");
            return;
        }
        let line = material::attachment_line(&i, &wpath, &topic);
        ctx.edit_week(&k, |w| w.topic_text = material::append_attachment(&w.topic_text, &line));
        ctx.toast("success", format!("Ans Thema der Woche angehängt: {}", material::attachment_name(&i, &topic)));
    };
    let open_note = move |_| {
        let p = it.with_value(|i| i.path.clone());
        crate::ui::notes::open_path(p.clone());
        // abgebrochen (ungespeicherte Aenderungen an einer anderen Notiz): Fenster bleibt
        if crate::ui::notes::current_path().as_deref() != Some(p.as_str()) {
            return;
        }
        close.run(());
        ctx.tab.set(Tab::Notizen);
        crate::util::window().scroll_to_with_x_and_y(0.0, 0.0);
    };

    // Vorschau links. Ein Knopf (Vorschau laden, Abspielen) bleibt beim Laden dasselbe Element
    // (aria-busy), damit der Fokus nicht verloren geht. Ist die Vorschau da und der Knopf weg,
    // geht der Fokus auf die erste Aktion der Zeile bzw. auf den Player.
    let thumb = RwSignal::new(Load::Idle);
    let audio = RwSignal::new(Load::Idle);
    let manual = RwSignal::new(false);
    let actions = NodeRef::<html::Div>::new();
    let player = NodeRef::<html::Audio>::new();
    if item.kind == Kind::Image {
        let (p, s) = (item.path.clone(), item.sha.clone());
        Effect::new(move |_| {
            if rank.get() < AUTO_THUMBS && thumb.get_untracked() == Load::Idle {
                want_thumb(ctx, p.clone(), &s, thumb, true);
            }
        });
        Effect::new(move |_| {
            if matches!(thumb.get(), Load::Ready(_)) && manual.get_untracked() {
                request_animation_frame(move || {
                    if let Some(a) = actions.try_get_untracked().flatten() {
                        focus_if_lost(a.query_selector("button").ok().flatten());
                    }
                });
            }
        });
    }
    let tid = format!("mat-t-{}", crate::util::hash_str(&item.path));
    let mid = format!("mat-m-{}", crate::util::hash_str(&item.path));
    // die Knoepfe jeder Zeile heissen gleich; ihre Beschreibung sagt, um welche Datei es geht
    let about = format!("{} {}", tid, mid);
    let preview = match item.kind {
        Kind::Image => {
            let shown = move || match thumb.get() {
                Load::Idle | Load::Failed => true,
                Load::Waiting => manual.get(),
                Load::Ready(_) => false,
            };
            let about = about.clone();
            view! {
                <Show when=shown fallback=move || view! {
                    {move || match thumb.get() {
                        Load::Ready(u) => view! {
                            <div class="mat-thumb"><img src=u alt="" decoding="async" on:error=move |_| thumb.set(Load::Failed)/></div>
                        }
                        .into_any(),
                        _ => view! { <div class="mat-thumb"><span class="mat-ph"></span></div> }.into_any(),
                    }}
                }>
                    <button class="mat-thumb" type="button" aria-describedby=about.clone()
                        aria-busy=move || (thumb.get() == Load::Waiting).to_string()
                        aria-label=move || if thumb.get() == Load::Failed { "Keine Vorschau, erneut versuchen" } else { "Vorschau laden" }
                        title=move || if thumb.get() == Load::Failed { "Keine Vorschau – erneut versuchen" } else { "Vorschau laden" }
                        on:click=move |_| {
                            manual.set(true);
                            let (p, s) = it.with_value(|i| (i.path.clone(), i.sha.clone()));
                            want_thumb(ctx, p, &s, thumb, false);
                        }>
                        {move || if thumb.get() == Load::Waiting {
                            view! { <span class="mat-ph"></span> }.into_any()
                        } else {
                            icon(ICON_IMAGE).into_any()
                        }}
                    </button>
                </Show>
            }
            .into_any()
        }
        Kind::Audio => {
            let play = move |_| {
                if audio.get_untracked() != Load::Idle {
                    return;
                }
                audio.set(Load::Waiting);
                let p = it.with_value(|i| i.path.clone());
                spawn_local(async move {
                    let url = repo_blob_url_quiet(ctx, &p).await;
                    if url.is_none() {
                        ctx.toast("error", "Die Sprachnachricht konnte nicht geladen werden.");
                    }
                    let ready = url.is_some();
                    let _ = audio.try_set(url.map(Load::Ready).unwrap_or(Load::Idle));
                    if ready {
                        request_animation_frame(move || {
                            focus_if_lost(player.try_get_untracked().flatten().map(Into::into));
                        });
                    }
                });
            };
            let about = about.clone();
            view! {
                <Show when=move || !matches!(audio.get(), Load::Ready(_))
                    fallback=|| view! { <div class="mat-thumb">{icon(ICON_MIC)}</div> }>
                    <button class="mat-thumb play" type="button" aria-label="Sprachnachricht abspielen" title="Abspielen"
                        aria-describedby=about.clone() aria-busy=move || (audio.get() == Load::Waiting).to_string() on:click=play>
                        {move || if audio.get() == Load::Waiting {
                            view! { <span class="mat-ph"></span> }.into_any()
                        } else {
                            icon(ICON_PLAY).into_any()
                        }}
                    </button>
                </Show>
            }
            .into_any()
        }
        Kind::Text => view! { <div class="mat-thumb">{icon(ICON_TEXT)}</div> }.into_any(),
        _ => view! { <div class="mat-thumb">{icon(ICON_FILE)}</div> }.into_any(),
    };

    let meta = {
        let w = material::when(&item, day);
        let f = folder_label(&item.top);
        if w.is_empty() {
            f
        } else {
            format!("{} · {}", w, f)
        }
    };
    let when_title = format!("Eintrag am {} anlegen", material::day_title(day));

    view! {
        <li class="mat-row">
            {preview}
            <div class="mat-main">
                <div class="mat-title" id=tid>{item.title.clone()}</div>
                <div class="mat-meta" id=mid>{meta}</div>
                {move || summary.get().map(|s| view! { <div class="mat-sum">{s}</div> })}
                {move || match audio.get() {
                    Load::Ready(u) => Some(view! { <audio class="mat-audio" controls=true autoplay=true src=u node_ref=player></audio> }),
                    _ => None,
                }}
                <div class="mat-actions" node_ref=actions>
                    <span class="mat-entry" title=when_title>
                        <ToReport text=entry label="Als Eintrag" target=(y, kw, idx) describedby=about.clone()/>
                    </span>
                    <button class="btn small" type="button" on:click=attach aria-disabled=move || attached.get().to_string()
                        aria-describedby=about.clone()
                        title=move || if attached.get() { "Hängt schon am Thema der Woche" } else { "Als Link an das Thema der Woche hängen" }>
                        {move || if attached.get() { "Angehängt" } else { "Ans Thema" }}
                    </button>
                    <button class="btn small" type="button" on:click=open_note title="In den Notizen öffnen" aria-describedby=about>"Öffnen"</button>
                </div>
            </div>
        </li>
    }
}
