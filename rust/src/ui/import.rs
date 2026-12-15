//! Woche aus Copilot uebernehmen: Prompt kopieren, Antwort einfuegen oder Datei
//! waehlen, Vorschau pruefen, uebernehmen. Uebernommen wird immer als Entwurf.
//!
//! Das Fenster (ui::modal) hat einen festen Kopf und Fuss, nur die Mitte scrollt. Ab 960 px
//! stehen Schritte und Vorschau nebeneinander. Strg+Enter loest die Hauptaktion aus.
//!
//! „Prompt anpassen“ zeigt im selben Fenster statt der Schritte einen Editor fuer die Vorlage
//! (Datei `state::PROMPT_PATH`). Esc schliesst dann erst den Editor, ungespeicherte Aenderungen
//! gehen nur nach Rueckfrage verloren.

use crate::gh::GhError;
use crate::import::{self, Mode, Parsed, PromptInfo, Scope};
use crate::state::*;
use crate::ui::icons::Icon;
use crate::ui::modal::{Modal, ModalHead};
use crate::util::*;
use crate::week::*;
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;

const MAX_FILE: f64 = 5_000_000.0;

/// Was der Fuss gerade zeigt
#[derive(Clone, Copy, PartialEq)]
enum Foot {
    /// noch kein lesbarer Text
    Empty,
    /// Text gehoert zu einer anderen Woche
    Other((i32, u32)),
    /// Woche wird noch geladen
    Loading,
    /// leere Woche: nur "Übernehmen"
    Take,
    /// Woche hat schon Inhalt: "Ergänzen" und "Ersetzen …"
    Merge,
}

/// Rueckfrage im Fuss, solange der Editor fuer die Vorlage offen ist
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    /// ungespeicherte Aenderungen verwerfen (true: danach das ganze Fenster schliessen)
    Discard(bool),
    /// eigene Vorlage loeschen, danach gilt der Standard
    Reset,
}

#[component]
pub fn ImportDialog(open: RwSignal<bool>, text: RwSignal<String>) -> impl IntoView {
    let ctx = ctx();
    let dlg = NodeRef::<html::Dialog>::new();
    let close = move || open.set(false);

    // Vorlage anpassen: Editor im selben Fenster statt der Schritte
    let editing = RwSignal::new(false);
    let draft = RwSignal::new(String::new());
    // Stand beim Oeffnen: weicht der Text davon ab, ist er ungespeichert
    let draft_base = RwSignal::new(String::new());
    let ask = RwSignal::new(None::<Ask>);
    let busy = RwSignal::new(false);
    let tpl_err = RwSignal::new(None::<String>);
    // Rueckmeldung nach dem Speichern, unter dem Kopieren-Knopf
    let tpl_msg = RwSignal::new(None::<String>);
    let edit_btn = NodeRef::<html::Button>::new();
    let tpl_area = NodeRef::<html::Textarea>::new();
    let ask_back = NodeRef::<html::Button>::new();
    let unsaved = move || draft.with_untracked(|d| draft_base.with_untracked(|b| d != b));
    let focus_area = move || {
        request_animation_frame(move || {
            if let Some(a) = tpl_area.try_get_untracked().flatten() {
                let _ = a.focus();
            }
        })
    };
    let ask_for = move |a: Ask| {
        let _ = ask.try_set(Some(a));
        request_animation_frame(move || {
            if let Some(b) = ask_back.try_get_untracked().flatten() {
                let _ = b.focus();
            }
        });
    };
    let close_editor = move || {
        let _ = editing.try_set(false);
        let _ = ask.try_set(None);
        let _ = tpl_err.try_set(None);
        request_animation_frame(move || {
            if let Some(b) = edit_btn.try_get_untracked().flatten() {
                let _ = b.focus();
            }
        });
    };
    // Kreuz und Klick daneben: eine ungespeicherte Vorlage nicht still verwerfen. Hat der Browser
    // das Fenster schon selbst geschlossen (mehrmals Esc), geht es nicht anders. Waehrend des
    // Speicherns bleibt es offen wie bei Esc: Ein Fehler kaeme sonst nicht mehr an, und die Frage
    // nach dem Verwerfen haette keine Wirkung mehr.
    let request_close = move || {
        let shut = dlg.try_get_untracked().flatten().map_or(true, |d| !d.open());
        if busy.get_untracked() && !shut {
            return;
        }
        if editing.get_untracked() && unsaved() && !shut {
            ask_for(Ask::Discard(true));
            return;
        }
        close();
    };
    let on_close = Callback::new(move |_: ()| request_close());
    let key = Memo::new(move |_| {
        let (y, k) = ctx.sel.get();
        week_key(y, k)
    });
    let week = Memo::new(move |_| ctx.weeks.with(|m| m.get(&key.get()).filter(|s| s.loaded || s.dirty).map(|s| s.week.clone())));

    // Umfang des Prompts: ganze Woche, ein Tag oder nur das Thema. Beim Oeffnen immer die Woche.
    let scope = RwSignal::new(Scope::Woche);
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
        let info = PromptInfo { year: y, kw: k, profession: &prof, training_year: training_year(start, y, k), targets, known, filled };
        let s = scope.get();
        ctx.prompt_tpl.with(|t| import::scope_prompt(&info, s, t.text.as_deref()))
    });
    // eigene Vorlage aus dem Repository (nur, wenn sich die Datei seit dem letzten Lesen geaendert hat)
    spawn_local(async move { ctx.load_prompt_tpl().await });
    let own_tpl = Memo::new(move |_| ctx.prompt_tpl.with(|t| t.text.is_some()));
    let tpl_failed = Memo::new(move |_| ctx.prompt_tpl.with(|t| t.failed));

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
    let foot_state = Memo::new(move |_| match parsed.get() {
        None | Some(Err(_)) => Foot::Empty,
        Some(Ok((_, target))) if target != ctx.sel.get() => Foot::Other(target),
        Some(Ok(_)) => match week.get() {
            None => Foot::Loading,
            Some(w) if w.is_blank() => Foot::Take,
            Some(_) => Foot::Merge,
        },
    });
    // Die Woche hat schon ein anderes Thema, und sonst bringt die Antwort nichts Neues (typisch: Prompt fuers
    // Thema). "Ergänzen" behielte das alte Thema und taete nichts, also bietet der Fuss "Thema ersetzen …" an.
    let keeps_topic = Memo::new(move |_| {
        if foot_state.get() != Foot::Merge {
            return false;
        }
        let (Some(Ok((p, _))), Some(w)) = (parsed.get(), week.get()) else { return false };
        import::topic_replaced(&w, &p) && import::changes_nothing(&w, &import::apply(&w, &p, Mode::Ergaenzen, String::new))
    });
    // ... und das volle Ersetzen braechte an den Tagen etwas anderes (Stunden, Tagesart, weniger Eintraege):
    // dann bietet der Fuss "Ersetzen …" zusaetzlich an
    let keeps_full = Memo::new(move |_| {
        if !keeps_topic.get() {
            return false;
        }
        let (Some(Ok((p, _))), Some(w)) = (parsed.get(), week.get()) else { return false };
        !import::same_days(&import::apply(&w, &p, Mode::Thema, String::new), &import::apply(&w, &p, Mode::Ersetzen, String::new))
    });
    // Die Antwort bringt nur Tagesarten fuer Tage, an denen schon etwas steht: "Ergänzen" taete nichts, also
    // zeigt der Fuss nur "Ersetzen …" (fragt vorher, wenn dabei Eintraege wegfallen)
    let only_kinds = Memo::new(move |_| {
        if foot_state.get() != Foot::Merge || keeps_topic.get() {
            return false;
        }
        let (Some(Ok((p, _))), Some(w)) = (parsed.get(), week.get()) else { return false };
        only_kinds_for_filled(&w, &p)
    });
    // Ersetzen fragt im Fuss nach, nicht im grauen Browserfenster (Some: welches Ersetzen)
    let confirm_replace = RwSignal::new(None::<Mode>);
    Effect::new(move |_| {
        parsed.track();
        key.track();
        confirm_replace.set(None);
    });

    // Prompt kopieren: Rueckmeldung im Fenster, auch wenn der Browser das Kopieren ablehnt
    // (Umfang, geklappt, Woche beim Kopieren)
    let copied = RwSignal::new(None::<(Scope, bool, (i32, u32))>);
    let copy_scope = move |s: Scope| {
        scope.set(s);
        let sel = ctx.sel.get_untracked();
        spawn_local(async move {
            // gerade erst geoeffnet oder auf einem anderen Geraet geaendert: Vorlage zuerst holen.
            // Tag und Thema nutzen sie nicht und kopieren sofort.
            if s == Scope::Woche {
                ctx.load_prompt_tpl().await;
            }
            // inzwischen ein anderer Knopf geklickt: der spaetere kopiert
            if scope.try_get_untracked() != Some(s) {
                return;
            }
            let Some(p) = prompt.try_get_untracked() else { return };
            let ok = copy_text_checked(&p).await;
            let _ = tpl_msg.try_set(None);
            let _ = copied.try_set(Some((s, ok, sel)));
        });
    };
    let copy_prompt = move |_| copy_scope(Scope::Woche);
    // andere Woche gewaehlt ("Zu KW … wechseln"): wieder die ganze Woche, die alte Meldung passt nicht mehr
    Effect::new(move |prev: Option<String>| {
        let k = key.get();
        if prev.is_some_and(|p| p != k) {
            copied.set(None);
            scope.set(Scope::Woche);
        }
        k
    });

    // Editor oeffnen: mit dem neuesten Stand aus dem Repository (oder dem Standard)
    let open_editor = move |_| {
        let _ = tpl_msg.try_set(None);
        spawn_local(async move {
            ctx.load_prompt_tpl().await;
            // nicht lesbar: der Editor zeigte sonst einen anderen Text als den im Repository, und
            // Speichern ersetzte ihn ungesehen. Die Warnung unter dem Knopf sagt, warum.
            if ctx.prompt_tpl.with_untracked(|t| t.failed) {
                return;
            }
            let t = ctx.prompt_tpl.with_untracked(|t| t.text.clone()).unwrap_or_else(|| import::DEFAULT_TEMPLATE.to_string());
            let _ = draft.try_set(t.clone());
            let _ = draft_base.try_set(t);
            let _ = tpl_err.try_set(None);
            let _ = ask.try_set(None);
            let _ = editing.try_set(true);
            request_animation_frame(move || {
                if let Some(a) = tpl_area.try_get_untracked().flatten() {
                    let _ = a.focus();
                    let _ = a.set_selection_range(0, 0);
                    a.set_scroll_top(0);
                }
            });
        });
    };
    // Speichern (leer: Standard). Fehler: Meldung im Editor, der Text bleibt stehen.
    let run_save = move |t: String| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        tpl_err.set(None);
        let standard = import::template_file(&t).is_empty();
        let no_format = !standard && !import::has_format(&t);
        let before_notes = import::notes_line(&t).is_some();
        let demo = ctx.demo.get_untracked();
        spawn_local(async move {
            let res = ctx.save_prompt_tpl(&t).await;
            let _ = busy.try_set(false);
            match res {
                Ok(replaced) => {
                    let mut msg = String::from(match (standard, demo) {
                        (true, _) => "Gespeichert. Es gilt der Standard.",
                        (false, true) => "Gespeichert. Die Vorlage gilt für alle Wochen.",
                        (false, false) => "Gespeichert. Die Vorlage gilt für alle Wochen und auf allen Geräten.",
                    });
                    if no_format && before_notes {
                        msg.push_str(" Weil {format} fehlt, setzt das Cockpit den Abschnitt AUSGABE mit dem Antwortformat vor die Zeile „MEINE STICHPUNKTE“.");
                    } else if no_format {
                        msg.push_str(" Weil {format} fehlt, hängt das Cockpit den Abschnitt AUSGABE mit dem Antwortformat ans Ende.");
                    }
                    if replaced && standard {
                        msg.push_str(" Ein anderes Gerät hatte die Vorlage inzwischen geändert, auch diese Fassung ist gelöscht.");
                        if !demo {
                            msg.push_str(" Sie bleibt im Verlauf der Datei auf GitHub.");
                        }
                    } else if replaced {
                        msg.push_str(" Im Repository stand inzwischen ein anderer Text, jetzt gilt deiner.");
                        if !demo {
                            msg.push_str(" Der andere bleibt im Verlauf der Datei auf GitHub.");
                        }
                    }
                    let _ = copied.try_set(None);
                    let _ = tpl_msg.try_set(Some(msg));
                    close_editor();
                }
                Err(e) => {
                    let _ = ask.try_set(None);
                    let _ = tpl_err.try_set(Some(save_error(&e, standard)));
                    focus_area();
                }
            }
        });
    };
    let save_tpl = move || {
        // nichts geaendert: nur schliessen, kein leerer Commit
        if !unsaved() {
            close_editor();
            return;
        }
        // Feld geleert (oder Standardtext): Das loescht die eigene Vorlage, also erst fragen
        if own_tpl.get_untracked() && draft.with_untracked(|d| import::template_file(d).is_empty()) {
            ask_for(Ask::Reset);
            return;
        }
        run_save(draft.get_untracked());
    };
    let cancel_editor = move || {
        // waehrend des Speicherns: der Editor schliesst danach selbst (bei einem Fehler bleibt er offen)
        if busy.get_untracked() {
            return;
        }
        if unsaved() {
            ask_for(Ask::Discard(false));
        } else {
            close_editor();
        }
    };
    // Esc im Editor: Rueckfrage zu, sonst Editor zu (ungespeichert: erst fragen)
    let editor_escape = move || {
        if busy.get_untracked() {
            return;
        }
        if ask.get_untracked().is_some() {
            let _ = ask.try_set(None);
            focus_area();
        } else {
            cancel_editor();
        }
    };

    let apply = move |mode: Mode| {
        let Some(Ok((p, target))) = parsed.get_untracked() else { return };
        if target != ctx.sel.get_untracked() {
            return;
        }
        let Some(w) = week.get_untracked() else { return };
        let before: usize = w.days.iter().map(|d| d.entries.len()).sum();
        let after = import::apply(&w, &p, mode, new_id);
        if mode == Mode::Ergaenzen && import::changes_nothing(&w, &after) && import::topic_replaced(&w, &p) {
            // nur ein anderes Thema: Antwort bleibt stehen, austauschen geht mit "Thema ersetzen …"
            ctx.toast("info", "Dein Thema der Woche bleibt, „Ergänzen“ übernimmt das neue nicht. Zum Austauschen nimm „Thema ersetzen …“.");
            return;
        }
        if mode == Mode::Ergaenzen && import::changes_nothing(&w, &after) && !kinds_txt(&w, &import::apply(&w, &p, Mode::Ersetzen, String::new)).is_empty() {
            // nur eine Tagesart an einem Tag mit Eintraegen: "Ergänzen" laesst den Tag, wie er ist
            ctx.toast("info", "„Ergänzen“ lässt Tage, an denen schon etwas steht (Einträge oder eine Tagesart), wie sie sind. Zum Eintragen nimm „Ersetzen …“.");
            return;
        }
        if import::changes_nothing(&w, &after) {
            // nichts Neues: die Woche bleibt, auch ihr Status
            text.set(String::new());
            close();
            ctx.toast("info", "Nichts Neues gefunden, die Woche bleibt, wie sie ist.");
            return;
        }
        let now: usize = after.days.iter().map(|d| d.entries.len()).sum();
        let n = if mode == Mode::Ersetzen { p.entry_count() } else { now.saturating_sub(before) };
        let topic_changed = after.topic_title != w.topic_title || crate::attach::body(&after.topic_text) != crate::attach::body(&w.topic_text);
        // nur Tagesarten (Schultag, Urlaub aus dem Prompt fuer einen Tag): keine "0 Einträge"
        let kinds = kinds_txt(&w, &after);
        let kind_items = kinds_list(&w, &after);
        // Eintraege, die eine Abwesenheit geloescht hat, ohne dass sich die Tagesart aendert (Urlaub bleibt Urlaub)
        let gone: Vec<usize> = if mode == Mode::Ersetzen {
            import::replaced_days(&w, &p).into_iter().filter(|&i| p.days[i].as_ref().is_some_and(|d| d.entries.is_empty()) && after.days[i].kind == w.days[i].kind).collect()
        } else {
            vec![]
        };
        let gone_txt = if gone.is_empty() { String::new() } else { format!(" Die Einträge am {} sind entfernt.", day_list(&gone)) };
        let k = key.get_untracked();
        ctx.edit_week(&k, move |wk| *wk = after);
        // Stand direkt nach dem Import: „Rückgängig“ greift nur, solange die Woche so geblieben ist
        let applied = ctx.weeks.with_untracked(|m| m.get(&k).map(|s| s.week.clone()));
        text.set(String::new());
        close();
        let done = match mode {
            _ if w.is_blank() => "übernommen",
            // nichts fiel weg (kein Thema, keine Eintraege an den Tagen): nicht ersetzt, sondern uebernommen
            Mode::Ersetzen | Mode::Thema if (mode == Mode::Thema || import::replaced_days(&w, &p).is_empty()) && !import::topic_replaced(&w, &p) => "übernommen",
            Mode::Ersetzen | Mode::Thema => "ersetzt",
            Mode::Ergaenzen => "ergänzt",
        };
        // Eintraege, die beim Ersetzen weggefallen sind (Abwesenheit an einem Tag mit Eintraegen)
        let removed = mode == Mode::Ersetzen && !import::replaced_days(&w, &p).is_empty();
        let mut parts = vec![];
        if n > 0 {
            parts.push(if n == 1 { "1 Eintrag".to_string() } else { format!("{} Einträge", n) });
        }
        parts.extend(kind_items);
        if topic_changed {
            parts.push("das Thema der Woche".to_string());
        }
        let list = join_list(&parts);
        let msg = match (n, topic_changed) {
            // nur das Thema (Prompt fuers Thema der Woche)
            (0, true) if kinds.is_empty() && !removed => format!("KW {}: Thema der Woche {}. Lies es noch einmal, bevor du die Woche als fertig markierst.", w.kw, done),
            (0, false) if !kinds.is_empty() && done == "ersetzt" => format!("KW {} ersetzt ({}).{}", w.kw, kinds, gone_txt),
            (0, false) if !kinds.is_empty() => format!("KW {}: {} eingetragen.{}", w.kw, kinds, gone_txt),
            _ if list.is_empty() => format!("KW {} {}.{}", w.kw, done, gone_txt),
            (_, true) => format!("KW {} {} ({}).{} Lies alles noch einmal, bevor du die Woche als fertig markierst.", w.kw, done, list, gone_txt),
            _ => format!("KW {} {} ({}).{} Lies jeden Eintrag noch einmal, bevor du die Woche als fertig markierst.", w.kw, done, list, gone_txt),
        };
        let Some(applied) = applied else {
            ctx.toast("success", msg);
            return;
        };
        let kw = w.kw;
        ctx.toast_undo("success", msg, move || {
            let cur = ctx.weeks.with_untracked(|m| m.get(&k).map(|s| s.week.clone()));
            match cur.and_then(|c| crate::week::undo_import(&c, &applied, &w)) {
                Some(old) => {
                    ctx.edit_week(&k, move |wk| *wk = old);
                    ctx.toast("info", format!("Import in KW {} zurückgenommen.", kw));
                }
                None => ctx.toast("error", format!("KW {} wurde inzwischen weiter bearbeitet. Nimm den Import bitte von Hand zurück.", kw)),
            }
        });
    };
    // "Ersetzen …": ersetzt es etwas, erst nachfragen
    let back_btn = NodeRef::<html::Button>::new();
    let replace_btn = NodeRef::<html::Button>::new();
    // "Ersetzen …" neben "Thema ersetzen …"
    let full_btn = NodeRef::<html::Button>::new();
    let ask_replace = move |mode: Mode| {
        let (Some(Ok((p, _))), Some(w)) = (parsed.get_untracked(), week.get_untracked()) else { return };
        if mode == Mode::Ersetzen && import::replaced_days(&w, &p).is_empty() && !import::topic_replaced(&w, &p) {
            apply(Mode::Ersetzen);
            return;
        }
        confirm_replace.set(Some(mode));
        request_animation_frame(move || {
            if let Some(b) = back_btn.try_get_untracked().flatten() {
                let _ = b.focus();
            }
        });
    };
    let cancel_replace = move || {
        let full = confirm_replace.get_untracked() == Some(Mode::Ersetzen) && keeps_topic.get_untracked();
        confirm_replace.set(None);
        request_animation_frame(move || {
            if let Some(b) = (if full { full_btn } else { replace_btn }).try_get_untracked().flatten() {
                let _ = b.focus();
            }
        });
    };
    let go_to = move |(y, k): (i32, u32)| ctx.select_week(y, k);
    // Hauptaktion (Strg+Enter): leere Woche uebernehmen, sonst "Ergänzen". Ersetzen nur ueber die Rueckfrage
    // ("Thema ersetzen …", "Ersetzen …" bei reinen Tagesarten), die sofort anwendet, wenn nichts wegfaellt.
    let primary = move || match foot_state.get_untracked() {
        Foot::Take => apply(Mode::Ersetzen),
        Foot::Merge if confirm_replace.get_untracked().is_none() && keeps_topic.get_untracked() => ask_replace(Mode::Thema),
        // nur Tagesarten: "Ersetzen …" fragt vorher, wenn dabei Eintraege wegfallen
        Foot::Merge if confirm_replace.get_untracked().is_none() && only_kinds.get_untracked() => ask_replace(Mode::Ersetzen),
        Foot::Merge if confirm_replace.get_untracked().is_none() => apply(Mode::Ergaenzen),
        Foot::Other(t) => go_to(t),
        _ => {}
    };

    let body = NodeRef::<html::Div>::new();
    // Nach dem Einfuegen die Vorschau ins Bild holen: unter 960 px steht sie unter dem Textfeld
    let show_preview = move || {
        request_animation_frame(move || {
            let Some(d) = body.try_get_untracked().flatten() else { return };
            let (found, block) = match d.query_selector(".imp-preview").ok().flatten() {
                Some(el) => (Some(el), web_sys::ScrollLogicalPosition::Start),
                None => (d.query_selector(".imp-err").ok().flatten(), web_sys::ScrollLogicalPosition::Nearest),
            };
            let Some(el) = found else { return };
            // nur, wenn sie nicht schon zu sehen ist (nebeneinander steht sie oben)
            let (r, b) = (el.get_bounding_client_rect(), d.get_bounding_client_rect());
            if r.top() >= b.top() && r.top() < b.bottom() - 80.0 {
                return;
            }
            // weich nur, wenn das System Bewegung nicht reduziert haben will
            let calm = crate::util::window().match_media("(prefers-reduced-motion: reduce)").ok().flatten().is_some_and(|m| m.matches());
            let opts = web_sys::ScrollIntoViewOptions::new();
            opts.set_behavior(if calm { web_sys::ScrollBehavior::Auto } else { web_sys::ScrollBehavior::Smooth });
            opts.set_block(block);
            el.scroll_into_view_with_scroll_into_view_options(&opts);
        });
    };
    // Einfuegen im Textfeld: nur zur Vorschau springen, wenn sie dadurch erst entsteht.
    // Wer im Text korrigiert oder eine weitere Antwort anhaengt, behaelt das Feld im Bild.
    let has_preview = move || body.try_get_untracked().flatten().and_then(|d| d.query_selector(".imp-preview").ok().flatten()).is_some();

    let file_input = NodeRef::<html::Input>::new();
    let drag = RwSignal::new(false);
    // Hinweis unter dem Textfeld (z. B. dieselbe Antwort noch einmal eingefuegt)
    let field_msg = RwSignal::new(None::<&'static str>);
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
            let _ = text.try_set(content);
            show_preview();
        });
    };

    // Strg+Enter: Hauptaktion. Einfuegen und Ziehen: im ganzen Fenster (auch auf dem
    // abgedunkelten Rand), sonst oeffnet der Browser eine gezogene Datei und das Cockpit ist weg.
    let keys = window_event_listener(leptos::ev::keydown, move |ev| {
        if super::composing(&ev) {
            return;
        }
        let ctrl_enter = ev.key() == "Enter" && (ev.ctrl_key() || ev.meta_key()) && !ev.repeat();
        if editing.get_untracked() {
            // Esc schliesst erst den Editor, nicht das Fenster; Strg+Enter speichert die Vorlage
            if ev.key() == "Escape" && !ev.default_prevented() {
                ev.prevent_default();
                editor_escape();
            } else if ctrl_enter {
                ev.prevent_default();
                if ask.get_untracked().is_none() {
                    save_tpl();
                }
            }
            return;
        }
        if ctrl_enter {
            ev.prevent_default();
            primary();
        }
    });
    let paste = window_event_listener(leptos::ev::paste, move |ev: web_sys::ClipboardEvent| {
        // im Editor fuegt der Browser selbst ein, daneben passiert nichts
        if editing.get_untracked() {
            return;
        }
        let t = ev.clipboard_data().and_then(|d| d.get_data("text/plain").ok()).unwrap_or_default();
        if let Some(ta) = imp_field(ev.target()) {
            // dieselbe Antwort noch einmal: das Feld bleibt, wie es ist
            let collapsed = matches!((ta.selection_start(), ta.selection_end()), (Ok(Some(a)), Ok(Some(b))) if a == b);
            let clip = t.trim();
            if collapsed && clip.chars().count() > 20 && text.with_untracked(|x| x.replace("\r\n", "\n").contains(&clip.replace("\r\n", "\n"))) {
                ev.prevent_default();
                field_msg.set(Some("Diese Antwort steht schon im Feld."));
                return;
            }
            // sonst fuegt der Browser selbst ein
            field_msg.set(None);
            if !has_preview() {
                show_preview();
            }
            return;
        }
        if in_field(ev.target()) {
            return;
        }
        ev.prevent_default();
        if t.trim().is_empty() {
            ctx.toast("warn", "Hier geht nur Text, eine Text- oder Word-Datei. Bilder kannst du unter Notizen einfügen.");
        } else {
            field_msg.set(None);
            text.set(t);
            show_preview();
        }
    });
    let dragover = window_event_listener(leptos::ev::dragover, move |ev: web_sys::DragEvent| {
        // Text ueber dem Textfeld: der Browser fuegt ihn selbst ein
        if in_field(ev.target()) && !has_files(&ev) {
            return;
        }
        ev.prevent_default();
        if !editing.get_untracked() {
            drag.set(true);
        }
    });
    let dragleave = window_event_listener(leptos::ev::dragleave, move |_| drag.set(false));
    let drop = window_event_listener(leptos::ev::drop, move |ev: web_sys::DragEvent| {
        drag.set(false);
        // Editor offen: Text ins Feld fuegt der Browser ein, alles andere bleibt liegen (eine
        // Datei saehe man nicht, und der Browser soll sie nicht oeffnen)
        if editing.get_untracked() {
            if !in_field(ev.target()) || has_files(&ev) {
                ev.prevent_default();
            }
            return;
        }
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
    });
    on_cleanup(move || {
        keys.remove();
        paste.remove();
        dragover.remove();
        dragleave.remove();
        drop.remove();
    });

    let sub = Signal::derive(move || {
        if editing.get() {
            return "Copilot-Prompt anpassen · gilt für alle Wochen".to_string();
        }
        let (y, k) = ctx.sel.get();
        format!("aus Copilot oder einer Datei · KW {} · {}", k, range_label(y, k))
    });

    view! {
        <Modal class="imp" labelledby="imp-title" on_close=on_close node_ref=dlg>
            <ModalHead id="imp-title" title="Woche importieren" sub=sub on_close=on_close/>
            <div class="dlg-body imp-body" node_ref=body>
                <div class="imp-cols" hidden=move || editing.get()>
                    <div class="imp-steps">
                        <section class="imp-step">
                            <h3><span class="imp-num" aria-hidden="true">"1"</span>"Copilot-Prompt"</h3>
                            <div class="imp-row">
                                // erster Schritt: der Knopf hat beim Oeffnen den Fokus, Enter kopiert
                                <button class="btn primary big imp-copy" type="button" autofocus=true on:click=copy_prompt
                                    title="Prompt für diese Woche kopieren und in Copilot Chat einfügen">"Copilot-Prompt kopieren"</button>
                                <button class="btn small" type="button" node_ref=edit_btn on:click=open_editor
                                    title="Text des Prompts ändern, gilt für alle Wochen und auf allen Geräten">"Prompt anpassen"</button>
                                <span class="muted small">{move || {
                                    let n = prompt.with(|p| p.chars().count());
                                    match scope.get() {
                                        Scope::Woche if own_tpl.get() => format!("{} Zeichen · eigene Vorlage", n),
                                        Scope::Woche => format!("{} Zeichen", n),
                                        Scope::Tag(d) => format!("{} Zeichen · Prompt für {}", n, DAY_NAMES[d.min(4)]),
                                        Scope::Thema => format!("{} Zeichen · Prompt fürs Thema", n),
                                    }
                                }}</span>
                            </div>
                            // gezielt nachfragen: ein Tag oder nur das Thema; ein Klick kopiert sofort
                            <div class="imp-row imp-parts" role="group" aria-label="Prompt nur für einen Teil der Woche kopieren">
                                <span class="muted small">"Oder nur einen Teil kopieren:"</span>
                                {(0..5usize).map(|d| view! {
                                    <button class="chip" class:active=move || scope.get() == Scope::Tag(d) type="button"
                                        aria-pressed=move || (scope.get() == Scope::Tag(d)).to_string()
                                        on:click=move |_| copy_scope(Scope::Tag(d)) title=move || part_title(d, ctx.sel.get(), week.get())>
                                        {move || { let (y, k) = ctx.sel.get(); format!("{} {}", &DAY_NAMES[d][..2], day_date(y, k, d).format("%d.%m.")) }}
                                    </button>
                                }).collect_view()}
                                <button class="chip" class:active=move || scope.get() == Scope::Thema type="button"
                                    aria-pressed=move || (scope.get() == Scope::Thema).to_string()
                                    on:click=move |_| copy_scope(Scope::Thema) title=move || topic_title(week.get())>"Thema der Woche"</button>
                            </div>
                            <Show when=move || tpl_failed.get()>
                                <p class="imp-warn"><Icon name="alert-triangle"/>{move || if own_tpl.get() {
                                    "Die neueste Fassung deiner Vorlage ließ sich nicht laden (keine Verbindung?). Bis dahin gilt die zuletzt geladene, ändern lässt sie sich erst wieder mit Verbindung."
                                } else {
                                    "Deine eigene Vorlage ließ sich nicht laden (keine Verbindung?). Bis dahin nimmt der Prompt den Standard, ändern lässt sie sich erst wieder mit Verbindung."
                                }}</p>
                            </Show>
                            <p class="imp-status" role="status">
                                {move || match copied.get() {
                                    Some((s, true, sel)) => view! {
                                        <span class="imp-ok"><Icon name="check"/>{copied_msg(s, sel, week.get())}</span>
                                    }.into_any(),
                                    Some((_, false, _)) => view! {
                                        <span class="imp-fail"><Icon name="alert-triangle"/>"Kopieren ging nicht. Öffne „Prompt ansehen“ und kopier den Text von Hand."</span>
                                    }.into_any(),
                                    None => tpl_msg.get().map(|m| view! { <span class="imp-ok"><Icon name="check"/>{m}</span> }).into_any(),
                                }}
                            </p>
                            <p class="small muted">
                                {move || { let (y, k) = ctx.sel.get(); format!("Der Prompt gilt für KW {} ({}). ", k, range_label(y, k)) }}
                                "Copilot sucht damit in Outlook (Mails, Kalender), Teams (Chats, Kanäle, Besprechungen), OneDrive, SharePoint und Planner, was du in der Woche gemacht hast, und schreibt die Woche im Format fürs Cockpit. Füge ihn in Copilot Chat ein (App, Browser oder links in Teams), nicht in den Copilot eines einzelnen Chats. "
                                "Mit „Oder nur einen Teil kopieren“ kopierst du einen Prompt nur für einen einzelnen Tag oder nur fürs Thema der Woche. Übernommen wird, was in der Antwort steht; Tage und Thema, die darin fehlen, bleiben, wie sie sind."
                            </p>
                            <details class="imp-more">
                                <summary>{move || match scope.get() {
                                    Scope::Woche => "Prompt ansehen".to_string(),
                                    Scope::Tag(d) => format!("Prompt ansehen ({})", DAY_NAMES[d.min(4)]),
                                    Scope::Thema => "Prompt ansehen (Thema der Woche)".to_string(),
                                }}</summary>
                                <pre class="imp-prompt">{move || prompt.get()}</pre>
                            </details>
                            <details class="imp-more">
                                <summary>"Copilot findet nichts?"</summary>
                                <ul class="small">
                                    <li>"Schau in Copilot unter deinem Namen: Steht dort „Premium“, kann Copilot Kalender, Mails und Teams lesen, solange der Schalter „Work IQ“ an ist."</li>
                                    <li>"Bei „Basic“ sieht Copilot deine Arbeitsdaten nicht. Dann nimm Copilot in Outlook (im Web oder im neuen Outlook; kennt Postfach und Kalender, Teams-Chats meist nicht) oder schreib am Ende des Prompts unter „Meine Stichpunkte“, was du an jedem Tag gemacht hast."</li>
                                    <li>"Antwortet Copilot mit „RÜCKFRAGE“, sieht er deine Daten nicht. Schreib ihm im selben Chat, worum er bittet (Stichpunkte oder ein paar Sätze zum Thema), und füge dann seine neue Antwort hier ein."</li>
                                    <li>"Fehlt etwas (siehe „Quellen“ und „Offene Fragen“ über dem Codeblock), frag im selben Chat nach, z. B. „Such noch in meinen Teams-Chats vom Mittwoch und gib deine Antwort vollständig neu aus“. Füge danach die neue Antwort ein; das Cockpit nimmt die letzte vollständige Fassung."</li>
                                    <li>"Arbeiten ohne Spur in Mails oder Kalender (Serverraum, Hardware, Konsole) kennt Copilot nicht. Die gehören in deine Stichpunkte."</li>
                                    <li>"Fang jede Woche einen neuen Chat an. Ob du Copilot dafür nutzen darfst, klärst du am besten kurz mit deiner Ausbilderin oder deinem Ausbilder."</li>
                                </ul>
                            </details>
                        </section>

                        <section class="imp-step">
                            <h3><span class="imp-num" aria-hidden="true">"2"</span><label for="imp-text">"Antwort einfügen"</label></h3>
                            <textarea id="imp-text" class="imp-text" class:dragging=move || drag.get() rows="8" spellcheck="false"
                                aria-describedby="imp-field-msg"
                                placeholder="Antwort von Copilot hier einfügen – am einfachsten mit dem Kopieren-Knopf an ihrem Codeblock. Der ganze Chat geht auch."
                                prop:value=move || text.get()
                                on:input=move |ev| { field_msg.set(None); text.set(event_target_value(&ev)); }></textarea>
                            <p id="imp-field-msg" class="imp-field-msg" role="status">{move || field_msg.get()}</p>
                            <div class="imp-row">
                                <button class="btn small" type="button" on:click=move |_| { if let Some(i) = file_input.get() { i.click(); } }>"Datei wählen"</button>
                                <span class="muted small">"Text (.txt, .md) oder Word (.docx), auch per Ziehen"</span>
                                <Show when=move || !text.with(|t| t.is_empty())>
                                    <button class="btn small" type="button" on:click=move |_| { field_msg.set(None); text.set(String::new()); }>"Leeren"</button>
                                </Show>
                                <input type="file" accept=".txt,.md,.text,.docx,text/plain" node_ref=file_input style="display:none" tabindex="-1"
                                    on:change=move |ev| {
                                        let input: web_sys::HtmlInputElement = event_target(&ev);
                                        if let Some(f) = input.files().and_then(|f| f.get(0)) { load_file(f); }
                                        input.set_value("");
                                    }/>
                            </div>
                        </section>
                    </div>

                    <div class="imp-result">
                        {move || match parsed.get() {
                            None => view! {
                                <p class="imp-wait muted">"Hier erscheint die Vorschau, sobald eine Antwort im Feld steht."</p>
                            }.into_any(),
                            Some(Err(e)) => view! { <section><p class="imp-err" role="alert">{e}</p></section> }.into_any(),
                            Some(Ok((p, target))) => {
                                let sel = ctx.sel.get();
                                let w = week.get();
                                preview(p, target, sel, w, text).into_any()
                            }
                        }}
                    </div>
                </div>
                <Show when=move || editing.get()>
                    <section class="tpl">
                        <h3><label for="tpl-text">"Vorlage für den Copilot-Prompt"</label></h3>
                        <p class="small muted">
                            "Die Platzhalter in geschweiften Klammern füllt das Cockpit beim Kopieren für die gewählte Woche aus. "
                            {move || if ctx.demo.get() {
                                view! { "In der Demo bleibt die Vorlage im Browser." }.into_any()
                            } else {
                                view! { "Gespeichert wird im Repository unter " <code>{crate::state::PROMPT_PATH}</code> ", also für alle Geräte." }.into_any()
                            }}
                            " Die Vorlage gilt nur für den Prompt der ganzen Woche. Die Prompts für einen einzelnen Tag und fürs Thema der Woche nutzen immer die Regeln des Standards, deine Änderungen gelten dort nicht."
                        </p>
                        <textarea id="tpl-text" class="tpl-text" node_ref=tpl_area rows="16" spellcheck="false" autocomplete="off"
                            aria-describedby="tpl-hint" readonly=move || busy.get()
                            prop:value=move || draft.get()
                            on:input=move |ev| draft.set(event_target_value(&ev))></textarea>
                        <div id="tpl-hint" class="tpl-hint" role="status">
                            {move || draft.with(|d| (!import::template_file(d).is_empty() && !import::has_format(d)).then(|| import::notes_line(d).is_some())).map(|notes| view! {
                                <p class="imp-warn"><Icon name="alert-triangle"/>{if notes {
                                    "{format} fehlt: Beim Kopieren setzt das Cockpit den Abschnitt AUSGABE mit dem Antwortformat vor die Zeile „MEINE STICHPUNKTE“, damit der Import die Antwort versteht."
                                } else {
                                    "{format} fehlt: Beim Kopieren hängt das Cockpit den Abschnitt AUSGABE mit dem Antwortformat ans Ende, damit der Import die Antwort versteht."
                                }}</p>
                            })}
                            {move || {
                                let unknown = draft.with(|d| import::unknown_placeholders(d));
                                (!unknown.is_empty()).then(|| {
                                    let names: Vec<String> = unknown.iter().map(|n| format!("{{{}}}", n)).collect();
                                    view! { <p class="imp-warn"><Icon name="alert-triangle"/>{format!("Unbekannt, bleibt als Text stehen: {}", names.join(", "))}</p> }
                                })
                            }}
                        </div>
                        {move || tpl_err.get().map(|e| view! { <p class="imp-err" role="alert">{e}</p> })}
                        <h4 class="tpl-keys-h">"Platzhalter"</h4>
                        <dl class="tpl-keys">
                            {import::PLACEHOLDERS.iter().map(|(k, d)| view! {
                                <dt><code>{format!("{{{}}}", k)}</code></dt>
                                <dd>{*d}</dd>
                            }).collect_view()}
                        </dl>
                        <p class="small muted">"Groß- und Kleinschreibung ist egal. Ein leerer Platzhalter allein in einer Zeile nimmt die Zeile mit, unbekannte Namen bleiben als Text stehen."</p>
                    </section>
                </Show>
            </div>
            <footer class="dlg-foot imp-foot" class:warn=move || if editing.get() { ask.get().is_some() } else { confirm_replace.get().is_some() }>
                {move || editing.get().then(|| view! {
                    {move || match ask.get() {
                        Some(Ask::Discard(then_close)) => view! {
                            <p class="imp-sum">"Deine Änderungen an der Vorlage sind noch nicht gespeichert."</p>
                            <div class="imp-actions">
                                <button class="btn ghost" type="button" node_ref=ask_back on:click=move |_| { ask.set(None); focus_area(); }>"Weiter bearbeiten"</button>
                                <button class="btn danger-solid" type="button" on:click=move |_| if then_close { close() } else { close_editor() }>"Verwerfen"</button>
                            </div>
                        }.into_any(),
                        Some(Ask::Reset) => view! {
                            <p class="imp-sum">{if ctx.demo.get_untracked() {
                                "Deine eigene Vorlage wird gelöscht, danach gilt wieder der Standard."
                            } else {
                                "Deine eigene Vorlage wird gelöscht, danach gilt wieder der Standard. Der bisherige Text bleibt im Verlauf der Datei auf GitHub."
                            }}</p>
                            <div class="imp-actions">
                                <button class="btn ghost" type="button" node_ref=ask_back disabled=move || busy.get() on:click=move |_| { ask.set(None); focus_area(); }>"Zurück"</button>
                                <button class="btn danger-solid" type="button" disabled=move || busy.get() on:click=move |_| run_save(String::new())>
                                    {move || if busy.get() { "Stellt wieder her …" } else { "Standard wiederherstellen" }}
                                </button>
                            </div>
                        }.into_any(),
                        None => view! {
                            <p class="imp-sum">{move || {
                                if busy.get() {
                                    "Speichert …"
                                } else if draft.with(|d| draft_base.with(|b| d != b)) {
                                    "Ungespeicherte Änderungen"
                                } else if own_tpl.get() {
                                    "Eigene Vorlage"
                                } else {
                                    "Standard-Vorlage"
                                }
                            }}</p>
                            <div class="imp-actions">
                                <button class="btn ghost" type="button" disabled=move || busy.get() on:click=move |_| cancel_editor()>"Abbrechen"</button>
                                <Show when=move || own_tpl.get()>
                                    <button class="btn" type="button" disabled=move || busy.get() on:click=move |_| ask_for(Ask::Reset)
                                        title="Eigene Vorlage löschen, danach gilt wieder der Standard">"Standard wiederherstellen"</button>
                                </Show>
                                <button class="btn primary" type="button" disabled=move || busy.get() on:click=move |_| save_tpl()
                                    title="Vorlage speichern (Strg+Enter)">{move || if busy.get() { "Speichert …" } else { "Speichern" }}</button>
                            </div>
                        }.into_any(),
                    }}
                })}
                {move || (!editing.get()).then(|| {
                    let state = foot_state.get();
                    let info = foot_info(state, parsed, week, confirm_replace.get(), keeps_topic.get(), keeps_full.get());
                    view! {
                        <p class="imp-sum">{info}</p>
                        <div class="imp-actions">
                            {match (state, confirm_replace.get()) {
                                (_, Some(mode)) => view! {
                                    <button class="btn ghost" type="button" node_ref=back_btn on:click=move |_| cancel_replace()>"Zurück"</button>
                                    <button class="btn danger-solid" type="button" on:click=move |_| apply(mode)>
                                        {if mode == Mode::Thema { "Thema ersetzen" } else { "Ersetzen" }}
                                    </button>
                                }.into_any(),
                                (Foot::Merge, None) if keeps_topic.get() => view! {
                                    <button class="btn ghost" type="button" on:click=move |_| close()>"Abbrechen"</button>
                                    {keeps_full.get().then(|| view! {
                                        <button class="btn" type="button" node_ref=full_btn on:click=move |_| ask_replace(Mode::Ersetzen)
                                            title="Die Tage und das Thema aus dem Import austauschen; fragt vorher">"Ersetzen …"</button>
                                    })}
                                    <button class="btn primary" type="button" node_ref=replace_btn on:click=move |_| ask_replace(Mode::Thema)
                                        title="Nur das Thema der Woche gegen das aus der Antwort tauschen, die Tage bleiben; fragt vorher (Strg+Enter)">"Thema ersetzen …"</button>
                                }.into_any(),
                                (Foot::Merge, None) if only_kinds.get() => view! {
                                    <button class="btn ghost" type="button" on:click=move |_| close()>"Abbrechen"</button>
                                    <button class="btn primary" type="button" node_ref=replace_btn on:click=move |_| ask_replace(Mode::Ersetzen)
                                        title="Die Tagesarten aus der Antwort eintragen; fragt vorher, wenn dabei Einträge wegfallen (Strg+Enter)">"Ersetzen …"</button>
                                }.into_any(),
                                (Foot::Merge, None) => view! {
                                    <button class="btn ghost" type="button" on:click=move |_| close()>"Abbrechen"</button>
                                    <button class="btn" type="button" node_ref=replace_btn on:click=move |_| ask_replace(Mode::Ersetzen)
                                        title="Tage und Thema aus dem Import austauschen">"Ersetzen …"</button>
                                    <button class="btn primary" type="button" on:click=move |_| apply(Mode::Ergaenzen)
                                        title="Vorhandenes behalten, neue Einträge dazunehmen, ein leeres Thema füllen (Strg+Enter)">"Ergänzen"</button>
                                }.into_any(),
                                (Foot::Take, _) => view! {
                                    <button class="btn ghost" type="button" on:click=move |_| close()>"Abbrechen"</button>
                                    <button class="btn primary" type="button" on:click=move |_| apply(Mode::Ersetzen)
                                        title="In die leere Woche übernehmen (Strg+Enter)">"Übernehmen"</button>
                                }.into_any(),
                                (Foot::Other(t), _) => view! {
                                    <button class="btn ghost" type="button" on:click=move |_| close()>"Abbrechen"</button>
                                    <button class="btn primary" type="button" on:click=move |_| go_to(t)>{format!("Zu KW {} wechseln", t.1)}</button>
                                }.into_any(),
                                (Foot::Empty | Foot::Loading, _) => view! {
                                    <button class="btn ghost" type="button" on:click=move |_| close()>"Abbrechen"</button>
                                    <button class="btn primary" type="button" disabled=true>"Übernehmen"</button>
                                }.into_any(),
                            }}
                        </div>
                    }
                })}
            </footer>
        </Modal>
    }
}

/// Text links im Fuss: was der Klick bewirkt
fn foot_info(state: Foot, parsed: Memo<Option<Result<(Parsed, (i32, u32)), String>>>, week: Memo<Option<Week>>, replace: Option<Mode>, keeps_topic: bool, keeps_full: bool) -> String {
    let days = |v: &[usize]| day_list(v);
    let entries = |n: usize| if n == 1 { "1 Eintrag".to_string() } else { format!("{} Einträge", n) };
    match state {
        Foot::Empty => match parsed.with(|p| p.as_ref().map(|r| r.is_err())) {
            Some(true) => "Nichts zu übernehmen.".into(),
            _ => "Erst Antwort einfügen.".into(),
        },
        Foot::Other((y, k)) => format!("Der Text gehört zu KW {}/{}.", k, y),
        Foot::Loading => "Woche wird geladen …".into(),
        Foot::Take | Foot::Merge => {
            let (Some(Ok((p, _))), Some(w)) = (parsed.get(), week.get()) else { return String::new() };
            if replace == Some(Mode::Thema) {
                let keeps = if !crate::attach::atts(&w.topic_text).is_empty() { " Die Tage und die Anlagen bleiben." } else { " Die Tage bleiben." };
                return format!("Ersetzt dein Thema der Woche.{} Danach kannst du es rückgängig machen.", keeps);
            }
            if replace.is_some() {
                let hit = import::replaced_days(&w, &p);
                let mut what = vec![];
                if !hit.is_empty() {
                    what.push(format!("die Einträge am {}", days(&hit)));
                }
                let topic = import::topic_replaced(&w, &p);
                if topic {
                    what.push("dein Thema der Woche".to_string());
                }
                // Anlagen am Thema bleiben beim Ersetzen
                let keeps = if topic && !crate::attach::atts(&w.topic_text).is_empty() { " Die Anlagen bleiben." } else { "" };
                let kinds = kinds_txt(&w, &import::apply(&w, &p, Mode::Ersetzen, String::new));
                let done = match (what.is_empty(), kinds.is_empty()) {
                    (false, true) => format!("Ersetzt {}.", join_list(&what)),
                    (false, false) => format!("Ersetzt {}. Trägt {} ein.", join_list(&what), kinds),
                    (true, _) => format!("Trägt {} ein.", kinds),
                };
                return format!("{}{} Danach kannst du es rückgängig machen.", done, keeps);
            }
            let mode = if state == Foot::Take { Mode::Ersetzen } else { Mode::Ergaenzen };
            let after = import::apply(&w, &p, mode, String::new);
            let count = |w: &Week| w.days.iter().map(|d| d.entries.len()).sum::<usize>();
            // nur der Fliesstext zaehlt: Anlagen allein sind noch kein Thema
            let (body, body_after) = (crate::attach::body(&w.topic_text), crate::attach::body(&after.topic_text));
            let topic = (w.topic_title.trim().is_empty() && after.topic_title != w.topic_title) || (body.trim().is_empty() && body_after != body);
            let hours = format!("danach {} von {} h", fmt_h(after.total()), fmt_h(after.target()));
            // nur das Thema oder nur Tagesarten: keine "0 Einträge"
            let kinds = kinds_txt(&w, &after);
            let what = |n: usize| match (n, topic) {
                (0, true) => "das Thema der Woche".to_string(),
                (n, true) => format!("{} und das Thema", entries(n)),
                (n, false) => entries(n),
            };
            let only_kinds = |n: usize| n == 0 && !topic && !kinds.is_empty();
            // Eintraege und Tagesarten: "Übernimmt 3 Einträge, trägt Donnerstag als Urlaub ein"
            let with_kinds = |s: String| if kinds.is_empty() { s } else { format!("{}, trägt {} ein", s, kinds) };
            if state == Foot::Take {
                if only_kinds(count(&after)) {
                    return format!("Trägt {} ein · {}", kinds, hours);
                }
                return format!("{} · {}", with_kinds(format!("Übernimmt {}", what(count(&after)))), hours);
            }
            let added = count(&after).saturating_sub(count(&w));
            let skipped = p.entry_count().saturating_sub(added);
            if import::changes_nothing(&w, &after) {
                // was "Ersetzen …" an den Tagen anders machte: Tagesarten, wegfallende Eintraege, Stunden
                let full = import::apply(&w, &p, Mode::Ersetzen, String::new);
                let full_kinds = kinds_txt(&w, &full);
                let full_list = kinds_list(&w, &full);
                let lost: Vec<usize> = (0..5).filter(|&i| w.days[i].entries.iter().any(|e| !import::already_in(&full, i, &e.text))).collect();
                let lost_txt = if lost.is_empty() { String::new() } else { format!(" (dabei fallen Einträge am {} weg)", days(&lost)) };
                if keeps_full {
                    let other_hours = (0..5).any(|i| {
                        p.days[i].as_ref().is_some_and(|d| d.entries.iter().any(|(t, h)| import::hours_in(&w, i, t).is_some_and(|x| (x - h).abs() > 0.001)))
                    });
                    let mut brings = vec!["ein anderes Thema der Woche".to_string()];
                    brings.extend(full_list);
                    let mut s = format!("Die Antwort bringt {}.", join_list(&brings));
                    if p.entry_count() > 0 {
                        s.push_str(if other_hours { " Ihre Einträge stehen schon in der Woche, teils mit anderen Stunden." } else { " Ihre Einträge stehen schon in der Woche." });
                    }
                    return format!("{} „Thema ersetzen …“ tauscht nur das Thema aus, „Ersetzen …“ auch die Tage aus der Antwort{}.", s, lost_txt);
                }
                if keeps_topic {
                    return "Die Antwort bringt ein anderes Thema der Woche, sonst nichts Neues. „Thema ersetzen …“ tauscht nur das Thema aus, die Tage bleiben.".into();
                }
                if !full_kinds.is_empty() {
                    // Schule oder Betrieb an einem Tag mit Eintraegen: die Eintraege bleiben
                    let stay: Vec<usize> = (0..5).filter(|&i| full.days[i].kind != w.days[i].kind && !full.days[i].kind.is_absence() && !full.days[i].entries.is_empty()).collect();
                    let stay_txt = if stay.is_empty() { String::new() } else { format!(" Die Einträge am {} bleiben stehen.", days(&stay)) };
                    return format!("Die Antwort trägt {} ein. Weil dort schon etwas steht, geht das nur mit „Ersetzen …“{}.{}", full_kinds, lost_txt, stay_txt);
                }
                return "Nichts Neues: Alles steht schon in der Woche.".into();
            }
            let mut parts = vec![if only_kinds(added) { format!("Trägt {} ein", kinds) } else { with_kinds(format!("Ergänzt {}", what(added))) }];
            if skipped > 0 {
                parts.push(format!("{} schon eingetragen", skipped));
            }
            parts.push(hours);
            parts.join(" · ")
        }
    }
}

/// Meldung im Editor, wenn Speichern nicht geklappt hat (der Text bleibt stehen)
fn save_error(e: &GhError, standard: bool) -> String {
    let what = if standard { "Der Standard ist nicht wiederhergestellt" } else { "Die Vorlage ist nicht gespeichert" };
    match e {
        GhError::Network => format!("Keine Verbindung zu GitHub. {}, dein Text bleibt hier stehen. Versuch es gleich noch einmal.", what),
        GhError::Conflict => format!("{}: Ein anderes Gerät hat die Vorlage gerade geändert. Versuch es noch einmal.", what),
        _ => format!("{}. {}", what, e.text()),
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

/// Das Antwortfeld des Imports, wenn es das Ziel ist
fn imp_field(target: Option<web_sys::EventTarget>) -> Option<web_sys::HtmlTextAreaElement> {
    target
        .and_then(|t| wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlTextAreaElement>(t).ok())
        .filter(|t| t.class_list().contains("imp-text"))
}

fn preview(p: Parsed, target: (i32, u32), sel: (i32, u32), week: Option<Week>, text: RwSignal<String>) -> impl IntoView {
    let other = target != sel;
    let (y, k) = sel;
    let existing: usize = week.as_ref().map(|w| w.days.iter().map(|d| d.entries.len()).sum()).unwrap_or(0);
    // auch Thema, Tagesarten und Notizen zaehlen als Vorhandenes
    let has_content = week.as_ref().map(|w| !w.is_blank()).unwrap_or(false);
    let own_topic = week.as_ref().map(has_topic).unwrap_or(false);
    // so saehe die Woche nach "Ergänzen" aus: an Tagen mit Eintraegen zaehlt die Summe danach
    let merged = week.as_ref().filter(|w| !other && !w.is_blank()).map(|w| import::apply(w, &p, Mode::Ergaenzen, String::new));
    // wie keeps_topic im Dialog: anderes Thema, sonst nichts Neues
    let keeps_topic = merged.as_ref().zip(week.as_ref()).is_some_and(|(m, w)| import::topic_replaced(w, &p) && import::changes_nothing(w, m));
    // so saehe die Woche nach "Ersetzen …" aus, und ob das an den Tagen etwas anders machte als "Thema ersetzen …"
    let full = week.as_ref().filter(|w| !other && !w.is_blank()).map(|w| import::apply(w, &p, Mode::Ersetzen, String::new));
    let keeps_full = keeps_topic && week.as_ref().zip(full.as_ref()).is_some_and(|(w, f)| !import::same_days(&import::apply(w, &p, Mode::Thema, String::new), f));
    let new_topic = p.topic_title.is_some() || p.topic_text.is_some();
    // nur Tagesarten an Tagen, an denen schon etwas steht: das traegt nur "Ersetzen …" ein
    let only = week.as_ref().filter(|w| !other && !w.is_blank()).is_some_and(|w| only_kinds_for_filled(w, &p));
    let days = (0..5)
        .map(|i| {
            let date = de_short(day_date(target.0, target.1, i));
            let cur = week.as_ref().filter(|_| !other);
            let cur_target = cur.map(|w| w.days[i].target);
            let body = match &p.days[i] {
                None => view! { <p class="imp-keep">"bleibt, wie er ist"</p> }.into_any(),
                Some(d) => {
                    let empty = d.entries.is_empty();
                    let had = cur.map(|w| !w.days[i].entries.is_empty()).unwrap_or(false);
                    let sum = match (had, &merged, cur, cur_target) {
                        // Tag mit Eintraegen: Copilot schreibt ihn oft umformuliert noch einmal, "Ergänzen" laesst nur
                        // gleich lautende weg. Massgeblich ist die Summe danach.
                        (true, Some(m), Some(w), Some(t)) if !empty => {
                            let before: f64 = w.days[i].entries.iter().map(|e| e.hours).sum();
                            let after = m.days[i].total();
                            let answer: f64 = d.entries.iter().map(|e| e.1).sum();
                            if after > t + 0.01 && after > before + 0.01 {
                                Some(format!(
                                    "Mit „Ergänzen“ hätte der Tag {} h statt {} h. Prüf auf doppelte Einträge{}.",
                                    fmt_h(after),
                                    fmt_h(t),
                                    if answer <= t + 0.01 { " oder nimm „Ersetzen …“" } else { "" }
                                ))
                            } else if answer > t + 0.01 {
                                import::day_sum_note(d, t)
                            } else if after > before + 0.01 && after + 0.01 < t {
                                Some(format!("Mit „Ergänzen“ danach nur {} h von {} h", fmt_h(after), fmt_h(t)))
                            } else {
                                None
                            }
                        }
                        (true, Some(_), _, _) => None,
                        _ => cur_target.and_then(|t| import::day_sum_note(d, t)),
                    };
                    // "Ergänzen" und "Thema ersetzen" lassen einen Tag, an dem schon etwas steht (Eintraege oder eine
                    // Tagesart), wie er ist: auch die Tagesart bleibt.
                    // "Ersetzen …" traegt sie ein.
                    let filled = cur.is_some_and(|w| !(w.days[i].entries.is_empty() && w.days[i].kind == DayKind::Betrieb));
                    let kept = cur.filter(|_| keeps_topic || (filled && merged.is_some())).map(|w| w.days[i].kind).filter(|k| d.kind.is_some_and(|n| n != *k));
                    let full_kind = full.as_ref().map(|f| f.days[i].kind).filter(|k| kept.is_some_and(|c| c != *k));
                    let kept_txt = kept.map(|k| match full_kind {
                        Some(n) if only => format!("Bisher {}, „Ersetzen …“ trägt {} ein", k.label(), n.label()),
                        Some(n) => format!("Tagesart bleibt {} (mit „Ersetzen …“: {})", k.label(), n.label()),
                        None => format!("Tagesart bleibt {}", k.label()),
                    });
                    let hint = match d.kind {
                        _ if kept.is_some() => "",
                        _ if !empty => "",
                        Some(DayKind::Schule) => "Themen trägst du selbst ein",
                        Some(k) if k.is_absence() => "",
                        _ => "Nichts gefunden, der Tag bleibt, wie er ist",
                    };
                    view! {
                        {kept_txt.map(|k| view! { <p class="imp-keep">{k}</p> })}
                        {(!hint.is_empty()).then(|| view! { <p class="imp-keep">{hint}</p> })}
                        {(!empty).then(|| view! {
                            <ul class="imp-entries">
                                {d.entries.iter().map(|(t, h)| {
                                    let times = p.times(i, t, *h);
                                    let known = cur.map(|w| import::already_in(w, i, t)).unwrap_or(false);
                                    // gleicher Eintrag mit anderen Stunden in der Woche
                                    let other_h = cur.and_then(|w| import::hours_in(w, i, t)).filter(|x| (x - h).abs() > 0.001);
                                    view! {
                                        <li class:known=known>
                                            <span class="imp-e">
                                                {t.clone()}
                                                {(times > 1).then(|| view! { <span class="imp-cap" title="So oft steht die Zeile im eingefügten Text, übernommen wird sie einmal">{format!("{}× im Text", times)}</span> })}
                                                {known.then(|| view! { <span class="imp-cap known">{match other_h {
                                                    Some(x) => format!("schon eingetragen, in der Woche {} h", fmt_h(x)),
                                                    None => "schon eingetragen".to_string(),
                                                }}</span> })}
                                            </span>
                                            <span class="imp-h">{format!("{} h", fmt_h(*h))}</span>
                                        </li>
                                    }
                                }).collect_view()}
                            </ul>
                        })}
                        {sum.map(|s| view! { <p class="imp-warn"><Icon name="alert-triangle"/>{s}</p> })}
                    }
                    .into_any()
                }
            };
            // ein blosses "Betrieb" ohne Eintraege aendert nichts
            let kind = p.days[i]
                .as_ref()
                .and_then(|d| d.kind.filter(|k| !(d.entries.is_empty() && *k == DayKind::Betrieb)))
                // nur, wenn sie so uebernommen wird: Tage, an denen schon etwas steht, behalten ihre Tagesart
                // ("Thema ersetzen", "Ergänzen")
                .filter(|k| {
                    let keeps_day = keeps_topic || (merged.is_some() && week.as_ref().is_some_and(|w| !(w.days[i].entries.is_empty() && w.days[i].kind == DayKind::Betrieb)));
                    !keeps_day || week.as_ref().is_some_and(|w| w.days[i].kind == *k)
                })
                .map(|k| k.label());
            view! {
                <div class="imp-day">
                    <div class="imp-dh">
                        <strong>{DAY_NAMES[i]}</strong>
                        <span class="imp-date">{date}</span>
                        {kind.map(|k| view! { <span class="imp-kind">{k}</span> })}
                    </div>
                    {body}
                </div>
            }
        })
        .collect_view();
    let topic = (p.topic_title.is_some() || p.topic_text.is_some()).then(|| {
        // so, wie es uebernommen wird: Links als Zeile „Link aus dem Import: …“ im Text,
        // Dateien im Repository als Anlage
        let (body, files) = p.topic_text.as_deref().map(import::imported_atts).unwrap_or_default();
        view! {
            <div class="imp-topic">
                <strong>"Thema der Woche: " {p.topic_title.clone().unwrap_or_default()}</strong>
                {(!body.trim().is_empty()).then(|| view! { <div class="imp-topic-text small">{body}</div> })}
                {(!files.is_empty()).then(|| view! {
                    <p class="imp-topic-atts small"><Icon name="paperclip"/><span>{crate::attach::plain_list(&files)}</span></p>
                })}
            </div>
        }
    });
    // mehrmals eingefuegt: eine Zeile mit Knopf zum Aufraeumen
    let copies = (p.copies > 1).then(|| {
        let msg = if p.copies_same {
            format!("Die Antwort steht {}-mal im Feld, übernommen wird sie einmal.", p.copies)
        } else {
            format!("Im Feld stehen {} verschiedene Antworten. Übernommen wird die letzte vollständige (Antwort {}), nichts wird vermischt.", p.copies, p.copy_used)
        };
        let keep = p.copy_text.clone();
        let label = if p.copies_same { "Feld aufräumen".to_string() } else { format!("Nur Antwort {} behalten", p.copy_used) };
        view! {
            <li class="imp-copies">
                <span>{msg}</span>
                <button class="btn small" type="button" on:click=move |_| {
                    text.set(keep.clone());
                    // der Knopf verschwindet mit dem Hinweis: Fokus ins Textfeld statt ins Leere
                    if let Some(t) = crate::util::document().get_element_by_id("imp-text").and_then(|e| wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlElement>(e).ok()) {
                        let _ = t.focus();
                    }
                }>{label}</button>
            </li>
        }
    });
    let notes = p.notes.clone();
    view! {
        <section class="imp-preview" aria-label="Vorschau">
            <h3 class="imp-ph">"Vorschau"</h3>
            {(copies.is_some() || !notes.is_empty()).then(|| view! {
                <ul class="imp-notes">
                    {copies}
                    {notes.into_iter().map(|n| view! { <li>{n}</li> }).collect_view()}
                </ul>
            })}
            {other.then(|| view! {
                <p class="imp-week">{format!("Der Text gehört zu KW {}/{} ({}). Angezeigt ist gerade KW {}.", target.1, target.0, range_label(target.0, target.1), k)}</p>
            })}
            {(!other && p.week.is_none() && p.kw.is_none()).then(|| view! {
                <p class="small muted">{format!("Im Text steht keine Kalenderwoche. Übernommen wird in KW {} ({}).", k, range_label(y, k))}</p>
            })}
            <div class="imp-days">{days}</div>
            {topic}
            {(has_content && !other).then(|| {
                let head = if existing > 0 {
                    format!("In KW {} {} schon {} {}.", k, if existing == 1 { "steht" } else { "stehen" }, existing, if existing == 1 { "Eintrag" } else { "Einträge" })
                } else {
                    format!("In KW {} steht schon etwas.", k)
                };
                let rest = if keeps_full {
                    "„Thema ersetzen …“ tauscht nur dein Thema der Woche gegen das aus der Antwort aus, die Tage bleiben. „Ersetzen …“ übernimmt auch die Tage aus der Antwort. Beide fragen vorher.".to_string()
                } else if keeps_topic {
                    "„Thema ersetzen …“ tauscht nur dein Thema der Woche gegen das aus der Antwort aus, die Tage bleiben. Es fragt vorher.".to_string()
                } else if only {
                    "Die Tagesarten aus der Antwort trägt nur „Ersetzen …“ ein, weil an diesen Tagen schon etwas steht. Es fragt vorher, wenn dabei Einträge wegfallen.".to_string()
                } else if p.day_count() == 0 && !own_topic {
                    "„Ergänzen“ trägt das Thema der Woche ein, die Tage bleiben, wie sie sind.".to_string()
                } else {
                    format!(
                        "„Ergänzen“ behält alles und fügt nur Neues hinzu{}. „Ersetzen“ tauscht {} aus und fragt vorher, wenn dabei etwas wegfällt.",
                        if own_topic && new_topic { ", dein Thema der Woche bleibt" } else { "" },
                        match (p.day_count(), new_topic) {
                            (0, _) => "dein Thema der Woche",
                            (_, true) => "die Tage und das Thema aus dem Import",
                            _ => "die Tage aus dem Import",
                        }
                    )
                };
                view! { <p class="small muted">{format!("{} {}", head, rest)}</p> }
            })}
            <p class="imp-sign small">"Übernommen wird als Entwurf. Lies jeden Eintrag noch einmal und pass ihn an: Mit deiner Unterschrift bestätigst du, dass alles stimmt."</p>
        </section>
    }
}

/// Geaenderte Tagesarten als Text ("Dienstag als Schule, Mittwoch als Urlaub"), leer wenn keine
fn kinds_txt(before: &Week, after: &Week) -> String {
    join_list(&kinds_list(before, after))
}

/// Geaenderte Tagesarten einzeln ("Mittwoch als Schule", "Freitag als Urlaub")
fn kinds_list(before: &Week, after: &Week) -> Vec<String> {
    (0..5).filter(|&i| after.days[i].kind != before.days[i].kind).map(|i| format!("{} als {}", DAY_NAMES[i], after.days[i].kind.label())).collect()
}

/// "a, b und c"; enthaelt ein Teil selbst "und" ("die Einträge am Montag und Dienstag"), dann "sowie" vor dem letzten
fn join_list(v: &[String]) -> String {
    match v.split_last() {
        Some((last, rest)) if !rest.is_empty() => {
            let and = if v.iter().any(|x| x.contains(" und ")) { "sowie" } else { "und" };
            format!("{} {} {}", rest.join(", "), and, last)
        }
        _ => v.join(""),
    }
}

/// Tage als Liste ("Montag, Mittwoch und Freitag")
fn day_list(v: &[usize]) -> String {
    join_list(&v.iter().map(|i| DAY_NAMES[*i].to_string()).collect::<Vec<_>>())
}

/// Bringt die Antwort nur Tagesarten fuer Tage, an denen schon etwas steht? "Ergänzen" aendert dann nichts, nur
/// "Ersetzen …" traegt sie ein
fn only_kinds_for_filled(w: &Week, p: &Parsed) -> bool {
    !import::topic_replaced(w, p) && import::changes_nothing(w, &import::apply(w, p, Mode::Ergaenzen, String::new)) && !kinds_list(w, &import::apply(w, p, Mode::Ersetzen, String::new)).is_empty()
}

/// Hat die Woche schon ein Thema? (Anlagen allein zaehlen nicht)
fn has_topic(w: &Week) -> bool {
    !w.topic_title.trim().is_empty() || !crate::attach::body(&w.topic_text).trim().is_empty()
}

/// Rueckmeldung nach dem Kopieren, je nach Umfang (Woche: die beim Kopieren gewaehlte)
fn copied_msg(s: Scope, (y, k): (i32, u32), week: Option<Week>) -> String {
    // Angaben zur Woche nur, wenn sie zur kopierten passt
    let week = week.filter(|w| w.year == y && w.kw == k);
    match s {
        Scope::Woche => "Kopiert. Füge ihn in Copilot Chat ein (App, Browser oder links in Teams), am besten in einem neuen Chat.".to_string(),
        Scope::Tag(d) => {
            let d = d.min(4);
            let mut m = format!(
                "Prompt für {}, {} kopiert. Füge ihn in Copilot Chat ein, am besten in einem neuen Chat. Steht in der Antwort nur dieser Tag, bleibt der Rest der Woche, wie er ist.",
                DAY_NAMES[d],
                day_date(y, k, d).format("%d.%m.")
            );
            // fester Tag: der Prompt bringt absehbar keine Eintraege (auch ohne Tooltip sichtbar, z. B. am Handy)
            if let Some(kind) = week.map(|w| w.days[d].kind).filter(|k| *k != DayKind::Betrieb) {
                m.push_str(&format!(" Im Berichtsheft steht der Tag auf „{}“, dafür schreibt Copilot keine Einträge.", kind.label()));
            }
            m
        }
        Scope::Thema => {
            let mut m = "Prompt fürs Thema der Woche kopiert. Füge ihn in Copilot Chat ein, am besten in einem neuen Chat. Die Tage bleiben beim Übernehmen, wie sie sind.".to_string();
            if week.as_ref().is_some_and(has_topic) {
                m.push_str(" Dein vorhandenes Thema tauschst du dann mit „Thema ersetzen …“ aus.");
            }
            m
        }
    }
}

/// Tooltip eines Tagesknopfs: Datum, dazu feste Tagesart oder schon vorhandene Eintraege
fn part_title(d: usize, (y, k): (i32, u32), week: Option<Week>) -> String {
    let mut t = format!("Prompt nur für {}, {} kopieren", DAY_NAMES[d], de_date(day_date(y, k, d)));
    if let Some(day) = week.as_ref().map(|w| &w.days[d]) {
        if day.kind != DayKind::Betrieb {
            t.push_str(&format!(" · im Berichtsheft „{}“, dafür schreibt Copilot keine Einträge", day.kind.label()));
        } else if !day.entries.is_empty() {
            t.push_str(" · hat schon Einträge: „Ergänzen“ lässt nur gleich lautende weg, „Ersetzen …“ tauscht den Tag aus");
        }
    }
    t
}

/// Tooltip des Knopfs „Thema der Woche“
fn topic_title(week: Option<Week>) -> String {
    let mut t = "Prompt nur für das Thema der Woche kopieren".to_string();
    if week.as_ref().is_some_and(has_topic) {
        t.push_str(" · du hast schon ein Thema, austauschen kannst du es mit „Thema ersetzen …“");
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: [f64; 5] = [7.75, 7.75, 7.75, 7.75, 6.0];

    #[test]
    fn listen_ohne_doppeltes_und() {
        let v = |x: &[&str]| x.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(join_list(&v(&["1 Eintrag"])), "1 Eintrag");
        assert_eq!(join_list(&v(&["1 Eintrag", "Mittwoch als Schule", "Freitag als Urlaub", "das Thema der Woche"])), "1 Eintrag, Mittwoch als Schule, Freitag als Urlaub und das Thema der Woche");
        assert_eq!(join_list(&v(&["die Einträge am Montag und Dienstag", "dein Thema der Woche"])), "die Einträge am Montag und Dienstag sowie dein Thema der Woche");
        assert_eq!(day_list(&[0, 2, 4]), "Montag, Mittwoch und Freitag");
    }

    #[test]
    fn nur_tagesarten_fuer_ausgefuellte_tage() {
        let p = import::parse("Quellen: Kalender gelesen\nBelege: x\nOffene Fragen: keine\n\nDonnerstag 17.12.2026 | Urlaub\nENDE").unwrap();
        // Do hat Eintraege: "Ergänzen" aendert nichts, nur "Ersetzen …" traegt Urlaub ein
        let mut w = Week::empty(2026, 51, &T);
        w.days[0].entries.push(crate::week::Entry { id: "a".into(), text: "Patchday".into(), hours: 1.0 });
        w.days[3].entries.push(crate::week::Entry { id: "b".into(), text: "Doku".into(), hours: 3.0 });
        assert!(only_kinds_for_filled(&w, &p));
        // Do leer, aber schon Schule: steht auch schon etwas
        let mut s = Week::empty(2026, 51, &T);
        s.days[0].entries.push(crate::week::Entry { id: "a".into(), text: "Patchday".into(), hours: 1.0 });
        s.days[3].kind = DayKind::Schule;
        assert!(only_kinds_for_filled(&s, &p));
        // Do leer und Betrieb: "Ergänzen" traegt Urlaub selbst ein
        let mut e = Week::empty(2026, 51, &T);
        e.days[0].entries.push(crate::week::Entry { id: "a".into(), text: "Patchday".into(), hours: 1.0 });
        assert!(!only_kinds_for_filled(&e, &p));
    }
}
