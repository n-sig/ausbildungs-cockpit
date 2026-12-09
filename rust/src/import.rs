//! Woche importieren: Text aus Copilot (oder einer Datei) lesen und in eine
//! Berichtsheft-Woche uebernehmen. Dazu der Prompt, den man Copilot gibt.
//!
//! Das Format ist absichtlich einfach und wird nachsichtig gelesen: Copilot
//! haelt sich nicht immer genau an Vorgaben (Fettschrift, Aufzaehlungszeichen,
//! "Std." statt "h", Text vor und nach dem Block). Alles, was unsicher ist,
//! landet als Hinweis in der Vorschau - uebernommen wird erst nach Klick.

use crate::util::{de_date, fmt_h};
use crate::week::*;
use chrono::NaiveDate;

pub const MARKER: &str = "COCKPIT-WOCHE";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ImportDay {
    /// None = im Text keine Tagesart erkannt
    pub kind: Option<DayKind>,
    pub entries: Vec<(String, f64)>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Parsed {
    /// Kalenderwoche aus dem Text (KW-Zeile oder Datumsangaben)
    pub week: Option<(i32, u32)>,
    pub days: [Option<ImportDay>; 5],
    pub topic_title: Option<String>,
    pub topic_text: Option<String>,
    /// Hinweise fuer die Vorschau (nichts davon verhindert den Import)
    pub notes: Vec<String>,
}

impl Parsed {
    pub fn entry_count(&self) -> usize {
        self.days.iter().flatten().map(|d| d.entries.len()).sum()
    }
    pub fn day_count(&self) -> usize {
        self.days.iter().flatten().count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Einträge dazunehmen, Vorhandenes bleibt
    Ergaenzen,
    /// Tage aus dem Import ersetzen, andere Tage bleiben
    Ersetzen,
}

const WEEKDAYS: [(&str, &str); 7] = [
    ("montag", "mo"),
    ("dienstag", "di"),
    ("mittwoch", "mi"),
    ("donnerstag", "do"),
    ("freitag", "fr"),
    ("samstag", "sa"),
    ("sonntag", "so"),
];

// ---------------------------------------------------------------------------
// Lesen
// ---------------------------------------------------------------------------

/// Den relevanten Teil herausschneiden: den Codeblock mit der Woche, ab der Kennzeile.
fn relevant(text: &str) -> String {
    let t = text.replace("\r\n", "\n").replace(['\u{a0}', '\u{202f}'], " ");
    let mut body = t.clone();
    if t.contains("```") {
        let parts: Vec<&str> = t.split("```").collect();
        // ungerade Teile liegen in Codebloecken; den letzten mit Woche nehmen
        // (wer den ganzen Chat kopiert, hat vorne das Beispiel aus dem Prompt)
        if let Some(block) = parts.iter().skip(1).step_by(2).rev().find(|b| {
            let l = b.to_lowercase();
            l.contains(&MARKER.to_lowercase()) || l.lines().any(|x| weekday_head(x).is_some())
        }) {
            // erste Zeile ist die Sprache (```text)
            body = match block.split_once('\n') {
                Some((first, rest)) if !first.trim().contains(' ') && weekday_head(first).is_none() => rest.to_string(),
                _ => block.to_string(),
            };
        }
    }
    let upper = body.to_uppercase();
    if let Some(i) = upper.find(MARKER) {
        let line_start = body[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
        body = body[line_start..].to_string();
    }
    body
}

/// Markdown-Schmuck am Zeilenanfang und Fettschrift entfernen.
fn clean(line: &str) -> String {
    let t = line.replace("**", "").replace("__", "");
    t.trim().trim_start_matches(['#', '>', ' ', '\t']).trim().to_string()
}

/// Aufzaehlungszeichen am Anfang? (- * • – oder 1.)
fn strip_bullet(line: &str) -> Option<&str> {
    let t = line.trim_start();
    for b in ["- ", "* ", "• ", "– ", "— ", "· ", "+ "] {
        if let Some(r) = t.strip_prefix(b) {
            return Some(r.trim_start());
        }
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits < 3 {
        let r = &t[digits..];
        if let Some(r) = r.strip_prefix(". ").or_else(|| r.strip_prefix(") ")) {
            return Some(r.trim_start());
        }
    }
    None
}

/// Beginnt die Zeile mit einem Wochentag? -> (Index 0..6, Rest der Zeile)
fn weekday_head(line: &str) -> Option<(usize, String)> {
    if strip_bullet(line).is_some() {
        return None;
    }
    let c = clean(line).trim_start_matches(['[', '(']).to_string();
    let l = c.to_lowercase();
    for (i, (long, short)) in WEEKDAYS.iter().enumerate() {
        let rest = if let Some(r) = l.strip_prefix(long) {
            r
        } else if let Some(r) = l.strip_prefix(short) {
            // "Mo", "Mo.", "Mo," - aber nicht "Monitor"
            if r.starts_with(|ch: char| ch.is_alphabetic()) {
                continue;
            }
            r
        } else {
            continue;
        };
        if rest.starts_with(|ch: char| ch.is_alphabetic()) {
            continue;
        }
        let off = c.len() - rest.len();
        return Some((i, c[off..].to_string()));
    }
    None
}

fn kind_in(s: &str) -> Option<DayKind> {
    let l = s.to_lowercase();
    if l.contains("unterricht") || l.contains("lernfeld") || l.contains("schule") {
        return Some(DayKind::Schule);
    }
    if l.contains("arbeitsunf") || l.contains("krank") {
        return Some(DayKind::Krank);
    }
    DayKind::from_str(&l)
}

/// "7,75" / "2.5" / "1:30" mit Einheit h, Std., Stunden oder min -> Stunden. Ohne Einheit: None.
fn hours_with_unit(s: &str) -> Option<f64> {
    let t = s.trim().trim_matches(['(', ')', '[', ']', '*', ' ']).to_lowercase();
    let units: [(&str, f64); 8] = [
        ("stunden", 1.0),
        ("stunde", 1.0),
        ("std.", 1.0),
        ("std", 1.0),
        ("minuten", 1.0 / 60.0),
        ("min.", 1.0 / 60.0),
        ("min", 1.0 / 60.0),
        ("h", 1.0),
    ];
    for (u, f) in units {
        if let Some(n) = t.strip_suffix(u) {
            let n = n.trim();
            if n.is_empty() || !n.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.' || c == ':') {
                continue;
            }
            let v = if f == 1.0 {
                crate::util::parse_hours(n)?
            } else {
                n.replace(',', ".").parse::<f64>().ok()? * f
            };
            return (v > 0.0 && v <= 24.0).then_some((v * 100.0).round() / 100.0);
        }
    }
    None
}

/// Eintragszeile zerlegen: (Text, Stunden). Erkennt "2,5 h | Text", "Text | 2,5 h",
/// "2,5 h: Text", "Text (2,5 h)", "Text – 2,5 h".
fn entry_line(line: &str) -> (String, Option<f64>) {
    let l = line.replace("**", "").replace('\t', " ");
    let l = l.trim();
    if l.contains('|') {
        let parts: Vec<&str> = l.split('|').map(str::trim).filter(|p| !p.is_empty()).collect();
        let plain = |p: &str| p.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.' || c == ':') && crate::util::parse_hours(p).map(|v| v > 0.0).unwrap_or(false);
        let pos = parts.iter().position(|p| hours_with_unit(p).is_some()).or_else(|| parts.iter().position(|p| plain(p)));
        if let Some(pos) = pos {
            let h = hours_with_unit(parts[pos]).or_else(|| crate::util::parse_hours(parts[pos]).map(|v| (v * 100.0).round() / 100.0));
            let text = parts.iter().enumerate().filter(|(i, _)| *i != pos).map(|(_, p)| *p).collect::<Vec<_>>().join(" – ");
            return (text, h);
        }
        // "? h | Text": Platzhalter statt Stunden
        if parts.len() >= 2 && parts[0].chars().count() <= 8 && (parts[0].contains('?') || parts[0].to_lowercase().ends_with('h')) {
            return (parts[1..].join(" – "), None);
        }
    }
    // Stunden vorne: Zahl + Einheit, dann Trenner
    let n = l.chars().take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | ':' | '(' | '[')).count();
    if n > 0 {
        let rest = &l[l.char_indices().nth(n).map(|(i, _)| i).unwrap_or(l.len())..];
        let unit: String = rest.trim_start().chars().take_while(|c| c.is_alphabetic() || *c == '.').collect();
        let cand = format!("{}{}", &l[..l.len() - rest.len()], unit);
        if let Some(h) = hours_with_unit(&cand) {
            let after = rest.trim_start()[unit.len()..].trim_start_matches([')', ']', ' ', ':', '|', '-', '–', '—', ',']);
            return (after.trim().to_string(), Some(h));
        }
    }
    // Stunden hinten in Klammern
    if l.ends_with(')') {
        if let Some(open) = l.rfind('(') {
            if let Some(h) = hours_with_unit(&l[open..]) {
                return (l[..open].trim().trim_end_matches([':', '-', '–', ',']).trim().to_string(), Some(h));
            }
        }
    }
    // Stunden hinten nach Trenner
    for sep in [" – ", " — ", " - ", ": ", ", "] {
        if let Some((a, b)) = l.rsplit_once(sep) {
            if let Some(h) = hours_with_unit(b) {
                return (a.trim().to_string(), Some(h));
            }
        }
    }
    // "Monitor getauscht 1 h"
    let w: Vec<&str> = l.rsplitn(3, ' ').collect();
    if w.len() == 3 {
        if let Some(h) = hours_with_unit(&format!("{}{}", w[1], w[0])).filter(|_| w[1].starts_with(|c: char| c.is_ascii_digit())) {
            return (w[2].trim().trim_end_matches([':', '-', '–', ',']).trim().to_string(), Some(h));
        }
    }
    (l.to_string(), None)
}

fn year_in(s: &str) -> Option<i32> {
    let b = s.as_bytes();
    (0..b.len().saturating_sub(3)).find_map(|i| {
        let w = &b[i..i + 4];
        let boundary = (i == 0 || !b[i - 1].is_ascii_digit()) && (i + 4 == b.len() || !b[i + 4].is_ascii_digit());
        (boundary && w.iter().all(u8::is_ascii_digit) && (w[0] == b'2'))
            .then(|| std::str::from_utf8(w).ok()?.parse().ok())
            .flatten()
    })
}

/// "KW 49/2026", "Kalenderwoche 49 (2026)", "KW49 2026"
fn kw_in(s: &str) -> Option<(Option<i32>, u32)> {
    let l = s.to_lowercase();
    for key in ["kalenderwoche", "kw"] {
        for (i, _) in l.match_indices(key) {
            if l[..i].chars().last().map(|c| c.is_alphabetic()).unwrap_or(false) {
                continue;
            }
            let rest = l[i + key.len()..].trim_start_matches([' ', '.', ':', '-']);
            let num: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(kw) = num.parse::<u32>() {
                if (1..=53).contains(&kw) {
                    return Some((year_in(&rest[num.len()..]), kw));
                }
            }
        }
    }
    None
}

/// dd.mm.yyyy oder dd.mm. in einer Zeile
fn date_in_line(s: &str, year: Option<i32>) -> Option<NaiveDate> {
    let b: Vec<char> = s.chars().collect();
    for i in 0..b.len() {
        if !b[i].is_ascii_digit() || (i > 0 && b[i - 1].is_ascii_digit()) {
            continue;
        }
        let rest: String = b[i..].iter().take(10).collect();
        let mut it = rest.split('.');
        let (Some(d), Some(m)) = (it.next(), it.next()) else { continue };
        let (Ok(d), Ok(m)) = (d.parse::<u32>(), m.parse::<u32>()) else { continue };
        let y = it
            .next()
            .map(|y| y.chars().take_while(|c| c.is_ascii_digit()).collect::<String>())
            .filter(|y| y.len() == 4)
            .and_then(|y| y.parse().ok())
            .or(year);
        if let Some(y) = y {
            if let Some(date) = NaiveDate::from_ymd_opt(y, m, d) {
                return Some(date);
            }
        }
    }
    None
}

/// Hinweise auf Daten, die nicht in einen Ausbildungsnachweis gehoeren.
fn sensitive(text: &str) -> Option<&'static str> {
    let l = text.to_lowercase();
    if ["passwort", "password", "kennwort", "pin:", "zugangsdaten"].iter().any(|w| l.contains(w)) {
        return Some("Zugangsdaten");
    }
    let ip = l.split(|c: char| !(c.is_ascii_digit() || c == '.')).any(|w| {
        let p: Vec<&str> = w.split('.').collect();
        p.len() == 4 && p.iter().all(|x| !x.is_empty() && x.len() <= 3 && x.parse::<u16>().map(|n| n <= 255).unwrap_or(false))
    });
    if ip {
        return Some("eine IP-Adresse");
    }
    if l.split_whitespace().any(|w| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '@' && c != '.');
        w.contains('@') && w.rsplit_once('@').map(|(a, d)| !a.is_empty() && d.contains('.')).unwrap_or(false)
    }) {
        return Some("eine E-Mail-Adresse");
    }
    None
}

fn short(s: &str) -> String {
    let t: String = s.chars().take(60).collect();
    if s.chars().count() > 60 {
        format!("{} …", t.trim_end())
    } else {
        t
    }
}

/// Text lesen. Err = darin ist keine Woche zu erkennen.
pub fn parse(text: &str) -> Result<Parsed, String> {
    let body = relevant(text);
    let mut p = Parsed::default();
    let mut kw_line: Option<(Option<i32>, u32)> = None;
    let mut first_date: Option<(usize, NaiveDate)> = None;
    let mut cur: Option<usize> = None;
    let mut weekend = false;
    let mut in_topic = false;
    let mut topic: Vec<String> = vec![];
    let mut no_hours = vec![];
    let mut open_days: Vec<&str> = vec![];
    let mut saw_end = false;
    let has_marker = body.to_uppercase().contains(MARKER);
    for raw in body.lines() {
        let c = clean(raw);
        let up = c.to_uppercase();
        if up == "ENDE" || up.starts_with("ENDE ") || up.starts_with(&format!("{} ENDE", MARKER)) {
            saw_end = true;
            break;
        }
        let before_days = p.day_count() == 0 && !in_topic;
        if up.starts_with(MARKER) || (before_days && (up.starts_with("KW") || up.starts_with("KALENDERWOCHE"))) {
            if kw_line.is_none() {
                kw_line = kw_in(&c);
            }
            continue;
        }
        if before_days && kw_line.is_none() && weekday_head(raw).is_none() {
            kw_line = kw_in(&c);
        }
        let lc = c.to_lowercase();
        let topic_head = ["thema der woche", "thema", "arbeitsvorgang", "wöchentlicher arbeitsvorgang", "woechentlicher arbeitsvorgang"]
            .iter()
            .find(|k| lc.starts_with(*k) && lc[k.len()..].trim_start().starts_with([':', '(', '-', '–']) || lc == **k);
        if strip_bullet(raw).is_none() && topic_head.is_some() {
            let k = topic_head.unwrap();
            let rest = c[k.len()..].trim_start_matches(|ch: char| ch == ':' || ch == '-' || ch == '–' || ch.is_whitespace());
            let rest = if rest.starts_with('(') { rest.split_once(')').map(|(_, r)| r).unwrap_or("") } else { rest };
            let title = rest.trim_start_matches([':', ' ', '-', '–']).trim();
            if !title.is_empty() {
                p.topic_title = Some(title.to_string());
            }
            in_topic = true;
            cur = None;
            continue;
        }
        if in_topic {
            let t = raw.trim_end();
            if p.topic_title.is_none() && topic.is_empty() {
                if let Some(r) = clean(t).strip_prefix("Titel:") {
                    p.topic_title = Some(r.trim().to_string());
                    continue;
                }
            }
            if t.trim().is_empty() && topic.is_empty() {
                continue;
            }
            topic.push(t.trim_start_matches('>').trim_start_matches(' ').replace("**", ""));
            continue;
        }
        if let Some((i, rest)) = weekday_head(raw) {
            weekend = i >= 5;
            cur = if weekend { None } else { Some(i) };
            if let Some(i) = cur {
                let day = p.days[i].get_or_insert_with(ImportDay::default);
                if let Some(k) = kind_in(&rest) {
                    day.kind = Some(k);
                }
                if first_date.is_none() {
                    let y = kw_line.and_then(|k| k.0);
                    if let Some(d) = date_in_line(&rest, y) {
                        first_date = Some((i, d));
                    }
                }
            }
            continue;
        }
        let Some(i) = cur else {
            if weekend && strip_bullet(raw).is_some() {
                p.notes.push(format!("Einträge am Wochenende werden nicht übernommen: „{}“", short(&c)));
            }
            continue;
        };
        if c.is_empty() {
            continue;
        }
        let item = strip_bullet(raw).unwrap_or(raw);
        let (text, hours) = entry_line(item);
        let t = text.trim().trim_matches(['"', '„', '“']).trim().to_string();
        let lt = t.to_lowercase();
        let day = p.days[i].get_or_insert_with(ImportDay::default);
        // Platzhalter bei freien Tagen
        if t.is_empty() || ["–", "-", "—", "keine einträge", "keine", "frei"].contains(&lt.as_str()) {
            continue;
        }
        if DayKind::from_str(&lt).map(|k| k.label().to_lowercase() == lt && k.is_absence()).unwrap_or(false) {
            day.kind = DayKind::from_str(&lt).or(day.kind);
            continue;
        }
        if lt.starts_with("offen") {
            open_days.push(DAY_NAMES[i]);
            continue;
        }
        if hours.is_none() {
            no_hours.push(format!("{}: „{}“", DAY_NAMES[i], short(&t)));
        }
        if let Some(what) = sensitive(&t) {
            p.notes.push(format!("{} enthält vielleicht {}: „{}“. Gehört so nicht ins Berichtsheft.", DAY_NAMES[i], what, short(&t)));
        }
        if t.chars().count() > 200 {
            p.notes.push(format!("{}: Ein Eintrag ist sehr lang ({} Zeichen). Kürzer ist besser lesbar.", DAY_NAMES[i], t.chars().count()));
        }
        day.entries.push((t, hours.unwrap_or(0.0)));
    }
    // Thema: Leerzeilen am Ende weg, Absaetze behalten
    while topic.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        topic.pop();
    }
    if !topic.is_empty() {
        p.topic_text = Some(topic.join("\n"));
        if let Some(what) = sensitive(&topic.join(" ")) {
            p.notes.push(format!("Das Thema der Woche enthält vielleicht {}. Gehört so nicht ins Berichtsheft.", what));
        }
    }
    if p.day_count() == 0 && p.topic_title.is_none() && p.topic_text.is_none() {
        return Err("Darin ist keine Woche zu erkennen. Füge die ganze Antwort von Copilot ein, mit den Zeilen „Montag …“ bis „Freitag …“.".into());
    }
    let all: Vec<&String> = p.days.iter().flatten().flat_map(|d| d.entries.iter().map(|e| &e.0)).collect();
    if (!all.is_empty() && all.iter().all(|t| *t == EXAMPLE_ENTRY)) || (all.is_empty() && p.topic_title.as_deref() == Some(EXAMPLE_TITLE)) {
        return Err("Das ist das Beispiel aus dem Prompt. Füge die Antwort von Copilot ein, am einfachsten über den Kopieren-Knopf an ihrem Codeblock.".into());
    }
    let check = all.iter().filter(|t| t.to_lowercase().contains("[prüfen]") || t.to_lowercase().contains("[pruefen]")).count();
    if check > 0 {
        p.notes.push(format!(
            "{} hat Copilot mit [prüfen] markiert. Prüf {} und lösch danach die Markierung.",
            if check == 1 { "Einen Eintrag".to_string() } else { format!("{} Einträge", check) },
            if check == 1 { "ihn" } else { "sie" }
        ));
    }
    if has_marker && !saw_end {
        p.notes.push("Die Antwort wirkt abgeschnitten: Die letzte Zeile „ENDE“ fehlt. Schau, ob alle Tage und das Thema da sind.".into());
    }
    if !open_days.is_empty() {
        open_days.dedup();
        p.notes.push(format!("Dazu hat Copilot nichts gefunden: {}. Diese Tage trägst du selbst ein.", open_days.join(", ")));
    }
    if !no_hours.is_empty() {
        p.notes.push(format!("Ohne Stundenangabe, mit 0 h übernommen: {}", no_hours.join(", ")));
    }
    // Woche bestimmen: KW-Zeile, sonst Datum
    let from_date = first_date.map(|(i, d)| iso_week_of(d - chrono::Duration::days(i as i64)));
    p.week = match (kw_line, from_date) {
        (Some((Some(y), kw)), Some(fd)) => {
            if fd != (y, kw) {
                p.notes.push(format!("Die Datumsangaben passen zu KW {} ({}), oben steht KW {} ({}). Übernommen wird KW {}.", fd.1, fd.0, kw, y, kw));
            }
            Some((y, kw))
        }
        (Some((Some(y), kw)), None) => Some((y, kw)),
        (Some((None, kw)), Some(fd)) => {
            if fd.1 != kw {
                p.notes.push(format!("Die Datumsangaben passen zu KW {}, oben steht KW {}. Übernommen wird KW {}.", fd.1, kw, kw));
            }
            Some((fd.0, kw))
        }
        (Some((None, _)), None) => None,
        (None, Some(fd)) => Some(fd),
        (None, None) => None,
    };
    Ok(p)
}

/// Fehlende Jahreszahl ergaenzen: die naechstgelegene Woche mit dieser Nummer.
pub fn resolve_week(p: &Parsed, kw_hint: Option<u32>, fallback: (i32, u32)) -> (i32, u32) {
    if let Some(w) = p.week {
        return w;
    }
    match kw_hint {
        Some(kw) => {
            let (y, _) = fallback;
            let cands = [y - 1, y, y + 1];
            let target = monday_of(fallback.0, fallback.1);
            cands
                .iter()
                .filter(|cy| kw <= weeks_in_year(**cy))
                .map(|cy| (*cy, kw))
                .min_by_key(|(cy, k)| (monday_of(*cy, *k) - target).num_days().abs())
                .unwrap_or(fallback)
        }
        None => fallback,
    }
}

/// KW ohne Jahr aus dem Text (fuer resolve_week)
pub fn kw_hint(text: &str) -> Option<u32> {
    relevant(text).lines().find_map(|l| {
        let u = clean(l).to_uppercase();
        (u.starts_with(MARKER) || u.starts_with("KW") || u.starts_with("KALENDERWOCHE")).then(|| kw_in(&clean(l)).map(|k| k.1)).flatten()
    })
}

// ---------------------------------------------------------------------------
// Uebernehmen
// ---------------------------------------------------------------------------

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Import auf eine Woche anwenden. Die Woche wird wieder zum Entwurf: erst pruefen, dann fertig.
pub fn apply(week: &Week, p: &Parsed, mode: Mode, mut new_id: impl FnMut() -> String) -> Week {
    let mut w = week.clone();
    for (i, d) in p.days.iter().enumerate() {
        let Some(d) = d else { continue };
        let day = &mut w.days[i];
        match mode {
            Mode::Ersetzen => {
                if d.entries.is_empty() {
                    // "Dienstag | Schule" ohne Eintraege: Themen traegt man selbst ein, die bleiben
                    if let Some(k) = d.kind {
                        day.kind = k;
                        if k.is_absence() {
                            day.entries.clear();
                        }
                    }
                    continue;
                }
                day.kind = d.kind.unwrap_or(if day.kind.is_absence() { DayKind::Betrieb } else { day.kind });
                day.entries = d.entries.iter().map(|(t, h)| Entry { id: new_id(), text: t.clone(), hours: *h }).collect();
            }
            Mode::Ergaenzen => {
                let untouched = day.entries.is_empty() && day.kind == DayKind::Betrieb;
                if let Some(k) = d.kind {
                    if untouched {
                        day.kind = k;
                    }
                }
                for (t, h) in &d.entries {
                    if !day.entries.iter().any(|e| norm(&e.text) == norm(t)) {
                        day.entries.push(Entry { id: new_id(), text: t.clone(), hours: *h });
                    }
                }
            }
        }
    }
    if let Some(t) = &p.topic_title {
        if mode == Mode::Ersetzen || w.topic_title.trim().is_empty() {
            w.topic_title = t.clone();
        }
    }
    if let Some(t) = &p.topic_text {
        if mode == Mode::Ersetzen || w.topic_text.trim().is_empty() {
            w.topic_text = t.clone();
        } else if !norm(&w.topic_text).contains(&norm(t)) {
            w.topic_text = format!("{}\n\n{}", w.topic_text.trim_end(), t);
        }
    }
    w.status = Status::Entwurf;
    w
}

/// Tage, an denen "Ersetzen" vorhandene Eintraege wegnimmt (fuer die Rueckfrage).
pub fn replaced_days(week: &Week, p: &Parsed) -> Vec<usize> {
    (0..5)
        .filter(|&i| {
            let Some(d) = &p.days[i] else { return false };
            let takes = !d.entries.is_empty() || d.kind.map(|k| k.is_absence()).unwrap_or(false);
            takes && !week.days[i].entries.is_empty()
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Word-Dateien (.docx): Copilot legt zuverlaessig Word-Dokumente an
// ---------------------------------------------------------------------------

/// Text aus einer Word-Datei: Absaetze als Zeilen, Aufzaehlungen mit "- ",
/// Tabellenzeilen mit " | " zwischen den Zellen.
pub fn docx_text(bytes: &[u8]) -> Result<String, String> {
    let xml = zip_entry(bytes, "word/document.xml").ok_or_else(|| "Das ist keine lesbare Word-Datei (.docx).".to_string())?;
    Ok(docx_xml_text(&String::from_utf8_lossy(&xml)))
}

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

/// Eine Datei aus einem ZIP-Archiv holen (gespeichert oder Deflate).
fn zip_entry(b: &[u8], name: &str) -> Option<Vec<u8>> {
    let last = b.len().checked_sub(22)?;
    let first = last.saturating_sub(65_535);
    let eocd = (first..=last).rev().find(|&i| b[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])?;
    let count = u16_at(b, eocd + 10)?;
    let mut p = u32_at(b, eocd + 16)?;
    for _ in 0..count {
        if b.get(p..p + 4)? != [0x50, 0x4b, 0x01, 0x02] {
            return None;
        }
        let method = u16_at(b, p + 10)?;
        let csize = u32_at(b, p + 20)?;
        let (nlen, elen, clen) = (u16_at(b, p + 28)?, u16_at(b, p + 30)?, u16_at(b, p + 32)?);
        let off = u32_at(b, p + 42)?;
        if b.get(p + 46..p + 46 + nlen)? == name.as_bytes() {
            if b.get(off..off + 4)? != [0x50, 0x4b, 0x03, 0x04] {
                return None;
            }
            let start = off + 30 + u16_at(b, off + 26)? + u16_at(b, off + 28)?;
            let data = b.get(start..start + csize)?;
            return match method {
                0 => Some(data.to_vec()),
                8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, 20_000_000).ok(),
                _ => None,
            };
        }
        p += 46 + nlen + elen + clen;
    }
    None
}

fn xml_unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let ent = &tail[1..end];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn docx_xml_text(xml: &str) -> String {
    let mut out = String::new();
    let mut line = String::new();
    let mut cell = String::new();
    let mut row: Vec<String> = vec![];
    let (mut in_t, mut in_cell, mut list) = (false, false, false);
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        if in_t {
            line.push_str(&xml_unescape(&rest[..lt]));
        }
        let Some(gt) = rest[lt..].find('>') else { break };
        let inner = &rest[lt + 1..lt + gt];
        rest = &rest[lt + gt + 1..];
        let closing = inner.starts_with('/');
        let body = inner.trim_start_matches('/');
        let self_closing = body.ends_with('/');
        let name = body.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        match (name, closing) {
            ("w:t", false) => in_t = !self_closing,
            ("w:t", true) => in_t = false,
            ("w:tab", false) => line.push(' '),
            ("w:br" | "w:cr", false) => line.push('\n'),
            ("w:p", false) => {
                line.clear();
                list = false;
            }
            ("w:numPr", false) => list = true,
            ("w:p", true) => {
                let l = format!("{}{}", if list { "- " } else { "" }, line.trim());
                if in_cell {
                    if !cell.is_empty() && !l.is_empty() {
                        cell.push(' ');
                    }
                    cell.push_str(&l);
                } else {
                    out.push_str(&l);
                    out.push('\n');
                }
                line.clear();
            }
            ("w:tc", false) => {
                in_cell = true;
                cell.clear();
            }
            ("w:tc", true) => {
                row.push(cell.trim().to_string());
                in_cell = false;
            }
            ("w:tr", true) => {
                out.push_str(&row.join(" | "));
                out.push('\n');
                row.clear();
            }
            _ => {}
        }
    }
    out
}

/// Was die Vorschau pro Tag zeigt: Summe gegen Soll.
pub fn day_sum_note(d: &ImportDay, target: f64) -> Option<String> {
    // leere Tage (Schule, OFFEN, Urlaub) bekommen eigene Hinweise
    if d.entries.is_empty() {
        return None;
    }
    let sum: f64 = d.entries.iter().map(|e| e.1).sum();
    if sum > target + 0.01 {
        Some(format!("{} h statt {} h", fmt_h(sum), fmt_h(target)))
    } else if sum + 0.01 < target {
        Some(format!("nur {} h von {} h", fmt_h(sum), fmt_h(target)))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Prompt fuer Copilot
// ---------------------------------------------------------------------------

pub struct PromptInfo<'a> {
    pub year: i32,
    pub kw: u32,
    pub profession: &'a str,
    pub training_year: u32,
    pub targets: [f64; 5],
    /// Tagesarten, die im Cockpit schon feststehen (Schule, Urlaub ...)
    pub known: [Option<DayKind>; 5],
}

/// Platzhalter im Beispiel des Prompts: wer nur den Prompt einfuegt, bekommt einen Hinweis.
pub const EXAMPLE_ENTRY: &str = "Tätigkeit";
pub const EXAMPLE_TITLE: &str = "Titel des Arbeitsvorgangs";

/// Der Prompt fuer den Copilot im Betrieb. Er enthaelt nur Woche, Beruf, Sollzeiten
/// und schon bekannte Tagesarten - nichts aus dem Repo.
pub fn copilot_prompt(i: &PromptInfo) -> String {
    let date = |d: usize| de_date(day_date(i.year, i.kw, d));
    let soll: Vec<String> = (0..5).map(|d| format!("{} {} h", &DAY_NAMES[d][..2], fmt_h(i.targets[d]))).collect();
    let beruf = if i.profession.trim().is_empty() { "Fachinformatiker/-in für Systemintegration" } else { i.profession.trim() };
    let known: Vec<String> = (0..5)
        .filter_map(|d| i.known[d].filter(|k| *k != DayKind::Betrieb).map(|k| format!("{} {}", DAY_NAMES[d], k.label())))
        .collect();
    let known = if known.is_empty() { String::new() } else { format!("\nSteht schon fest: {}.", known.join(", ")) };
    let mut example = String::new();
    for d in 0..5 {
        let kind = i.known[d].unwrap_or(DayKind::Betrieb);
        example.push_str(&format!("{} {} | {}\n", DAY_NAMES[d], date(d), kind.label()));
        let t = i.targets[d];
        if kind == DayKind::Betrieb && t > 0.0 {
            let a = ((t * 0.4) / 0.25).round() * 0.25;
            if a > 0.0 && a < t {
                example.push_str(&format!("- {} h | {}\n- {} h | {}\n", fmt_h(a), EXAMPLE_ENTRY, fmt_h(t - a), EXAMPLE_ENTRY));
            } else {
                example.push_str(&format!("- {} h | {}\n", fmt_h(t), EXAMPLE_ENTRY));
            }
        }
        example.push('\n');
    }
    format!(
        "Du hilfst mir, meinen Ausbildungsnachweis (Berichtsheft) zu schreiben.

ZEITRAUM
KW {kw}/{year}: Montag {von} bis Freitag {bis}. Nur diese fünf Tage.

ÜBER MICH
Auszubildende/r {beruf}, {jahr}. Ausbildungsjahr. Sollzeit: {soll}.{known}

SCHRITT 1: ZUGRIFF PRÜFEN
Kannst du meinen Outlook-Kalender, meine E-Mails und Teams-Chats lesen? Wenn nicht: Sag das in einem Satz, frag mich nach Stichpunkten zu jedem Tag und gib sonst nichts aus.

SCHRITT 2: BELEGE SAMMELN
Schau für jeden Tag nach: Termine und Besprechungen, E-Mails, die ich geschrieben oder bearbeitet habe, Teams-Chats, Besprechungsnotizen, Dateien, die ich bearbeitet habe. Eine Einladung allein beweist nicht, dass ich dabei war.

SCHRITT 3: SCHREIBEN
- Nur, was die Belege oder meine Stichpunkte hergeben. Erfinde nichts. Findest du zu einem Tag nichts, schreib dort nur „- ? h | OFFEN“.
- Bist du unsicher (z. B. nur ein Termin ohne Notizen), häng „[prüfen]“ an den Eintrag.
- Sachliche Stichpunkte mit Fachbegriffen: was, womit, mit welchem Ergebnis. Also „Notebook mit Intune bereitgestellt und übergeben“, nicht „IT-Support“.
- Ein Eintrag = eine Tätigkeit, höchstens etwa 120 Zeichen.
- Stunden in Viertelstunden (0,25 h). Die Summe eines Tages entspricht seiner Sollzeit.
- Unterweisungen und Schulungen als eigener Eintrag, beginnend mit „Unterweisung:“ oder „Schulung:“.
- Berufsschule: nur die Zeile mit der Tagesart, die Themen trage ich selbst ein. Urlaub, Krank, Feiertag: auch nur die Tagesart.
- Keine Namen von Personen, Kunden oder Firmen (schreib „für die Buchhaltung“), keine E-Mail- oder IP-Adressen, Rechnernamen, Ticketnummern, Passwörter oder Lizenzschlüssel. Zitiere keine Mails oder Chats wörtlich.
- THEMA: der wichtigste Arbeitsvorgang der Woche in 600 bis 1200 Zeichen, drei Absätze: Ausgangslage, Durchführung, Ergebnis und was ich gelernt habe.

AUSGABE
Genau ein Codeblock in diesem Format, ohne Fettschrift. Das Beispiel zeigt nur das Format, übernimm keine Inhalte daraus:

```text
{marker} KW {kw}/{year}

{example}THEMA: {title}
Ausgangslage: …

Durchführung: …

Ergebnis: …
ENDE
```

Tagesart ist Betrieb, Schule, Urlaub, Krank oder Feiertag. Prüf vor der Ausgabe: alle fünf Tage da, Summen passen, letzte Zeile ENDE.
Nach dem Codeblock: pro Tag kurz die Belege (Titel des Termins, Betreff der Mail) und deine offenen Fragen.

MEINE STICHPUNKTE (haben Vorrang, falls ich welche ergänze)
- ",
        kw = i.kw,
        year = i.year,
        von = date(0),
        bis = date(4),
        beruf = beruf,
        jahr = i.training_year.max(1),
        soll = soll.join(", "),
        known = known,
        marker = MARKER,
        example = example,
        title = EXAMPLE_TITLE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: [f64; 5] = [7.75, 7.75, 7.75, 7.75, 6.0];

    fn ids() -> impl FnMut() -> String {
        let mut n = 0;
        move || {
            n += 1;
            format!("t{}", n)
        }
    }

    const SAMPLE: &str = "Hier ist dein Wochenbericht:

```text
COCKPIT-WOCHE KW 49/2026

Montag 30.11.2026 | Betrieb
- 2,5 h | Benutzerkonten im Active Directory angelegt
- 5,25 h | Drucker im Netzwerk eingerichtet

Dienstag 01.12.2026 | Schule
- 3 h | LF3: Subnetting mit IPv4
- 3 h | LF4: Schutzbedarfsanalyse

Mittwoch 02.12.2026 | Urlaub

Donnerstag 03.12.2026 | Betrieb
- ? h | OFFEN: Was hast du hier gemacht?

Freitag 04.12.2026 | Krank

THEMA: Arbeitsplätze für neue Mitarbeitende eingerichtet
Ausgangslage: Zwei neue Kolleginnen brauchten Laptops.

Durchführung: Image eingespielt, Software verteilt.

Ergebnis: Beide konnten am Montag starten.
ENDE
```

Offene Fragen:
- Was war am Donnerstag?";

    #[test]
    fn copilot_antwort() {
        let p = parse(SAMPLE).unwrap();
        assert_eq!(p.week, Some((2026, 49)));
        let mo = p.days[0].as_ref().unwrap();
        assert_eq!(mo.kind, Some(DayKind::Betrieb));
        assert_eq!(mo.entries, vec![("Benutzerkonten im Active Directory angelegt".to_string(), 2.5), ("Drucker im Netzwerk eingerichtet".to_string(), 5.25)]);
        assert_eq!(p.days[1].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert_eq!(p.days[1].as_ref().unwrap().entries[0].0, "LF3: Subnetting mit IPv4");
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Urlaub));
        assert!(p.days[2].as_ref().unwrap().entries.is_empty());
        let d = p.days[3].as_ref().unwrap();
        assert!(d.entries.is_empty(), "OFFEN ist kein Eintrag: {:?}", d.entries);
        assert!(p.notes.iter().any(|n| n.contains("nichts gefunden") && n.contains("Donnerstag")), "{:?}", p.notes);
        assert!(!p.notes.iter().any(|n| n.contains("Ohne Stundenangabe")), "{:?}", p.notes);
        assert_eq!(p.days[4].as_ref().unwrap().kind, Some(DayKind::Krank));
        assert_eq!(p.topic_title.as_deref(), Some("Arbeitsplätze für neue Mitarbeitende eingerichtet"));
        let t = p.topic_text.as_deref().unwrap();
        assert!(t.starts_with("Ausgangslage:") && t.ends_with("am Montag starten.") && t.contains("\n\nDurchführung"), "{}", t);
        assert!(!t.contains("Offene Fragen"));
    }

    #[test]
    fn schludrige_antwort() {
        // ohne Codeblock, mit Fettschrift, Std., Stunden hinten, Kurzformen und Text drumherum
        let t = "Gern! **KW 49 (2026)**\n\n### **Mo, 30.11.** – Betrieb\n* **2,5 Std.** – Benutzerkonten angelegt\n* Netzwerkdrucker eingerichtet (1,5 h)\n* Switch getauscht – 2 h\n* 1:30 h: Doku geschrieben\n\n**Di 01.12.: Berufsschule**\n1. LF3 Subnetting | 6 h\n\n**Freitag**\n- Teambesprechung\n\n**Thema der Woche:** Drucker\nText eins\n> zweite Zeile\n";
        let p = parse(t).unwrap();
        assert_eq!(p.week, Some((2026, 49)));
        let mo = &p.days[0].as_ref().unwrap().entries;
        assert_eq!(mo.len(), 4, "{:?}", mo);
        assert_eq!(mo[0], ("Benutzerkonten angelegt".to_string(), 2.5));
        assert_eq!(mo[1], ("Netzwerkdrucker eingerichtet".to_string(), 1.5));
        assert_eq!(mo[2], ("Switch getauscht".to_string(), 2.0));
        assert_eq!(mo[3], ("Doku geschrieben".to_string(), 1.5));
        assert_eq!(p.days[1].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert_eq!(p.days[1].as_ref().unwrap().entries[0], ("LF3 Subnetting".to_string(), 6.0));
        assert_eq!(p.days[4].as_ref().unwrap().entries[0], ("Teambesprechung".to_string(), 0.0));
        assert_eq!(p.topic_title.as_deref(), Some("Drucker"));
        assert_eq!(p.topic_text.as_deref(), Some("Text eins\nzweite Zeile"));
        // "3 Server" ist keine Stundenangabe
        let q = parse("Montag\n- 3 Server neu installiert | 2 h\n- 3 Server neu installiert").unwrap();
        let e = &q.days[0].as_ref().unwrap().entries;
        assert_eq!(e[0], ("3 Server neu installiert".to_string(), 2.0));
        assert_eq!(e[1], ("3 Server neu installiert".to_string(), 0.0));
        assert_eq!(q.week, None);
    }

    #[test]
    fn woche_aus_datum_und_hinweise() {
        let p = parse("Dienstag 01.12.2026 | Betrieb\n- 2 h | Server 192.168.10.5 neu gestartet\n- 1 h | Passwort zurückgesetzt für max@firma.de").unwrap();
        assert_eq!(p.week, Some((2026, 49)));
        assert!(p.notes.iter().any(|n| n.contains("IP-Adresse")), "{:?}", p.notes);
        assert!(p.notes.iter().any(|n| n.contains("Zugangsdaten")), "{:?}", p.notes);
        // KW ohne Jahr: naechstgelegene Woche
        let t = "KW 2\nMontag | Betrieb\n- 1 h | x";
        let q = parse(t).unwrap();
        assert_eq!(q.week, None);
        assert_eq!(resolve_week(&q, kw_hint(t), (2026, 50)), (2027, 2));
        assert_eq!(resolve_week(&q, kw_hint(t), (2026, 3)), (2026, 2));
        // Widerspruch KW und Datum
        let r = parse("COCKPIT-WOCHE KW 48/2026\nMontag 30.11.2026 | Betrieb\n- 1 h | x").unwrap();
        assert_eq!(r.week, Some((2026, 48)));
        assert!(r.notes.iter().any(|n| n.contains("KW 49")), "{:?}", r.notes);
        assert!(parse("Hallo, wie kann ich helfen?").is_err());
        // Stunden ohne Einheit im Format "2,5 | Text"
        let z = parse("Montag | Betrieb\n- 2,5 | Server gepatcht\n- 1 | Doku").unwrap();
        assert_eq!(z.days[0].as_ref().unwrap().entries, vec![("Server gepatcht".to_string(), 2.5), ("Doku".to_string(), 1.0)]);
        // Wochenende wird nicht uebernommen, "Monitor" ist kein Montag
        let s = parse("Freitag | Betrieb\n- Monitor getauscht 1 h\n- 2 h | Kabel\nSamstag\n- 3 h | Notfall").unwrap();
        assert_eq!(s.days[4].as_ref().unwrap().entries.len(), 2);
        assert!(s.notes.iter().any(|n| n.contains("Wochenende")));
    }

    #[test]
    fn uebernehmen() {
        let p = parse(SAMPLE).unwrap();
        let mut w = Week::empty(2026, 49, &T);
        w.status = Status::Fertig;
        w.days[0].entries.push(Entry { id: "a".into(), text: "Drucker  im Netzwerk eingerichtet".into(), hours: 1.0 });
        w.days[3].entries.push(Entry { id: "b".into(), text: "Eigenes".into(), hours: 7.75 });
        w.topic_text = "Schon da".into();
        let e = apply(&w, &p, Mode::Ergaenzen, ids());
        assert_eq!(e.status, Status::Entwurf);
        assert_eq!(e.days[0].entries.len(), 2, "doppelter Text nicht noch einmal");
        assert_eq!(e.days[0].kind, DayKind::Betrieb);
        assert_eq!(e.days[2].kind, DayKind::Urlaub);
        assert_eq!(e.days[3].entries.len(), 1);
        assert_eq!(e.topic_title, "Arbeitsplätze für neue Mitarbeitende eingerichtet");
        assert!(e.topic_text.starts_with("Schon da\n\nAusgangslage"));
        let r = apply(&w, &p, Mode::Ersetzen, ids());
        assert_eq!(r.days[0].entries.len(), 2);
        assert_eq!(r.days[0].entries[0].text, "Benutzerkonten im Active Directory angelegt");
        assert_eq!(r.days[3].entries[0].text, "Eigenes", "OFFEN-Tag bleibt beim Ersetzen");
        assert_eq!(replaced_days(&w, &p), vec![0]);
        // Schultag ohne Eintraege: Tagesart ja, eigene Themen bleiben
        let mut s = Week::empty(2026, 49, &T);
        s.days[1].entries.push(Entry { id: "s".into(), text: "LF3: Subnetting".into(), hours: 6.0 });
        let q = parse("KW 49/2026\nDienstag | Schule\nMittwoch | Urlaub").unwrap();
        let r2 = apply(&s, &q, Mode::Ersetzen, ids());
        assert_eq!(r2.days[1].kind, DayKind::Schule);
        assert_eq!(r2.days[1].entries.len(), 1);
        assert_eq!(r2.days[2].kind, DayKind::Urlaub);
        assert!(replaced_days(&s, &q).is_empty());
        assert!(r.topic_text.starts_with("Ausgangslage"));
        // in Markdown und zurueck verlustfrei
        let meta = Meta { name: "", profession: "FISI", company: "", start: parse_start("2026-09-01") };
        let back = parse_markdown(&to_markdown(&r, &meta), 2026, 49, &T);
        assert_eq!(back, r);
        assert_eq!(day_sum_note(p.days[0].as_ref().unwrap(), 7.75), None);
        assert_eq!(day_sum_note(p.days[1].as_ref().unwrap(), 7.75).as_deref(), Some("nur 6 h von 7,75 h"));
        assert_eq!(day_sum_note(p.days[2].as_ref().unwrap(), 7.75), None);
    }

    #[test]
    fn prompt_und_eigenes_format_passen_zusammen() {
        let known = [None, Some(DayKind::Schule), None, Some(DayKind::Feiertag), None];
        let pr = copilot_prompt(&PromptInfo { year: 2026, kw: 49, profession: "", training_year: 1, targets: T, known });
        assert!(pr.contains("KW 49/2026") && pr.contains("Montag 30.11.2026") && pr.contains("Freitag 04.12.2026"));
        assert!(pr.contains("Mo 7,75 h") && pr.contains("Fr 6 h"));
        assert!(pr.contains("Steht schon fest: Dienstag Schule, Donnerstag Feiertag."));
        assert!(pr.contains("Montag 30.11.2026 | Betrieb\n- 3 h | Tätigkeit\n- 4,75 h | Tätigkeit\n"), "{}", pr);
        assert!(pr.contains("Dienstag 01.12.2026 | Schule\n\nMittwoch"));
        // kurz genug fuer das Eingabefeld von Copilot
        assert!(pr.chars().count() < 3800, "{} Zeichen", pr.chars().count());
        // nur den Prompt eingefuegt: Hinweis statt Platzhaltern
        let e = parse(&pr).unwrap_err();
        assert!(e.contains("Beispiel aus dem Prompt"), "{}", e);
        // ganzer Chat (Prompt + Antwort): die Antwort zaehlt
        let p = parse(&format!("{}\n\n{}", pr, SAMPLE)).unwrap();
        assert_eq!(p.week, Some((2026, 49)));
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 2);
        assert!(!p.notes.iter().any(|n| n.contains("abgeschnitten")), "{:?}", p.notes);
        // abgeschnitten und [prüfen]
        let q = parse("COCKPIT-WOCHE KW 49/2026\nMontag | Betrieb\n- 2 h | Teambesprechung [prüfen]\n- 1 h | Doku").unwrap();
        assert!(q.notes.iter().any(|n| n.contains("abgeschnitten")), "{:?}", q.notes);
        assert!(q.notes.iter().any(|n| n.starts_with("Einen Eintrag hat Copilot mit [prüfen]")), "{:?}", q.notes);
        assert_eq!(q.days[0].as_ref().unwrap().entries[0].0, "Teambesprechung [prüfen]");
    }

    /// Minimales ZIP wie von Word: [(Name, Daten, komprimieren)]
    fn zip(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = vec![];
        let mut central = vec![];
        for (name, data, deflate) in files {
            let packed = if *deflate { miniz_oxide::deflate::compress_to_vec(data, 6) } else { data.to_vec() };
            let off = out.len() as u32;
            let method: u16 = if *deflate { 8 } else { 0 };
            let mut h = vec![0x50, 0x4b, 0x03, 0x04, 20, 0, 0, 0];
            h.extend(method.to_le_bytes());
            h.extend([0u8; 8]); // Zeit, Datum, CRC
            h.extend((packed.len() as u32).to_le_bytes());
            h.extend((data.len() as u32).to_le_bytes());
            h.extend((name.len() as u16).to_le_bytes());
            h.extend(0u16.to_le_bytes());
            h.extend(name.as_bytes());
            out.extend(h);
            out.extend(&packed);
            let mut c = vec![0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0, 0];
            c.extend(method.to_le_bytes());
            c.extend([0u8; 8]);
            c.extend((packed.len() as u32).to_le_bytes());
            c.extend((data.len() as u32).to_le_bytes());
            c.extend((name.len() as u16).to_le_bytes());
            c.extend([0u8; 12]); // extra, Kommentar, Disk, Attribute
            c.extend(off.to_le_bytes());
            c.extend(name.as_bytes());
            central.extend(c);
        }
        let cd_off = out.len() as u32;
        out.extend(&central);
        let mut e = vec![0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0];
        e.extend((files.len() as u16).to_le_bytes());
        e.extend((files.len() as u16).to_le_bytes());
        e.extend((central.len() as u32).to_le_bytes());
        e.extend(cd_off.to_le_bytes());
        e.extend(0u16.to_le_bytes());
        out.extend(e);
        out
    }

    #[test]
    fn word_datei() {
        let p = |t: &str| format!(r#"<w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#, t);
        let li = |t: &str| format!(r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>{}</w:t></w:r></w:p>"#, t);
        let cell = |t: &str| format!("<w:tc><w:tcPr/>{}</w:tc>", p(t));
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="x"><w:body>{}{}{}{}<w:tbl><w:tr>{}{}</w:tr></w:tbl>{}{}<w:p><w:r><w:t>Ausgangslage: A &amp; B</w:t><w:br/><w:t>zweite Zeile</w:t></w:r></w:p>{}</w:body></w:document>"#,
            p("COCKPIT-WOCHE KW 49/2026"),
            p("Montag 30.11.2026 | Betrieb"),
            li("2,5 h | Benutzer &quot;neu&quot; angelegt"),
            li("5,25 h | Drucker eingerichtet &lt;Etage 2&gt;"),
            cell("1 h"),
            cell("Doku geschrieben"),
            p("Dienstag | Schule"),
            p("THEMA: Drucker"),
            p("ENDE"),
        );
        let docx = zip(&[("[Content_Types].xml", b"<Types/>", false), ("word/document.xml", xml.as_bytes(), true)]);
        let t = docx_text(&docx).unwrap();
        assert!(t.contains("- 2,5 h | Benutzer \"neu\" angelegt\n"), "{}", t);
        assert!(t.contains("1 h | Doku geschrieben\n"), "{}", t);
        let w = parse(&t).unwrap();
        assert_eq!(w.week, Some((2026, 49)));
        let mo = &w.days[0].as_ref().unwrap().entries;
        assert_eq!(mo.len(), 3, "{:?}", mo);
        assert_eq!(mo[1], ("Drucker eingerichtet <Etage 2>".to_string(), 5.25));
        assert_eq!(mo[2], ("Doku geschrieben".to_string(), 1.0));
        assert_eq!(w.days[1].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert_eq!(w.topic_text.as_deref(), Some("Ausgangslage: A & B\nzweite Zeile"));
        // ungespeichert/kaputt
        assert!(docx_text(b"PK kaputt").is_err());
        let stored = zip(&[("word/document.xml", xml.as_bytes(), false)]);
        assert_eq!(docx_text(&stored).unwrap(), t);
    }
}
