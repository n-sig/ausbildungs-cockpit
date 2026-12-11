//! Berichtsheft als Wochenblatt: Kopf mit Navigation und Wochenbalken, Jahresleiste, eine Flaeche
//! mit fuenf Tageszeilen (Tagesspalte | Eintraege) und das Thema der Woche. Speichert von selbst.
//! Die Stundenspalte ist an allen Tagen gleich breit und fluchtet von Montag bis Freitag.

use super::icons::Icon;
use super::menu::{Item, MoreMenu};
use crate::state::*;
use crate::util::*;
use crate::week::*;
use chrono::Datelike;
use leptos::html;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

fn sel_key(ctx: Ctx) -> String {
    let (y, k) = ctx.sel.get();
    week_key(y, k)
}

/// Zum Tag scrollen (Wochenbalken, Pruefliste)
pub(crate) fn scroll_to_day(idx: usize) {
    if let Some(el) = crate::util::document().get_element_by_id(&format!("day-{}", idx)) {
        el.scroll_into_view();
    }
}

#[component]
pub fn WeekView() -> impl IntoView {
    let ctx = ctx();
    let key = Memo::new(move |_| sel_key(ctx));
    let week = Memo::new(move |_| ctx.weeks.with(|m| m.get(&key.get()).filter(|s| s.loaded || s.dirty).map(|s| s.week.clone())));

    let go = move |delta: i32| {
        let (y, k) = ctx.sel.get_untracked();
        let (ny, nk) = if delta < 0 { prev_week(y, k) } else { next_week(y, k) };
        ctx.select_week(ny, nk);
    };
    let today = move |_| {
        let (y, k) = iso_today_key();
        ctx.select_week(y, k);
    };
    let is_current = move || ctx.sel.get() == iso_today_key();
    // Import aus Copilot: Text bleibt erhalten, wenn man das Fenster schliesst
    let imp_open = RwSignal::new(false);
    let imp_text = RwSignal::new(String::new());

    // Ohne field-sizing (Safari, aeltere Firefox) messen die mitwachsenden Felder sonst nur
    // beim Tippen: nach Groessenaenderung (Fenster, Handy drehen) und beim Zurueckkommen aus
    // Notizen oder Lernen (versteckt laesst sich nichts messen) neu messen
    let remeasure = || request_animation_frame(|| super::widgets::autosize_all("textarea.e-text-in, textarea.topic-text, textarea.add-text, textarea.topic-title"));
    let resize = window_event_listener(leptos::ev::resize, move |_| remeasure());
    on_cleanup(move || resize.remove());
    Effect::new(move |_| {
        if ctx.tab.get() == Tab::Woche {
            remeasure();
        }
    });

    // ← und → wechseln die Woche, solange kein Feld, Menue oder Fenster die Tasten braucht und
    // keine Bearbeiten-Karte den Fokus hat (auch nicht auf ihren Knoepfen).
    // (Kein Alt+←: das ist im Edge-App-Fenster „Zurueck“.)
    let keys = window_event_listener(leptos::ev::keydown, move |ev| {
        if ev.default_prevented() || ev.alt_key() || ev.ctrl_key() || ev.meta_key() || ev.shift_key() || ev.is_composing() {
            return;
        }
        let delta = match ev.key().as_str() {
            "ArrowLeft" => -1,
            "ArrowRight" => 1,
            _ => return,
        };
        if ctx.phase.get_untracked() != Phase::Ready || ctx.tab.get_untracked() != Tab::Woche || ctx.modals.get_untracked() > 0 {
            return;
        }
        if super::in_field(&ev) {
            return;
        }
        let busy = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
            .and_then(|e| e.closest(".strip-cells, .e-card, [role=menu], [role=listbox], [role=dialog], dialog").ok().flatten())
            .is_some();
        if busy {
            return;
        }
        // offene Pruefliste „Noch offen“: ihr Befund gehoert zu dieser Woche
        if crate::util::document().query_selector(".done-pop").ok().flatten().is_some() {
            return;
        }
        ev.prevent_default();
        go(delta);
    });
    on_cleanup(move || keys.remove());

    let info = move || {
        let (y, k) = ctx.sel.get();
        let start = ctx.shared.with(|s| s.start_date());
        let ty = training_year(start, y, k);
        if ty == 0 {
            "vor Ausbildungsbeginn".to_string()
        } else {
            format!("{}. Ausbildungsjahr · Woche {}", ty, training_week_number(start, y, k))
        }
    };
    let done = move || week.with(|w| w.as_ref().map(|w| w.status == Status::Fertig).unwrap_or(false));

    let copy_week = move || {
        if let Some(w) = week.get_untracked() {
            copy_text(&week_plain(&w));
            ctx.toast("success", "Woche als Text kopiert, zum Beispiel für e-bizA oder eine Mail.");
        }
    };
    let reopen = move || {
        let k = key.get_untracked();
        ctx.edit_week(&k, |w| w.status = Status::Entwurf);
        let (_, kw) = ctx.sel.get_untracked();
        ctx.toast("info", format!("KW {} ist wieder offen.", kw));
    };
    let week_menu = Callback::new(move |_: ()| {
        let mut items = vec![Item::new("Woche als Text kopieren", "copy", copy_week)];
        if done() {
            items.push(Item::new("Wieder öffnen", "pencil", reopen));
        }
        items
    });

    view! {
        <div class="wk-head">
            <div class="wk-row1">
                <div class="wk-titlebox">
                    <h2 class="wk-title">{move || format!("KW {}", ctx.sel.get().1)}</h2>
                    <span class="wk-range">
                        <span class="long">{move || { let (y, k) = ctx.sel.get(); range_long(y, k) }}</span>
                        <span class="short">{move || { let (y, k) = ctx.sel.get(); range_compact(y, k) }}</span>
                    </span>
                </div>
                <div class="wk-nav" role="group" aria-label="Woche wechseln">
                    <button type="button" class="wk-prev" on:click=move |_| go(-1)
                        aria-label=move || { let (y, k) = ctx.sel.get(); format!("Vorige Woche, KW {}", prev_week(y, k).1) }
                        title="Vorige Woche (←)">
                        <Icon name="chevron-left"/>
                    </button>
                    <button type="button" class="wk-today" on:click=today disabled=is_current
                        title=move || if is_current() { "Du bist in der aktuellen Woche" } else { "Zur aktuellen Woche" }>"Heute"</button>
                    <button type="button" class="wk-next" on:click=move |_| go(1)
                        aria-label=move || { let (y, k) = ctx.sel.get(); format!("Nächste Woche, KW {}", next_week(y, k).1) }
                        title="Nächste Woche (→)">
                        <Icon name="chevron-right"/>
                    </button>
                </div>
            </div>
            <div class="wk-row2">
                <div class="wk-meta">
                    <span>{info}</span>
                    {move || week.get().map(|w| {
                        let fin = w.status == Status::Fertig;
                        view! { <span class="status-chip" class:done=fin>{if fin { "Abgeschlossen" } else { "Entwurf" }}</span> }
                    })}
                </div>
                <div class="wk-actions">
                    <button type="button" class="btn" on:click=move |_| imp_open.set(true)
                        title="Woche aus einer Antwort von Copilot oder aus einer Datei übernehmen">
                        <Icon name="tray-in"/>"Importieren"
                    </button>
                    <button type="button" class="btn wk-print" class:when-done=done on:click=move |_| print_week()
                        title="Als Ausbildungsnachweis drucken oder als PDF speichern (Strg+P)">
                        <Icon name="printer"/>"Drucken"
                    </button>
                    <MoreMenu label="Weitere Aktionen zur Woche" items=week_menu class="btn icon-only"/>
                    <DoneButton key=key week=week class="wk-done-top"/>
                </div>
            </div>
            <WeekBar week=week/>
        </div>
        <YearStrip/>
        {move || {
            let k = key.get();
            view! { <WeekBody key=k/> }
        }}
        <div class="wk-done-bottom">
            <DoneButton key=key week=week class="wide"/>
        </div>
        <Show when=move || imp_open.get()>
            <super::import::ImportDialog open=imp_open text=imp_text/>
        </Show>
    }
}

fn print_week() {
    let _ = crate::util::window().print();
}

thread_local! {
    static SEQ: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// „Woche abschließen“. Ohne Befund schliesst der Knopf sofort ab (mit „Rückgängig“). Sonst
/// oeffnet er die Prüfliste „Noch offen“: jede Zeile springt zur Stelle, „Trotzdem abschließen“
/// schliesst ab. Eine leere Woche (0 h, keine Abwesenheit) nur nach ausdruecklicher Bestaetigung.
/// Urlaub, Feiertag und Krank zaehlen als erfuellt (week::review).
#[component]
fn DoneButton(key: Memo<String>, week: Memo<Option<Week>>, #[prop(into)] class: String) -> impl IntoView {
    let ctx = ctx();
    let done = move || week.with(|w| w.as_ref().map(|w| w.status == Status::Fertig).unwrap_or(false));
    let open = RwSignal::new(false);
    let up = RwSignal::new(false);
    let confirm_empty = RwSignal::new(false);
    let found = RwSignal::new(Review { open: vec![], empty: false });
    let btn = NodeRef::<html::Button>::new();
    let pop = NodeRef::<html::Div>::new();
    let wrap = NodeRef::<html::Span>::new();
    // solange die Liste offen ist: Klick und Fokus daneben, Esc (auch ohne Fokus in der Liste)
    let outside = StoredValue::new_local(Vec::<WindowListenerHandle>::new());
    let n = SEQ.with(|s| {
        s.set(s.get() + 1);
        s.get()
    });
    let (pop_id, head_id) = (format!("done-pop-{}", n), format!("done-h-{}", n));

    let stop_outside = move || {
        for h in outside.try_update_value(std::mem::take).unwrap_or_default() {
            h.remove();
        }
    };
    on_cleanup(move || stop_outside());
    // Signale und NodeRefs hier nur mit try_ lesen: Rueckrufe (focusout beim Entfernen, naechster
    // Frame) koennen kommen, wenn der Knopf schon entsorgt ist; sonst bricht die App mit einer Panik ab.
    let close = move |refocus: bool| {
        open.set(false);
        stop_outside();
        if refocus {
            if let Some(b) = btn.try_get_untracked().flatten() {
                let _ = b.focus();
            }
        }
    };
    let finish = move || {
        close(false);
        // der Knopf wird zu „Drucken oder PDF“: Fokus dorthin, sonst faellt er auf die Seite
        request_animation_frame(move || {
            if let Some(b) = wrap.try_get_untracked().flatten().and_then(|w| w.query_selector(".btn").ok().flatten()).and_then(|b| b.dyn_into::<web_sys::HtmlElement>().ok()) {
                let _ = b.focus();
            }
        });
        let k = key.get_untracked();
        let kw = split_key(&k).map(|(_, kw)| kw).unwrap_or(0);
        ctx.edit_week(&k, |w| w.status = Status::Fertig);
        let k2 = k.clone();
        ctx.toast_undo("success", format!("KW {} abgeschlossen.", kw), move || {
            ctx.edit_week(&k2, |w| w.status = Status::Entwurf);
        });
    };
    // Woche gewechselt (Jahresleiste, „Heute“ …): der Befund gehoert zur alten Woche
    Effect::new(move |prev: Option<String>| {
        let k = key.get();
        if prev.is_some_and(|p| p != k) && open.get_untracked() {
            close(false);
        }
        k
    });
    let inside = move |t: Option<web_sys::EventTarget>| {
        t.and_then(|t| t.dyn_into::<web_sys::Node>().ok()).zip(wrap.try_get_untracked().flatten()).map(|(n, w)| w.contains(Some(&n))).unwrap_or(false)
    };
    let start = move |_| {
        if open.get_untracked() {
            close(true);
            return;
        }
        let Some(r) = week.with_untracked(|w| w.as_ref().map(review)) else { return };
        if r.clear() {
            finish();
            return;
        }
        found.set(r);
        confirm_empty.set(false);
        up.set(false);
        open.set(true);
        stop_outside();
        let handles = vec![
            window_event_listener(leptos::ev::pointerdown, move |ev| {
                if !inside(ev.target()) {
                    close(false);
                }
            }),
            // Fokus kommt woanders an, auch nach Tab aus der Seite heraus und wieder hinein
            window_event_listener(leptos::ev::focusin, move |ev| {
                if !inside(ev.target()) {
                    close(false);
                }
            }),
            window_event_listener(leptos::ev::keydown, move |ev| {
                if ev.key() == "Escape" && !ev.default_prevented() {
                    ev.prevent_default();
                    close(true);
                }
            }),
        ];
        outside.set_value(handles);
        request_animation_frame(move || {
            let Some(p) = pop.try_get_untracked().flatten() else { return };
            let r = p.get_bounding_client_rect();
            let vh = crate::util::window().inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(800.0);
            if r.bottom() > vh - 8.0 && r.top() - r.height() > 72.0 {
                up.set(true);
            }
            // erstes Bedienelement: Zeile, Haken (leere Woche) oder „Zurück“
            if let Some(el) = p.query_selector(".pop-row, .pop-check input, .pop-back").ok().flatten().and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) {
                let _ = el.focus();
            }
        });
    };
    // Zeile der Pruefliste: hin zur Stelle, Fokus ins Feld
    let go = move |o: Open| {
        close(false);
        let sel = match o {
            Open::Day { idx, .. } => format!("#day-{} .add-text", idx),
            Open::Topic { title: true, .. } => ".topic-title".to_string(),
            Open::Topic { .. } => ".topic-text".to_string(),
        };
        if let Open::Day { idx, .. } = o {
            scroll_to_day(idx);
        }
        request_animation_frame(move || {
            if let Some(el) = crate::util::document().query_selector(&sel).ok().flatten().and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) {
                if matches!(o, Open::Topic { .. }) {
                    let o = web_sys::ScrollIntoViewOptions::new();
                    o.set_block(web_sys::ScrollLogicalPosition::Center);
                    el.scroll_into_view_with_scroll_into_view_options(&o);
                }
                let _ = el.focus();
            }
        });
    };
    let on_key = move |ev: web_sys::KeyboardEvent| {
        if ev.key() == "Escape" {
            ev.prevent_default();
            ev.stop_propagation();
            close(true);
        }
    };
    // Fokus verlaesst die Pruefliste (Tab): schliessen
    let on_focusout = move |ev: web_sys::FocusEvent| {
        if !open.try_get_untracked().unwrap_or(false) {
            return;
        }
        let to = ev.related_target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
        if to.clone().zip(wrap.try_get_untracked().flatten()).map(|(n, w)| w.contains(Some(&n))).unwrap_or(false) {
            return;
        }
        // Fokus geht ins Leere (Klick auf Text in der Liste): offen lassen
        if to.is_none() {
            return;
        }
        close(false);
    };

    let pid = pop_id.clone();
    let (pop_id, head_id) = (StoredValue::new(pop_id), StoredValue::new(head_id));
    view! {
        <span class=format!("done-wrap {}", class) node_ref=wrap on:focusout=on_focusout>
            {move || if done() {
                view! {
                    <button type="button" class="btn primary" on:click=move |_| print_week()
                        title="Als Ausbildungsnachweis drucken oder als PDF speichern (Strg+P)">
                        <Icon name="printer"/>"Drucken oder PDF"
                    </button>
                }.into_any()
            } else {
                view! {
                    <button type="button" class="btn primary" node_ref=btn on:click=start disabled=move || week.with(|w| w.is_none())
                        aria-haspopup="dialog" aria-expanded=move || open.get().to_string() aria-controls=pid.clone()>
                        <Icon name="check"/>"Woche abschließen"
                    </button>
                }.into_any()
            }}
            <Show when=move || open.get()>
                // tabindex: ein Klick auf Text in der Liste laesst den Fokus darin (sonst auf body)
                <div class="done-pop" class:up=move || up.get() role="dialog" id=pop_id.get_value() aria-labelledby=head_id.get_value() tabindex="-1" node_ref=pop on:keydown=on_key>
                    {move || {
                        let r = found.get();
                        let hid = head_id.get_value();
                        if r.empty {
                            view! {
                                <h3 id=hid>"Diese Woche ist leer"</h3>
                                <p class="pop-sub">"Es sind keine Stunden eingetragen. Leer abschließen nur, wenn das so stimmt – Urlaub, Feiertag und Krank stellst du beim Tag ein."</p>
                                <label class="pop-check">
                                    <input type="checkbox" prop:checked=move || confirm_empty.get() on:change=move |ev| confirm_empty.set(event_target_checked(&ev))/>
                                    <span>"Ja, die Woche bleibt leer."</span>
                                </label>
                                <div class="pop-acts">
                                    <button type="button" class="btn ghost pop-back" on:click=move |_| close(true)>"Zurück"</button>
                                    <button type="button" class="btn primary" disabled=move || !confirm_empty.get() on:click=move |_| finish()>"Leere Woche abschließen"</button>
                                </div>
                            }.into_any()
                        } else {
                            view! {
                                <h3 id=hid>"Noch offen"</h3>
                                <p class="pop-sub">"Urlaub, Feiertag und Krank zählen als erfüllt. Ein Klick springt zur Stelle."</p>
                                <ul class="pop-list">
                                    {r.open.into_iter().map(|o| {
                                        let label = o.label();
                                        view! {
                                            <li><button type="button" class="pop-row" on:click=move |_| go(o)>
                                                <Icon name="alert-triangle"/><span>{label}</span>
                                            </button></li>
                                        }
                                    }).collect_view()}
                                </ul>
                                <div class="pop-acts">
                                    <button type="button" class="btn ghost pop-back" on:click=move |_| close(true)>"Zurück"</button>
                                    <button type="button" class="btn primary" on:click=move |_| finish()>"Trotzdem abschließen"</button>
                                </div>
                            }.into_any()
                        }
                    }}
                </div>
            </Show>
        </span>
    }
}

/// Summe und Balken aus fuenf Segmenten (Breite nach Soll, Fuellung nach Stunden)
#[component]
fn WeekBar(week: Memo<Option<Week>>) -> impl IntoView {
    view! {
        <div class="wk-row3">
            {move || week.get().map(|w| {
                let open = open_days(&w);
                let met = open.is_empty();
                view! {
                    <div class="wk-sum">
                        <strong>{format!("{} von {} h", fmt_h(w.total()), fmt_h(w.target()))}</strong>
                        <span class="wk-open" class:met=met>{if met { "Soll erreicht".to_string() } else { format!("{} offen", open) }}</span>
                    </div>
                    <div class="wk-bar">
                        {(0..5).map(|i| {
                            let d = w.days[i].clone();
                            let pct = if d.target > 0.0 { (d.total() / d.target * 100.0).min(100.0) } else { 100.0 };
                            let state = if d.kind.is_absence() { "absent" } else if day_met(&d) { "met" } else if d.total() > 0.0 { "part" } else { "empty" };
                            let label = format!("{} {}/{}", DAY_SHORT[i], fmt_h(d.total()), fmt_h(d.target));
                            let aria = format!("{}: {} von {} h, zum Tag springen", DAY_NAMES[i], fmt_h(d.total()), fmt_h(d.target));
                            view! {
                                <button type="button" class=format!("wseg {} kind-{}", state, d.kind.key()) style:flex-grow=format!("{}", d.target.max(1.0))
                                    aria-label=aria on:click=move |_| scroll_to_day(i)>
                                    <span class="wseg-track"><i style:width=format!("{:.0}%", pct)></i></span>
                                    <span class="wseg-l">{label}</span>
                                </button>
                            }
                        }).collect_view()}
                    </div>
                }
            })}
        </div>
    }
}

#[component]
fn WeekBody(key: String) -> impl IntoView {
    let ctx = ctx();
    let k = key.clone();
    let loaded = Memo::new(move |_| ctx.weeks.with(|m| m.get(&k).map(|s| s.loaded || s.dirty).unwrap_or(false)));
    let k2 = key.clone();
    view! {
        <Show when=move || loaded.get() fallback=|| view! { <Skeleton/> }>
            <div class="sheet">
                {(0..5).map(|i| view! { <DayRow key=k2.clone() idx=i/> }).collect_view()}
            </div>
            <Topic key=k2.clone()/>
        </Show>
    }
}

/// Platzhalter in der Form des Wochenblatts, solange die Woche laedt
#[component]
fn Skeleton() -> impl IntoView {
    view! {
        <div class="sheet skel" aria-busy="true">
            <span class="sr-only" role="status">"Woche wird geladen"</span>
            {(0..5).map(|_| view! {
                <div class="dayrow" aria-hidden="true">
                    <div class="day-col"><i class="sk sk-name"></i><i class="sk sk-date"></i><i class="sk sk-chip"></i></div>
                    <div class="ent-col"><i class="sk sk-line"></i><i class="sk sk-line sk-short"></i><i class="sk sk-add"></i></div>
                </div>
            }).collect_view()}
        </div>
    }
}

#[component]
fn DayRow(key: String, idx: usize) -> impl IntoView {
    let ctx = ctx();
    let k = key.clone();
    let day = Memo::new(move |_| ctx.weeks.with(|m| m.get(&k).map(|s| s.week.days[idx].clone()).unwrap_or_default()));
    let (y, kw) = split_key(&key).unwrap_or((2026, 1));
    let date = day_date(y, kw, idx);
    let is_today = date == today();

    let text = RwSignal::new(String::new());
    let hours = RwSignal::new("1".to_string());
    // Stunden seit dem letzten Hinzufuegen selbst geaendert: dann setzt ein Vorschlag sie nicht
    let hours_touched = RwSignal::new(false);
    // Stunden nicht lesbar („abc“, „-1“, über 24): nichts anlegen, Feld markieren
    let hours_bad = RwSignal::new(false);
    // mehrzeilig eingefuegt: der Text, bis „einzeln“ oder „als ein Eintrag“ gewaehlt ist
    let pasted = RwSignal::new(None::<String>);
    let input = NodeRef::<html::Textarea>::new();
    let hours_in = NodeRef::<html::Input>::new();

    // Stunden aus dem Feld; leer zaehlt wie bisher als 1 h. None: nicht lesbar (Hinweis gezeigt)
    let read_hours = move || -> Option<f64> {
        let raw = hours.get_untracked();
        let h = if raw.trim().is_empty() { Some(1.0) } else { parse_hours(&raw) };
        if h.is_none() {
            hours_bad.set(true);
            ctx.toast("error", "Stunden als Zahl eingeben, z. B. 1,5 oder 1:30 (höchstens 24).");
            if let Some(i) = hours_in.get_untracked() {
                let _ = i.focus();
                i.select();
            }
        }
        h
    };
    let reset_field = move || {
        text.set(String::new());
        hours_touched.set(false);
        if let Some(i) = input.get_untracked() {
            i.set_value("");
            super::widgets::autosize(&i);
            let _ = i.focus();
        }
    };

    // Schluessel als StoredValue: die Handler bleiben kopierbar (Formular, Enter, Leiste)
    let ks = StoredValue::new(key.clone());
    let add = move || {
        let t = single_line(&text.get_untracked());
        if t.is_empty() {
            return;
        }
        let Some(h) = read_hours() else { return };
        ctx.edit_week(&ks.get_value(), |w| {
            w.days[idx].entries.push(crate::week::Entry { id: new_id(), text: t, hours: h });
        });
        // ein anderer Eintrag: die Leiste „N Zeilen erkannt“ ist erledigt
        pasted.set(None);
        reset_field();
    };
    // „Als N Einträge anlegen“: je Zeile ein Eintrag, Stunden aus der Zeile, sonst aus dem Feld
    let add_lines = move || {
        let Some(raw) = pasted.get_untracked() else { return };
        let lines = crate::import::pasted_lines(&raw);
        if lines.is_empty() {
            pasted.set(None);
            return;
        }
        let needs_default = lines.iter().any(|(_, h)| h.is_none());
        let default = if needs_default {
            match read_hours() {
                Some(h) => h,
                None => return,
            }
        } else {
            1.0
        };
        let ids: Vec<String> = lines.iter().map(|_| new_id()).collect();
        let n = lines.len();
        let k = ks.get_value();
        ctx.edit_week(&k, |w| {
            for ((t, h), id) in lines.into_iter().zip(ids.iter()) {
                w.days[idx].entries.push(crate::week::Entry { id: id.clone(), text: t, hours: h.unwrap_or(default) });
            }
        });
        pasted.set(None);
        if let Some(i) = input.get_untracked() {
            let _ = i.focus();
        }
        ctx.toast_undo("success", format!("{} Einträge am {} angelegt.", n, DAY_NAMES[idx]), move || {
            ctx.edit_week(&k, |w| {
                for id in &ids {
                    remove_entry(w, id);
                }
            });
        });
    };
    // „Als einen Eintrag“: die Zeilen mit Leerzeichen an der Cursorstelle ins Feld
    let add_joined = move || {
        let Some(raw) = pasted.get_untracked() else { return };
        pasted.set(None);
        let one = single_line(&raw);
        if let Some(el) = input.get_untracked() {
            let start = el.selection_start().ok().flatten().unwrap_or(0);
            let end = el.selection_end().ok().flatten().unwrap_or(start);
            let _ = el.set_range_text_with_start_and_end(&one, start, end);
            let caret = start + one.encode_utf16().count() as u32;
            let _ = el.focus();
            let _ = el.set_selection_range(caret, caret);
            text.set(el.value());
            super::widgets::autosize(&el);
        }
    };
    let n_pasted = Memo::new(move |_| pasted.with(|p| p.as_deref().map(|t| crate::import::pasted_lines(t).len()).unwrap_or(0)));
    // Leiste verwerfen: ×, Esc im leeren Feld oder auf der Leiste, neue Eingabe im Feld
    let dismiss = move |refocus: bool| {
        pasted.set(None);
        if refocus {
            if let Some(i) = input.get_untracked() {
                let _ = i.focus();
            }
        }
    };
    let on_form_key = move |ev: web_sys::KeyboardEvent| {
        if ev.key() == "Escape" && !ev.default_prevented() && pasted.with_untracked(Option::is_some) {
            ev.prevent_default();
            ev.stop_propagation();
            dismiss(true);
        }
    };
    let on_form_input = move |ev: web_sys::Event| {
        let in_text = ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()).map(|e| e.class_list().contains("add-text")).unwrap_or(false);
        if in_text && pasted.with_untracked(Option::is_some) {
            dismiss(false);
        }
    };

    // Vorschlaege: alle geladenen Wochen, erst beim Tippen berechnet (Memo ist faul)
    let pool = Memo::new(move |_| {
        ctx.weeks.with(|m| super::suggest::collect(m.iter().filter_map(|(k, s)| split_key(k).map(|(y, kw)| (y, kw, &s.week)))))
    });
    let now = super::suggest::week_ord(y, kw);
    let source = Callback::new(move |q: String| {
        let d = day.get_untracked();
        let texts: Vec<String> = d.entries.iter().map(|e| e.text.clone()).collect();
        pool.with_untracked(|p| super::suggest::rank(p, &q, &texts, d.kind == DayKind::Schule, idx, now))
    });
    let on_take = Callback::new(move |h: super::suggest::Hit| {
        if !hours_touched.get_untracked() {
            hours.set(fmt_h(h.hours));
        }
    });

    let k_kind = key.clone();
    let set_kind = move |ev| {
        let v = event_target_value(&ev);
        let kind = DayKind::from_str(&v).unwrap_or(DayKind::Betrieb);
        ctx.edit_week(&k_kind, |w| w.days[idx].kind = kind);
    };
    let k_copy = key.clone();
    let copy_day = move |_| {
        if let Some(w) = ctx.weeks.with_untracked(|m| m.get(&k_copy).map(|s| s.week.clone())) {
            copy_text(&day_plain(&w, idx));
            ctx.toast("success", format!("{} kopiert.", DAY_NAMES[idx]));
        }
    };

    let k_rows = key.clone();
    let name = DAY_NAMES[idx];
    view! {
        <section class=move || format!("dayrow kind-{}{}", day.get().kind.key(), if is_today { " today" } else { "" })
            id=format!("day-{}", idx) aria-labelledby=format!("dn-{}", idx)>
            <div class="day-col">
                <div class="day-top">
                    <h3 class="day-name" id=format!("dn-{}", idx)>{name}</h3>
                    {is_today.then(|| view! { <span class="today-badge">"Heute"</span> })}
                    <span class="day-date">{de_short(date)}</span>
                </div>
                <label class="kind-chip" title="Art des Tages">
                    <span class="dot" aria-hidden="true"></span>
                    <span class="kind-l" aria-hidden="true">{move || day.get().kind.label()}</span>
                    <select on:change=set_kind prop:value=move || day.get().kind.key().to_string() aria-label=format!("Art des Tages am {}", name)>
                        {DayKind::ALL.iter().map(|k| view! { <option value=k.key()>{k.label()}</option> }).collect_view()}
                    </select>
                    <Icon name="chevron-down"/>
                </label>
                {move || {
                    let d = day.get();
                    let met = day_met(&d);
                    let part = !met && d.total() > 0.0;
                    let pct = if d.target > 0.0 { (d.total() / d.target * 100.0).min(100.0) } else { 100.0 };
                    view! {
                        <div class="day-sum" class:met=met class:part=part>
                            {met.then(|| view! { <Icon name="check"/> })}
                            {part.then(|| view! { <Icon name="alert-triangle"/> })}
                            <span>{format!("{} / {} h", fmt_h(d.total()), fmt_h(d.target))}</span>
                        </div>
                        <div class="day-meter" class:met=met aria-hidden="true"><i style:width=format!("{:.0}%", pct)></i></div>
                    }
                }}
                <div class="day-tools">
                    <super::material::MaterialButton key=key.clone() idx=idx/>
                    <button type="button" class="icon-btn day-copy" on:click=copy_day
                        aria-label=format!("{} als Text kopieren", name) title=format!("{} als Text kopieren", name)>
                        <Icon name="copy"/>
                    </button>
                </div>
            </div>
            <div class="ent-col">
                <ul class="entries">
                    <For
                        each=move || day.get().entries
                        key=|e| format!("{}|{}|{}", e.id, e.text, e.hours)
                        children=move |e| view! { <EntryRow key=k_rows.clone() idx=idx entry=e/> }
                    />
                </ul>
                {move || {
                    let d = day.get();
                    (d.entries.is_empty() && d.kind.is_absence()).then(|| view! {
                        <p class="absence">{format!("{}: zählt mit {} h", d.kind.label(), fmt_h(d.target))}</p>
                    })
                }}
                <form class="add" on:submit=move |ev| { ev.prevent_default(); add(); } on:keydown=on_form_key on:input=on_form_input>
                    <super::suggest::SuggestInput input=input text=text source=source on_take=on_take
                        on_enter=Callback::new(move |_| add())
                        on_lines=Callback::new(move |t: String| pasted.set(Some(t)))
                        label=format!("Neuer Eintrag am {}", name)
                        placeholder=Signal::derive(move || if day.get().kind == DayKind::Schule { "Fach / Lernfeld und Thema …".to_string() } else { "Was hast du gemacht?".to_string() })/>
                    <span class="hbox">
                        <input class="add-h" type="text" inputmode="decimal" aria-label=format!("Stunden für den neuen Eintrag am {}", name)
                            title="Stunden (z. B. 1,5 oder 1:30)" node_ref=hours_in
                            class:bad=move || hours_bad.get() aria-invalid=move || hours_bad.get().then_some("true")
                            prop:value=move || hours.get()
                            on:input=move |ev| { hours.set(event_target_value(&ev)); hours_touched.set(true); hours_bad.set(false); }
                            on:keydown=move |ev: web_sys::KeyboardEvent| if ev.key() == "Enter" && !ev.is_composing() { ev.prevent_default(); add(); }/>
                        <span class="h-unit" aria-hidden="true">"h"</span>
                    </span>
                    <button class="add-btn" type="submit" aria-label=format!("Eintrag am {} hinzufügen", name) title="Eintrag hinzufügen (Enter)">
                        <Icon name="plus"/>
                    </button>
                    {move || (n_pasted.get() >= 2).then(|| {
                        let n = n_pasted.get();
                        view! {
                            <div class="add-lines" role="group" aria-label=format!("{} Zeilen erkannt", n)>
                                <span class="add-lines-t" role="status">{format!("{} Zeilen erkannt", n)}</span>
                                <button type="button" class="btn small primary" on:click=move |_| add_lines()>{format!("Als {} Einträge anlegen", n)}</button>
                                <button type="button" class="btn small" on:click=move |_| add_joined()>"Als einen Eintrag"</button>
                                <button type="button" class="icon-btn small add-lines-x" on:click=move |_| dismiss(true)
                                    aria-label="Erkannte Zeilen verwerfen" title="Verwerfen (Esc)">
                                    <Icon name="x"/>
                                </button>
                            </div>
                        }
                    })}
                </form>
            </div>
        </section>
    }
}

/// Kurzform eines Eintrags fuer Vorlesetexte
fn short(t: &str) -> String {
    let t = t.trim();
    if t.chars().count() > 40 {
        format!("{} …", t.chars().take(38).collect::<String>().trim_end())
    } else {
        t.to_string()
    }
}

/// Nach Speichern, Verschieben oder Rueckgaengig: Fokus auf den Textknopf des Eintrags, sobald die
/// Woche neu gezeichnet ist (die Zeile kann dabei neu entstehen oder umgehaengt werden; beides
/// nimmt dem Knopf den Fokus).
fn want_focus(id: &str) {
    let id = id.to_string();
    request_animation_frame(move || {
        let doc = crate::util::document();
        let Ok(list) = doc.query_selector_all(".sheet .entry[data-eid]") else { return };
        for i in 0..list.length() {
            let Some(li) = list.item(i).and_then(|n| n.dyn_into::<web_sys::Element>().ok()) else { continue };
            if li.get_attribute("data-eid").as_deref() == Some(id.as_str()) {
                if let Some(b) = li.query_selector("button.e-text").ok().flatten().and_then(|b| b.dyn_into::<web_sys::HtmlElement>().ok()) {
                    let _ = b.focus();
                }
                return;
            }
        }
    });
}

/// Nach dem Loeschen: Fokus auf den Eintrag, der jetzt an der Stelle steht, sonst auf das Eingabefeld
fn focus_after_remove(day: usize, pos: usize) {
    request_animation_frame(move || {
        let doc = crate::util::document();
        let list = doc.query_selector_all(&format!("#day-{} .entry button.e-text", day)).ok();
        let n = list.as_ref().map(|l| l.length()).unwrap_or(0);
        let target = if n > 0 { list.and_then(|l| l.item((pos as u32).min(n - 1))) } else { doc.query_selector(&format!("#day-{} .add-text", day)).ok().flatten().map(Into::into) };
        if let Some(el) = target.and_then(|t| t.dyn_into::<web_sys::HtmlElement>().ok()) {
            let _ = el.focus();
        }
    });
}

/// Eintrag loeschen, mit „Rückgängig“ (gleiche Stelle, gleiche id)
fn delete_entry(ctx: Ctx, key: String, id: String) {
    let mut removed = None;
    ctx.edit_week(&key, |w| removed = remove_entry(w, &id));
    let Some((day, pos, e)) = removed else { return };
    focus_after_remove(day, pos);
    ctx.toast_undo("info", "Eintrag gelöscht.", move || {
        let e = e.clone();
        want_focus(&e.id);
        ctx.edit_week(&key, |w| {
            restore_entry(w, day, pos, e);
        });
    });
}

/// Eintrag auf einen anderen Tag, mit „Rückgängig“ (zurueck an die alte Stelle)
fn move_to_day(ctx: Ctx, key: String, id: String, to: usize) {
    let mut from = None;
    ctx.edit_week(&key, |w| {
        let at = w.days.iter().enumerate().find_map(|(d, day)| day.entries.iter().position(|e| e.id == id).map(|p| (d, p)));
        if move_entry(w, &id, to) {
            from = at;
        }
    });
    let Some((day, pos)) = from else { return };
    want_focus(&id);
    ctx.toast_undo("info", format!("Auf {} verschoben.", DAY_NAMES[to]), move || {
        want_focus(&id);
        ctx.edit_week(&key, |w| {
            if let Some((_, _, e)) = remove_entry(w, &id) {
                restore_entry(w, day, pos, e);
            }
        });
    });
}

/// Ein Eintrag. In Ruhe: Text als Knopf (Tab, Enter oder F2 oeffnen), Stunden, Menue „…“.
/// Beim Bearbeiten an derselben Stelle eine Karte: Text waechst mit, Stunden in ihrer Spalte,
/// darunter Tag, Loeschen, Abbrechen, Fertig.
#[component]
fn EntryRow(key: String, idx: usize, entry: crate::week::Entry) -> impl IntoView {
    let ctx = ctx();
    let editing = RwSignal::new(false);
    let text = RwSignal::new(entry.text.clone());
    let hours = RwSignal::new(fmt_h(entry.hours));
    let to_day = RwSignal::new(idx);
    let id = entry.id.clone();
    let label = format!("Aktionen zu „{}“", short(&entry.text));
    let (orig_text, orig_hours) = (entry.text.clone(), entry.hours);
    let empty = Memo::new(move |_| text.with(|t| single_line(t).is_empty()));

    let kr = key.clone();
    let idr = id.clone();
    // Rest bis zum Tagessoll ohne diesen Eintrag
    let rest = Memo::new(move |_| {
        ctx.weeks.with(|m| {
            let d = &m.get(&kr)?.week.days[idx];
            if d.kind.is_absence() || d.target <= 0.0 {
                return None;
            }
            let others: f64 = d.entries.iter().filter(|e| e.id != idr).map(|e| e.hours).sum();
            Some((d.target - others).max(0.0))
        })
    });

    let open_edit = move || {
        to_day.set(idx);
        editing.set(true);
    };
    let reset = {
        let (t, h) = (orig_text.clone(), orig_hours);
        move || {
            text.set(t.clone());
            hours.set(fmt_h(h));
            to_day.set(idx);
        }
    };
    // Schliessen ohne Speichern (Esc, Abbrechen, leerer Text beim Verlassen)
    let cancel = {
        let reset = reset.clone();
        let id = id.clone();
        move |refocus: bool| {
            reset();
            editing.set(false);
            if refocus {
                want_focus(&id);
            }
        }
    };
    // Speichern: Text einzeilig, Stunden nur wenn lesbar, Tag atomar im selben edit_week
    let k1 = key.clone();
    let id1 = id.clone();
    let save = {
        let cancel = cancel.clone();
        let orig_text = orig_text.clone();
        move |refocus: bool| {
            let t = single_line(&text.get_untracked());
            if t.is_empty() {
                // leer loescht nie: dafuer gibt es den Papierkorb
                return;
            }
            let h = parse_hours(&hours.get_untracked());
            let to = to_day.get_untracked();
            let changed = t != orig_text || h.is_some_and(|h| (h - orig_hours).abs() > 1e-9) || to != idx;
            if !changed {
                cancel(refocus);
                return;
            }
            if h.is_none() {
                hours.set(fmt_h(orig_hours));
            }
            editing.set(false);
            let id = id1.clone();
            let mut moved = None;
            ctx.edit_week(&k1, |w| {
                if let Some(e) = w.days[idx].entries.iter_mut().find(|e| e.id == id) {
                    e.text = t;
                    if let Some(h) = h {
                        e.hours = h;
                    }
                }
                if to != idx {
                    let pos = w.days[idx].entries.iter().position(|e| e.id == id);
                    if move_entry(w, &id, to) {
                        moved = pos;
                    }
                }
            });
            if refocus || moved.is_some() {
                want_focus(&id);
            }
            if let Some(pos) = moved {
                let (key, id) = (k1.clone(), id.clone());
                ctx.toast_undo("info", format!("Auf {} verschoben.", DAY_NAMES[to]), move || {
                    want_focus(&id);
                    ctx.edit_week(&key, |w| {
                        if let Some((_, _, e)) = remove_entry(w, &id) {
                            restore_entry(w, idx, pos, e);
                        }
                    });
                });
            }
        }
    };

    let card = NodeRef::<html::Div>::new();
    let field = NodeRef::<html::Textarea>::new();
    // Bearbeiten: Feld waechst mit, der ganze Text ist sichtbar, der Cursor steht am Ende
    Effect::new(move |_| {
        if let Some(el) = field.get() {
            // erst wenn das Feld im Dokument steht und seinen Text hat
            request_animation_frame(move || {
                super::widgets::autosize(&el);
                let _ = el.focus();
                let end = el.value().encode_utf16().count() as u32;
                let _ = el.set_selection_range(end, end);
                // am Handy die Karte in die Mitte holen (Tastatur)
                if crate::util::window().match_media("(pointer: coarse)").ok().flatten().is_some_and(|m| m.matches()) {
                    let o = web_sys::ScrollIntoViewOptions::new();
                    o.set_block(web_sys::ScrollLogicalPosition::Center);
                    el.scroll_into_view_with_scroll_into_view_options(&o);
                }
            });
        }
    });
    // Tasten in Text- und Stundenfeld: Enter (auch mit Strg/Umschalt) speichert, Esc verwirft
    let on_key = {
        let save = save.clone();
        let cancel = cancel.clone();
        move |ev: web_sys::KeyboardEvent| {
            // Enter bestaetigt eine laufende Eingabe (IME, z. B. Japanisch) und speichert nicht.
            // Safari meldet dieses Enter nach compositionend ohne isComposing, aber mit keyCode 229.
            if ev.is_composing() || ev.key_code() == 229 {
                return;
            }
            match ev.key().as_str() {
                "Enter" => {
                    ev.prevent_default();
                    save(true);
                }
                "Escape" => {
                    ev.prevent_default();
                    cancel(true);
                }
                _ => {}
            }
        }
    };
    // Fokus verlaesst die Karte: speichern, wenn sich etwas geaendert hat (leer: alter Stand)
    let leave = {
        let save = save.clone();
        let cancel = cancel.clone();
        move || {
            if empty.try_get_untracked().unwrap_or(true) {
                cancel(false);
            } else {
                save(false);
            }
        }
    };
    let on_focusout = {
        let leave = leave.clone();
        move |ev: web_sys::FocusEvent| {
            // try_: verschwindet die Zeile samt Karte (andere Woche), ist `card` schon entsorgt
            let inside = move |n: Option<web_sys::Node>| n.zip(card.try_get_untracked().flatten()).map(|(n, c)| c.contains(Some(&n))).unwrap_or(false);
            let to = ev.related_target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
            if inside(to.clone()) {
                return;
            }
            // Fokus geht auf etwas anderes auf der Seite: sofort speichern. Ein Tipp auf „›“,
            // „Heute“ oder die Jahresleiste wechselt die Woche noch vor jedem Timer.
            if to.is_some() {
                if editing.try_get_untracked().unwrap_or(false) {
                    leave();
                }
                return;
            }
            let leave = leave.clone();
            // ohne Ziel erst schauen, wo der Fokus landet: anderes Fenster (Alt+Tab) laesst die Karte offen
            set_timeout(
                move || {
                    // Zeile inzwischen neu gezeichnet (gespeichert) oder entsorgt (dann hat
                    // on_cleanup unten gespeichert): nichts mehr zu tun
                    if !editing.try_get_untracked().unwrap_or(false) {
                        return;
                    }
                    let doc = crate::util::document();
                    if !doc.has_focus().unwrap_or(true) || inside(doc.active_element().map(Into::into)) {
                        return;
                    }
                    leave();
                },
                std::time::Duration::ZERO,
            );
        }
    };
    // Zeile verschwindet bei offener Karte (Wochenwechsel, bevor das Verlassen gespeichert hat,
    // z. B. Safari: Knoepfe nehmen dort keinen Fokus): Aenderung trotzdem uebernehmen. Die Signale
    // leben hier noch, Cleanups laufen vor dem Entsorgen.
    {
        let (k, id) = (key.clone(), id.clone());
        let leave = leave.clone();
        on_cleanup(move || {
            if !editing.try_get_untracked().unwrap_or(false) {
                return;
            }
            // Papierkorb in der Karte: der Eintrag ist schon weg
            let alive = ctx.weeks.with_untracked(|m| m.get(&k).is_some_and(|s| s.week.days.iter().any(|d| d.entries.iter().any(|e| e.id == id))));
            if alive {
                leave();
            }
        });
    }

    let kd = key.clone();
    let idd = id.clone();
    let menu = {
        let (key, id) = (key.clone(), id.clone());
        Callback::new(move |_: ()| {
            let (pos, len) = ctx.weeks.with_untracked(|m| {
                let list = m.get(&key).map(|s| s.week.days[idx].entries.clone()).unwrap_or_default();
                (list.iter().position(|e| e.id == id).unwrap_or(0), list.len())
            });
            let mut items = vec![Item::new("Bearbeiten", "pencil", open_edit)];
            for (delta, label, icon, ok) in [(-1, "Nach oben", "arrow-up", pos > 0), (1, "Nach unten", "arrow-down", pos + 1 < len)] {
                if ok {
                    let (key, id) = (key.clone(), id.clone());
                    items.push(Item::new(label, icon, move || {
                        want_focus(&id);
                        ctx.edit_week(&key, |w| {
                            shift_entry(w, idx, &id, delta);
                        });
                    }));
                }
            }
            for to in (0..5).filter(|d| *d != idx) {
                let (key, id) = (key.clone(), id.clone());
                let mut it = Item::new(DAY_NAMES[to], "", move || move_to_day(ctx, key.clone(), id.clone(), to)).aria(format!("Auf {} verschieben", DAY_NAMES[to]));
                if items.len() == 1 + (pos > 0) as usize + (pos + 1 < len) as usize {
                    it = it.group("Auf anderen Tag verschieben");
                }
                items.push(it);
            }
            let (key, id) = (key.clone(), id.clone());
            items.push(Item::new("Löschen", "trash", move || delete_entry(ctx, key.clone(), id.clone())).danger());
            items
        })
    };

    let hint_id = format!("eh-{}", id);
    let view_card = {
        let save = save.clone();
        let cancel = cancel.clone();
        let on_key = on_key.clone();
        let (kd, idd) = (kd.clone(), idd.clone());
        move || {
            let (s1, c1, k1, k2) = (save.clone(), cancel.clone(), on_key.clone(), on_key.clone());
            let (kd, idd) = (kd.clone(), idd.clone());
            let hint_id = hint_id.clone();
            // Knoepfe nehmen den Fokus nicht (pointerdown ohne Standard): sonst speichert das Verlassen
            // des Textfelds schon vor „Abbrechen“
            let keep = |ev: web_sys::PointerEvent| ev.prevent_default();
            view! {
                <div class="e-card" node_ref=card on:focusout=on_focusout.clone()>
                    // Enter speichert: das sagen Name und Tastatur-Beschriftung (enterkeyhint),
                    // sonst erwarten Screenreader und Handy-Tastatur bei einer textarea einen Zeilenumbruch
                    <textarea class="e-text-in" rows="1" node_ref=field prop:value=text.get_untracked()
                        aria-label="Eintrag bearbeiten, Enter speichert, Esc verwirft" enterkeyhint="done" aria-describedby=hint_id.clone()
                        on:input=move |ev| {
                            text.set(event_target_value(&ev));
                            if let Some(el) = field.get_untracked() { super::widgets::autosize(&el); }
                        }
                        on:keydown=k1></textarea>
                    <span class="hbox e-hbox">
                        <input class="e-hours-in" type="text" inputmode="decimal" prop:value=hours.get_untracked()
                            aria-label="Stunden" enterkeyhint="done" title="Stunden (z. B. 1,5 oder 1:30)"
                            on:input=move |ev| hours.set(event_target_value(&ev)) on:keydown=k2/>
                        <span class="h-unit" aria-hidden="true">"h"</span>
                    </span>
                    <div class="e-bar">
                        <span class="e-keys" aria-hidden="true"><kbd>"Enter"</kbd>" speichert · "<kbd>"Esc"</kbd>" verwirft"</span>
                        {move || rest.get().map(|r| view! { <span class="rest-chip">{format!("Rest {} h", fmt_h(r))}</span> })}
                        <span class="e-acts">
                            <select class="e-day" aria-label="Tag" title="Auf einen anderen Tag verschieben"
                                prop:value=move || to_day.get().to_string()
                                on:change=move |ev| to_day.set(event_target_value(&ev).parse().unwrap_or(idx))
                                on:keydown=move |ev: web_sys::KeyboardEvent| if ev.key() == "Escape" { ev.prevent_default(); }>
                                {(0..5).map(|d| view! { <option value=d.to_string()>{DAY_NAMES[d]}</option> }).collect_view()}
                            </select>
                            <button type="button" class="icon-btn e-del" aria-label="Eintrag löschen" title="Löschen"
                                on:pointerdown=keep on:click=move |_| delete_entry(ctx, kd.clone(), idd.clone())>
                                <Icon name="trash"/>
                            </button>
                            <button type="button" class="btn ghost" on:pointerdown=keep on:click=move |_| c1(true)>"Abbrechen"</button>
                            <button type="button" class="btn primary" on:pointerdown=keep disabled=move || empty.get() on:click=move |_| s1(true)>"Fertig"</button>
                        </span>
                    </div>
                    <p class="e-hint" id=hint_id>
                        {move || if empty.get() {
                            "Leer – zum Löschen den Papierkorb nehmen.".to_string()
                        } else if text.with(|t| t.chars().count()) >= 160 {
                            "Lange Beschreibungen passen gut ins Thema der Woche.".to_string()
                        } else {
                            String::new()
                        }}
                    </p>
                </div>
            }
        }
    };

    let on_text_key = move |ev: web_sys::KeyboardEvent| {
        if ev.key() == "F2" {
            ev.prevent_default();
            open_edit();
        }
    };
    view! {
        <li class="entry" class:editing=move || editing.get() data-eid=id.clone()>
            {move || if editing.get() {
                view_card().into_any()
            } else {
                view! {
                    <button type="button" class="e-text" title="Bearbeiten (Enter oder F2)"
                        on:click=move |_| open_edit() on:keydown=on_text_key>{text.get_untracked()}</button>
                    <span class="e-hours" on:click=move |_| open_edit()>{format!("{} h", hours.get_untracked())}</span>
                    <MoreMenu label=label.clone() items=menu class="icon-btn e-more"/>
                }.into_any()
            }}
        </li>
    }
}

#[component]
fn Topic(key: String) -> impl IntoView {
    let ctx = ctx();
    let kt = key.clone();
    let title = Memo::new(move |_| ctx.weeks.with(|m| m.get(&kt).map(|s| s.week.topic_title.clone()).unwrap_or_default()));
    let kx = key.clone();
    let text = Memo::new(move |_| ctx.weeks.with(|m| m.get(&kx).map(|s| s.week.topic_text.clone()).unwrap_or_default()));
    // Das Textfeld zeigt nur den Fliesstext, die Anlagen stehen als Kacheln darunter
    let body = Memo::new(move |_| crate::attach::body(&text.get()));
    let k1 = key.clone();
    let k2 = key.clone();
    let chars = move || body.with(|t| t.chars().count());
    // waechst mit dem Text (field-sizing, sonst per Skript), nichts wird abgeschnitten
    let area = NodeRef::<html::Textarea>::new();
    Effect::new(move |_| {
        body.track();
        if let Some(el) = area.get() {
            request_animation_frame(move || super::widgets::autosize(&el));
        }
    });

    // Dateien auf die Karte ziehen oder ein Bild einfuegen: Anlage
    let ks = StoredValue::new(key.clone());
    let over = RwSignal::new(false);
    let over_timer = StoredValue::new_local(None::<TimeoutHandle>);
    let page_drag = super::attach::page_drag();
    let on_dragover = move |ev: web_sys::DragEvent| {
        if !super::attach::has_files(&ev) {
            return;
        }
        ev.prevent_default();
        if let Some(d) = ev.data_transfer() {
            d.set_drop_effect("copy");
        }
        super::attach::page_drag_tick();
        over.set(true);
        if let Some(h) = over_timer.try_update_value(|t| t.take()).flatten() {
            h.clear();
        }
        let h = set_timeout_with_handle(move || { let _ = over.try_set(false); }, std::time::Duration::from_millis(200)).ok();
        over_timer.set_value(h);
    };
    let on_drop = move |ev: web_sys::DragEvent| {
        if !super::attach::has_files(&ev) {
            return;
        }
        ev.prevent_default();
        over.set(false);
        super::attach::page_drag_end();
        super::attach::attach_files(ctx, &ks.get_value(), super::attach::dropped_files(&ev), false);
    };
    let on_paste = move |ev: web_sys::ClipboardEvent| {
        if let Some(f) = super::attach::pasted_image(&ev) {
            ev.prevent_default();
            super::attach::attach_files(ctx, &ks.get_value(), vec![f], true);
        }
    };
    let pd = page_drag.clone();
    let pd2 = page_drag.clone();
    view! {
        <section class="topic" id="topic" aria-labelledby="topic-h" class:drop-ready=move || page_drag.get() class:drop-over=move || over.get()
            on:dragover=on_dragover on:drop=on_drop on:paste=on_paste>
            {move || (pd.get() || over.get()).then(|| view! {
                <div class="drop-cover" aria-hidden="true">
                    <Icon name="paperclip"/>
                    <span>{move || if over.get() { "Loslassen zum Anhängen" } else { "Zum Anhängen hierher ziehen" }}</span>
                </div>
            })}
            <div class="topic-in">
            <div class="topic-side">
                <h3 id="topic-h">"Thema der Woche"</h3>
                <p class="topic-sub">"Arbeitsvorgang · erscheint im Nachweis"</p>
                <p class="topic-count">{move || format!("{} Zeichen", chars())}</p>
            </div>
            <div class="topic-main">
                // Titel als mitwachsende Textarea: am Handy bricht ein langer Titel um statt
                // abgeschnitten zu werden. Er bleibt einzeilig (Enter und Umbrueche werden zu nichts
                // bzw. Leerzeichen).
                <textarea class="topic-title" rows="1" placeholder="Worum ging es diese Woche vor allem?" aria-label="Titel des Themas"
                    enterkeyhint="next"
                    prop:value=move || title.get()
                    // Enter, das eine IME-Eingabe bestaetigt, springt nicht: Safari meldet es nach
                    // compositionend ohne isComposing, aber mit keyCode 229 (wie im Neu-Feld)
                    on:keydown=move |ev: web_sys::KeyboardEvent| if ev.key() == "Enter" && !ev.is_composing() && ev.key_code() != 229 {
                        ev.prevent_default();
                        if let Some(el) = area.get_untracked() {
                            let _ = el.focus();
                        }
                    }
                    on:input=move |ev| {
                        let raw = event_target_value(&ev);
                        let v = if raw.contains(['\n', '\r']) { raw.replace("\r\n", " ").replace(['\n', '\r'], " ") } else { raw.clone() };
                        if v != raw {
                            if let Some(el) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlTextAreaElement>().ok()) {
                                el.set_value(&v);
                            }
                        }
                        if let Some(el) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlTextAreaElement>().ok()) {
                            super::widgets::autosize(&el);
                        }
                        ctx.edit_week(&k1, |w| w.topic_title = v);
                    }></textarea>
                <textarea class="topic-text" rows="9" node_ref=area aria-label="Bericht zum Thema"
                    placeholder="Beschreib in eigenen Worten: Ausgangslage, was du gemacht hast, was du gelernt hast. Stichpunkte reichen."
                    prop:value=move || body.get()
                    on:input=move |ev| {
                        let v = event_target_value(&ev);
                        // die Anlagen bleiben, wie sie sind
                        ctx.edit_week(&k2, |w| w.topic_text = crate::attach::set_body(&w.topic_text, &v));
                        // eine getippte Zeile „- Anlage: [Titel](Ziel)“ wird zur Kachel und verschwindet
                        // aus dem Feld (sonst stuende sie doppelt da und liesse sich nicht wegloeschen)
                        let b = body.get_untracked();
                        if b != v {
                            if let Some(el) = area.get_untracked() {
                                el.set_value(&b);
                            }
                        }
                    }></textarea>
                <super::attach::TopicAtts key=key.clone() text=text/>
            </div>
            </div>
        </section>
        // Datei wird weiter oben gezogen: Hinweis unten am Fenster; darueber gezogen springt die
        // Seite zum Thema
        {move || (pd2.get() && !over.get()).then(|| view! {
            <div class="drop-hint" on:dragover=move |ev: web_sys::DragEvent| {
                ev.prevent_default();
                if let Some(t) = crate::util::document().get_element_by_id("topic") {
                    t.scroll_into_view();
                }
            }>
                <Icon name="arrow-down"/>
                <span>"Zum Anhängen auf „Thema der Woche“ ziehen"</span>
            </div>
        })}
    }
}

/// Jahresleiste: alle Wochen des Ausbildungsjahres in einer Zeile mit Monatsachse.
/// Ein Tabstopp, Pfeiltasten wandern (roving tabindex), Enter waehlt.
#[component]
fn YearStrip() -> impl IntoView {
    let ctx = ctx();
    let data = Memo::new(move |_| {
        let (sy, sk) = ctx.sel.get();
        let start = ctx.shared.with(|s| s.start_date());
        let done = ctx.shared.with(|s| s.weeks.clone());
        ctx.files.track();
        let index = ctx.week_index();
        let loaded: std::collections::BTreeMap<String, (bool, Status)> =
            ctx.weeks.with(|m| m.iter().map(|(k, s)| (k.clone(), (s.week.is_blank(), s.week.status))).collect());
        let ty = training_year(start, sy, sk).max(1);
        // erste Woche dieses Ausbildungsjahres suchen
        let (mut y, mut k) = iso_week_of(start);
        let mut guard = 0;
        while training_year(start, y, k) < ty && guard < 400 {
            (y, k) = next_week(y, k);
            guard += 1;
        }
        let today_key = iso_today_key();
        let mut out = vec![];
        let mut past = true;
        while training_year(start, y, k) == ty && out.len() < 54 {
            let key = week_key(y, k);
            if (y, k) == today_key {
                past = false;
            }
            let state = match loaded.get(&key) {
                Some((_, Status::Fertig)) => "done",
                Some((false, _)) => "draft",
                _ if done.get(&key).map(|s| s == "fertig").unwrap_or(false) => "done",
                _ if index.contains_key(&key) => "draft",
                _ if (y, k) == today_key => "draft",
                _ if past => "missing",
                _ => "future",
            };
            out.push((y, k, state));
            (y, k) = next_week(y, k);
        }
        (ty, out)
    });
    let count = move |st: &str| data.with(|d| d.1.iter().filter(|(_, _, s)| *s == st).count());
    // Monatsachse: Monat des Donnerstags (ISO), Beschriftung ueber der ersten Woche des Monats
    let months = Memo::new(move |_| {
        let weeks = data.get().1;
        let mut starts = vec![];
        let mut last = 0;
        for (i, (y, k, _)) in weeks.iter().enumerate() {
            let m = day_date(*y, *k, 3).month0() as usize + 1;
            if m != last {
                starts.push((i, MONTHS_SHORT[m - 1]));
                last = m;
            }
        }
        // Breite bis zum naechsten Monat (kurzer erster Monat: keine Ueberlappung)
        (0..starts.len())
            .map(|j| {
                let end = starts.get(j + 1).map(|n| n.0).unwrap_or(weeks.len());
                (starts[j].0, (end - starts[j].0).max(1), starts[j].1)
            })
            .collect::<Vec<_>>()
    });
    // roving tabindex: der Tabstopp liegt auf der zuletzt fokussierten, sonst auf der gewaehlten Woche
    let focus_idx = RwSignal::new(None::<usize>);
    Effect::new(move |_| {
        ctx.sel.track();
        focus_idx.set(None);
    });
    let cells = NodeRef::<html::Div>::new();
    let on_key = move |ev: web_sys::KeyboardEvent| {
        let k = ev.key();
        if !matches!(k.as_str(), "ArrowLeft" | "ArrowRight" | "Home" | "End") || ev.alt_key() || ev.ctrl_key() || ev.meta_key() {
            return;
        }
        let Some(c) = cells.get_untracked() else { return };
        let Ok(list) = c.query_selector_all("button.sq") else { return };
        let all: Vec<web_sys::HtmlElement> = (0..list.length()).filter_map(|i| list.item(i)).filter_map(|n| n.dyn_into().ok()).collect();
        if all.is_empty() {
            return;
        }
        let active = crate::util::document().active_element();
        let cur = all.iter().position(|e| active.as_ref().map(|a| a.is_same_node(Some(e.as_ref()))).unwrap_or(false)).unwrap_or(0);
        let next = match k.as_str() {
            "ArrowLeft" => cur.saturating_sub(1),
            "ArrowRight" => (cur + 1).min(all.len() - 1),
            "Home" => 0,
            _ => all.len() - 1,
        };
        ev.prevent_default();
        focus_idx.set(Some(next));
        let _ = all[next].focus();
    };
    let first_missing = move || data.with(|d| d.1.iter().find(|(_, _, s)| *s == "missing").map(|(y, k, _)| (*y, *k)));
    view! {
        <div class="strip card">
            <div class="strip-head">
                <span class="strip-title">{move || format!("{}. Ausbildungsjahr", data.get().0)}</span>
                <span class="legend">
                    <span><i class="lg done"></i>{move || format!("{} fertig", count("done"))}</span>
                    <span><i class="lg draft"></i>{move || format!("{} angefangen", count("draft"))}</span>
                    <span><i class="lg missing"></i>{move || format!("{} fehlt", count("missing"))}</span>
                </span>
                {move || {
                    let n = count("missing");
                    (n > 0).then(|| view! {
                        <button type="button" class="strip-missing" title="Zur ersten Woche ohne Eintrag"
                            on:click=move |_| if let Some((y, k)) = first_missing() { ctx.select_week(y, k) }>
                            <Icon name="alert-triangle"/>
                            {format!("{} {} ohne Eintrag", n, if n == 1 { "Woche" } else { "Wochen" })}
                        </button>
                    })
                }}
            </div>
            <div class="strip-cells" role="group" node_ref=cells on:keydown=on_key
                aria-label=move || format!("Wochen im {}. Ausbildungsjahr, Pfeiltasten wählen", data.get().0)
                style=move || data.with(|d| format!("--n:{}", d.1.len()))>
                {move || {
                    let sel = ctx.sel.get();
                    let list = data.get().1;
                    let sel_i = list.iter().position(|(y, k, _)| (*y, *k) == sel).unwrap_or(0);
                    let stop = focus_idx.get().unwrap_or(sel_i);
                    list.into_iter().enumerate().map(|(i, (y, k, st))| {
                        let what = match st { "done" => "fertig", "draft" => "angefangen", "missing" => "fehlt", _ => "kommt noch" };
                        let label = format!("KW {}, {}: {}", k, range_long(y, k), what);
                        let is_sel = (y, k) == sel;
                        view! {
                            <button type="button" class=format!("sq {}", st) class:sel=is_sel tabindex=if i == stop { "0" } else { "-1" }
                                aria-label=label.clone() title=label aria-current=is_sel.then_some("true") data-kw=k.to_string()
                                on:focus=move |_| focus_idx.set(Some(i))
                                on:click=move |_| ctx.select_week(y, k)>
                                <span>{k}</span>
                            </button>
                        }
                    }).collect_view()
                }}
            </div>
            <div class="strip-months" aria-hidden="true" style=move || data.with(|d| format!("--n:{}", d.1.len()))>
                {move || months.get().into_iter().map(|(i, n, m)| view! { <span style:grid-column=format!("{} / span {}", i + 1, n)>{m}</span> }).collect_view()}
            </div>
        </div>
    }
}

/// Druckansicht: Ausbildungsnachweis der gewaehlten Woche. Steht in `.print-root` der Shell,
/// damit Strg+P auch aus Notizen und Lernen den Nachweis druckt.
#[component]
pub fn PrintSheet() -> impl IntoView {
    let ctx = ctx();
    view! {
        <div class="print-sheet">
            {move || {
                let (y, k) = ctx.sel.get();
                let w = ctx.weeks.with(|m| m.get(&week_key(y, k)).map(|s| s.week.clone()))?;
                let s = ctx.shared.get();
                let ty = training_year(s.start_date(), y, k).max(1);
                Some(view! {
                    <h1>{format!("Ausbildungsnachweis Nr. {} – KW {} ({})", training_week_number(s.start_date(), y, k).max(1), k, y)}</h1>
                    <table class="print-meta">
                        <tr><td>"Name"</td><td>{s.name.clone()}</td><td>"Ausbildungsjahr"</td><td>{ty}</td></tr>
                        <tr><td>"Beruf"</td><td>{s.profession.clone()}</td><td>"Zeitraum"</td><td>{range_label(y, k)}</td></tr>
                        <tr><td>"Betrieb"</td><td>{s.company.clone()}</td><td>"Stunden"</td><td>{format!("{} von {} h", fmt_h(w.total()), fmt_h(w.target()))}</td></tr>
                    </table>
                    <table class="print-days">
                        <thead><tr><th>"Tag"</th><th>"Tätigkeiten"</th><th>"Std."</th></tr></thead>
                        <tbody>
                            {(0..5).map(|i| {
                                let d = w.days[i].clone();
                                view! {
                                    <tr>
                                        <td>{DAY_NAMES[i]}<br/>{de_short(day_date(y, k, i))}<br/><small>{d.kind.label()}</small></td>
                                        <td>
                                            {if d.entries.is_empty() { view! { <span>{if d.kind.is_absence() { d.kind.label() } else { "–" }}</span> }.into_any() } else {
                                                view! { <ul>{d.entries.iter().map(|e| view! { <li>{e.text.clone()}</li> }).collect_view()}</ul> }.into_any()
                                            }}
                                        </td>
                                        <td>{fmt_h(d.total())}</td>
                                    </tr>
                                }
                            }).collect_view()}
                        </tbody>
                    </table>
                    {(!w.topic_title.trim().is_empty() || !w.topic_text.trim().is_empty()).then(|| {
                        // Fliesstext, darunter immer die nummerierte Liste der Anlagen
                        let (body, atts) = crate::attach::split(&w.topic_text);
                        let body = crate::attach::print_text(body.trim());
                        view! {
                            <h2>{format!("Thema der Woche: {}", w.topic_title)}</h2>
                            {(!body.is_empty()).then(|| view! { <p class="print-topic">{body}</p> })}
                            {(!atts.is_empty()).then(|| view! { <p class="print-atts">{crate::attach::print_list(&atts)}</p> })}
                        }
                    })}
                    <div class="signs">
                        <div>"Datum, Unterschrift Auszubildende/r"</div>
                        <div>"Datum, Unterschrift Ausbilder/in"</div>
                    </div>
                })
            }}
        </div>
    }
}
