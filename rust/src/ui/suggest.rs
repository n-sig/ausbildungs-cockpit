//! Vorschlagsliste „Schon mal eingetragen“ am Eingabefeld eines Tages (ersetzt die datalist).
//!
//! Das Feld ist eine mitwachsende `<textarea rows=1>` mit ARIA-Combobox (langer Text ist beim
//! Tippen ganz zu sehen; Eintraege bleiben einzeilig, Enter fuegt keinen Umbruch ein). Die Liste
//! erscheint ab 2 Zeichen (Pfeil runter im leeren Feld zeigt die haeufigsten), Pfeile waehlen,
//! Enter uebernimmt Text und zuletzt benutzte Stunden. Enter ohne markierte Zeile traegt ein, was im
//! Feld steht. Esc schliesst, ein zweites Esc leert das Feld. Die Trefferzahl wird vorgelesen.
//! Am Handy stehen hoechstens 3 Vorschlaege ueber dem Feld, damit nichts unter der Tastatur liegt.
//! Mehrzeilig Eingefuegtes geht an `on_lines`, wenn daraus mindestens zwei Eintraege werden (der
//! Aufrufer fragt: einzeln oder als ein Eintrag); sonst kommt es als eine Zeile ins Feld.
//!
//! Die Rangfolge ist rein und getestet: Anfang des Textes vor Wortanfang vor irgendwo im Text,
//! danach Haeufigkeit, wie kurz es her ist und ob es am selben Wochentag war. Schul- und
//! Betriebseintraege bleiben getrennt (die andere Art kommt nur hinten dran). Was am Tag schon
//! steht, wird nicht vorgeschlagen. Umlaute zaehlen auch ausgeschrieben (ä = ae).

use leptos::html;
use leptos::prelude::*;
use std::cell::Cell;

/// Hoechstens so viele Vorschlaege
pub const MAX: usize = 6;

/// Was beim Einfuegen passiert
#[derive(Debug, PartialEq)]
pub(crate) enum Paste {
    /// eine Zeile: der Browser fuegt selbst ein
    Native,
    /// mindestens zwei Eintraege (wie `import::pasted_lines` sie zaehlt): an `on_lines`
    Lines,
    /// sonst als eine Zeile an der Cursorstelle ins Feld, nichts geht verloren
    /// („Drucker eingerichtet“ und „2 h“ in getrennten Zeilen, Zeilen nur mit „**“ oder „|“)
    One(String),
}

pub(crate) fn paste_plan(t: &str) -> Paste {
    if !t.contains(['\n', '\r']) {
        Paste::Native
    } else if crate::import::pasted_lines(t).len() >= 2 {
        Paste::Lines
    } else {
        Paste::One(crate::week::single_line(t))
    }
}

/// Ein frueher eingetragener Text (zusammengefasst ueber alle Wochen)
#[derive(Clone, Debug, PartialEq)]
pub struct Cand {
    /// Text wie zuletzt geschrieben
    pub text: String,
    /// Stunden beim letzten Mal
    pub hours: f64,
    /// So oft eingetragen
    pub count: u32,
    /// Fortlaufende Woche des letzten Males (Jahr * 53 + KW)
    pub last: i64,
    /// Bitmaske der Wochentage (Mo = 1)
    pub weekdays: u8,
    /// Wie oft an Schultagen eingetragen
    pub school: u32,
}

/// Ein Treffer fuer die Liste: Text, Stunden und der passende Teil (Zeichen von, bis) zum Hervorheben
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub text: String,
    pub hours: f64,
    pub mark: Option<(usize, usize)>,
}

/// Fortlaufende Wochennummer fuer „wie lange her“
pub fn week_ord(y: i32, kw: u32) -> i64 {
    y as i64 * 53 + kw as i64
}

/// Klein, Umlaute ausgeschrieben. Liefert die Zeichen und zu jedem die Stelle im Original.
pub fn fold(s: &str) -> (Vec<char>, Vec<usize>) {
    let mut out = vec![];
    let mut map = vec![];
    for (i, c) in s.chars().enumerate() {
        let rep: &[char] = match c {
            'ä' | 'Ä' => &['a', 'e'],
            'ö' | 'Ö' => &['o', 'e'],
            'ü' | 'Ü' => &['u', 'e'],
            'ß' | 'ẞ' => &['s', 's'],
            _ => &[],
        };
        if rep.is_empty() {
            for l in c.to_lowercase() {
                out.push(l);
                map.push(i);
            }
        } else {
            for l in rep {
                out.push(*l);
                map.push(i);
            }
        }
    }
    (out, map)
}

fn fold_str(s: &str) -> String {
    fold(s).0.into_iter().collect()
}

/// Alle frueheren Eintraege zusammenfassen. `weeks`: (Jahr, KW, Woche), Reihenfolge egal.
pub fn collect<'a>(weeks: impl IntoIterator<Item = (i32, u32, &'a crate::week::Week)>) -> Vec<Cand> {
    let mut by: std::collections::HashMap<String, Cand> = std::collections::HashMap::new();
    for (y, kw, w) in weeks {
        let ord = week_ord(y, kw);
        for (d, day) in w.days.iter().enumerate() {
            let school = day.kind == crate::week::DayKind::Schule;
            for e in &day.entries {
                let t = crate::week::single_line(&e.text);
                if t.chars().count() < 2 {
                    continue;
                }
                let c = by.entry(fold_str(&t)).or_insert_with(|| Cand { text: t.clone(), hours: e.hours, count: 0, last: i64::MIN, weekdays: 0, school: 0 });
                c.count += 1;
                c.weekdays |= 1 << d;
                c.school += school as u32;
                // juengster Stand zaehlt fuer Text und Stunden
                if ord >= c.last {
                    c.last = ord;
                    c.text = t;
                    c.hours = e.hours;
                }
            }
        }
    }
    let mut out: Vec<Cand> = by.into_values().collect();
    out.sort_by(|a, b| b.last.cmp(&a.last).then(b.count.cmp(&a.count)).then(a.text.cmp(&b.text)));
    out
}

/// Wo passt die Eingabe? 0 = Textanfang, 1 = Wortanfang, 2 = irgendwo; dazu die Stelle im gefalteten Text
fn match_at(hay: &[char], q: &[char]) -> Option<(u8, usize)> {
    if q.is_empty() {
        return Some((0, 0));
    }
    if hay.len() < q.len() {
        return None;
    }
    let mut best: Option<(u8, usize)> = None;
    for i in 0..=hay.len() - q.len() {
        if hay[i..i + q.len()] == *q {
            let class = if i == 0 {
                0
            } else if !hay[i - 1].is_alphanumeric() {
                1
            } else {
                2
            };
            if best.is_none_or(|b| class < b.0) {
                best = Some((class, i));
            }
            if class == 0 {
                break;
            }
        }
    }
    best
}

/// Vorschlaege fuer eine Eingabe. `day_texts`: was am Tag schon steht (wird ausgelassen).
/// `school`: der Tag ist ein Schultag. `weekday`: 0 = Montag. `now`: week_ord der Woche.
pub fn rank(pool: &[Cand], query: &str, day_texts: &[String], school: bool, weekday: usize, now: i64) -> Vec<Hit> {
    let (q, _) = fold(query.trim());
    let taken: Vec<String> = day_texts.iter().map(|t| fold_str(&crate::week::single_line(t))).collect();
    let mut scored: Vec<(bool, u8, f64, Hit)> = vec![];
    for c in pool {
        let (hay, map) = fold(&c.text);
        let folded: String = hay.iter().collect();
        if taken.contains(&folded) {
            continue;
        }
        // genau das Getippte: nichts mehr vorzuschlagen
        if !q.is_empty() && hay == q {
            continue;
        }
        let Some((class, at)) = match_at(&hay, &q) else { continue };
        // Schule und Betrieb trennen: die andere Art nur hinten dran
        let other = if school { c.school * 2 < c.count } else { c.school * 2 > c.count };
        let age = (now - c.last).max(0) as f64;
        let mut score = (1.0 + c.count as f64).ln() + 2.0 / (1.0 + age / 4.0);
        if c.weekdays & (1 << weekday.min(7)) != 0 {
            score += 0.6;
        }
        let mark = (!q.is_empty()).then(|| (map[at], map[at + q.len() - 1] + 1));
        scored.push((other, class, score, Hit { text: c.text.clone(), hours: c.hours, mark }));
    }
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(b.2.total_cmp(&a.2)).then(a.3.text.cmp(&b.3.text)));
    scored.into_iter().take(MAX).map(|s| s.3).collect()
}

/// Text in (davor, Treffer, danach) teilen, nach Zeichen
pub fn split_mark(text: &str, mark: Option<(usize, usize)>) -> (String, String, String) {
    let Some((a, b)) = mark else { return (text.to_string(), String::new(), String::new()) };
    let cs: Vec<char> = text.chars().collect();
    let (a, b) = (a.min(cs.len()), b.min(cs.len()));
    (cs[..a].iter().collect(), cs[a..b].iter().collect(), cs[b..].iter().collect())
}

thread_local! {
    static SEQ: Cell<u32> = const { Cell::new(0) };
}

/// Am Handy: hoechstens so viele Vorschlaege, direkt ueber dem Feld
pub const MAX_TOUCH: usize = 3;

fn coarse() -> bool {
    crate::util::window().match_media("(pointer: coarse)").ok().flatten().is_some_and(|m| m.matches())
}

/// Sichtbarer Bereich (oben, unten) im Fenster. Die Bildschirmtastatur am Handy verkleinert nur
/// den visualViewport, `innerHeight` bleibt gleich.
fn visible_band() -> (f64, f64) {
    let w = crate::util::window();
    let vv = js_sys::Reflect::get(&w, &"visualViewport".into()).ok().filter(|v| v.is_object());
    let num = |v: &wasm_bindgen::JsValue, k: &str| js_sys::Reflect::get(v, &k.into()).ok().and_then(|x| x.as_f64());
    match vv.as_ref().and_then(|v| Some((num(v, "offsetTop")?, num(v, "height")?))) {
        Some((top, h)) => (top, top + h),
        None => (0.0, w.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(800.0)),
    }
}

/// Eingabefeld mit Vorschlagsliste. `source` liefert die Treffer zur Eingabe, `on_take` uebernimmt
/// einen Treffer (Text setzt die Komponente selbst, Stunden entscheidet der Aufrufer). `on_enter`:
/// Enter ohne markierten Vorschlag (eintragen). `on_lines`: mehrzeiliger Text wurde eingefuegt.
#[component]
pub fn SuggestInput(
    input: NodeRef<html::Textarea>,
    text: RwSignal<String>,
    source: Callback<String, Vec<Hit>>,
    on_take: Callback<Hit>,
    on_enter: Callback<()>,
    on_lines: Callback<String>,
    label: String,
    #[prop(into)] placeholder: Signal<String>,
) -> impl IntoView {
    let id = SEQ.with(|s| {
        s.set(s.get() + 1);
        format!("sg-{}", s.get())
    });
    let hits = RwSignal::new(Vec::<Hit>::new());
    let open = RwSignal::new(false);
    let active = RwSignal::new(None::<usize>);
    let up = RwSignal::new(false);
    let list = NodeRef::<html::Div>::new();
    let touch = coarse();

    let close = move || {
        open.set(false);
        active.set(None);
    };
    let grow = move || {
        if let Some(el) = input.get_untracked() {
            super::widgets::autosize(&el);
        }
    };
    // Liste fuer die aktuelle Eingabe (force: auch unter 2 Zeichen, z. B. Pfeil runter)
    let refresh = move |force: bool| {
        let q = text.get_untracked();
        if !force && q.trim().chars().count() < 2 {
            hits.set(vec![]);
            close();
            return;
        }
        let mut h = source.run(q);
        if touch {
            h.truncate(MAX_TOUCH);
        }
        let any = !h.is_empty();
        hits.set(h);
        active.set(None);
        open.set(any);
        if any {
            // Platz im sichtbaren Bereich: am Handy darueber (die Tastatur steht unten), sonst
            // darunter, wenn es passt
            up.set(touch);
            request_animation_frame(move || {
                // inzwischen eine andere Woche: Feld und Liste sind schon entsorgt
                let (Some(l), Some(i)) = (list.try_get_untracked().flatten(), input.try_get_untracked().flatten()) else { return };
                let (top, bottom) = visible_band();
                let r = i.get_bounding_client_rect();
                let need = l.get_bounding_client_rect().height() + 8.0;
                let (above, below) = (r.top() - top, bottom - r.bottom());
                up.set(if touch { above >= need || below < need } else { below < need && above > need });
            });
        }
    };
    let take = move |i: usize| {
        let Some(h) = hits.with_untracked(|v| v.get(i).cloned()) else { return };
        text.set(h.text.clone());
        if let Some(el) = input.get_untracked() {
            el.set_value(&h.text);
            let end = h.text.encode_utf16().count() as u32;
            let _ = el.set_selection_range(end, end);
            let _ = el.focus();
        }
        grow();
        close();
        on_take.run(h);
    };
    let opt_id = {
        let id = id.clone();
        move |i: usize| format!("{}-{}", id, i)
    };
    // aktive Zeile sichtbar halten
    let oid = opt_id.clone();
    Effect::new(move |_| {
        if let Some(i) = active.get() {
            if let Some(el) = crate::util::document().get_element_by_id(&oid(i)) {
                let o = web_sys::ScrollIntoViewOptions::new();
                o.set_block(web_sys::ScrollLogicalPosition::Nearest);
                el.scroll_into_view_with_scroll_into_view_options(&o);
            }
        }
    });

    let on_key = move |ev: web_sys::KeyboardEvent| {
        // Enter bestaetigt eine laufende Eingabe (IME)
        if super::composing(&ev) {
            return;
        }
        // Enter (auch mit Umschalt oder Strg) fuegt nie einen Umbruch ein: Eintraege sind einzeilig
        if ev.key() == "Enter" {
            ev.prevent_default();
            if let (true, Some(a), false) = (open.get_untracked(), active.get_untracked(), ev.ctrl_key() || ev.meta_key()) {
                take(a);
            } else {
                close();
                on_enter.run(());
            }
            return;
        }
        if ev.alt_key() || ev.ctrl_key() || ev.meta_key() {
            return;
        }
        let n = hits.with_untracked(|h| h.len());
        match ev.key().as_str() {
            "ArrowDown" => {
                // langer, umbrochener Text: Pfeil runter bewegt erst den Cursor, am Textende oeffnet er
                // die Liste
                let inside = input.get_untracked().is_some_and(|el| {
                    let end = el.value().encode_utf16().count() as u32;
                    el.client_height() > 50 && el.selection_end().ok().flatten() != Some(end)
                });
                if !open.get_untracked() && inside {
                    return;
                }
                ev.prevent_default();
                if !open.get_untracked() {
                    refresh(true);
                    if open.get_untracked() {
                        active.set(Some(0));
                    }
                } else if n > 0 {
                    active.set(Some(active.get_untracked().map(|a| (a + 1) % n).unwrap_or(0)));
                }
            }
            "ArrowUp" if open.get_untracked() && n > 0 => {
                ev.prevent_default();
                active.set(Some(active.get_untracked().map(|a| (a + n - 1) % n).unwrap_or(n - 1)));
            }
            "Escape" => {
                if open.get_untracked() {
                    ev.prevent_default();
                    ev.stop_propagation();
                    close();
                } else if !text.get_untracked().is_empty() {
                    ev.prevent_default();
                    ev.stop_propagation();
                    text.set(String::new());
                    if let Some(el) = input.get_untracked() {
                        el.set_value("");
                    }
                    grow();
                }
            }
            "Tab" => close(),
            _ => {}
        }
    };

    // Einfuegen: mehrere Eintraege fragt der Aufrufer nach, sonst eine Zeile ohne Umbruch ins Feld
    let on_paste = move |ev: web_sys::ClipboardEvent| {
        let Some(t) = ev.clipboard_data().and_then(|d| d.get_data("text/plain").ok()) else { return };
        let one = match paste_plan(&t) {
            Paste::Native => return,
            Paste::Lines => {
                ev.prevent_default();
                close();
                on_lines.run(t);
                return;
            }
            Paste::One(one) => one,
        };
        ev.prevent_default();
        if let Some(el) = input.get_untracked() {
            let start = el.selection_start().ok().flatten().unwrap_or(0);
            let end = el.selection_end().ok().flatten().unwrap_or(start);
            let _ = el.set_range_text_with_start_and_end(&one, start, end);
            let caret = start + one.encode_utf16().count() as u32;
            let _ = el.set_selection_range(caret, caret);
            text.set(el.value());
        }
        grow();
        refresh(false);
    };

    let status = move || {
        if !open.get() {
            return String::new();
        }
        match hits.with(|h| h.len()) {
            1 => "1 Vorschlag, mit Pfeil nach unten auswählen".to_string(),
            n => format!("{} Vorschläge, mit Pfeil nach unten auswählen", n),
        }
    };
    let list_id = format!("{}-list", id);
    let oid = opt_id.clone();
    view! {
        <span class="sugg-wrap">
            <textarea
                node_ref=input
                class="add-text"
                rows="1"
                role="combobox"
                autocomplete="off"
                enterkeyhint="done"
                aria-autocomplete="list"
                aria-expanded=move || open.get().to_string()
                aria-controls=list_id.clone()
                aria-activedescendant=move || active.get().map(|i| oid(i))
                aria-label=label
                placeholder=move || placeholder.get()
                on:input=move |ev| {
                    let v = event_target_value(&ev);
                    // Umbrueche (gezogener Text, Diktat) gleich zu Leerzeichen: Eintraege sind einzeilig
                    if v.contains(['\n', '\r']) {
                        let one = v.replace("\r\n", " ").replace(['\n', '\r'], " ");
                        if let Some(el) = input.get_untracked() {
                            el.set_value(&one);
                        }
                        text.set(one);
                    } else {
                        text.set(v);
                    }
                    grow();
                    refresh(false);
                }
                on:keydown=on_key
                on:paste=on_paste
                on:blur=move |_| close()
            ></textarea>
            <div class="sugg" class:up=move || up.get() class:touch=touch node_ref=list hidden=move || !open.get()>
                <div class="sugg-h" aria-hidden="true">"Schon mal eingetragen"</div>
                <div role="listbox" id=list_id aria-label="Schon mal eingetragen">
                    {move || {
                        let oid = opt_id.clone();
                        hits.get().into_iter().enumerate().map(|(i, h)| {
                            let (a, m, b) = split_mark(&h.text, h.mark);
                            view! {
                                <div role="option" id=oid(i) class="sugg-opt" aria-selected=move || (active.get() == Some(i)).to_string()
                                    on:pointerdown=|ev: web_sys::PointerEvent| ev.prevent_default()
                                    on:click=move |_| take(i)>
                                    <span class="sugg-t">{a}<mark>{m}</mark>{b}</span>
                                    <span class="sugg-hours">{format!("{} h", crate::util::fmt_h(h.hours))}</span>
                                </div>
                            }
                        }).collect_view()
                    }}
                </div>
                <div class="sugg-foot" aria-hidden="true"><kbd>"↑"</kbd><kbd>"↓"</kbd>" auswählen · "<kbd>"Enter"</kbd>" übernehmen · "<kbd>"Esc"</kbd>" schließen"</div>
            </div>
            <span class="sr-only" role="status" aria-live="polite">{status}</span>
        </span>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::week::{DayKind, Entry, Week};

    fn wk(y: i32, kw: u32, days: &[(DayKind, &[(&str, f64)])]) -> Week {
        let mut w = Week::empty(y, kw, &[8.0; 5]);
        for (i, (k, es)) in days.iter().enumerate() {
            w.days[i].kind = *k;
            w.days[i].entries = es.iter().enumerate().map(|(n, (t, h))| Entry { id: format!("{}-{}-{}", kw, i, n), text: t.to_string(), hours: *h }).collect();
        }
        w
    }

    #[test]
    fn einfuegen_verschluckt_nichts() {
        // nur wenn die Leiste „N Zeilen erkannt“ erscheint (ab 2 Eintraegen), geht der Text dorthin
        assert_eq!(paste_plan("Drucker eingerichtet"), Paste::Native);
        assert_eq!(paste_plan("Drucker eingerichtet\nMonitor getauscht"), Paste::Lines);
        assert_eq!(paste_plan("- Drucker eingerichtet\n- Monitor getauscht 1 h\n"), Paste::Lines);
        assert_eq!(paste_plan("Drucker eingerichtet\n2 h\nMonitor getauscht\n1 h"), Paste::Lines);
        for (t, one) in [
            ("Drucker eingerichtet\n2 h", "Drucker eingerichtet 2 h"),
            ("Drucker eingerichtet\n(1,5 h)", "Drucker eingerichtet (1,5 h)"),
            ("Drucker eingerichtet\r\n1,5 Std.\r\n", "Drucker eingerichtet 1,5 Std."),
            ("Monitor getauscht\n**", "Monitor getauscht **"),
            ("Ticket 4711\n|", "Ticket 4711 |"),
            ("Drucker eingerichtet\n\n", "Drucker eingerichtet"),
            ("\n \n", ""),
        ] {
            assert_eq!(paste_plan(t), Paste::One(one.to_string()), "{:?}", t);
        }
    }

    #[test]
    fn folding_maps_back_to_original() {
        let (f, m) = fold("Prüfung Öl");
        assert_eq!(f.iter().collect::<String>(), "pruefung oel");
        assert_eq!(m[2], 2); // u von ü
        assert_eq!(m[3], 2); // e von ü
        assert_eq!(m[4], 3); // f
        // „ue“ und „ü“ finden dasselbe, die Markierung deckt das ganze ü
        let pool = collect([(2026, 50, &wk(2026, 50, &[(DayKind::Betrieb, &[("Drucker prüfen", 1.0)])]))]);
        let a = rank(&pool, "prue", &[], false, 1, week_ord(2026, 50));
        let b = rank(&pool, "prü", &[], false, 1, week_ord(2026, 50));
        assert_eq!(a, b);
        assert_eq!(split_mark(&a[0].text, a[0].mark), ("Drucker ".into(), "prü".into(), "fen".into()));
        // ein halbes ü markiert das ganze Zeichen
        let c = rank(&pool, "dru", &[], false, 1, week_ord(2026, 50));
        assert_eq!(split_mark(&c[0].text, c[0].mark).1, "Dru");
    }

    #[test]
    fn ranking_order_and_limits() {
        use DayKind::*;
        let weeks = [
            wk(2026, 40, &[(Betrieb, &[("Tickets bearbeitet", 2.0), ("Server neu gestartet", 1.0)]), (Schule, &[("LF3: Subnetting", 3.0)])]),
            wk(2026, 48, &[(Betrieb, &[("Tickets bearbeitet", 3.0), ("Netzwerkdose geprüft", 1.5)]), (Schule, &[("LF5: Python", 3.0)])]),
            wk(2026, 49, &[(Betrieb, &[("Alte Tickets archiviert", 1.0), ("Monitor getauscht", 0.5)])]),
        ];
        let pool = collect(weeks.iter().map(|w| (w.year, w.kw, w)));
        let now = week_ord(2026, 50);
        // Textanfang vor Wortanfang; Stunden vom letzten Mal (KW 48: 3 h)
        let h = rank(&pool, "tick", &[], false, 0, now);
        assert_eq!(h.iter().map(|h| h.text.as_str()).collect::<Vec<_>>(), ["Tickets bearbeitet", "Alte Tickets archiviert"]);
        assert_eq!(h[0].hours, 3.0);
        // Textanfang am Betriebstag zuerst; der Schuleintrag (passt mitten im Wort) nur dahinter
        let h = rank(&pool, "net", &[], false, 0, now);
        assert_eq!(h.iter().map(|h| h.text.as_str()).collect::<Vec<_>>(), ["Netzwerkdose geprüft", "LF3: Subnetting"]);
        // am Schultag andersherum
        let h = rank(&pool, "net", &[], true, 0, now);
        assert_eq!(h.iter().map(|h| h.text.as_str()).collect::<Vec<_>>(), ["LF3: Subnetting", "Netzwerkdose geprüft"]);
        // Wortanfang vor mitten im Wort
        let h = rank(&pool, "ar", &[], false, 0, now);
        assert_eq!(h[0].text, "Alte Tickets archiviert");
        let h = rank(&pool, "tz", &[], false, 0, now);
        assert_eq!(h[0].text, "Netzwerkdose geprüft");
        // was am Tag schon steht, kommt nicht; genau das Getippte auch nicht
        let h = rank(&pool, "tick", &["Tickets bearbeitet".into()], false, 0, now);
        assert_eq!(h.iter().map(|h| h.text.as_str()).collect::<Vec<_>>(), ["Alte Tickets archiviert"]);
        assert!(rank(&pool, "tickets bearbeitet", &[], false, 0, now).iter().all(|h| h.text != "Tickets bearbeitet"));
        // Schultag: Schuleintraege zuerst, Betrieb nur dahinter
        let h = rank(&pool, "", &[], true, 1, now);
        assert_eq!(&h[0].text[..2], "LF");
        assert_eq!(&h[1].text[..2], "LF");
        // Betriebstag: Schule hinten
        let h = rank(&pool, "", &[], false, 0, now);
        assert!(!h[0].text.starts_with("LF"));
        assert!(h.len() <= MAX);
        // kurz her schlaegt lange her (gleiche Haeufigkeit, kein Wochentag-Vorteil)
        let h = rank(&pool, "", &[], false, 4, now);
        let pos = |t: &str| h.iter().position(|x| x.text == t);
        assert!(pos("Monitor getauscht") < pos("Server neu gestartet") || pos("Server neu gestartet").is_none());
        // nichts passt: leer
        assert!(rank(&pool, "xyz", &[], false, 0, now).is_empty());
    }

    #[test]
    fn collect_merges_spelling_and_keeps_latest() {
        let w1 = wk(2026, 10, &[(DayKind::Betrieb, &[("Backup prüfen", 1.0), ("x", 1.0)])]);
        let w2 = wk(2026, 12, &[(DayKind::Betrieb, &[("Backup Prüfen", 2.0)])]);
        let pool = collect([(2026, 12, &w2), (2026, 10, &w1)]);
        assert_eq!(pool.len(), 1, "zu kurze Texte fallen weg, Gross/Klein zaehlt nicht");
        assert_eq!(pool[0].count, 2);
        assert_eq!(pool[0].text, "Backup Prüfen");
        assert_eq!(pool[0].hours, 2.0);
    }
}
