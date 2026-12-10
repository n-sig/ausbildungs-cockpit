//! Baustein fuer Fenster: natives `<dialog>` mit `showModal()`. Der Browser legt es in die oberste
//! Ebene, macht die Seite dahinter inert und schliesst mit Esc. Dazu kommen hier: Klick auf den
//! Hintergrund schliesst (nur wenn Druecken und Loslassen dort lagen), Tab bleibt im Fenster, der
//! Fokus geht beim Schliessen an den Ausloeser zurueck, und Meldungen erscheinen im Fenster.
//!
//! Aufbau der Kinder: `<header class="dlg-head">`, `<div class="dlg-body">` (scrollt allein) und
//! optional `<footer class="dlg-foot">`. Kopf und Fuss stehen fest.
//!
//! Der Aufrufer zeigt das Fenster mit `<Show>` und nimmt es in `on_close` wieder weg.

use crate::state::*;
use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

const ICON_CLOSE: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" focusable="false"><path d="M6 6l12 12M18 6L6 18"/></svg>"#;

#[component]
pub fn Modal(
    /// Klasse fuer Groesse und Inhalt ("imp", "mat", "set")
    #[prop(into)]
    class: String,
    /// id der Ueberschrift im Kopf
    #[prop(into)]
    labelledby: String,
    /// Esc, Klick auf den Hintergrund, Kreuz: der Aufrufer nimmt das Fenster weg
    on_close: Callback<()>,
    /// Fokus beim Oeffnen auf das Fenster selbst. Sonst bekommt ihn das Element mit `autofocus`
    /// (ohne: das erste bedienbare Element).
    #[prop(optional)]
    focus_self: bool,
    #[prop(optional)]
    node_ref: NodeRef<html::Dialog>,
    children: Children,
) -> impl IntoView {
    let ctx = ctx();
    // der Ausloeser (Knopf), solange er noch den Fokus hat
    let opener = StoredValue::new_local(crate::util::document().active_element().and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()));
    let shown = StoredValue::new_local(None::<web_sys::HtmlDialogElement>);
    let cancel = StoredValue::new_local(None::<Closure<dyn FnMut(web_sys::Event)>>);
    ctx.modals.update(|n| *n += 1);

    Effect::new(move |_| {
        let Some(d) = node_ref.get() else { return };
        if shown.with_value(|s| s.is_some()) {
            return;
        }
        // Esc (cancel): selbst schliessen, damit der Zustand stimmt. Bricht Chrome den cancel ab
        // (mehrmals Esc ohne Klick dazwischen), kommt nur close – das faengt on:close ab.
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |ev: web_sys::Event| {
            ev.prevent_default();
            let _ = on_close.try_run(());
        });
        let _ = d.add_event_listener_with_callback("cancel", cb.as_ref().unchecked_ref());
        cancel.set_value(Some(cb));
        if !d.open() {
            let _ = d.show_modal();
        }
        if focus_self {
            let _ = d.focus();
        }
        shown.set_value(Some(d));
    });
    on_cleanup(move || {
        ctx.modals.update(|n| *n = n.saturating_sub(1));
        if let Some(d) = shown.try_with_value(|s| s.clone()).flatten() {
            if let Some(cb) = cancel.try_with_value(|c| c.as_ref().map(|c| c.as_ref().clone())).flatten() {
                let _ = d.remove_event_listener_with_callback("cancel", cb.unchecked_ref());
            }
            // erst schliessen: solange das Fenster offen ist, ist der Ausloeser inert
            if d.open() {
                d.close();
            }
        }
        // Fokus zurueck auf den Ausloeser, wenn es ihn noch gibt
        if let Some(o) = opener.try_with_value(|o| o.clone()).flatten() {
            if o.is_connected() {
                let _ = o.focus();
            }
        }
    });

    // Klick auf den Hintergrund: Druecken und Loslassen ausserhalb des Fensters (wer im Textfeld
    // markiert und draussen loslaesst, schliesst nichts)
    let down_outside = StoredValue::new(false);
    let outside = move |ev: &web_sys::MouseEvent| {
        let Some(d) = node_ref.try_get_untracked().flatten() else { return false };
        let r = d.get_bounding_client_rect();
        let (x, y) = (ev.client_x() as f64, ev.client_y() as f64);
        x < r.left() || x > r.right() || y < r.top() || y > r.bottom()
    };
    let on_down = move |ev: web_sys::PointerEvent| {
        down_outside.try_set_value(outside(&ev));
    };
    let on_click = move |ev: web_sys::MouseEvent| {
        // Klicks mit der Tastatur (Enter auf einem Knopf) haben keine Koordinaten
        if ev.detail() > 0 && down_outside.try_get_value().unwrap_or(false) && outside(&ev) {
            let _ = on_close.try_run(());
        }
        down_outside.try_set_value(false);
    };

    // Tab bleibt im Fenster (ohne den Umweg ueber die Adressleiste)
    let trap = move |ev: web_sys::KeyboardEvent| {
        if ev.key() != "Tab" || ev.default_prevented() {
            return;
        }
        let Some(d) = node_ref.try_get_untracked().flatten() else { return };
        let all = focusables(&d);
        let (Some(first), Some(last)) = (all.first(), all.last()) else { return };
        let active = crate::util::document().active_element();
        let is = |e: &web_sys::HtmlElement| active.as_ref().map(|a| a.is_same_node(Some(e.as_ref()))).unwrap_or(false);
        let on_dialog = active.as_ref().map(|a| a.is_same_node(Some(d.as_ref()))).unwrap_or(true);
        let target = if ev.shift_key() && (is(first) || on_dialog) {
            Some(last)
        } else if !ev.shift_key() && (is(last) || on_dialog && all.len() == 1) {
            Some(first)
        } else {
            None
        };
        if let Some(t) = target {
            ev.prevent_default();
            let _ = t.focus();
        }
    };

    view! {
        <dialog class=format!("dlg {}", class) node_ref=node_ref aria-labelledby=labelledby tabindex="-1"
            on:close=move |_| { let _ = on_close.try_run(()); }
            on:pointerdown=on_down on:click=on_click on:keydown=trap>
            {children()}
            <ModalToasts/>
        </dialog>
    }
}

/// Kopf eines Fensters: Titel, optional eine Zeile darunter, rechts das Kreuz
#[component]
pub fn ModalHead(
    #[prop(into)] id: String,
    #[prop(into)] title: String,
    #[prop(optional, into)] sub: Option<Signal<String>>,
    on_close: Callback<()>,
    #[prop(optional)] children: Option<Children>,
) -> impl IntoView {
    view! {
        <header class="dlg-head">
            <div class="dlg-title">
                <h2 id=id>{title}</h2>
                {sub.map(|s| view! { <p class="dlg-sub">{move || s.get()}</p> })}
            </div>
            <button class="icon-btn dlg-x" type="button" aria-label="Schließen" title="Schließen (Esc)" on:click=move |_| on_close.run(())>
                <span class="ico" aria-hidden="true" inner_html=ICON_CLOSE></span>
            </button>
            {children.map(|c| view! { <div class="dlg-head-more">{c()}</div> })}
        </header>
    }
}

/// Bedienbare, sichtbare Elemente im Fenster in Tab-Reihenfolge (ohne positive tabindex-Werte)
fn focusables(d: &web_sys::HtmlDialogElement) -> Vec<web_sys::HtmlElement> {
    let sel = "button:not([disabled]), input:not([disabled]):not([type=hidden]), select:not([disabled]), textarea:not([disabled]), \
               summary, audio[controls], [href], [tabindex]:not([tabindex='-1'])";
    let Ok(list) = d.query_selector_all(sel) else { return vec![] };
    (0..list.length())
        .filter_map(|i| list.item(i))
        .filter_map(|n| n.dyn_into::<web_sys::HtmlElement>().ok())
        // ausgeblendet (display:none, in einem geschlossenen details) zaehlt nicht
        .filter(|e| e.offset_width() > 0 || e.offset_height() > 0)
        .collect()
}

/// Meldungen im Fenster: Die Seite dahinter ist inert, dort waeren sie verdeckt und fuer
/// Screenreader stumm. Sie stehen ueber dem Fuss, damit sie keine Knoepfe verdecken.
#[component]
fn ModalToasts() -> impl IntoView {
    let ctx = ctx();
    view! {
        <div class="toasts dlg-toasts" role="status" aria-live="polite">
            <For
                each=move || ctx.toasts.get()
                key=|t| t.id
                children=move |t| {
                    let id = t.id;
                    view! {
                        <div class=format!("toast {}", t.kind) on:click=move |_| ctx.toasts.update(|v| v.retain(|x| x.id != id))>
                            {t.text.clone()}
                        </div>
                    }
                }
            />
        </div>
    }
}
