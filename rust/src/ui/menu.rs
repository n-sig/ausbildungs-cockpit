//! Menue hinter einem „…“-Knopf (ARIA menu/menuitem). Oeffnet unter dem Knopf, rechtsbuendig, bei
//! wenig Platz darueber. Tastatur: Pfeile, Pos1/Ende, Esc (Fokus zurueck auf den Knopf), Tab schliesst.
//! Ein Klick ausserhalb schliesst. Die Punkte werden erst beim Oeffnen gebaut.

use super::icons::Icon;
use leptos::html;
use leptos::prelude::*;
use std::cell::Cell;
use wasm_bindgen::JsCast;

#[derive(Clone)]
pub struct Item {
    pub label: String,
    /// Symbol vor dem Text ("" = keins)
    pub icon: &'static str,
    pub danger: bool,
    /// Ueberschrift einer Gruppe, die mit diesem Punkt beginnt
    pub group: Option<String>,
    /// Vorlesetext, wenn der sichtbare Text allein nicht reicht (z. B. „Auf Dienstag verschieben“)
    pub aria: Option<String>,
    pub act: Callback<()>,
}

impl Item {
    pub fn new(label: impl Into<String>, icon: &'static str, act: impl Fn() + Send + Sync + 'static) -> Item {
        Item { label: label.into(), icon, danger: false, group: None, aria: None, act: Callback::new(move |_: ()| act()) }
    }
    pub fn danger(mut self) -> Item {
        self.danger = true;
        self
    }
    pub fn group(mut self, title: impl Into<String>) -> Item {
        self.group = Some(title.into());
        self
    }
    pub fn aria(mut self, text: impl Into<String>) -> Item {
        self.aria = Some(text.into());
        self
    }
}

thread_local! {
    static SEQ: Cell<u32> = const { Cell::new(0) };
}

#[component]
pub fn MoreMenu(
    /// Name des Knopfs fuer Screenreader, z. B. „Mehr zu: Tickets bearbeitet“
    #[prop(into)]
    label: String,
    /// baut die Punkte beim Oeffnen
    items: Callback<(), Vec<Item>>,
    /// zusaetzliche Klasse fuer den Knopf
    #[prop(optional, into)]
    class: String,
    /// sichtbarer Text neben dem Symbol (sonst nur „…“)
    #[prop(optional, into)]
    text: Option<String>,
    /// Symbol im Knopf (sonst „…“)
    #[prop(optional)]
    icon: Option<&'static str>,
) -> impl IntoView {
    let id = SEQ.with(|s| {
        s.set(s.get() + 1);
        format!("menu-{}", s.get())
    });
    let open = RwSignal::new(false);
    let up = RwSignal::new(false);
    let list = RwSignal::new(Vec::<Item>::new());
    let btn = NodeRef::<html::Button>::new();
    let menu = NodeRef::<html::Div>::new();
    let wrap = NodeRef::<html::Span>::new();
    let outside = StoredValue::new_local(None::<WindowListenerHandle>);

    let stop_outside = move || {
        if let Some(h) = outside.try_update_value(|o| o.take()).flatten() {
            h.remove();
        }
    };
    // Alle Zugriffe hier mit try_: Beim Wochenwechsel wird das Menue entsorgt, bevor sein Knopf
    // aus dem DOM faellt; das focusout danach (oder ein spaeter Rueckruf) faende sonst ein
    // entsorgtes Signal vor und braeche die App mit einer Panik ab.
    let close = move |refocus: bool| {
        open.set(false);
        stop_outside();
        if refocus {
            if let Some(b) = btn.try_get_untracked().flatten() {
                let _ = b.focus();
            }
        }
    };
    let items_of = move || -> Vec<web_sys::HtmlElement> {
        let Some(m) = menu.try_get_untracked().flatten() else { return vec![] };
        let Ok(l) = m.query_selector_all("[role=menuitem]") else { return vec![] };
        (0..l.length()).filter_map(|i| l.item(i)).filter_map(|n| n.dyn_into::<web_sys::HtmlElement>().ok()).collect()
    };
    let show = move || {
        list.set(items.run(()));
        up.set(false);
        open.set(true);
        // Klick irgendwo anders schliesst (nach diesem Klick einrichten)
        let h = window_event_listener(leptos::ev::pointerdown, move |ev| {
            let inside = ev
                .target()
                .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                .zip(wrap.try_get_untracked().flatten())
                .map(|(n, w)| w.contains(Some(&n)))
                .unwrap_or(false);
            if !inside {
                close(false);
            }
        });
        stop_outside();
        outside.set_value(Some(h));
        request_animation_frame(move || {
            // zu wenig Platz unter dem Knopf: darueber oeffnen
            if let Some(m) = menu.try_get_untracked().flatten() {
                let r = m.get_bounding_client_rect();
                let vh = crate::util::window().inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(800.0);
                if r.bottom() > vh - 8.0 && r.top() - r.height() > 64.0 {
                    up.set(true);
                }
            }
            if let Some(first) = items_of().into_iter().next() {
                let _ = first.focus();
            }
        });
    };
    on_cleanup(move || stop_outside());

    let on_key = move |ev: web_sys::KeyboardEvent| {
        let k = ev.key();
        let all = items_of();
        if all.is_empty() {
            return;
        }
        let active = crate::util::document().active_element();
        let cur = all.iter().position(|e| active.as_ref().map(|a| a.is_same_node(Some(e.as_ref()))).unwrap_or(false));
        let n = all.len();
        let next = match k.as_str() {
            "ArrowDown" => Some(cur.map(|c| (c + 1) % n).unwrap_or(0)),
            "ArrowUp" => Some(cur.map(|c| (c + n - 1) % n).unwrap_or(n - 1)),
            "Home" => Some(0),
            "End" => Some(n - 1),
            "Escape" => {
                ev.prevent_default();
                ev.stop_propagation();
                close(true);
                return;
            }
            "Tab" => {
                close(false);
                return;
            }
            _ => None,
        };
        if let Some(i) = next {
            ev.prevent_default();
            let _ = all[i].focus();
        }
    };
    // Fokus verlaesst das Menue (Tab, Klick woanders): schliessen. Kommt auch, wenn der Knopf
    // mit der ganzen Woche verschwindet (←/→); dann ist das Menue schon entsorgt.
    let on_focusout = move |ev: web_sys::FocusEvent| {
        if !open.try_get_untracked().unwrap_or(false) {
            return;
        }
        let to = ev.related_target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
        let inside = to.zip(wrap.try_get_untracked().flatten()).map(|(n, w)| w.contains(Some(&n))).unwrap_or(false);
        if !inside {
            close(false);
        }
    };

    let id2 = id.clone();
    view! {
        <span class="more-wrap" node_ref=wrap on:focusout=on_focusout>
            <button type="button" class=format!("more-btn {}", class) node_ref=btn aria-haspopup="menu"
                aria-expanded=move || open.get().to_string() aria-controls=id.clone() aria-label=label.clone() title=label
                on:click=move |_| if open.get_untracked() { close(true) } else { show() }>
                <Icon name=icon.unwrap_or("more-horizontal")/>
                {text.map(|t| view! { <span>{t}</span> })}
            </button>
            <Show when=move || open.get()>
                <div class="menu" class:up=move || up.get() role="menu" id=id2.clone() node_ref=menu on:keydown=on_key>
                    {move || list.get().into_iter().map(|it| {
                        let act = it.act;
                        view! {
                            {it.group.clone().map(|g| view! { <div class="menu-h" role="presentation">{g}</div> })}
                            <button type="button" role="menuitem" tabindex="-1" class="menu-item" class:danger=it.danger
                                aria-label=it.aria.clone()
                                on:click=move |_| { close(true); act.run(()); }>
                                {(!it.icon.is_empty()).then(|| view! { <Icon name=it.icon/> })}
                                <span>{it.label.clone()}</span>
                            </button>
                        }
                    }).collect_view()}
                </div>
            </Show>
        </span>
    }
}
