//! Oberflaeche (Leptos). Drei flache Bereiche: Berichtsheft, Notizen, Lernen.

pub mod attach;
pub mod icons;
pub mod import;
pub mod learn;
pub mod material;
pub mod menu;
pub mod modal;
pub mod notes;
pub mod settings;
pub mod setup;
pub mod suggest;
pub mod week;
pub mod widgets;

use crate::state::*;
use leptos::prelude::*;
use leptos::task::spawn_local;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

pub fn apply_theme() {
    let t = crate::util::ls_get(THEME_KEY).unwrap_or_else(|| "auto".into());
    if let Some(el) = crate::util::document().document_element() {
        let _ = el.set_attribute("data-theme", &t);
    }
}

#[component]
pub fn App() -> impl IntoView {
    let ctx = Ctx::new();
    provide_context(ctx);
    apply_theme();
    ctx.boot();
    install_global_handlers(ctx);

    view! {
        {move || match ctx.phase.get() {
            Phase::Boot => view! {
                <div class="boot"><div class="spinner"></div><p>"Cockpit startet …"</p></div>
            }.into_any(),
            Phase::Setup(msg) => view! { <setup::Setup msg=msg/> }.into_any(),
            Phase::Offline => view! { <OfflineScreen/> }.into_any(),
            Phase::Ready => view! { <Shell/> }.into_any(),
        }}
        <Toasts/>
    }
}

/// Start ohne Verbindung: alle 15 Sekunden und beim Wieder-online neu versuchen.
#[component]
fn OfflineScreen() -> impl IntoView {
    let ctx = use_context::<Ctx>().expect("ctx");
    let handle = set_interval_with_handle(move || ctx.retry_connect(), std::time::Duration::from_secs(15)).ok();
    on_cleanup(move || {
        if let Some(h) = handle {
            h.clear();
        }
    });
    view! {
        <div class="setup">
            <div class="card setup-card">
                <h1>"Keine Verbindung zu GitHub"</h1>
                <p>"Prüfe die Internetverbindung. Das Cockpit versucht es alle paar Sekunden von selbst."</p>
                <p class="muted small">"Einträge, die noch nicht hochgeladen waren, sind in diesem Browser gespeichert und gehen nicht verloren."</p>
                <div class="row">
                    <button class="btn primary" on:click=move |_| ctx.retry_connect()>"Nochmal versuchen"</button>
                    <button class="btn" on:click=move |_| ctx.phase.set(Phase::Setup(String::new()))>"Repository oder Token ändern"</button>
                </div>
            </div>
        </div>
    }
}

/// Zurueck ins Fenster: neue Staende anderer Geraete holen. Strg+V: Bild hochladen.
fn install_global_handlers(ctx: Ctx) {
    let last = std::rc::Rc::new(std::cell::Cell::new(crate::util::now_ms()));
    let vis = Closure::<dyn FnMut()>::new(move || {
        let doc = crate::util::document();
        if doc.visibility_state() == web_sys::VisibilityState::Visible
            && ctx.phase.get_untracked() == Phase::Ready
            && crate::util::now_ms() - last.get() > 60_000.0
        {
            last.set(crate::util::now_ms());
            spawn_local(async move { ctx.refresh().await });
        }
    });
    let _ = crate::util::document().add_event_listener_with_callback("visibilitychange", vis.as_ref().unchecked_ref());
    vis.forget();

    let online = Closure::<dyn FnMut()>::new(move || match ctx.phase.get_untracked() {
        Phase::Ready => ctx.schedule_save(500),
        Phase::Offline => ctx.retry_connect(),
        _ => {}
    });
    let _ = crate::util::window().add_event_listener_with_callback("online", online.as_ref().unchecked_ref());
    online.forget();

    // Vor dem Schliessen warnen, solange etwas nicht hochgeladen ist
    let before = Closure::<dyn FnMut(web_sys::Event)>::new(move |ev: web_sys::Event| {
        let dirty = ctx.weeks.with_untracked(|m| m.values().any(|s| s.dirty)) || ctx.shared_dirty.get_untracked() || notes::has_unsaved();
        if dirty && !ctx.demo.get_untracked() {
            ev.prevent_default();
            let _ = js_sys::Reflect::set(&ev, &JsValue::from_str("returnValue"), &JsValue::from_str(""));
        }
    });
    let _ = crate::util::window().add_event_listener_with_callback("beforeunload", before.as_ref().unchecked_ref());
    before.forget();

    let paste = Closure::<dyn FnMut(web_sys::ClipboardEvent)>::new(move |ev: web_sys::ClipboardEvent| {
        if ctx.phase.get_untracked() != Phase::Ready {
            return;
        }
        // Offenes Fenster (Import, Einstellungen, Material): das entscheidet selbst
        if crate::util::document().query_selector("dialog[open]").ok().flatten().is_some() {
            return;
        }
        // schon erledigt (Thema der Woche haengt Bilder an)
        if ev.default_prevented() {
            return;
        }
        // In Eingabefeldern und im Thema der Woche entscheidet das Feld selbst (Notiz-Editor)
        if let Some(t) = ev.target() {
            if let Ok(el) = t.dyn_into::<web_sys::Element>() {
                let tag = el.tag_name().to_lowercase();
                if tag == "input" || tag == "textarea" || el.closest(".topic").ok().flatten().is_some() {
                    return;
                }
            }
        }
        if let Some(file) = widgets::clipboard_image(&ev) {
            ev.prevent_default();
            spawn_local(async move {
                if let Some(path) = notes::upload_file(ctx, file, "04_Assets_Screenshots", Some("screenshot")).await {
                    ctx.toast("success", "Screenshot hochgeladen (Notizen → Bilder).");
                    notes::open_path(path);
                    ctx.tab.set(Tab::Notizen);
                }
            });
        }
    });
    let _ = crate::util::document().add_event_listener_with_callback("paste", paste.as_ref().unchecked_ref());
    paste.forget();

    // Gezogene Dateien, die kein Bereich angenommen hat (Themenkarte, Notizen, Import): abfangen,
    // sonst oeffnet der Browser die Datei und das Cockpit ist weg. Auf der Berichtsheft-Seite
    // zeigt die Themenkarte beim Ziehen, wohin; beim Loslassen daneben kommt ein Hinweis.
    let dragover = Closure::<dyn FnMut(web_sys::DragEvent)>::new(move |ev: web_sys::DragEvent| {
        if !attach::has_files(&ev) || ev.default_prevented() {
            return;
        }
        ev.prevent_default();
        let ready = ctx.phase.get_untracked() == Phase::Ready;
        let dialog = crate::util::document().query_selector("dialog[open]").ok().flatten().is_some();
        if ready && !dialog && ctx.tab.get_untracked() == Tab::Woche {
            attach::page_drag_tick();
        }
    });
    let _ = crate::util::window().add_event_listener_with_callback("dragover", dragover.as_ref().unchecked_ref());
    dragover.forget();
    let drop = Closure::<dyn FnMut(web_sys::DragEvent)>::new(move |ev: web_sys::DragEvent| {
        if !attach::has_files(&ev) || ev.default_prevented() {
            return;
        }
        ev.prevent_default();
        attach::page_drag_end();
        // offenes Fenster (Import nimmt die Datei selbst): nichts weiter
        if ctx.phase.get_untracked() != Phase::Ready || crate::util::document().query_selector("dialog[open]").ok().flatten().is_some() {
            return;
        }
        match ctx.tab.get_untracked() {
            Tab::Woche => {
                ctx.toast("info", "Zum Anhängen die Datei auf „Thema der Woche“ ziehen.");
                if let Some(t) = crate::util::document().get_element_by_id("topic") {
                    t.scroll_into_view();
                }
            }
            Tab::Notizen => ctx.toast("info", "Zum Hochladen die Datei auf die Liste der Notizen ziehen."),
            Tab::Lernen => ctx.toast("info", "Dateien kannst du unter Notizen oder im Thema der Woche ablegen."),
        }
    });
    let _ = crate::util::window().add_event_listener_with_callback("drop", drop.as_ref().unchecked_ref());
    drop.forget();

    // Strg+Z ausserhalb von Feldern: letzte Aktion mit „Rückgängig“-Meldung zuruecknehmen
    let undo = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |ev: web_sys::KeyboardEvent| {
        if ctx.phase.get_untracked() != Phase::Ready || ev.default_prevented() || ev.alt_key() || ev.shift_key() {
            return;
        }
        if !(ev.ctrl_key() || ev.meta_key()) || ev.key().to_lowercase() != "z" || in_field(&ev) {
            return;
        }
        // offenes Fenster: die Seite dahinter ist inert, dort wird nichts zurueckgenommen
        if ctx.modals.get_untracked() > 0 {
            return;
        }
        if ctx.undo_last() {
            ev.prevent_default();
        }
    });
    let _ = crate::util::window().add_event_listener_with_callback("keydown", undo.as_ref().unchecked_ref());
    undo.forget();
}

/// Tastendruck in einem Eingabefeld (dort gelten die Tasten dem Feld)
pub fn in_field(ev: &web_sys::KeyboardEvent) -> bool {
    let Some(el) = ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) else { return false };
    let tag = el.tag_name().to_lowercase();
    matches!(tag.as_str(), "input" | "textarea" | "select" | "audio" | "video")
        || el.closest("[contenteditable=\"true\"], [contenteditable=\"\"]").ok().flatten().is_some()
}

/// Taste gehoert zu einer laufenden Eingabe (IME, z. B. Japanisch): Enter bestaetigt dann nur die
/// Zeichen. Safari meldet dieses Enter nach compositionend ohne isComposing, aber mit keyCode 229.
pub fn composing(ev: &web_sys::KeyboardEvent) -> bool {
    ev.is_composing() || ev.key_code() == 229
}

#[component]
fn Shell() -> impl IntoView {
    let ctx = ctx();
    let tab_btn = move |tab: Tab, label: &'static str, icon: &'static str| {
        view! {
            <button
                type="button"
                class="tab"
                class:active=move || ctx.tab.get() == tab
                aria-current=move || (ctx.tab.get() == tab).then_some("page")
                on:click=move |_| ctx.tab.set(tab)
            >
                <icons::Icon name=icon/>
                <span class="tab-label">{label}</span>
            </button>
        }
    };
    view! {
        <header class="top">
            <div class="brand">
                <icons::Logo/>
                <span class="brand-name">"Ausbildungs-Cockpit"</span>
            </div>
            <nav class="tabs" aria-label="Bereiche">
                {tab_btn(Tab::Woche, "Berichtsheft", "book")}
                {tab_btn(Tab::Notizen, "Notizen", "note")}
                {tab_btn(Tab::Lernen, "Lernen", "cap")}
            </nav>
            <div class="top-right">
                <SyncBadge/>
                {move || ctx.update_tag.get().map(|t| view! {
                    <button class="btn small accent" on:click=move |_| ctx.settings_open.set(true)>
                        "Update " {t.trim_start_matches('v').to_string()}
                    </button>
                })}
                <button type="button" class="icon-btn top-gear" title="Einstellungen" aria-label="Einstellungen" on:click=move |_| ctx.settings_open.set(true)>
                    <icons::Icon name="settings"/>
                </button>
            </div>
        </header>
        <Show when=move || ctx.demo.get()>
            <div class="demo-bar">
                "Demo: Alles bleibt nur in deinem Browser. Eigenes Cockpit? "
                <a href="https://github.com/n-sig/ausbildungs-cockpit#readme" target="_blank" rel="noopener">"So richtest du es ein"</a>
                " · "
                <button class="linklike" on:click=move |_| { ctx.start_demo(true); ctx.toast("info", "Demo zurückgesetzt."); }>"Demo zurücksetzen"</button>
            </div>
        </Show>
        <main class="main">
            <div class="view" style:display=move || if ctx.tab.get() == Tab::Woche { "" } else { "none" }>
                <week::WeekView/>
            </div>
            <div class="view" style:display=move || if ctx.tab.get() == Tab::Notizen { "" } else { "none" }>
                <notes::NotesView/>
            </div>
            <div class="view" style:display=move || if ctx.tab.get() == Tab::Lernen { "" } else { "none" }>
                <learn::LearnView/>
            </div>
        </main>
        <footer class="foot">
            "Ausbildungs-Cockpit " {APP_VERSION} " · "
            <span class="muted">{move || ctx.repo.get()}</span>
        </footer>
        // Ausbildungsnachweis fuer den Druck: aus jedem Bereich (Strg+P in Notizen druckt ihn auch)
        <div class="print-root">
            <week::PrintSheet/>
        </div>
        <Show when=move || ctx.settings_open.get()>
            <settings::Settings/>
        </Show>
    }
}

#[component]
fn SyncBadge() -> impl IntoView {
    let ctx = ctx();
    let retry = move |_| {
        ctx.schedule_save(10);
        spawn_local(async move { ctx.refresh().await });
    };
    view! {
        {move || {
            let (cls, txt, title) = match ctx.sync.get() {
                SyncState::Ok => ("sync ok", "Gespeichert".to_string(), "Alles liegt in deinem GitHub-Repository.".to_string()),
                SyncState::Saving => ("sync busy", "Speichert …".to_string(), String::new()),
                SyncState::Pending => ("sync busy", "Ungespeichert …".to_string(), "Wird gleich hochgeladen.".to_string()),
                SyncState::Offline => ("sync warn", "Offline – wird nachgeholt".to_string(), "Deine Änderungen sind im Browser gesichert und werden hochgeladen, sobald GitHub erreichbar ist.".to_string()),
                SyncState::Error(e) => ("sync err", "Nicht gespeichert".to_string(), e),
            };
            let demo = ctx.demo.get();
            let txt = if demo { "Demo – nur im Browser".to_string() } else { txt };
            // die Demo schreibt nie nach GitHub, auch wenn der Zustand „gespeichert“ ist
            let title = if demo && cls != "sync err" { "Nur in diesem Browser gespeichert. Nichts geht an GitHub.".to_string() } else { title };
            // Punkt in der Zustandsfarbe, daneben der Zustand als Text (schmal nur fuer Screenreader)
            view! {
                <button type="button" class=cls title=title on:click=retry>
                    <span class="sync-dot" aria-hidden="true"></span>
                    <span class="sync-text">{txt}</span>
                </button>
            }
        }}
    }
}

#[component]
fn Toasts() -> impl IntoView {
    let ctx = ctx();
    view! {
        // bei offenem Fenster stehen die Meldungen dort (ui::modal); hier waeren sie verdeckt
        <div class="toasts" role="status" aria-live="polite">
            <For
                each=move || if ctx.modals.get() == 0 { ctx.toasts.get() } else { vec![] }
                key=|t| t.id
                children=move |t| view! { <ToastItem t=t/> }
            />
        </div>
    }
}

/// Eine Meldung. Klick schliesst sie; „Rückgängig“ nimmt die Aktion dahinter zurueck.
#[component]
pub fn ToastItem(t: Toast) -> impl IntoView {
    let ctx = ctx();
    let id = t.id;
    let close = move |ev: web_sys::MouseEvent| {
        // Klick auf „Rückgängig“ erledigt das selbst
        let on_button = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .and_then(|e| e.closest("button").ok().flatten())
            .is_some();
        if !on_button {
            ctx.dismiss_toast(id);
        }
    };
    view! {
        <div class=format!("toast {}", t.kind) class:has-act=t.undo on:click=close>
            <span class="toast-text">{t.text.clone()}</span>
            {t.undo.then(|| view! {
                <button type="button" class="toast-act" title="Rückgängig (Strg+Z)" on:click=move |_| { ctx.run_undo(id); }>
                    <icons::Icon name="undo"/>
                    "Rückgängig"
                </button>
            })}
        </div>
    }
}
