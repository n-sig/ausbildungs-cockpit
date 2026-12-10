//! Berichtsheft: eine Woche, fuenf Tage, Thema der Woche. Speichert von selbst.

use crate::state::*;
use crate::util::*;
use crate::week::*;
use leptos::html;
use leptos::prelude::*;

fn sel_key(ctx: Ctx) -> String {
    let (y, k) = ctx.sel.get();
    week_key(y, k)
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
    let remeasure = || request_animation_frame(|| super::widgets::autosize_all("textarea.e-text-in, textarea.topic-text"));
    let resize = window_event_listener(leptos::ev::resize, move |_| remeasure());
    on_cleanup(move || resize.remove());
    Effect::new(move |_| {
        if ctx.tab.get() == Tab::Woche {
            remeasure();
        }
    });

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

    let copy_week = move |_| {
        if let Some(w) = week.get_untracked() {
            copy_text(&week_plain(&w));
            ctx.toast("success", "Woche als Text kopiert, zum Beispiel für e-bizA oder eine Mail.");
        }
    };
    let print = move |_| {
        let _ = crate::util::window().print();
    };
    let toggle_status = move |_| {
        let k = key.get_untracked();
        ctx.edit_week(&k, |w| {
            w.status = if w.status == Status::Fertig { Status::Entwurf } else { Status::Fertig };
        });
    };

    view! {
        <div class="week-head card">
            <div class="week-nav">
                <button class="icon-btn" title="Vorige Woche" on:click=move |_| go(-1)>"‹"</button>
                <div class="week-title">
                    <h2>{move || { let (_, k) = ctx.sel.get(); format!("KW {}", k) }}</h2>
                    <div class="muted">{move || { let (y, k) = ctx.sel.get(); range_label(y, k) }} " · " {info}</div>
                </div>
                <button class="icon-btn" title="Nächste Woche" on:click=move |_| go(1)>"›"</button>
                <Show when=move || !is_current()>
                    <button class="btn small" on:click=today>"Heute"</button>
                </Show>
            </div>
            <div class="week-sum">
                {move || week.get().map(|w| {
                    let total = w.total();
                    let target = w.target().max(0.01);
                    let pct = (total / target * 100.0).min(100.0);
                    view! {
                        <div class="sum-line"><strong>{fmt_h(total)}</strong>" von "{fmt_h(w.target())}" h"</div>
                        <div class="bar"><div class="bar-fill" style:width=format!("{:.0}%", pct)></div></div>
                    }
                })}
            </div>
            <div class="week-actions">
                {move || week.get().map(|w| {
                    let done = w.status == Status::Fertig;
                    view! {
                        <button class=if done { "btn small ok" } else { "btn small" } on:click=toggle_status
                            title="Fertige Wochen sind in der Jahresleiste grün.">
                            {if done { "✓ Fertig" } else { "Als fertig markieren" }}
                        </button>
                    }
                })}
                <button class="btn small" on:click=move |_| imp_open.set(true)
                    title="Woche aus einer Antwort von Copilot oder aus einer Datei übernehmen">"Importieren"</button>
                <button class="btn small" on:click=copy_week title="Ganze Woche als Text kopieren">"Kopieren"</button>
                <button class="btn small" on:click=print title="Als Ausbildungsnachweis drucken oder als PDF speichern">"Drucken"</button>
            </div>
        </div>
        <YearStrip/>
        {move || {
            let k = key.get();
            view! { <WeekBody key=k/> }
        }}
        <PrintSheet/>
        <Show when=move || imp_open.get()>
            <super::import::ImportDialog open=imp_open text=imp_text/>
        </Show>
        <datalist id="recent-entries">
            {move || recent_texts(ctx).into_iter().map(|t| view! { <option value=t></option> }).collect_view()}
        </datalist>
    }
}

/// Zuletzt benutzte Taetigkeiten als Vorschlaege beim Tippen.
fn recent_texts(ctx: Ctx) -> Vec<String> {
    ctx.weeks.with(|m| {
        let mut seen = std::collections::BTreeSet::new();
        let mut out = vec![];
        for s in m.values().rev() {
            for d in &s.week.days {
                for e in d.entries.iter().rev() {
                    let t = e.text.trim().to_string();
                    if t.len() > 2 && seen.insert(t.to_lowercase()) {
                        out.push(t);
                    }
                    if out.len() >= 60 {
                        return out;
                    }
                }
            }
        }
        out
    })
}

#[component]
fn WeekBody(key: String) -> impl IntoView {
    let ctx = ctx();
    let k = key.clone();
    let loaded = Memo::new(move |_| ctx.weeks.with(|m| m.get(&k).map(|s| s.loaded || s.dirty).unwrap_or(false)));
    let k2 = key.clone();
    view! {
        <Show when=move || loaded.get() fallback=|| view! { <div class="card loading">"Woche wird geladen …"</div> }>
            <div class="days">
                {(0..5).map(|i| view! { <DayCard key=k2.clone() idx=i/> }).collect_view()}
            </div>
            <Topic key=k2.clone()/>
        </Show>
    }
}

#[component]
fn DayCard(key: String, idx: usize) -> impl IntoView {
    let ctx = ctx();
    let k = key.clone();
    let day = Memo::new(move |_| ctx.weeks.with(|m| m.get(&k).map(|s| s.week.days[idx].clone()).unwrap_or_default()));
    let (y, kw) = split_key(&key).unwrap_or((2026, 1));
    let date = day_date(y, kw, idx);
    let is_today = date == today();

    let text = RwSignal::new(String::new());
    let hours = RwSignal::new("1".to_string());
    let input = NodeRef::<html::Input>::new();

    let k_add = key.clone();
    let add = move || {
        let t = text.get_untracked().trim().to_string();
        if t.is_empty() {
            return;
        }
        let h = parse_hours(&hours.get_untracked()).unwrap_or(1.0);
        ctx.edit_week(&k_add, |w| {
            w.days[idx].entries.push(crate::week::Entry { id: new_id(), text: t, hours: h });
        });
        text.set(String::new());
        if let Some(i) = input.get() {
            i.set_value("");
            let _ = i.focus();
        }
    };
    let add2 = add.clone();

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
    view! {
        <section class=move || format!("day card kind-{}{}", day.get().kind.key(), if is_today { " today" } else { "" })>
            <header class="day-head">
                <div class="day-name">
                    <strong>{DAY_NAMES[idx]}</strong>
                    <span class="muted">" " {de_short(date)}</span>
                    {is_today.then(|| view! { <span class="pill">"heute"</span> })}
                    <super::material::MaterialButton key=key.clone() idx=idx/>
                </div>
                <select class="kind" on:change=set_kind prop:value=move || day.get().kind.key().to_string() title="Art des Tages">
                    {DayKind::ALL.iter().map(|k| view! { <option value=k.key()>{k.label()}</option> }).collect_view()}
                </select>
                <span class="day-sum" class:met=move || { let d = day.get(); d.total() + 0.001 >= d.target }>
                    {move || { let d = day.get(); format!("{} / {} h", fmt_h(d.total()), fmt_h(d.target)) }}
                </span>
                <button class="icon-btn small" title="Tag als Text kopieren" on:click=copy_day>"📋"</button>
            </header>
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
            <form class="add" on:submit=move |ev| { ev.prevent_default(); add2(); }>
                <input
                    node_ref=input
                    type="text"
                    list="recent-entries"
                    placeholder=move || if day.get().kind == DayKind::Schule { "Fach / Lernfeld und Thema …" } else { "Was hast du gemacht?" }
                    on:input=move |ev| text.set(event_target_value(&ev))
                />
                <input class="h" type="text" inputmode="decimal" title="Stunden (z. B. 1,5 oder 1:30)"
                    prop:value=move || hours.get() on:input=move |ev| hours.set(event_target_value(&ev))/>
                <span class="h-unit">"h"</span>
                <button class="btn small primary" type="submit" title="Eintrag hinzufügen">"+"</button>
            </form>
        </section>
    }
}

#[component]
fn EntryRow(key: String, idx: usize, entry: crate::week::Entry) -> impl IntoView {
    let ctx = ctx();
    let editing = RwSignal::new(false);
    let text = RwSignal::new(entry.text.clone());
    let hours = RwSignal::new(fmt_h(entry.hours));
    let id = entry.id.clone();

    let k1 = key.clone();
    let id1 = id.clone();
    let (orig_text, orig_hours) = (entry.text.clone(), entry.hours);
    let commit = move || {
        // Eintraege sind einzeilig: eingefuegte Zeilenumbrueche werden zu Leerzeichen
        let t = single_line(&text.get_untracked());
        let h = parse_hours(&hours.get_untracked());
        editing.set(false);
        // leerer Text oder unlesbare Stunden: alten Wert wieder anzeigen
        if h.is_none() {
            hours.set(fmt_h(orig_hours));
        }
        if t.is_empty() {
            text.set(orig_text.clone());
            return;
        }
        let id = id1.clone();
        ctx.edit_week(&k1, |w| {
            if let Some(e) = w.days[idx].entries.iter_mut().find(|e| e.id == id) {
                e.text = t;
                if let Some(h) = h {
                    e.hours = h;
                }
            }
        });
    };
    let commit2 = commit.clone();
    let k2 = key.clone();
    let id2 = id.clone();
    let remove = move |_| {
        let id = id2.clone();
        ctx.edit_week(&k2, |w| w.days[idx].entries.retain(|e| e.id != id));
    };
    let k3 = key.clone();
    let id3 = id.clone();
    let move_up = move |_| {
        let id = id3.clone();
        ctx.edit_week(&k3, |w| {
            let list = &mut w.days[idx].entries;
            if let Some(p) = list.iter().position(|e| e.id == id) {
                if p > 0 {
                    list.swap(p, p - 1);
                }
            }
        });
    };
    let on_key = move |ev: web_sys::KeyboardEvent| {
        // Enter bestaetigt eine laufende Eingabe (IME, z. B. Japanisch) und speichert nicht.
        // Safari meldet dieses Enter nach compositionend ohne isComposing, aber mit keyCode 229.
        if ev.is_composing() || ev.key_code() == 229 {
            return;
        }
        // Enter speichert, auch mit Umschalt: ein Eintrag hat keine Zeilenumbrueche
        if ev.key() == "Enter" {
            ev.prevent_default();
            commit2();
        } else if ev.key() == "Escape" {
            text.set(entry.text.clone());
            hours.set(fmt_h(entry.hours));
            editing.set(false);
        }
    };
    let on_key2 = on_key.clone();
    let commit3 = commit.clone();
    // Bearbeiten: Feld waechst mit, der ganze Text ist sichtbar, der Cursor steht am Ende
    let field = NodeRef::<html::Textarea>::new();
    Effect::new(move |_| {
        if let Some(el) = field.get() {
            // erst wenn das Feld im Dokument steht und seinen Text hat
            request_animation_frame(move || {
                super::widgets::autosize(&el);
                let _ = el.focus();
                let end = el.value().encode_utf16().count() as u32;
                let _ = el.set_selection_range(end, end);
            });
        }
    });
    view! {
        <li class="entry" class:editing=move || editing.get()>
            {move || if editing.get() {
                let ok = on_key.clone();
                let ok2 = on_key2.clone();
                let c = commit3.clone();
                // Enter speichert: das sagen Name und Tastatur-Beschriftung (enterkeyhint),
                // sonst erwarten Screenreader und Handy-Tastatur bei einer textarea einen Zeilenumbruch
                view! {
                    <textarea class="e-text-in" rows="1" node_ref=field prop:value=text.get_untracked()
                        aria-label="Eintrag bearbeiten, Enter speichert" enterkeyhint="done"
                        on:input=move |ev| {
                            text.set(event_target_value(&ev));
                            if let Some(el) = field.get_untracked() { super::widgets::autosize(&el); }
                        }
                        on:keydown=ok></textarea>
                    <input class="e-hours-in" type="text" inputmode="decimal" prop:value=hours.get_untracked()
                        aria-label="Stunden" enterkeyhint="done"
                        on:input=move |ev| hours.set(event_target_value(&ev)) on:keydown=ok2/>
                    <button class="icon-btn small" title="Übernehmen" on:click=move |_| c()>"✓"</button>
                }.into_any()
            } else {
                view! {
                    <span class="e-text" title="Klicken zum Bearbeiten" on:click=move |_| editing.set(true)>{text.get_untracked()}</span>
                    <span class="e-hours" on:click=move |_| editing.set(true)>{format!("{} h", hours.get_untracked())}</span>
                    <span class="e-tools">
                        <button class="icon-btn tiny" title="Nach oben" on:click=move_up.clone()>"↑"</button>
                        <button class="icon-btn tiny danger" title="Löschen" on:click=remove.clone()>"×"</button>
                    </span>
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
    let k1 = key.clone();
    let k2 = key.clone();
    let chars = move || text.with(|t| t.chars().count());
    // waechst mit dem Text (field-sizing, sonst per Skript), nichts wird abgeschnitten
    let area = NodeRef::<html::Textarea>::new();
    Effect::new(move |_| {
        text.track();
        if let Some(el) = area.get() {
            request_animation_frame(move || super::widgets::autosize(&el));
        }
    });
    view! {
        <section class="card topic">
            <h3>"Thema der Woche" <span class="muted small">" (Arbeitsvorgang / ausführlicher Bericht)"</span></h3>
            <input class="topic-title" type="text" placeholder="Worum ging es diese Woche vor allem?"
                prop:value=move || title.get()
                on:input=move |ev| { let v = event_target_value(&ev); ctx.edit_week(&k1, |w| w.topic_title = v); }/>
            <textarea class="topic-text" rows="9" node_ref=area
                placeholder="Beschreib in eigenen Worten: Ausgangslage, was du gemacht hast, was du gelernt hast. Stichpunkte reichen."
                prop:value=move || text.get()
                on:input=move |ev| {
                    let v = event_target_value(&ev);
                    ctx.edit_week(&k2, |w| w.topic_text = v);
                }></textarea>
            <div class="muted small right">{move || format!("{} Zeichen", chars())}</div>
        </section>
    }
}

/// Leiste mit allen Wochen des aktuellen Ausbildungsjahres.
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
    let missing = move || data.get().1.iter().filter(|(_, _, s)| *s == "missing").count();
    view! {
        <div class="strip card">
            <div class="strip-head">
                <span>{move || format!("{}. Ausbildungsjahr", data.get().0)}</span>
                {move || {
                    let n = missing();
                    (n > 0).then(|| view! { <span class="pill warn">{format!("{} {} ohne Eintrag", n, if n == 1 { "Woche" } else { "Wochen" })}</span> })
                }}
                <span class="legend"><i class="sq done"></i>"fertig" <i class="sq draft"></i>"angefangen" <i class="sq missing"></i>"fehlt"</span>
            </div>
            <div class="strip-cells">
                {move || {
                    let sel = ctx.sel.get();
                    data.get().1.into_iter().map(|(y, k, st)| {
                        let title = format!("KW {} ({}) – {}", k, range_label(y, k), match st { "done" => "fertig", "draft" => "angefangen", "missing" => "fehlt", _ => "kommt noch" });
                        view! {
                            <button class=format!("sq {}", st) class:sel=(y, k) == sel title=title on:click=move |_| ctx.select_week(y, k)>
                                <span>{k}</span>
                            </button>
                        }
                    }).collect_view()
                }}
            </div>
        </div>
    }
}

/// Druckansicht: Ausbildungsnachweis der gewaehlten Woche.
#[component]
fn PrintSheet() -> impl IntoView {
    let ctx = ctx();
    view! {
        <div class="print-only">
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
                    {(!w.topic_title.trim().is_empty() || !w.topic_text.trim().is_empty()).then(|| view! {
                        <h2>{format!("Thema der Woche: {}", w.topic_title)}</h2>
                        <p class="print-topic">{crate::material::print_text(&w.topic_text)}</p>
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
