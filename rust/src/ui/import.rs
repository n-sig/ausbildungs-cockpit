//! Woche aus Copilot uebernehmen: Prompt kopieren, Antwort einfuegen oder Datei
//! waehlen, Vorschau pruefen, uebernehmen. Uebernommen wird immer als Entwurf.

use crate::import::{self, Mode, Parsed, PromptInfo};
use crate::state::*;
use crate::util::*;
use crate::week::*;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;

const MAX_FILE: f64 = 5_000_000.0;

#[component]
pub fn ImportDialog(open: RwSignal<bool>, text: RwSignal<String>) -> impl IntoView {
    let ctx = ctx();
    let close = move || open.set(false);
    let key = Memo::new(move |_| {
        let (y, k) = ctx.sel.get();
        week_key(y, k)
    });
    let week = Memo::new(move |_| ctx.weeks.with(|m| m.get(&key.get()).filter(|s| s.loaded || s.dirty).map(|s| s.week.clone())));

    let prompt = Memo::new(move |_| {
        let (y, k) = ctx.sel.get();
        let (prof, start, targets) = ctx.shared.with(|s| (s.profession.clone(), s.start_date(), s.targets));
        let w = week.get();
        let targets = w.as_ref().map(|w| std::array::from_fn(|i| w.days[i].target)).unwrap_or(targets);
        let known = w
            .as_ref()
            .map(|w| std::array::from_fn(|i| Some(w.days[i].kind).filter(|k| *k != DayKind::Betrieb)))
            .unwrap_or([None; 5]);
        let filled = w.as_ref().map(|w| std::array::from_fn(|i| !w.days[i].entries.is_empty())).unwrap_or([false; 5]);
        import::copilot_prompt(&PromptInfo { year: y, kw: k, profession: &prof, training_year: training_year(start, y, k), targets, known, filled })
    });

    let parsed = Memo::new(move |_| {
        let t = text.get();
        if t.trim().is_empty() {
            return None;
        }
        let sel = ctx.sel.get();
        Some(import::parse(&t).map(|p| {
            let target = import::resolve_week(&p, import::kw_hint(&t), sel);
            (p, target)
        }))
    });

    let copy_prompt = move |_| {
        copy_text(&prompt.get_untracked());
        ctx.toast("success", "Prompt kopiert. Jetzt im Copilot deines Betriebs einfügen, am besten in einem neuen Chat.");
    };

    let apply = move |mode: Mode| {
        let Some(Ok((p, target))) = parsed.get_untracked() else { return };
        if target != ctx.sel.get_untracked() {
            return;
        }
        let Some(w) = week.get_untracked() else { return };
        if mode == Mode::Ersetzen {
            let hit = import::replaced_days(&w, &p);
            let topic = import::topic_replaced(&w, &p);
            let mut what = vec![];
            if !hit.is_empty() {
                let names: Vec<&str> = hit.iter().map(|i| DAY_NAMES[*i]).collect();
                let list = match names.split_last() {
                    Some((last, rest)) if !rest.is_empty() => format!("{} und {}", rest.join(", "), last),
                    _ => names.join(""),
                };
                what.push(format!("die vorhandenen Einträge am {}", list));
            }
            if topic {
                what.push("dein Thema der Woche".to_string());
            }
            if !what.is_empty() && !confirm(&format!("Ersetzen überschreibt {} mit dem Import.\n\nFortfahren?", what.join(" und "))) {
                return;
            }
        }
        let before: usize = w.days.iter().map(|d| d.entries.len()).sum();
        let after = import::apply(&w, &p, mode, new_id);
        if import::changes_nothing(&w, &after) {
            // nichts Neues: die Woche bleibt, auch ihr Status
            text.set(String::new());
            open.set(false);
            ctx.toast("info", "Nichts Neues gefunden, die Woche bleibt, wie sie ist.");
            return;
        }
        let now: usize = after.days.iter().map(|d| d.entries.len()).sum();
        let n = if mode == Mode::Ergaenzen { now.saturating_sub(before) } else { p.entry_count() };
        ctx.edit_week(&key.get_untracked(), move |wk| *wk = after);
        text.set(String::new());
        open.set(false);
        ctx.toast(
            "success",
            format!(
                "KW {} übernommen ({} {}). Lies jeden Eintrag noch einmal, bevor du die Woche als fertig markierst.",
                w.kw,
                n,
                if n == 1 { "Eintrag" } else { "Einträge" }
            ),
        );
    };

    let dialog = NodeRef::<html::Div>::new();
    // Nach dem Einfuegen die Vorschau ins Bild holen: sie entsteht sonst unterhalb
    // des sichtbaren Bereichs, und man sieht keine Reaktion
    let show_preview = move || {
        request_animation_frame(move || {
            let Some(d) = dialog.get_untracked() else { return };
            let (found, block) = match d.query_selector(".imp-preview").ok().flatten() {
                Some(el) => (Some(el), web_sys::ScrollLogicalPosition::Start),
                None => (d.query_selector(".imp-err").ok().flatten(), web_sys::ScrollLogicalPosition::Nearest),
            };
            if let Some(el) = found {
                // weich nur, wenn das System Bewegung nicht reduziert haben will
                let calm = crate::util::window()
                    .match_media("(prefers-reduced-motion: reduce)")
                    .ok()
                    .flatten()
                    .is_some_and(|m| m.matches());
                let opts = web_sys::ScrollIntoViewOptions::new();
                opts.set_behavior(if calm { web_sys::ScrollBehavior::Auto } else { web_sys::ScrollBehavior::Smooth });
                opts.set_block(block);
                el.scroll_into_view_with_scroll_into_view_options(&opts);
            }
        });
    };
    // Einfuegen im Textfeld: nur zur Vorschau springen, wenn sie dadurch erst entsteht.
    // Wer im Text korrigiert oder eine weitere Antwort anhaengt, behaelt das Feld im Bild.
    let has_preview = move || dialog.get_untracked().and_then(|d| d.query_selector(".imp-preview").ok().flatten()).is_some();

    let file_input = NodeRef::<html::Input>::new();
    let drag = RwSignal::new(false);
    let load_file = move |file: web_sys::File| {
        let name = file.name();
        if file.size() > MAX_FILE {
            ctx.toast("error", format!("„{}“ ist zu groß für eine Woche.", name));
            return;
        }
        let lower = name.to_lowercase();
        if [".doc", ".pdf", ".xlsx", ".pptx", ".rtf", ".odt"].iter().any(|e| lower.ends_with(e)) {
            ctx.toast("warn", "Das Cockpit liest Text (.txt, .md) und Word (.docx). Bei anderen Dateien kopier den Text und füge ihn ein.");
            return;
        }
        spawn_local(async move {
            let Some(bytes) = crate::ui::widgets::file_bytes(&file).await else {
                ctx.toast("error", format!("„{}“ ließ sich nicht lesen.", name));
                return;
            };
            // Word-Dateien sind ZIP-Archive (PK 03 04); alles andere als Text lesen
            let content = if bytes.starts_with(b"PK\x03\x04") {
                match import::docx_text(&bytes) {
                    Ok(t) => t,
                    Err(_) if !lower.ends_with(".docx") => import::decode_text(&bytes),
                    Err(e) => {
                        ctx.toast("error", e);
                        return;
                    }
                }
            } else {
                import::decode_text(&bytes)
            };
            text.set(content);
            show_preview();
        });
    };

    let go_to = move |(y, k): (i32, u32)| ctx.select_week(y, k);

    // Escape schliesst, egal wo der Fokus ist; das Fenster bekommt beim Oeffnen den Fokus
    let esc = window_event_listener(leptos::ev::keydown, move |ev| {
        if ev.key() == "Escape" {
            close();
        }
    });
    on_cleanup(move || esc.remove());
    Effect::new(move |_| {
        if let Some(d) = dialog.get() {
            let _ = d.focus();
        }
    });

    // Einfuegen ausserhalb des Textfelds: Text uebernehmen statt Screenshot hochladen
    let on_paste = move |ev: web_sys::ClipboardEvent| {
        if in_field(ev.target()) {
            // der Browser fuegt selbst ein
            if !has_preview() {
                show_preview();
            }
            return;
        }
        ev.prevent_default();
        let t = ev.clipboard_data().and_then(|d| d.get_data("text/plain").ok()).unwrap_or_default();
        if t.trim().is_empty() {
            ctx.toast("warn", "Hier geht nur Text, eine Text- oder Word-Datei. Bilder kannst du unter Notizen einfügen.");
        } else {
            text.set(t);
            show_preview();
        }
    };
    // Datei irgendwo im Fenster ablegen (sonst oeffnet der Browser sie und das Cockpit ist weg)
    let on_drop = move |ev: web_sys::DragEvent| {
        drag.set(false);
        let dt = ev.data_transfer();
        if let Some(f) = dt.as_ref().and_then(|d| d.files()).and_then(|f| f.get(0)) {
            ev.prevent_default();
            load_file(f);
            return;
        }
        // gezogener Text: im Textfeld fuegt der Browser ihn selbst ein, sonst hier uebernehmen
        if in_field(ev.target()) {
            if !has_preview() {
                show_preview();
            }
            return;
        }
        ev.prevent_default();
        if let Some(t) = dt.and_then(|d| d.get_data("text/plain").ok()).filter(|t| !t.trim().is_empty()) {
            text.set(t);
            show_preview();
        }
    };

    view! {
        <div class="modal-back" on:click=move |_| close()
            on:dragover=move |ev: web_sys::DragEvent| {
                // Text ueber dem Textfeld: der Browser fuegt ihn selbst ein
                if in_field(ev.target()) && !has_files(&ev) {
                    return;
                }
                ev.prevent_default();
                drag.set(true);
            }
            on:dragleave=move |_| drag.set(false)
            on:drop=on_drop>
            <div class="modal imp" role="dialog" aria-modal="true" aria-label="Woche aus Copilot übernehmen" tabindex="-1" node_ref=dialog
                on:click=|ev| ev.stop_propagation()
                on:paste=on_paste>
                <header class="modal-head">
                    <h2>"Woche aus Copilot übernehmen"</h2>
                    <button class="icon-btn" aria-label="Schließen" on:click=move |_| close()>"×"</button>
                </header>

                <section>
                    <h3>"1. Prompt kopieren"</h3>
                    <p class="small muted">
                        {move || { let (y, k) = ctx.sel.get(); format!("Der Prompt gilt für KW {} ({}). ", k, range_label(y, k)) }}
                        "Copilot sucht damit in Kalender, Mails und Teams, was du in der Woche gemacht hast, und schreibt die Einträge in einem festen Format."
                    </p>
                    <div class="imp-row">
                        <button class="btn primary" on:click=copy_prompt>"Prompt kopieren"</button>
                        <span class="muted small">{move || format!("{} Zeichen", prompt.with(|p| p.chars().count()))}</span>
                    </div>
                    <details class="imp-more">
                        <summary>"Prompt ansehen"</summary>
                        <pre class="imp-prompt">{move || prompt.get()}</pre>
                    </details>
                    <details class="imp-more">
                        <summary>"Copilot findet nichts?"</summary>
                        <ul class="small">
                            <li>"Schau in Copilot unter deinem Namen: Steht dort „Premium“, kann Copilot Kalender, Mails und Teams lesen, solange der Schalter „Work IQ“ an ist."</li>
                            <li>"Bei „Basic“ sieht Copilot deine Arbeitsdaten nicht. Dann nimm Copilot in Outlook (im Web oder im neuen Outlook; kennt Postfach und Kalender, Teams-Chats meist nicht) oder schreib am Ende des Prompts unter „Meine Stichpunkte“, was du an jedem Tag gemacht hast."</li>
                            <li>"Arbeiten ohne Spur in Mails oder Kalender (Serverraum, Hardware, Konsole) kennt Copilot nicht. Die gehören in deine Stichpunkte."</li>
                            <li>"Fang jede Woche einen neuen Chat an. Ob du Copilot dafür nutzen darfst, klärst du am besten kurz mit deiner Ausbilderin oder deinem Ausbilder."</li>
                        </ul>
                    </details>
                </section>

                <section>
                    <h3>"2. Antwort einfügen"</h3>
                    <textarea class="imp-text" class:dragging=move || drag.get() rows="8" spellcheck="false"
                        placeholder="Antwort von Copilot hier einfügen – am einfachsten mit dem Kopieren-Knopf an ihrem Codeblock. Der ganze Chat geht auch."
                        prop:value=move || text.get()
                        on:input=move |ev| text.set(event_target_value(&ev))></textarea>
                    <div class="imp-row">
                        <button class="btn small" on:click=move |_| { if let Some(i) = file_input.get() { i.click(); } }>"Datei wählen"</button>
                        <span class="muted small">"Text (.txt, .md) oder Word (.docx), auch per Ziehen"</span>
                        <Show when=move || !text.with(|t| t.is_empty())>
                            <button class="btn small" on:click=move |_| text.set(String::new())>"Leeren"</button>
                        </Show>
                        <input type="file" accept=".txt,.md,.text,.docx,text/plain" node_ref=file_input style="display:none"
                            on:change=move |ev| {
                                let input: web_sys::HtmlInputElement = event_target(&ev);
                                if let Some(f) = input.files().and_then(|f| f.get(0)) { load_file(f); }
                                input.set_value("");
                            }/>
                    </div>
                </section>

                {move || parsed.get().map(|r| match r {
                    Err(e) => view! { <section><p class="imp-err">{e}</p></section> }.into_any(),
                    Ok((p, target)) => {
                        let sel = ctx.sel.get();
                        let w = week.get();
                        preview(p, target, sel, w, go_to).into_any()
                    }
                })}
                // direkt im Dialog statt in der Vorschau: so klebt die Leiste im ganzen
                // Dialog unten, auch wenn man oben bei Schritt 1 oder 2 ist
                {move || parsed.with(|r| match r { Some(Ok((_, target))) => Some(*target), _ => None }).map(|target| {
                    let w = week.get();
                    actions(target != ctx.sel.get(), w.map(|w| !w.is_blank()), apply, close)
                })}
            </div>
        </div>
    }
}

/// Werden Dateien gezogen?
fn has_files(ev: &web_sys::DragEvent) -> bool {
    ev.data_transfer().map(|d| d.types().includes(&"Files".into(), 0)).unwrap_or(false)
}

/// Liegt das Ziel eines Ereignisses in einem Eingabefeld?
fn in_field(target: Option<web_sys::EventTarget>) -> bool {
    target
        .and_then(|t| wasm_bindgen::JsCast::dyn_into::<web_sys::Element>(t).ok())
        .map(|el| matches!(el.tag_name().to_lowercase().as_str(), "textarea" | "input"))
        .unwrap_or(false)
}

fn preview(
    p: Parsed,
    target: (i32, u32),
    sel: (i32, u32),
    week: Option<Week>,
    go_to: impl Fn((i32, u32)) + Copy + 'static,
) -> impl IntoView {
    let other = target != sel;
    let (y, k) = sel;
    let existing: usize = week.as_ref().map(|w| w.days.iter().map(|d| d.entries.len()).sum()).unwrap_or(0);
    // auch Thema, Tagesarten und Notizen zaehlen als Vorhandenes
    let has_content = week.as_ref().map(|w| !w.is_blank()).unwrap_or(false);
    let own_topic = week.as_ref().map(|w| !w.topic_title.trim().is_empty() || !w.topic_text.trim().is_empty()).unwrap_or(false);
    let days = (0..5)
        .map(|i| {
            let date = de_short(day_date(target.0, target.1, i));
            let cur_target = week.as_ref().filter(|_| !other).map(|w| w.days[i].target);
            let body = match &p.days[i] {
                None => view! { <span class="muted small">"bleibt, wie er ist"</span> }.into_any(),
                Some(d) => {
                    let empty = d.entries.is_empty();
                    // ein blosses "Betrieb" ohne Eintraege aendert nichts
                    let kind = d.kind.filter(|k| !(empty && *k == DayKind::Betrieb)).map(|k| k.label());
                    let sum = cur_target.and_then(|t| import::day_sum_note(d, t));
                    let hint = match d.kind {
                        _ if !empty => "",
                        Some(DayKind::Schule) => " Themen trägst du selbst ein",
                        Some(k) if k.is_absence() => "",
                        _ => " Nichts gefunden, der Tag bleibt, wie er ist",
                    };
                    view! {
                        {kind.map(|k| view! { <span class="imp-kind">{k}</span> })}
                        {(!hint.is_empty()).then(|| view! { <span class="muted small">{hint}</span> })}
                        <ul>
                            {d.entries.iter().map(|(t, h)| view! {
                                <li><span class="imp-h">{format!("{} h", fmt_h(*h))}</span><span>{t.clone()}</span></li>
                            }).collect_view()}
                        </ul>
                        {sum.map(|s| view! { <div class="imp-warn">{s}</div> })}
                    }
                    .into_any()
                }
            };
            view! {
                <tr>
                    <th>{DAY_NAMES[i]}<small>{date}</small></th>
                    <td>{body}</td>
                </tr>
            }
        })
        .collect_view();
    let topic = (p.topic_title.is_some() || p.topic_text.is_some()).then(|| {
        view! {
            <div class="imp-topic">
                <strong>"Thema der Woche: " {p.topic_title.clone().unwrap_or_default()}</strong>
                {p.topic_text.clone().map(|t| view! { <div class="imp-topic-text small">{t}</div> })}
            </div>
        }
    });
    let notes = p.notes.clone();
    view! {
        <section class="imp-preview">
            <h3>"3. Prüfen und übernehmen"</h3>
            {other.then(|| view! {
                <div class="imp-week">
                    <span>{format!("Der Text gehört zu KW {}/{} ({}). Angezeigt ist gerade KW {}.", target.1, target.0, range_label(target.0, target.1), k)}</span>
                    <button class="btn small primary" on:click=move |_| go_to(target)>{format!("Zu KW {} wechseln", target.1)}</button>
                </div>
            })}
            {(!other && p.week.is_none() && p.kw.is_none()).then(|| view! {
                <p class="small muted">{format!("Im Text steht keine Kalenderwoche. Übernommen wird in KW {} ({}).", k, range_label(y, k))}</p>
            })}
            <table class="imp-table">{days}</table>
            {topic}
            {(!notes.is_empty()).then(|| view! {
                <ul class="imp-notes">{notes.into_iter().map(|n| view! { <li>{n}</li> }).collect_view()}</ul>
            })}
            {(has_content && !other).then(|| view! {
                <p class="small muted">{format!(
                    "{} „Ergänzen“ behält alles und fügt nur Neues hinzu{}. „Ersetzen“ tauscht die Tage aus dem Import aus und fragt vorher.",
                    if existing > 0 {
                        format!("In KW {} {} schon {} {}.", k, if existing == 1 { "steht" } else { "stehen" }, existing, if existing == 1 { "Eintrag" } else { "Einträge" })
                    } else {
                        format!("In KW {} steht schon etwas.", k)
                    },
                    if own_topic { ", dein Thema der Woche bleibt" } else { "" }
                )}</p>
            })}
            <p class="imp-sign small">"Übernommen wird als Entwurf. Lies jeden Eintrag noch einmal und pass ihn an: Mit deiner Unterschrift bestätigst du, dass alles stimmt."</p>
        </section>
    }
}

/// Aktionsleiste unten im Dialog. `content`: None = Woche wird noch geladen,
/// Some(true) = in der Woche steht schon etwas.
fn actions(
    other: bool,
    content: Option<bool>,
    apply: impl Fn(Mode) + Copy + 'static,
    close: impl Fn() + Copy + 'static,
) -> impl IntoView {
    view! {
        <div class="imp-actions">
            {match (other, content) {
                (true, _) => view! { <span class="muted small">"Erst zur passenden Woche wechseln."</span> }.into_any(),
                (false, None) => view! { <span class="muted small">"Woche wird geladen …"</span> }.into_any(),
                (false, Some(true)) => view! {
                    <button class="btn primary" on:click=move |_| apply(Mode::Ergaenzen)>"Ergänzen"</button>
                    <button class="btn" on:click=move |_| apply(Mode::Ersetzen)>"Ersetzen"</button>
                }
                .into_any(),
                (false, Some(false)) => {
                    view! { <button class="btn primary" on:click=move |_| apply(Mode::Ersetzen)>"Übernehmen"</button> }.into_any()
                }
            }}
            // der Text bleibt erhalten, wie beim Schliessen ueber das Kreuz
            <button class="btn" on:click=move |_| close()>"Abbrechen"</button>
        </div>
    }
}
