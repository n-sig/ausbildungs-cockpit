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
    /// KW-Nummer aus dem Kopf, auch ohne Jahr ("Hier ist dein Bericht für KW 49:")
    pub kw: Option<u32>,
    pub days: [Option<ImportDay>; 5],
    pub topic_title: Option<String>,
    pub topic_text: Option<String>,
    /// Hinweise fuer die Vorschau (nichts davon verhindert den Import)
    pub notes: Vec<String>,
    /// Zeilen, die mehrmals im Text stehen und einmal uebernommen sind (Termin und Recap,
    /// Antwort mehrfach eingefuegt)
    pub repeats: Vec<Repeat>,
    /// Die Woche steht mehrmals im Text: Zahl der Fassungen (0 = nur einmal)
    pub copies: usize,
    /// Verwendete Fassung, ab 1 gezaehlt (die letzte vollstaendige)
    pub copy_used: usize,
    /// Alle Fassungen ergeben dieselbe Woche
    pub copies_same: bool,
    /// Die verwendete Fassung allein (zum Aufraeumen des Textfelds)
    pub copy_text: String,
}

/// Eine Zeile, die `times`-mal im Text steht (Schluessel: Tag, Text ohne "[prüfen]", Stunden)
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Repeat {
    pub day: usize,
    pub key: String,
    pub hours: f64,
    pub times: usize,
}

impl Parsed {
    pub fn entry_count(&self) -> usize {
        self.days.iter().flatten().map(|d| d.entries.len()).sum()
    }
    pub fn day_count(&self) -> usize {
        self.days.iter().flatten().count()
    }
    /// Wie oft steht diese Zeile im Text? 0 = gar nicht, sonst mindestens 1
    pub fn times(&self, day: usize, text: &str, hours: f64) -> usize {
        let key = dup_key(text);
        let here = self.days[day].as_ref().map(|d| d.entries.iter().any(|e| dup_key(&e.0) == key && (e.1 - hours).abs() < 0.001)).unwrap_or(false);
        if !here {
            return 0;
        }
        self.repeats.iter().find(|r| r.day == day && r.key == key && (r.hours - hours).abs() < 0.001).map(|r| r.times).unwrap_or(1)
    }
}

/// Vergleichsschluessel fuer gleiche Zeilen: Leerraum und Gross-/Kleinschreibung egal, ein "[prüfen]" am Ende auch
fn dup_key(s: &str) -> String {
    norm(s).trim_end_matches("[prüfen]").trim_end_matches("[pruefen]").trim_end().to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Einträge dazunehmen, Vorhandenes bleibt
    Ergaenzen,
    /// Tage aus dem Import ersetzen, andere Tage bleiben
    Ersetzen,
    /// Nur das Thema der Woche austauschen, die Tage wie beim Ergaenzen
    Thema,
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

/// Kopf des letzten Prompt-Abschnitts: wer den ganzen Chat kopiert, hat davor den Prompt.
const PROMPT_TAIL: &str = "MEINE STICHPUNKTE (haben Vorrang";

/// Der relevante Teil des Texts. Steht die Woche mehrmals darin (mehrfach eingefuegt oder neu
/// erzeugt), dazu alle Fassungen und die verwendete.
struct Relevant {
    body: String,
    /// leer, wenn die Woche nur einmal im Text steht
    copies: Vec<String>,
    used: usize,
    /// Hinweise zum Schnitt im ganzen Chat (spaetere Nachricht, Rueckfrage davor, Tag doppelt)
    cut_notes: Vec<String>,
    /// Zweifel an einer Antwort im Codeblock ohne Kennzeile (darueber "kein Zugriff", eine Bitte oder ein Beispiel)
    doubt_note: Option<String>,
}

/// Den relevanten Teil herausschneiden: den Codeblock mit der Woche, ab der Kennzeile.
fn relevant(text: &str) -> String {
    relevant_all(text).body
}

/// Wie `relevant`, dazu die Fassungen, wenn die Woche mehrmals im Text steht
fn relevant_all(text: &str) -> Relevant {
    let mut t = split_seams(&text.replace("\r\n", "\n").replace(['\u{a0}', '\u{202f}'], " "));
    let mut cut_notes = vec![];
    // Text vor dem Anfang der Antwort (ganzer Chat): fuer den Zweifel an einem Codeblock ohne Kennzeile
    let mut before_t = String::new();
    // ganzer Chat kopiert: den Prompt samt Beispiel weglassen, wenn danach eine Antwort kommt
    if let Some(i) = t.rfind(PROMPT_TAIL) {
        let tail = &t[i..];
        match answer_start_cut(tail) {
            // Antwort ab ihrem Anfang (Pruefliste, Codeblock, Rueckfrage, Kennzeile), auch ohne Kennzeile
            Some(c) if answer_after(&tail[c.start..]) => {
                cut_notes.extend(c.notes);
                // ohne die eigenen Stichpunkte direkt unter "MEINE STICHPUNKTE" (bis zur ersten Leerzeile)
                before_t = tail[..c.start].split_once('\n').map(|x| x.1).unwrap_or("").split_once("\n\n").map(|x| x.1).unwrap_or("").to_string();
                let later = c.later.filter(|&e| e > c.start);
                if let Some(e) = later {
                    cut_notes.push(if asks_back(&tail[e..]) {
                        "Darunter fragt Copilot noch etwas zurück („RÜCKFRAGE“). Übernommen ist die vollständige Antwort darüber.".to_string()
                    } else {
                        "Darunter steht noch eine abgebrochene Antwort ohne „ENDE“. Übernommen ist die vollständige darüber.".to_string()
                    });
                }
                t = tail[c.start..later.unwrap_or(tail.len())].to_string();
            }
            // ... oder Copilots Rueckfrage (Plan B): dann zaehlt sie, nicht das Beispiel im Prompt
            _ if tail.to_ascii_uppercase().contains(MARKER) || asks_back(tail) => t = tail.to_string(),
            _ => {}
        }
    }
    // eigene Vorlage ohne {format}: Das Beispiel steht vor der Zeile "MEINE STICHPUNKTE" oder am Ende, und
    // danach kann noch Text von mir kommen. Kommt hinter dem Beispiel eine Antwort oder die Rueckfrage,
    // zaehlt nur das.
    if let Some(e) = example_end(&t) {
        if t[e..].to_ascii_uppercase().contains(MARKER) || asks_back(&t[e..]) {
            t = t[e..].to_string();
        }
    }
    // abgebrochene Antwort, darunter die neue: "```text" oeffnet einen neuen Block, auch wenn der vorige
    // noch offen ist. Sonst kippt die Zaehlung und die vollstaendigen Bloecke landen "ausserhalb".
    if t.contains("```") {
        let mut open = false;
        let mut fixed = String::with_capacity(t.len() + 8);
        for l in t.split_inclusive('\n') {
            if let Some(info) = l.trim().strip_prefix("```") {
                let info = info.trim();
                if open && !info.is_empty() && !info.contains(' ') {
                    fixed.push_str("```\n");
                } else {
                    open = !open;
                }
            }
            fixed.push_str(l);
        }
        t = fixed;
    }
    let mut body = t.clone();
    let mut doubt_note = None;
    if t.contains("```") {
        let parts: Vec<&str> = t.split("```").collect();
        // ungerade Teile liegen in Codebloecken
        let blocks: Vec<&str> = parts.iter().skip(1).step_by(2).copied().collect();
        let marker = |b: &&str| b.to_ascii_uppercase().contains(MARKER);
        let days = |b: &&str| b.lines().any(|x| weekday_head(x).is_some());
        let entries = |b: &&str| b.lines().any(|x| strip_bullet(x).is_some() || x.contains('|'));
        // am liebsten der letzte Block mit Kennzeile, der nicht das Beispiel ist
        let example = |b: &&str| b.contains(EXAMPLE_TITLE);
        let pick = blocks
            .iter()
            .rev()
            .find(|b| marker(b) && !example(b))
            .or_else(|| blocks.iter().rev().find(|b| days(b) && entries(b) && !example(b)))
            .or_else(|| blocks.iter().rev().find(|b| marker(b)))
            .or_else(|| blocks.iter().rev().find(|b| days(b) && entries(b)))
            .or_else(|| blocks.iter().rev().find(|b| days(b)));
        if let Some(block) = pick {
            // erste Zeile ist die Sprache (```text)
            body = match block.split_once('\n') {
                Some((first, rest)) if !first.trim().contains(' ') && weekday_head(first).is_none() => rest.to_string(),
                _ => block.to_string(),
            };
            // Block ohne Kennzeile: Steht direkt darueber, dass Copilot nichts lesen kann, eine Bitte um Stichpunkte
            // ohne Gelesenes oder eine Beispiel-Einleitung? Dann kann der Block ein erdachtes Beispiel sein.
            if !marker(block) {
                if let Some(i) = blocks.iter().position(|b| std::ptr::eq(b.as_ptr(), block.as_ptr())) {
                    let pre = format!("{}{}", before_t, parts[..2 * i + 1].join("```"));
                    doubt_note = block_doubt(&pre);
                }
            }
        }
    }
    // mehrmals eingefuegt oder abgebrochen und neu erzeugt: ab der letzten Kennzeile mit ENDE darunter,
    // sonst ab der letzten Kennzeile
    let mut starts = vec![];
    let mut pos = 0;
    for l in body.split_inclusive('\n') {
        if marker_start(l) {
            starts.push(pos);
        }
        pos += l.len();
    }
    let ended = |s: usize| body[s..].lines().skip(1).take_while(|l| !marker_start(l)).any(|l| end_line(&clean(l)));
    if let Some(&s) = starts.iter().rev().find(|&&s| ended(s)).or(starts.last()) {
        body = body[s..].to_string();
    } else if let Some(i) = body.to_ascii_uppercase().find(MARKER) {
        // ASCII-Grossschreibung: die Byte-Positionen bleiben gleich
        let line_start = body[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
        body = body[line_start..].to_string();
    }
    // Fassungen: mit Kennzeile gilt die letzte vollstaendige, ohne Kennzeile die letzte
    let mut copies = marker_copies(&t);
    let mut used = 0;
    if copies.len() > 1 {
        used = copies.iter().rposition(|c| c.lines().any(|l| end_line(&clean(l)))).unwrap_or(copies.len() - 1);
    } else if !body.to_ascii_uppercase().contains(MARKER) {
        copies = kw_copies(&body);
        used = copies.len().saturating_sub(1);
    }
    if copies.len() > 1 {
        body = copies[used].clone();
    } else {
        copies.clear();
        used = 0;
    }
    // Rueckfrage vor oder unter der Antwort, die der Schnitt oben nicht erfasst hat (Antwort im Codeblock oder ab
    // der Kennzeile): Hinweis, denn darueber kann auch ein Beispiel von Copilot stehen
    if let Some(head) = body.lines().find(|l| !l.trim().is_empty()).map(str::trim) {
        let rf = |x: &str| x.lines().any(rueckfrage);
        if let Some(i) = t.find(head) {
            if rf(&t[..i]) && !asks_back(&body) {
                cut_notes.push("Über der Antwort steht noch eine Rückfrage von Copilot. Prüf, ob die Antwort aus deinen Stichpunkten stammt und kein Beispiel ist.".to_string());
            }
        }
        let last_end = t.lines().rev().position(|l| end_line(&clean(l)));
        if let Some(k) = last_end {
            let after: Vec<&str> = t.lines().rev().take(k).collect();
            if after.iter().any(|l| rueckfrage(l)) && !cut_notes.iter().any(|n| n.contains("fragt Copilot")) {
                cut_notes.push("Darunter fragt Copilot noch etwas zurück („RÜCKFRAGE“). Übernommen ist die vollständige Antwort darüber.".to_string());
            }
        }
    }
    if cut_notes.iter().any(|n| n.contains("Rückfrage von Copilot")) {
        doubt_note = None;
    }
    Relevant { body, copies, used, cut_notes, doubt_note }
}

/// Zweifel an einem Codeblock ohne Kennzeile: die Zeilen direkt darueber (Pruefliste, Einleitung), nicht ueber
/// ein ENDE, den Prompt oder einen anderen Block hinweg. Wie bei Antworten ohne Codeblock: nichts gelesen, eine
/// Beispiel-Einleitung ohne Gelesenes in der Quellen-Zeile oder eine Bitte, ohne dass Copilot etwas gelesen hat.
fn block_doubt(pre: &str) -> Option<String> {
    let mut near: Vec<String> = pre
        .lines()
        .rev()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take_while(|l| !end_line(&clean(l)) && !l.contains(PROMPT_TAIL) && !l.starts_with("```"))
        .take(8)
        .map(|l| clean(strip_bullet(l).unwrap_or(l)).to_lowercase())
        .collect();
    near.reverse();
    let is_check = |c: &str| ["quelle", "belege", "vorgang", "offene fragen"].iter().any(|k| c.starts_with(k));
    let all = near.join("\n");
    let talk = near.iter().filter(|c| !is_check(c)).cloned().collect::<Vec<_>>().join("\n");
    let sources: Vec<&String> = near.iter().filter(|c| c.starts_with("quelle")).collect();
    let q_read = sources.iter().any(|c| source_line(c).0);
    let read_pos = q_read || read_something(&all) || reads_a_source(&all);
    let nothing = if sources.is_empty() { says_no_access(&talk) && !read_pos } else { sources.iter().all(|c| reads_nothing(c)) };
    let hypo = near.last().is_some_and(|l| hypothetical_intro(l));
    let msg = if nothing {
        "Über dem Codeblock schreibt Copilot, dass er deine Daten nicht lesen kann."
    } else if hypo && !q_read {
        "Copilot leitet den Codeblock wie ein Beispiel ein."
    } else if asks_for_notes(&talk) && !read_pos {
        "Über dem Codeblock bittet Copilot noch um Stichpunkte."
    } else {
        return None;
    };
    Some(format!("{} Prüf, ob die Antwort wirklich aus deinen Daten stammt und kein erfundenes Beispiel ist.", msg))
}

/// Anfang der Antwort hinter dem Prompt-Schluss (die erste Zeile ist der Schluss selbst). Davor stehen die
/// eigenen Stichpunkte, und die koennen auch "Thema: …", "Montag | …", "Quellen: …" oder einen Codeblock
/// enthalten. Am liebsten die letzte Pruefliste mit einer Antwort darunter (eine Quellen-Zeile, unter der
/// Belege, Vorgang oder Offene Fragen stehen oder gleich die Antwort beginnt), und davon die letzte, unter der
/// die Antwort mit ENDE schliesst: Sie beginnt die neueste vollstaendige Antwort. Sonst der erste klare
/// Anfang: Rueckfrage, Kennzeile, ein Codeblock mit einer Antwort darin oder eine Kopfzeile im Format, unter
/// der ENDE folgt (samt einem Satz davor, der ein Beispiel einleitet: "…, dann schreibe ich ihn so:").
/// Stehen darunter mehrere Antworten ohne Kennzeile, gilt die letzte.
fn answer_start(t: &str) -> Option<usize> {
    answer_start_cut(t).map(|c| c.start)
}

/// Anfang der Antwort im ganzen Chat, dazu der Anfang einer spaeteren Nachricht, die nicht dazugehoert, und ein
/// Hinweis, wenn etwas uebersprungen wurde
struct Cut {
    start: usize,
    /// spaetere Nachricht ohne ENDE (abgebrochene Antwort oder Rueckfrage)
    later: Option<usize>,
    notes: Vec<String>,
}

/// Wie `answer_start`, dazu: Steht unter der gewaehlten Antwort noch eine spaetere Nachricht ohne ENDE
/// (abgebrochene Antwort oder Rueckfrage)? Dann deren Anfang: Sie gehoert nicht dazu.
fn answer_start_cut(t: &str) -> Option<Cut> {
    let lines: Vec<&str> = t.split_inclusive('\n').collect();
    let n = lines.len();
    let mut pos = vec![0usize; n + 1];
    for (k, l) in lines.iter().enumerate() {
        pos[k + 1] = pos[k] + l.len();
    }
    let key = |l: &str| clean(strip_bullet(l).unwrap_or(l)).to_lowercase();
    let fence = |l: &str| l.trim_start().starts_with("```");
    let next = |k: usize| (k + 1..n).find(|&j| !lines[j].trim().is_empty());
    let ended = |k: usize| lines[k + 1..].iter().any(|x| end_line(&clean(x)));
    // Kopfzeile im Format: "THEMA: …" gross geschrieben, eine Tageszeile mit Datum und Tagesart hinter dem "|"
    // ("Dienstag 15.12.2026 | Betrieb") oder eine Tageszeile mit "|" und einem Eintrag "- 2 h | …" darunter.
    // Eigene Stichpunkte wie "Montag 14.12. | Patchday 3 h" zaehlen nicht.
    let head = |k: usize| {
        let l = lines[k];
        let entry_below = next(k).is_some_and(|j| strip_bullet(lines[j]).is_some_and(|r| r.contains('|')));
        topic_line(l) || weekday_head(l).is_some_and(|(_, rest)| l.contains('|') && ((lead_dates(&rest).0.is_some() && kind_after_bar(l)) || entry_below))
    };
    // Codebloecke: Ende des Blocks und ob eine Antwort darin steht (nicht ein Skript aus den Stichpunkten)
    let mut in_block = vec![false; n];
    let mut block_end = vec![n; n];
    let mut k = 0;
    while k < n {
        if fence(lines[k]) {
            let e = (k + 1..n).find(|&j| fence(lines[j])).unwrap_or(n);
            block_end[k] = e;
            for b in in_block.iter_mut().take(e.min(n - 1) + 1).skip(k + 1) {
                *b = true;
            }
            k = e + 1;
        } else {
            k += 1;
        }
    }
    let block_answer = |k: usize| lines[k + 1..block_end[k]].iter().any(|x| marker_start(x) || rueckfrage(x) || topic_line(x) || (weekday_head(x).is_some() && x.contains('|')));
    let check = |k: usize| {
        !in_block[k]
            && key(lines[k]).starts_with("quelle")
            && ((k + 1..n).filter(|&j| !lines[j].trim().is_empty()).take(3).any(|j| {
                let y = key(lines[j]);
                ["belege", "vorgang", "offene fragen"].iter().any(|p| y.starts_with(p))
            }) || next(k).is_some_and(|j| marker_start(lines[j]) || fence(lines[j]) || rueckfrage(lines[j]) || head(j)))
    };
    // Absatz direkt vor der Kopfzeile, der ein erdachtes Beispiel einleitet ("…, dann schreibe ich ihn so:"):
    // gehoert dazu, damit eine Bitte davor zaehlt
    // (auch "Ich sehe deinen Kalender nicht. Erzähl mir, was du gemacht hast, dann sieht er etwa so aus:")
    let intro = |k: usize| match (1..k).rev().find(|&j| !lines[j].trim().is_empty()) {
        Some(p) => {
            let first = (1..=p).rev().take_while(|&j| !lines[j].trim().is_empty()).last().unwrap_or(p);
            let par = (first..=p).map(|j| key(lines[j])).collect::<Vec<_>>().join("\n");
            let last = key(lines[p]);
            let copilot = last.trim_end().ends_with(':')
                && (says_no_access(&par) || asks_for_notes(&par) || words_of(&drop_format_refs(&last)).iter().any(|w| ["etwa", "ungefähr", "beispiel", "muster", "vorlage"].contains(w)));
            if hypothetical_intro(&last) || copilot {
                first
            } else {
                k
            }
        }
        None => k,
    };
    let answer_head = |k: usize| !in_block[k] && head(k) && ended(k);
    let mut first = None;
    let mut k = 1;
    while k < n {
        let l = lines[k];
        if fence(l) {
            if block_answer(k) {
                first = Some(k);
                break;
            }
            k = block_end[k] + 1;
            continue;
        }
        if rueckfrage(l) || marker_start(l) {
            first = Some(k);
            break;
        }
        if answer_head(k) {
            first = Some(intro(k));
            break;
        }
        k += 1;
    }
    let checks: Vec<usize> = (1..n).filter(|&k| check(k) && answer_after(&t[pos[k]..])).collect();
    let done = checks.iter().rev().find(|&&c| ended(c)).copied();
    let mut later = done.and_then(|d| checks.iter().copied().find(|&c| c > d));
    let mut a = match (done, checks.last().copied()) {
        (Some(d), _) => d,
        // die letzte Pruefliste bricht ab (kein ENDE darunter), davor steht eine vollstaendige Antwort ohne
        // Pruefliste: die vollstaendige, mit Hinweis
        (None, Some(c)) => match first.filter(|&f| f < c && (f..c).any(|j| end_line(&clean(lines[j])))) {
            Some(f) => {
                later = Some(c);
                f
            }
            None => c,
        },
        (None, None) => first?,
    };
    let mut notes = vec![];
    // ganzer Chat: Rueckfrage, eigene Stichpunkte als eigener Absatz, darunter die neue Antwort ohne Pruefliste
    // ("RÜCKFRAGE … Schick mir Stichpunkte." / "Drucker 2 h, Konten 1,5 h" / "Danke! Hier ist dein Dienstag:" /
    // "Dienstag 15.12.2026 | Betrieb …"): ab der Antwort, mit Hinweis. Nur, wenn der Absatz wie eigene
    // Stichpunkte aussieht (Stunden oder Aufzaehlung, kein Satz an mich, kein Beispiel) und danach hoechstens
    // Copilots Einleitung steht.
    let rf = (a..n).take_while(|&j| !answer_head(j)).find(|&j| !in_block[j] && rueckfrage(lines[j]));
    if let Some(r) = rf {
        if let Some(h) = (r + 1..n).find(|&j| answer_head(j)) {
            let mut paras: Vec<Vec<usize>> = vec![];
            let mut cur = vec![];
            for j in r..h {
                if lines[j].trim().is_empty() {
                    if !cur.is_empty() {
                        paras.push(std::mem::take(&mut cur));
                    }
                } else {
                    cur.push(j);
                }
            }
            if !cur.is_empty() {
                paras.push(cur);
            }
            let text = |p: &[usize]| p.iter().map(|&j| key(lines[j])).collect::<Vec<_>>().join("\n");
            let no_block = (r..h).all(|j| !fence(lines[j]) && !in_block[j]);
            if let Some(ni) = (1..paras.len()).find(|&i| user_notes(&text(&paras[i]))).filter(|_| no_block) {
                // davor nur Copilots Rueckfrage ohne Beispiel und ohne Doppelpunkt am Ende, danach nur Einleitungen
                let before_ok = paras[1..ni].iter().all(|p| answer_intro(&text(p))) && !text(&paras[ni - 1]).trim_end().ends_with(':');
                let after_ok = paras[ni + 1..].iter().all(|p| user_notes(&text(p)) || answer_intro(&text(p)));
                if before_ok && after_ok {
                    a = h;
                    // Kennzeile direkt ueber dem Tag gehoert dazu (sonst fehlt die KW, wenn die Tageszeile kein Datum hat)
                    if let Some(m) = (r + 1..h).rev().find(|&j| !lines[j].trim().is_empty()).filter(|&j| marker_start(lines[j])) {
                        a = m;
                    }
                    notes.push("Über der Antwort stehen noch Copilots Rückfrage und Stichpunkte. Übernommen ist die Antwort darunter. Prüf, ob sie aus deinen Stichpunkten stammt.".to_string());
                }
            }
        }
    }
    // darunter mehrere Antworten (ENDE mehrmals), die letzte ohne Kennzeile: ab ihrem Anfang. Nur bis zur
    // abgebrochenen Antwort darunter (`later`), sonst laege der Anfang hinter ihr.
    let ends: Vec<usize> = (a..n).filter(|&j| end_line(&clean(lines[j]))).collect();
    if let [.., prev, _] = ends[..] {
        if !lines[prev + 1..].iter().any(|x| marker_start(x)) {
            if let Some(s) = (prev + 1..later.unwrap_or(n)).find(|&j| answer_head(j) || (fence(lines[j]) && !in_block[j] && block_answer(j))) {
                a = if fence(lines[s]) { s } else { intro(s) };
            }
        }
    }
    // Ein Tag steht vor dem ENDE zweimal (abgebrochene Antwort und darunter die neue, oder eigene Stichpunkte
    // genau im Format): ab der letzten Fassung, also vom ENDE rueckwaerts bis vor den ersten Tag, der darunter
    // schon vorkommt. Nur, wenn jeder Tag davor darunter noch einmal steht (eine neu erzeugte Antwort wiederholt
    // ihre Tage); sonst ist es ein geteilter Tag oder ein Nachtrag, und alles zaehlt. Mit Hinweis.
    if !fence(lines[a]) && !in_block[a] {
        if let Some(h) = (a..n).find(|&j| !in_block[j] && head(j)) {
            let e = (h..n).find(|&j| end_line(&clean(lines[j]))).unwrap_or(n);
            let hkey = |j: usize| weekday_head(lines[j]).map(|(d, _)| d).unwrap_or(9);
            let heads: Vec<usize> = (h..e).filter(|&j| !in_block[j] && head(j)).collect();
            // Copilot teilt einen Tag in Teile ("Dienstag … | Betrieb (Nachmittag)"): keine zweite Fassung
            let part = |j: usize| {
                let l = lines[j].to_lowercase();
                ["vormittag", "nachmittag", "mittag", "morgen", "abend", "teil ", "fortsetzung", "forts."].iter().any(|k| l.contains(k))
            };
            let mut seen = vec![];
            let mut start = h;
            let mut dup = None;
            for &j in heads.iter().rev() {
                if seen.contains(&hkey(j)) {
                    if part(j) || heads.iter().any(|&x| x > j && hkey(x) == hkey(j) && part(x)) {
                        start = j;
                        continue;
                    }
                    dup = Some(hkey(j));
                    break;
                }
                seen.push(hkey(j));
                start = j;
            }
            let again = heads.iter().filter(|&&x| x < start).all(|&x| heads.iter().any(|&y| y >= start && hkey(y) == hkey(x)));
            if let Some(d) = dup.filter(|_| start != h && again) {
                a = intro(start);
                notes.push(if d < 7 {
                    format!("Der {} steht im Text zweimal. Übernommen ist die untere Fassung.", DAY_NAMES[d])
                } else {
                    "Das Thema der Woche steht im Text zweimal. Übernommen ist die untere Fassung.".to_string()
                });
            }
        }
    }
    // ein Schnitt ueber dem Anfang zaehlt nicht mehr
    if later.is_some_and(|l| l <= a) {
        later = None;
    }
    // spaetere Rueckfrage oder abgebrochene Antwort unter der fertigen Antwort (ohne Pruefliste): gehoert nicht dazu
    if let Some(e) = (a..n).find(|&j| !in_block[j] && end_line(&clean(lines[j]))) {
        // Zitat im Chat ("> Dienstag 15.12.2026 | Betrieb") ist keine neue Antwort
        if let Some(r) = (e + 1..n).find(|&j| !in_block[j] && !lines[j].trim_start().starts_with('>') && (rueckfrage(lines[j]) || (head(j) && !ended(j)))) {
            if later.is_none_or(|l| r < l) && !rueckfrage(lines[a]) {
                later = Some(r);
            }
        }
    }
    Some(Cut { start: pos[a], later: later.filter(|&l| l > a).map(|l| pos[l]), notes })
}

/// Steht hinter dem ersten "|" eine Tagesart? ("Dienstag 15.12.2026 | Schule [prüfen]")
fn kind_after_bar(l: &str) -> bool {
    l.split_once('|').is_some_and(|(_, r)| r.split(|ch: char| !ch.is_alphanumeric()).find(|w| !w.is_empty()).is_some_and(|w| word_kind(w).is_some()))
}

/// Woerter eines Texts (nur Buchstaben und Ziffern)
fn words_of(s: &str) -> Vec<&str> {
    s.split(|ch: char| !ch.is_alphanumeric()).filter(|w| !w.is_empty()).collect()
}

/// Sagt Copilot, dass er nichts lesen kann? ("Ich sehe deinen Kalender nicht.", "Ich habe keinen Zugriff auf
/// deine Daten.", "Ich kann nicht auf deine Termine zugreifen.", "Ohne Zugriff kann ich dir nur …", "Ich kann
/// keine Termine sehen."), je Satzteil: nicht "Planner kann ich nicht öffnen" (nur eine Nebenquelle), nicht "Ich
/// habe deinen Kalender ausgewertet, auf Teams habe ich keinen Zugriff" und nicht "Am Nachmittag sehe ich keine
/// Termine" (gelesen, aber leer)
fn says_no_access(lower: &str) -> bool {
    no_abbrev(lower).replace(" aber ", ",").split(['.', ',', '!', '?', ';', '\n']).any(|s| {
        let w = words_of(s);
        let has = |x: &[&str]| w.iter().any(|y| x.contains(y));
        let no_access = has(&["zugriff", "zugreifen", "zugang", "berechtigung", "berechtigungen"]) && negation(s);
        let cannot_see = has(&["sehe", "sehen", "lesen", "einsehen", "abrufen", "öffnen", "erreichen"])
            && (w.contains(&"nicht") || (has(&["kann", "konnte", "können"]) && has(&["kein", "keine", "keinen", "keinem", "keiner"])));
        (no_access || cannot_see) && main_source_or_none(s)
    })
}

/// Sagt ein Satzteil ohne Verneinung, dass Copilot aus einer Quelle etwas hat? ("Aus deinen Mails habe ich den
/// Tag so zusammengestellt.", "…, aber in deinen Mails habe ich Folgendes gefunden.", "…, deine Mails aber schon.",
/// "…, konnte aber deine Mails lesen.", "Aus deinen Mails ergibt sich folgender Dienstag:", "…, aber deine Mails."),
/// nicht in einer Bitte, Bedingung oder einem Versuch ("Ich habe versucht, deinen Kalender zu lesen, …")
fn reads_a_source(lower: &str) -> bool {
    no_abbrev(lower).split(['.', '!', '?', ';', '\n']).any(|sentence| {
        let sw = words_of(sentence);
        if sw.iter().any(|x| ["versucht", "versuche", "probiert", "wollte", "gesucht", "wenn", "falls", "sobald", "würde", "könnte", "hätte", "wäre"].contains(x)) {
            return false;
        }
        let ask = |c: &str| words_of(c).iter().any(|y| ["schick", "schicke", "nenn", "nenne", "gib", "sag", "sage", "schreib", "schreibe", "erzähl", "erzähle"].contains(y));
        // verkuerzter Gegensatz hinter einer Verneinung: "Deinen Kalender kann ich nicht öffnen, aber deine Mails."
        let contrast = negation(sentence.split(" aber ").next().unwrap_or(""))
            && sentence.split(" aber ").skip(1).any(|c| {
                let c = c.split(',').next().unwrap_or("");
                SOURCES.iter().chain(MAIN_SOURCES.iter()).any(|k| c.contains(k)) && !negation(c) && !ask(c)
            });
        contrast
            || sentence.split(',').any(|c| {
                let w = words_of(c);
                let has = |x: &[&str]| w.iter().any(|y| x.contains(y));
                has_source(c)
                    && !negation(c)
                    && !ask(c)
                    && (c.contains("habe ich")
                        || c.contains("ich habe")
                        || c.contains("hab ich")
                        || has(&["konnte", "schon", "ergibt", "ergeben", "entstanden", "zusammengestellt", "erstellt", "abgeleitet", "basiert", "stammt", "stammen"])
                        || c.contains("kann ich")
                        || positive_word(c))
            })
    })
}

/// Hauptquellen: Ohne sie hat Copilot fuer den Bericht nichts (Teams-Chats, Planner und OneNote sind Nebenquellen)
const MAIN_SOURCES: [&str; 6] = ["kalender", "termin", "outlook", "mail", "postfach", "daten"];

/// Nennt der Text eine Hauptquelle oder gar keine Quelle? ("kein Zugriff auf deinen Kalender", "kein Zugriff")
fn main_source_or_none(s: &str) -> bool {
    MAIN_SOURCES.iter().any(|k| s.contains(k)) || !has_source(s)
}

/// Quellen, die Copilot lesen kann
const SOURCES: [&str; 14] = ["kalender", "termin", "outlook", "mail", "postfach", "teams", "chat", "onedrive", "sharepoint", "onenote", "planner", "dateien", "dokumente", "besprechung"];

/// Nennt der Text eine Quelle? (auch "Daten" und in der Quellen-Zeile "deine Stichpunkte")
fn has_source(s: &str) -> bool {
    SOURCES.iter().chain(MAIN_SOURCES.iter()).chain(["stichpunkt", "notiz", "angaben"].iter()).any(|k| s.contains(k))
}

/// Verneinungen ("kein Zugriff", "nicht lesbar", "nichts gelesen")
fn negation(s: &str) -> bool {
    words_of(s).iter().any(|w| ["kein", "keine", "keinen", "keinem", "keiner", "nicht", "nichts", "ohne", "fehlt", "verweigert"].contains(w)) || ['✗', '❌', '✘', '✖', '⛔', '🚫'].iter().any(|c| s.contains(*c))
}

/// Woerter fuer Gelesenes ("gelesen", "ausgewertet", "3 Termine", Haken)
fn positive_word(s: &str) -> bool {
    let pos = ["gelesen", "ausgewertet", "durchsucht", "durchgesehen", "geprüft", "gefunden", "gesehen", "lesbar", "verfügbar", "entnommen", "genutzt", "verwendet", "berücksichtigt", "teilweise"];
    words_of(s).iter().any(|w| pos.iter().any(|p| w.starts_with(p))) || ['✓', '✔', '✅', '☑'].iter().any(|c| s.contains(*c))
}

/// Nennt ein Satzteil ohne Verneinung etwas Gelesenes? ("Ich habe drei Termine gefunden.", "Kalender ausgewertet"),
/// aber nicht "keine Mails gefunden", "nicht lesbar" oder in einer Bedingung
fn read_something(lower: &str) -> bool {
    no_abbrev(lower).split(['.', ',', ';', '!', '?', '\n']).any(|c| {
        !negation(c) && positive_word(c) && !words_of(c).iter().any(|w| ["wenn", "falls", "sobald", "würde", "könnte"].contains(w))
    })
}

/// Was sagt die Quellen-Zeile? (etwas gelesen, eine Hauptquelle oder alles nicht lesbar). Aufgezaehlte Quellen ohne
/// Aussage gelten als gelesen ("Kalender, Outlook; Teams nicht lesbar"). Eine Verneinung hinter Quellen gilt auch
/// fuer die Quellen davor ohne Aussage ("Kalender, Outlook und Teams nicht lesbar", "Kalender und Outlook: kein
/// Zugriff", "Outlook, Kalender, Teams – kein Zugriff"), eine Verneinung vor ihrer Quelle nur fuer diese ("…, kein
/// Zugriff auf Planner"), und nicht ueber einen Gedankenstrich vor einer eigenen Quelle hinweg ("Kalender, Outlook –
/// Teams nicht lesbar"). "und", "sowie" und Gedankenstriche trennen wie ein Komma ("Outlook gelesen und Kalender
/// nicht lesbar"). Ein Etikett gilt fuer die Liste dahinter, mit Doppelpunkt oder Gedankenstrich ("gelesen: keine;
/// nicht lesbar: Kalender, Outlook", "gelesen – Kalender, nicht lesbar – Teams", "kein Zugriff – Kalender"). Die
/// Verneinung eines Details ("Transkript fehlt", "Loop nicht lesbar") gilt nicht fuer die Quellen davor. Eigene
/// Stichpunkte sind nie "nicht lesbar".
fn source_line(c: &str) -> (bool, bool) {
    let c = no_abbrev(&c.to_lowercase());
    let mut body = match c.split_once(':') {
        Some((l, r)) if l.trim().starts_with("quelle") => r.to_string(),
        _ => c.clone(),
    };
    // nur ein Strich: nichts gelesen ("Quellen: –")
    if ["-", "–", "—", "/"].contains(&body.trim()) {
        return (false, true);
    }
    for m in ['✓', '✔', '✅', '☑', '❌', '✗', '✘', '✖', '⛔', '🚫'] {
        body = body.replace(m, &format!("{},", m));
    }
    let labels = ["nicht oder nur teilweise lesbar", "nur teilweise lesbar", "teilweise lesbar", "nicht lesbar", "nicht gelesen", "kein zugriff", "gelesen", "lesbar"];
    // Etikett mit Gedankenstrich wie mit Doppelpunkt ("gelesen – Kalender, Outlook, nicht lesbar – Teams",
    // "kein Zugriff – Kalender, Outlook")
    for lab in labels {
        for dash in [" – ", " — ", " - "] {
            let with = format!("{}{}", lab, dash);
            if body.trim_start().starts_with(&with) {
                body = format!("{}:{}", lab, &body.trim_start()[with.len() - 1..]);
            }
            for sep in [", ", "; "] {
                body = body.replace(&format!("{}{}", sep, with), &format!("; {}: ", lab));
            }
        }
    }
    for lab in labels {
        for sep in [", ", " – ", " — ", " - "] {
            body = body.replace(&format!("{}{}:", sep, lab), &format!("; {}:", lab));
        }
    }
    let main = |s: &str| MAIN_SOURCES.iter().any(|k| s.contains(k));
    let own_notes = |s: &str| ["stichpunkt", "notiz", "angaben"].iter().any(|k| s.contains(k));
    // Woerter einer reinen Aussage zum Zugriff ("Zugriff verweigert", "nicht oder nur teilweise lesbar")
    let access = [
        "zugriff", "zugang", "berechtigung", "berechtigungen", "auf", "der", "die", "das", "den", "dem", "des", "ist", "sind", "war", "waren", "wurde", "leider", "komplett", "vollständig", "ganz", "alle",
        "alles", "quelle", "quellen", "deine", "deinen", "deinem", "deiner", "dein", "und", "fehlt", "verweigert",
    ];
    // "fehlt" und "verweigert" verneinen nur den Zugriff oder eine Quelle ("Zugriff verweigert", "Outlook fehlt"),
    // nicht ein Detail ("Transkript der Teamrunde fehlt", "Zugriff auf Gesendete Elemente fehlt") und nicht
    // "teilweise verweigert"
    let neg_item = |s: &str| {
        let w = words_of(s);
        let strong = w.iter().any(|x| ["kein", "keine", "keinen", "keinem", "keiner", "nicht", "nichts", "ohne"].contains(x)) || ['✗', '❌', '✘', '✖', '⛔', '🚫'].iter().any(|ch| s.contains(*ch));
        strong || (w.iter().any(|x| *x == "fehlt" || *x == "verweigert") && !w.contains(&"teilweise") && w.iter().all(|x| access.contains(x) || has_source(x)))
    };
    // Verneinung ohne erkannte Quelle, aber mit eigenem Gegenstand ("Transkript der Teamrunde nicht lesbar", "Loop
    // nicht lesbar"): eine Aussage zu diesem, nicht zu den Quellen davor. Nur reine Verneinungen ("nicht lesbar",
    // "kein Zugriff", "Zugriff verweigert", "✖") gelten fuer die Liste davor.
    let bare = |s: &str| {
        let more = [
            "kein", "keine", "keinen", "keinem", "keiner", "nicht", "nichts", "ohne", "lesbar", "gelesen", "möglich", "verfügbar", "abrufbar", "vorhanden", "oder", "nur", "teilweise", "mehr", "noch",
            "bisher", "derzeit", "aktuell", "gefunden", "erreichbar", "einsehbar", "sichtbar", "freigegeben", "erlaubt", "ich", "habe", "hatte", "kann", "konnte", "darauf", "dazu", "da", "es", "gibt",
            "gab", "zu", "lesen", "sehen", "öffnen", "einsehen", "abrufen", "zugreifen", "erhalten",
        ];
        words_of(s).iter().all(|x| access.contains(x) || more.contains(x))
    };
    // in der Quellen-Zeile heisst auch "ja", "vollständig" oder "komplett" gelesen
    let pos_word = |s: &str| positive_word(s) || words_of(s).iter().any(|w| *w == "ja" || w.starts_with("vollständig") || w.starts_with("komplett"));
    let (mut read, mut unread) = (false, false);
    for seg in body.split([';', '|', '\n']).flat_map(|x| x.split(". ")).flat_map(|x| x.split(" aber ")) {
        // Etikett mit Liste: "gelesen: Kalender, Outlook", "nicht lesbar: Teams", "gelesen: keine"
        if let Some((label, list)) = seg.split_once(':') {
            if !has_source(label) && (negation(label) || pos_word(label)) {
                // "gelesen: keine (nur deine Stichpunkte)": Klammer mit eigener Quelle
                if !negation(label) {
                    if let Some((_, r)) = list.split_once('(') {
                        let inner = r.split(')').next().unwrap_or("");
                        if has_source(inner) && !negation(inner) {
                            read = true;
                        }
                    }
                }
                if has_source(list) && !(negation(list) && !negation(label)) {
                    if negation(label) {
                        unread |= main(list);
                    } else {
                        read = true;
                    }
                }
                continue;
            }
        }
        // Gedankenstrich merken: Er beginnt eine neue Aussage, wenn dahinter eine eigene Quelle steht
        let seg = seg.replace(" – ", ",\u{2}").replace(" — ", ",\u{2}").replace(" - ", ",\u{2}").replace(" und ", ",").replace(" sowie ", ",");
        let mut pending: Vec<String> = vec![];
        // Verneinung vor der ersten Quelle gilt fuer die Aufzaehlung dahinter ("kein Zugriff auf Kalender, Outlook
        // und Teams"), bis etwas Gelesenes kommt
        let mut carry = false;
        // (Text, eigene Klammer, hinter Gedankenstrich)
        let mut items: Vec<(String, bool, bool)> = vec![];
        // voriger Teil war eine Verneinung ohne Quelle ("keine Berechtigung – Kalender, Outlook"): gilt fuer die
        // Liste hinter dem Strich
        let mut prev_neg = false;
        for raw in seg.split([',', '/']) {
            let dash = raw.starts_with('\u{2}');
            let raw = raw.trim_start_matches('\u{2}');
            // Klammern: mit eigener Quelle ein eigener Teil ("deine Stichpunkte (Kalender nicht lesbar)"),
            // sonst eine Aussage zum Teil davor ("Kalender (3 Termine)", "Outlook (Gesendete Elemente) gelesen")
            match raw.split_once('(') {
                Some((head, rest)) => {
                    let (inner, after) = rest.split_once(')').unwrap_or((rest, ""));
                    if has_source(inner) {
                        items.push((format!("{} {}", head, after), false, dash));
                        items.push((inner.to_string(), true, false));
                    } else {
                        items.push((format!("{} {} {}", head, inner, after), false, dash));
                    }
                }
                None => items.push((raw.to_string(), false, dash)),
            }
        }
        for (item, own, dash) in items {
            let item = item.as_str();
            let src = has_source(item);
            if dash && src {
                read |= !pending.is_empty();
                pending.clear();
                carry = prev_neg;
            }
            let neg = neg_item(item);
            if neg && !src && !own && !bare(item) {
                prev_neg = false;
                continue;
            }
            prev_neg = neg && !src && !own;
            let pos = !neg && (pos_word(item) || item.chars().any(|ch| ch.is_ascii_digit()));
            if !neg && !pos {
                if src && carry {
                    unread |= main(item);
                } else if src {
                    pending.push(item.to_string());
                }
                continue;
            }
            // steht die Quelle vor der Aussage ("Teams nicht lesbar") oder fehlt sie ("nicht lesbar")?
            let w = words_of(item);
            let first_src = w.iter().position(|x| has_source(x));
            let first_pred = w.iter().position(|x| negation(x) || pos_word(x) || x.chars().any(|ch| ch.is_ascii_digit()));
            let extends = !own && (first_src.is_none() || first_src < first_pred);
            if neg {
                carry = !extends && src && pending.is_empty();
                if src {
                    unread |= main(item);
                } else if pending.is_empty() {
                    // "kein Zugriff" ohne Quelle: gilt fuer alles
                    unread = true;
                }
                if extends {
                    read |= pending.iter().any(|x| own_notes(x));
                    unread |= pending.iter().any(|x| main(x));
                    pending.clear();
                }
            } else {
                carry = false;
                if src || (extends && !pending.is_empty()) {
                    read = true;
                }
                if extends {
                    pending.clear();
                }
            }
        }
        read |= !pending.is_empty();
    }
    (read, unread)
}

/// Sagt die Quellen-Zeile, dass Copilot nichts lesen konnte? (keine Quelle gelesen, eine Hauptquelle oder alles
/// nicht lesbar)
fn reads_nothing(c: &str) -> bool {
    let (read, unread) = source_line(c);
    !read && unread
}

/// Leitet die Zeile ein erdachtes Beispiel ein? ("…, dann schreibe ich ihn so:", "Zum Beispiel so:", "So sähe
/// dein Dienstag aus:", "Hier ein Muster:"), aber nicht das Ergebnis ("So sieht dein Dienstag aus:", "Dann sieht
/// dein Dienstag so aus:", "Dein Dienstag sieht etwa so aus:"). Es zaehlt der letzte Satz ("Wenn du mir noch
/// Stichpunkte gibst, ergänze ich ihn. Bis dahin sieht er so aus:" ist das Ergebnis), "dann" nur mit Frage, Bitte
/// oder Bedingung ("Was hast du gemacht? Dann schreibe ich es so:").
fn hypothetical_intro(c: &str) -> bool {
    let t = c.trim_end();
    let n = drop_format_refs(&no_abbrev(t));
    let last = n.rsplit(['.', '!', '?']).find(|x| !x.trim().is_empty() && x.trim() != ":").unwrap_or(&n);
    let last = if last.trim() == ":" { n.as_str() } else { last };
    let w = words_of(last);
    let has = |x: &[&str]| w.iter().any(|y| x.contains(y));
    t.ends_with(':')
        && (last.contains("wenn du")
            || has(&["zb", "würde", "würden", "sähe", "sähen", "könnte", "könnten", "wäre", "hätte", "beispiel", "beispielsweise", "muster", "vorlage", "sobald"])
            || (w.contains(&"dann") && (n.contains('?') || has(&["wenn", "falls"]) || asks_for_notes(&n))))
}

/// Verweise aufs Format sind keine Beispiel-Einleitung ("Hier ist dein Dienstag nach der Vorlage:", "…, aufgebaut
/// wie im Beispiel aus deinem Prompt:")
fn drop_format_refs(s: &str) -> String {
    let mut t = s.to_string();
    for k in [
        "im format der vorlage", "im format deiner vorlage", "gemäß der vorlage", "gemäß deiner vorlage", "gemäß vorlage", "laut der vorlage", "laut deiner vorlage", "laut vorlage",
        "entsprechend der vorlage", "entsprechend deiner vorlage", "entsprechend vorlage", "nach der vorlage", "nach deiner vorlage", "nach vorlage", "wie in der vorlage", "wie in deiner vorlage",
        "wie im prompt-beispiel", "wie im promptbeispiel", "wie in deinem prompt-beispiel", "wie in deinem beispiel", "wie in dem beispiel", "wie im beispiel", "wie das beispiel", "nach dem beispiel",
        "nach dem muster", "nach deinem muster", "wie im muster", "im gewünschten format", "im format",
    ] {
        t = t.replace(k, "");
    }
    t
}

/// Abkuerzungen ohne Punkt, damit die Satztrennung nicht an "ca." oder "z. B." schneidet
fn no_abbrev(lower: &str) -> String {
    let mut t = lower.to_string();
    for (a, b) in [("z. b.", "zb"), ("z.b.", "zb"), ("u. a.", "ua"), ("u.a.", "ua"), ("d. h.", "dh"), ("d.h.", "dh"), ("z. t.", "zt"), ("ca.", "ca"), ("bzw.", "bzw"), ("evtl.", "evtl"), ("ggf.", "ggf"), ("bspw.", "bspw"), ("inkl.", "inkl"), ("usw.", "usw"), ("etc.", "etc"), ("max.", "max"), ("min.", "min"), ("std.", "std"), ("nr.", "nr")] {
        t = t.replace(a, b);
    }
    t
}

/// Sieht der Absatz aus wie eigene Stichpunkte? ("Drucker im Lager inventarisiert, 2 h", "Teamrunde, Drucker 2 h,
/// Konten 1,5 h"): Stunden oder eine Aufzaehlung, kein Satz an mich, keine Frage, kein Beispiel
fn user_notes(t: &str) -> bool {
    let t = &no_abbrev(t);
    let w = words_of(t);
    let has = |x: &[&str]| w.iter().any(|y| x.contains(y));
    let hours = w.windows(2).any(|p| p[0].chars().all(|ch| ch.is_ascii_digit()) && ["h", "std", "stunde", "stunden", "min", "minuten"].contains(&p[1]))
        || w.iter().any(|x| x.len() > 1 && x.ends_with('h') && x[..x.len() - 1].chars().all(|ch| ch.is_ascii_digit()))
        || t.contains("halbe stunde");
    let list = t.contains(',') || t.lines().filter(|l| !l.trim().is_empty()).count() >= 2;
    (hours || list)
        && !t.contains('?')
        && !t.trim_end().ends_with(':')
        && !has(&[
            "du", "dir", "dich", "dein", "deine", "deinen", "deinem", "deiner", "deines", "beispiel", "beispielsweise", "zb", "muster", "vorlage", "format", "art", "unten", "sähe", "könnte", "würde",
            "wäre", "sobald", "wenn", "zugriff", "zugang", "rückfrage",
        ])
        && !["etwa so", "ungefähr so", "so etwa", "so ungefähr"].iter().any(|k| t.contains(k))
}

/// Copilots Einleitung ueber der neuen Antwort ("Danke! Hier ist dein Dienstag:"), kein Beispiel, keine Bitte
fn answer_intro(t: &str) -> bool {
    let lines = t.lines().count();
    // "Wenn du noch etwas ändern willst, sag Bescheid." gehoert zur Einleitung, eine Bitte um Stichpunkte nicht
    let kept: String = no_abbrev(t)
        .split_inclusive(['.', '!', '\n'])
        .filter(|s| !(words_of(s).iter().any(|x| x.starts_with("änder") || *x == "anders" || *x == "bescheid") && !s.contains("stichpunkt") && !s.contains("stichw")))
        .collect();
    let t = kept.as_str();
    let w = words_of(t);
    lines <= 3
        && !t.contains('?')
        && !hypothetical_intro(t)
        && !asks_for_notes(t)
        && !w.iter().any(|y| ["beispiel", "beispielsweise", "zb", "muster", "vorlage", "format", "unten", "etwa", "ungefähr", "sähe", "könnte", "würde", "sobald", "wenn"].contains(y))
}

/// "RÜCKFRAGE" am Zeilenanfang (auch fett, als Ueberschrift oder mit Doppelpunkt)
fn rueckfrage(l: &str) -> bool {
    let c = clean(strip_bullet(l).unwrap_or(l));
    let w = c.split(|ch: char| !ch.is_alphanumeric()).next().unwrap_or("");
    w == "RÜCKFRAGE" || w == "RUECKFRAGE"
}

/// Thema-Kopf im Format des Prompts, gross geschrieben ("THEMA: …", "**THEMA:**")
fn topic_line(l: &str) -> bool {
    clean(l).starts_with("THEMA") && is_topic_head(l)
}

/// Bittet Copilot um Stichpunkte? (Plan B ohne "RÜCKFRAGE": "Schick mir bitte Stichpunkte …", "Erzähl mir, was du
/// gemacht hast", fürs Thema "Schreib mir ein paar Sätze …"). Bitte und Stichpunkte im selben Satz. Kein Bitten: "Danke für deine
/// Stichpunkte! Gib mir Bescheid, …", "Aus den Stichpunkten, die du mir geschickt hast, …", die eigene Bitte
/// "Schreib mir aus meinen Stichpunkten …"
fn asks_for_notes(lower: &str) -> bool {
    no_abbrev(lower).split(['.', '!', '?', '\n']).any(|s| {
        let w = words_of(s);
        // "was du gemacht hast", nicht "was du noch ändern möchtest"
        let did = w.iter().any(|x| ["gemacht", "getan", "erledigt", "gearbeitet", "unternommen", "beschäftigt", "gelernt", "machst", "gesessen", "hattest", "getrieben"].contains(x));
        let notes = ["stichpunkt", "stichwort", "sätze", "saetze"].iter().any(|k| s.contains(k));
        (notes || (did && ["was du", "woran du", "womit du"].iter().any(|k| s.contains(k))))
            // "Sag Bescheid, was du noch ändern möchtest" ist keine Bitte, "Schick mir Stichpunkte, dann passe ich es an" schon
            && (notes || !w.iter().any(|x| x.starts_with("änder") || *x == "anders" || x.starts_with("anpass") || x.starts_with("korrigier")))
            && !["keine weiteren", "keine stichpunkte mehr", "brauche keine", "brauche nichts", "benötige keine", "benötige nichts"].iter().any(|k| s.contains(k))
            && ![
                "die du mir", "dass du mir", "was du mir", "meine stichpunkt", "meinen stichpunkt", "diesen stichpunkt", "meine stichw", "meinen stichw", "diesen stichw", "aus den stichpunkt",
                "aus den stichw",
            ]
            .iter()
            .any(|k| s.contains(k))
            && [
                "schick mir", "schicke mir", "schreib mir", "schreibe mir", "gib mir", "nenn mir", "nenne mir", "sag mir", "sage mir", "teil mir", "teile mir", "erzähl mir", "erzähle mir",
                "kannst du mir", "könntest du mir", "koenntest du mir", "würdest du mir", "magst du mir", "wenn du mir", "sobald du", "sobald ich", "gibst du mir", "schickst du mir",
                "nennst du mir", "schreibst du mir", "sagst du mir", "teilst du mir", "erzählst du mir", "ich brauche", "brauche ich", "ich benötige", "benötige ich",
                "ich bräuchte", "bräuchte ich",
            ]
            .iter()
            .any(|k| s.contains(k))
    })
}

/// Ist das (ab dem Anfang der Antwort) eine Antwort? Kennzeile, Rueckfrage, eine Tageszeile im Format
/// ("Dienstag 15.12.2026 | Betrieb", auch ohne Kennzeile) oder ein Thema-Kopf.
fn answer_after(t: &str) -> bool {
    t.to_ascii_uppercase().contains(MARKER) || asks_back(t) || t.lines().any(|l| (weekday_head(l).is_some() && l.contains('|')) || is_topic_head(l))
}

/// Nur der Prompt eingefuegt (samt eigener Stichpunkte), keine Antwort: Vor dem Schluss steht das
/// Formatbeispiel, danach kein Anfang einer Antwort, keine Kennzeile, keine Rueckfrage und keine
/// Tageszeile. Erkennt auch das Beispiel eines Tages-Prompts ohne Eintraege (Schultag, Sollzeit 0),
/// das sonst wie eine Antwort aussieht.
fn prompt_only(text: &str) -> bool {
    let t = text.replace("\r\n", "\n").replace(['\u{a0}', '\u{202f}'], " ");
    let Some(i) = t.rfind(PROMPT_TAIL) else { return false };
    let tail = &t[i..];
    t[..i].contains(FORMAT_HINT)
        && !answer_start(tail).is_some_and(|a| answer_after(&tail[a..]))
        && !tail.to_ascii_uppercase().contains(MARKER)
        && !asks_back(tail)
        && !tail.lines().any(|l| weekday_head(l).is_some())
}

/// Satz im Prompt direkt vor dem Formatbeispiel
const FORMAT_HINT: &str = "Das Beispiel zeigt nur das Format";

const EXAMPLE_ERR: &str = "Das ist das Beispiel aus dem Prompt. Füge die Antwort von Copilot ein, am einfachsten über den Kopieren-Knopf an ihrem Codeblock.";

/// Ende des letzten Beispiels aus dem Prompt (hinter "ENDE" und dem schliessenden ```), mit oder ohne
/// Codeblock. Beispiel heisst: Platzhalter-Titel und unter der Kennzeile davor nur Platzhalter-Eintraege.
/// Uebernimmt Copilot nur den Titel, ist es seine Woche und kein Beispiel.
fn example_end(t: &str) -> Option<usize> {
    let i = t.rfind(EXAMPLE_TITLE)?;
    // ASCII-Grossschreibung: die Byte-Positionen bleiben gleich
    let start = t[..i].to_ascii_uppercase().rfind(MARKER)?;
    if t[start..i].lines().filter_map(strip_bullet).any(|r| r.rsplit('|').next().map(str::trim) != Some(EXAMPLE_ENTRY)) {
        return None;
    }
    let mut pos = i;
    let mut lines = t[i..].split_inclusive('\n');
    loop {
        let l = lines.next()?;
        pos += l.len();
        if end_line(&clean(l)) {
            break;
        }
    }
    // schliessender Codeblock dahinter
    for l in lines {
        let s = l.trim();
        if s.is_empty() || s == "```" {
            pos += l.len();
        }
        if !s.is_empty() {
            break;
        }
    }
    Some(pos)
}

/// Zeile mit der Kennzeile am Anfang ("COCKPIT-WOCHE KW 50/2026"), aber nicht "COCKPIT-WOCHE ENDE"
fn marker_start(l: &str) -> bool {
    let u = clean(l).to_ascii_uppercase();
    u.starts_with(MARKER) && !u[MARKER.len()..].trim_start().starts_with("ENDE")
}

/// Schlusszeile der Antwort: "ENDE" (gross), auch "ENDE." oder "COCKPIT-WOCHE ENDE"
fn end_line(c: &str) -> bool {
    c.trim_end_matches(['.', ':', '!']) == "ENDE" || c.starts_with("ENDE ") || c.to_uppercase().starts_with(&format!("{} ENDE", MARKER))
}

/// Nahtstellen: mehrmals hintereinander eingefuegt, ohne Zeilenumbruch dazwischen ("3 hKW 50/2026",
/// "ENDECOCKPIT-WOCHE KW 50/2026", "übergeben.ENDE"). Vor einer angeklebten Kennzeile, einem angeklebten
/// Wochenkopf mit Jahr oder einem angeklebten "ENDE" am Zeilenende wird umbrochen.
fn split_seams(t: &str) -> String {
    if !t.contains("KW") && !t.contains("ENDE") && !t.to_ascii_uppercase().contains(MARKER) {
        return t.to_string();
    }
    // angeklebt: direkt nach Buchstabe, Ziffer, Punkt oder Klammer, ohne Leerzeichen
    let glued = |s: &str| s.chars().last().map(|c| c.is_alphanumeric() || matches!(c, '.' | ')' | ']')).unwrap_or(false);
    let mut out = String::with_capacity(t.len() + 16);
    for (n, line) in t.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let mut cuts: Vec<usize> = vec![];
        // ASCII-Grossschreibung: die Byte-Positionen bleiben gleich
        for (i, _) in line.to_ascii_uppercase().match_indices(MARKER) {
            if i > 0 && glued(&line[..i]) {
                cuts.push(i);
            }
        }
        for (i, _) in line.match_indices("KW") {
            if i > 0 && glued(&line[..i]) && kw_year_at(&line[i..]) {
                cuts.push(i);
            }
        }
        // "ENDE" am Zeilenende oder vor einer angeklebten Kennzeile, nach einem Kleinbuchstaben, einer Ziffer
        // oder einem Satzzeichen ("LEGENDE" bleibt)
        cuts.sort_unstable();
        cuts.dedup();
        let mut from = 0;
        for to in cuts.clone().into_iter().chain([line.len()]) {
            if let Some(head) = line[from..to].trim_end().strip_suffix("ENDE").filter(|h| !h.is_empty()) {
                if head.chars().last().map(|c| c.is_lowercase() || c.is_ascii_digit() || matches!(c, '.' | ')' | ']')).unwrap_or(false) {
                    cuts.push(from + head.len());
                }
            }
            from = to;
        }
        cuts.sort_unstable();
        cuts.dedup();
        let mut last = 0;
        for c in cuts {
            out.push_str(&line[last..c]);
            out.push('\n');
            last = c;
        }
        out.push_str(&line[last..]);
    }
    out
}

/// Beginnt hier ein Wochenkopf mit Jahr? ("KW 50/2026", "KW50/2026")
fn kw_year_at(s: &str) -> bool {
    let b = s.as_bytes();
    if !s.starts_with("KW") {
        return false;
    }
    let mut i = 2;
    while i < b.len() && i < 4 && matches!(b[i], b' ' | b'.') {
        i += 1;
    }
    let d = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if !(1..=2).contains(&(i - d)) || b.get(i) != Some(&b'/') {
        return false;
    }
    i += 1;
    let y = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    i - y == 4
}

/// Fassungen mit Kennzeile: je von der Kennzeile bis "ENDE" oder zum Ende des Codeblocks. Nur Fassungen
/// mit Tageszeilen zaehlen, das Beispiel aus dem Prompt nie.
fn marker_copies(t: &str) -> Vec<String> {
    let lines: Vec<&str> = t.split_inclusive('\n').collect();
    let starts: Vec<usize> = (0..lines.len()).filter(|&i| marker_start(lines[i])).collect();
    if starts.len() < 2 {
        return vec![];
    }
    let mut all = vec![];
    for (n, &s) in starts.iter().enumerate() {
        let e = starts.get(n + 1).copied().unwrap_or(lines.len());
        let mut c = String::new();
        for l in &lines[s..e] {
            if l.trim().starts_with("```") {
                break;
            }
            c.push_str(l);
            if end_line(&clean(l)) {
                break;
            }
        }
        if c.lines().any(|l| weekday_head(l).is_some()) {
            all.push(c);
        }
    }
    // das Beispiel aus dem Prompt ist keine Fassung (ganzer Chat mehrmals eingefuegt)
    all.retain(|c| !c.contains(EXAMPLE_TITLE));
    all
}

/// Fassungen ohne Kennzeile: ein Wochenkopf derselben KW ("KW 50/2026" allein in der Zeile), der nach
/// Tageszeilen noch einmal kommt, beginnt eine neue Fassung (Tabelle mehrmals eingefuegt). Ein Rest
/// ohne Tageszeilen gehoert zur Fassung davor.
fn kw_copies(body: &str) -> Vec<String> {
    let mut starts = vec![0usize];
    let mut first: Option<u32> = None;
    let mut days = false;
    let mut pos = 0;
    for l in body.split_inclusive('\n') {
        if let Some(k) = kw_heading(l) {
            match first {
                None => first = Some(k),
                Some(f) if f == k && days => {
                    starts.push(pos);
                    days = false;
                }
                _ => {}
            }
        } else if weekday_head(l).is_some() {
            days = true;
        }
        pos += l.len();
    }
    if starts.len() < 2 {
        return vec![];
    }
    let mut out: Vec<String> = vec![];
    for (n, &s) in starts.iter().enumerate() {
        let c = &body[s..starts.get(n + 1).copied().unwrap_or(body.len())];
        match out.last_mut() {
            Some(prev) if !c.lines().any(|l| weekday_head(l).is_some()) => prev.push_str(c),
            _ => out.push(c.to_string()),
        }
    }
    out
}

/// Zeile, die nur die KW nennt ("KW 50/2026", "Kalenderwoche 50 (07.12.–11.12.2026)")
fn kw_heading(l: &str) -> Option<u32> {
    let c = clean(l);
    let u = c.to_uppercase();
    if !(u.starts_with("KW") || u.starts_with("KALENDERWOCHE")) || !kw_last(&c) {
        return None;
    }
    kw_in(&c).map(|k| k.1)
}

/// Plan B des Prompts: Copilot sieht keine Arbeitsdaten und schreibt "RÜCKFRAGE" in die erste Zeile
/// (auch fett, als Ueberschrift oder mit Doppelpunkt). Nur in Grossbuchstaben, wie im Prompt verlangt.
fn asks_back(text: &str) -> bool {
    text.lines().any(rueckfrage)
}

/// Markdown-Schmuck am Zeilenanfang, Fett- und Kursivschrift entfernen.
fn clean(line: &str) -> String {
    let t = strip_emphasis(&line.replace("**", "").replace("__", ""));
    t.trim().trim_start_matches(['#', '>', ' ', '\t']).trim().to_string()
}

/// Kursiv-Sternchen um Woerter entfernen ("*Unterweisung:*", "*[prüfen]*"), aber nicht "*.log"
/// oder das Aufzaehlungszeichen "* ". Ein Paar: oeffnendes '*' am Wortanfang vor einem Buchstaben oder einer
/// Klammer, schliessendes '*' am Wortende nach einem Zeichen ohne Leerzeichen.
fn strip_emphasis(s: &str) -> String {
    if !s.contains('*') {
        return s.to_string();
    }
    let ch: Vec<char> = s.chars().collect();
    let n = ch.len();
    let opens = |i: usize| ch[i] == '*' && (i == 0 || ch[i - 1].is_whitespace() || "([„\"|".contains(ch[i - 1])) && i + 1 < n && (ch[i + 1].is_alphanumeric() || "[(„\"".contains(ch[i + 1]));
    let closes = |i: usize| ch[i] == '*' && i > 0 && !ch[i - 1].is_whitespace() && (i + 1 == n || ch[i + 1].is_whitespace() || ".,;:!?)]|".contains(ch[i + 1]));
    let mut drop = vec![false; n];
    let mut i = 0;
    while i < n {
        if opens(i) {
            if let Some(j) = (i + 1..n).find(|&j| closes(j)) {
                drop[i] = true;
                drop[j] = true;
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    ch.iter().zip(drop).filter(|(_, d)| !d).map(|(c, _)| *c).collect()
}

/// Aufzaehlungszeichen am Anfang? (- * • – oder 1.)
fn strip_bullet(line: &str) -> Option<&str> {
    // nach dem Zeichen Leerzeichen oder Tab ("•<Tab>" aus Word, Outlook oder OneNote)
    fn gap(r: &str) -> Option<&str> {
        r.starts_with(char::is_whitespace).then(|| r.trim_start())
    }
    let t = line.trim_start();
    for b in ["-", "*", "•", "–", "—", "·", "+"] {
        if let Some(r) = t.strip_prefix(b).and_then(gap) {
            return Some(r);
        }
    }
    // tiefere Word-Ebenen nur mit Tab, damit "o Doku" kein Aufzaehlungspunkt wird
    for b in ["o\t", "§\t", "▪\t", "\u{f0a7}\t", "\u{f0b7}\t"] {
        if let Some(r) = t.strip_prefix(b) {
            return Some(r.trim_start());
        }
    }
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits < 3 {
        let r = &t[digits..];
        if let Some(r) = r.strip_prefix('.').or_else(|| r.strip_prefix(')')).and_then(gap) {
            return Some(r);
        }
    }
    None
}

/// Beginnt die Zeile mit einem Wochentag? -> (Index 0..6, Rest der Zeile)
fn weekday_head(line: &str) -> Option<(usize, String)> {
    if strip_bullet(line).is_some() {
        return None;
    }
    // "| Montag | ... |" aus Tabellen; ASCII-Kleinschreibung, damit die Byte-Positionen stimmen
    let c = clean(line).trim_start_matches(['[', '(', '|', ' ']).to_string();
    let l = c.to_ascii_lowercase();
    for (i, (long, short)) in WEEKDAYS.iter().enumerate() {
        let rest = if let Some(r) = l.strip_prefix(long) {
            r
        } else if let Some(r) = l.strip_prefix(short) {
            // "Mo", "Mo.", "Mo," - aber nicht "Monitor"
            if r.starts_with(|ch: char| ch.is_alphabetic()) {
                continue;
            }
            r.strip_prefix('.').unwrap_or(r)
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

/// Nennt dieses Wort eine Tagesart? ("Berufsschule", "Erholungsurlaub", "krankgeschrieben")
/// Ganze Woerter, damit "Krankmeldungen", "Schulung" oder "Urlaubsvertretung" Eintraege bleiben.
fn word_kind(w: &str) -> Option<DayKind> {
    let w = w.to_lowercase();
    let w = w.as_str();
    // "Realschule" oder "Grundschule" ist ein Einsatzort, keine Tagesart
    // "Betriebsunterricht" oder "Werksunterricht" findet im Betrieb statt
    let in_company = w.starts_with("betrieb") || w.starts_with("werk");
    if w == "schule" || w.ends_with("berufsschule") || (w.ends_with("unterricht") && !in_company) || ["schultag", "berufsschultag", "unterrichtstag", "lernfeld"].contains(&w) {
        Some(DayKind::Schule)
    } else if w.ends_with("urlaub") || ["urlaubstag", "urlaubstage"].contains(&w) {
        Some(DayKind::Urlaub)
    } else if ["krank", "erkrankt", "krankheit", "krankheitstag", "krankheitstage", "krankheitsbedingt"].contains(&w)
        || ["krankgeschrieben", "krankgemeldet", "arbeitsunf"].iter().any(|x| w.starts_with(x))
    {
        Some(DayKind::Krank)
    } else if w.ends_with("feiertag") {
        Some(DayKind::Feiertag)
    } else if ["betrieb", "betriebstag", "ausbildungsbetrieb"].contains(&w) {
        Some(DayKind::Betrieb)
    } else {
        None
    }
}

/// Trennzeichen rund um Zellen und Tageszeilen
fn is_sep(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, ':' | '-' | '–' | '—' | ',' | '(' | ')' | '[' | ']' | '|')
}

/// "7,75" / "2.5" / "1:30" mit Einheit h, Std., Stunden oder min -> Stunden. Ohne Einheit: None.
fn hours_with_unit(s: &str) -> Option<f64> {
    let lower = s.trim().trim_matches(['(', ')', '[', ']', '*', ' ']).to_lowercase();
    // "ca. 2 h", "~1 h", "etwa 1,5 Std.": Copilot schaetzt, die Zahl gilt
    let t = approx(&lower);
    if let Some(v) = compound_hours(t) {
        return Some(v);
    }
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

const H_UNITS: [&str; 5] = ["h", "std", "std.", "stunde", "stunden"];
const M_UNITS: [&str; 3] = ["min", "min.", "minuten"];

/// "2 h 30 min", "3 Std. 15 Min.", "2h30min" -> Stunden
fn compound_hours(t: &str) -> Option<f64> {
    let mut spaced = String::new();
    let mut prev: Option<char> = None;
    for ch in t.chars() {
        if let Some(p) = prev {
            if (p.is_ascii_digit() && ch.is_alphabetic()) || (p.is_alphabetic() && ch.is_ascii_digit()) {
                spaced.push(' ');
            }
        }
        spaced.push(ch);
        prev = Some(ch);
    }
    let w: Vec<&str> = spaced.split_whitespace().collect();
    if w.len() != 4 || !H_UNITS.contains(&w[1]) || !M_UNITS.contains(&w[3]) {
        return None;
    }
    let h: f64 = w[0].replace(',', ".").parse().ok()?;
    let m: f64 = w[2].parse().ok()?;
    let v = h + m / 60.0;
    (v > 0.0 && v <= 24.0 && m < 60.0).then_some((v * 100.0).round() / 100.0)
}

/// Vorsatz einer geschaetzten Zahl weglassen: "ca. 2 h" -> "2 h", "~1 h" -> "1 h"
fn approx(t: &str) -> &str {
    for p in ["ca.", "ca ", "circa ", "etwa ", "rund ", "ungefähr ", "~", "≈"] {
        if t.len() > p.len() && t.is_char_boundary(p.len()) && t[..p.len()].eq_ignore_ascii_case(p) && t[p.len()..].trim_start().starts_with(|c: char| c.is_ascii_digit()) {
            return t[p.len()..].trim_start();
        }
    }
    t
}

/// Spanne statt Stunden: "1–2 h", "1-1,5 Std."
fn hour_range(s: &str) -> bool {
    let lower = s.trim().to_lowercase();
    let t = approx(&lower);
    let Some(n) = ["stunden", "std.", "std", "h"].iter().find_map(|u| t.strip_suffix(u)) else { return false };
    let parts: Vec<&str> = n.trim().split(['–', '-', '—']).map(str::trim).collect();
    parts.len() == 2 && parts.iter().all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.'))
}

/// Eintragszeile zerlegen: (Text, Stunden). Erkennt "2,5 h | Text", "Text | 2,5 h",
/// "2,5 h: Text", "Text (2,5 h)", "Text – 2,5 h".
fn entry_line(line: &str) -> (String, Option<f64>) {
    let l = strip_emphasis(&line.replace("**", "").replace('\t', " "));
    let l = approx(l.trim());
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
        if parts.len() >= 2 && parts[0].chars().count() <= 8 && parts[0].contains('?') {
            return (parts[1..].join(" – "), None);
        }
        // "1–2 h | Text": Spanne, keine sichere Zahl. Ohne Stunden, take_entry nennt die Spanne im Hinweis
        if let Some(r) = parts.iter().position(|p| hour_range(p)).filter(|_| parts.len() >= 2) {
            return (parts.iter().enumerate().filter(|(i, _)| *i != r).map(|(_, p)| *p).collect::<Vec<_>>().join(" – "), None);
        }
    }
    // Zellen ohne Stunden: wie eine Zeile mit Gedankenstrichen weiterlesen
    let joined;
    let l = if l.contains('|') {
        joined = l.split('|').map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" – ");
        joined.as_str()
    } else {
        l
    };
    // Stunden vorne: Zahl + Einheit, dann Trenner
    let n = l.chars().take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | ':' | '(' | '[')).count();
    if n > 0 {
        let rest = &l[l.char_indices().nth(n).map(|(i, _)| i).unwrap_or(l.len())..];
        let unit: String = rest.trim_start().chars().take_while(|c| c.is_alphabetic() || *c == '.').collect();
        let cand = format!("{}{}", &l[..l.len() - rest.len()], unit);
        let after_unit = &rest.trim_start()[unit.len()..];
        // "24h-Test" ist keine Stundenangabe
        let bounded = after_unit.is_empty() || after_unit.starts_with(|c: char| c.is_whitespace() || matches!(c, ':' | '|' | ')' | ']' | ','));
        if let Some(mut h) = hours_with_unit(&cand).filter(|_| bounded) {
            let mut after = after_unit.trim_start_matches([')', ']', ' ', ':', '|', '-', '–', '—', ',']);
            // "2 h 30 min Doku"
            let n2 = after.chars().take_while(|c| c.is_ascii_digit()).count();
            if n2 > 0 {
                let r2 = after[n2..].trim_start();
                let u2: String = r2.chars().take_while(|c| c.is_alphabetic() || *c == '.').collect();
                let tail = &r2[u2.len()..];
                if M_UNITS.contains(&u2.to_lowercase().as_str()) && (tail.is_empty() || tail.starts_with(|c: char| c.is_whitespace() || matches!(c, ':' | '|' | ')' | ']' | ','))) {
                    let m: f64 = after[..n2].parse().unwrap_or(0.0);
                    if m < 60.0 {
                        h = ((h + m / 60.0) * 100.0).round() / 100.0;
                        after = tail.trim_start_matches([')', ']', ' ', ':', '|', '-', '–', '—', ',']);
                    }
                }
            }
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
    // "Doku 2 h 30 min"
    let w: Vec<&str> = l.rsplitn(5, ' ').collect();
    if w.len() == 5 {
        if let Some(h) = compound_hours(&format!("{} {} {} {}", w[3], w[2], w[1], w[0]).to_lowercase()) {
            return (w[4].trim().trim_end_matches([':', '-', '–', ',']).trim().to_string(), Some(h));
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

/// Mehrzeilig ins Feld „Was hast du gemacht?“ eingefuegt: je Zeile mit Text ein Eintrag (Text,
/// Stunden, falls die Zeile welche nennt). Aufzaehlungszeichen vorne fallen weg, Leerzeilen auch.
/// Zeilen nur mit Stunden: Die Form zeigt die erste Zeile mit Inhalt. Ist sie Text („Drucker
/// eingerichtet“, darunter „2 h“), gehoert eine Stundenzeile zum Eintrag davor, sonst („2 h“,
/// darunter „Drucker eingerichtet“) zum Eintrag danach – jeweils nur, wenn der noch keine Stunden
/// hat. Sonst landete jede Stunde beim falschen Eintrag.
pub fn pasted_lines(text: &str) -> Vec<(String, Option<f64>)> {
    let mut out: Vec<(String, Option<f64>)> = vec![];
    let mut hours_first = None;
    let mut ahead: Option<f64> = None;
    for l in text.lines() {
        let l = l.trim();
        let l = strip_bullet(l).unwrap_or(l);
        if l.is_empty() {
            continue;
        }
        let (t, h) = entry_line(l);
        let t = crate::week::single_line(&t);
        if t.is_empty() && h.is_none() {
            continue;
        }
        let first = *hours_first.get_or_insert(t.is_empty());
        if !t.is_empty() {
            let pending = ahead.take();
            out.push((t, h.or(pending)));
        } else if first {
            ahead = ahead.or(h);
        } else if let Some(last) = out.last_mut().filter(|(_, lh)| lh.is_none()) {
            last.1 = h;
        }
    }
    out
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

/// Steht hinter der ersten KW-Angabe nur noch Jahr, Datum oder Zeitraum? ("… für KW 49.",
/// "KW 49/2026 (30.11.–04.12.)", aber nicht "KW 51 angekündigt" oder "KW 48 hast du schon eingetragen")
fn kw_last(s: &str) -> bool {
    let l = s.to_lowercase();
    for key in ["kalenderwoche", "kw"] {
        for (i, _) in l.match_indices(key) {
            if l[..i].chars().last().map(|c| c.is_alphabetic()).unwrap_or(false) {
                continue;
            }
            let rest = l[i + key.len()..].trim_start_matches([' ', '.', ':', '-']);
            let num: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !num.parse::<u32>().map(|k| (1..=53).contains(&k)).unwrap_or(false) {
                continue;
            }
            return rest[num.len()..]
                .split(|ch: char| ch.is_whitespace() || matches!(ch, '/' | '(' | ')' | '[' | ']' | ',' | ':' | '–' | '—' | '-' | '*' | '!' | '?'))
                .all(|w| {
                    let y = w.trim_end_matches('.');
                    y.is_empty() || (y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit())) || date_token(w).is_some() || ["bis", "vom", "von"].contains(&y)
                });
        }
    }
    false
}

/// Datumsangabe wie 30.11.2026, 30.11.26, 30.11. oder 30.11 -> (Tag, Monat, Jahr).
/// "2.5", "Version 1.2" oder "1.4.2" sind keine.
fn date_token(w: &str) -> Option<(u32, u32, Option<i32>)> {
    let w = w.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
    let p: Vec<&str> = w.split('.').collect();
    let num = |s: &str| if !s.is_empty() && s.len() <= 2 && s.bytes().all(|b| b.is_ascii_digit()) { s.parse::<u32>().ok() } else { None };
    let year = |s: &str| match s.len() {
        2 | 4 if s.bytes().all(|b| b.is_ascii_digit()) => s.parse::<i32>().ok().map(|y| if y < 100 { 2000 + y } else { y }),
        _ => None,
    };
    let (d, m, y) = match p.as_slice() {
        [d, m] if d.len() == 2 && m.len() == 2 => (num(d)?, num(m)?, None),
        [d, m, ""] => (num(d)?, num(m)?, None),
        [d, m, y] | [d, m, y, ""] if !y.is_empty() => (num(d)?, num(m)?, Some(year(y)?)),
        _ => return None,
    };
    ((1..=31).contains(&d) && (1..=12).contains(&m)).then_some((d, m, y))
}

/// Datumsangaben am Anfang abtrennen (", 30.11.2026 – Betrieb", "(30.11.)") -> (erstes Datum, Rest).
/// Zahlen mitten im Text bleiben ("Ubuntu 22.04 installiert").
fn lead_dates(s: &str) -> (Option<(u32, u32, Option<i32>)>, &str) {
    let word_end = |t: &str| t.find(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ')' | ']' | '|' | ':' | '*')).unwrap_or(t.len());
    let mut first = None;
    let mut rest = s;
    loop {
        let mut t = rest.trim_start_matches(|ch: char| is_sep(ch) || ch == '*');
        // "Montag, den 30.11.2026", "am 01.12." - das Fuellwort nur vor einem Datum
        let w = word_end(t);
        if ["den", "am", "vom"].contains(&t[..w].to_lowercase().as_str()) {
            let u = t[w..].trim_start();
            if date_token(&u[..word_end(u)]).is_some() {
                t = u;
            }
        }
        let end = word_end(t);
        // "30. November 2026", "1. Dez. 2026"
        let month = || {
            let d = t[..end].strip_suffix('.')?;
            if d.is_empty() || d.len() > 2 || !d.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let r = t[end..].trim_start();
            let e = word_end(r);
            let mw = r[..e].trim_end_matches('.').to_lowercase();
            const MONTHS: [&str; 12] = ["januar", "februar", "märz", "april", "mai", "juni", "juli", "august", "september", "oktober", "november", "dezember"];
            let m = MONTHS.iter().position(|x| *x == mw || (mw.chars().count() >= 3 && x.starts_with(&mw))).or_else(|| ["mrz", "maerz"].contains(&mw.as_str()).then_some(2))?;
            let mut used = t.len() - r.len() + e;
            let r2 = r[e..].trim_start();
            let e2 = word_end(r2);
            let y = (e2 == 4 && r2[..4].bytes().all(|b| b.is_ascii_digit())).then(|| r2[..4].parse::<i32>().ok()).flatten();
            if y.is_some() {
                used = t.len() - r2.len() + 4;
            }
            let d: u32 = d.parse().ok()?;
            (1..=31).contains(&d).then_some(((d, m as u32 + 1, y), used))
        };
        match date_token(&t[..end]) {
            Some(d) if end > 0 => {
                first = first.or(Some(d));
                rest = &t[end..];
            }
            _ => match month() {
                Some((d, used)) => {
                    first = first.or(Some(d));
                    rest = &t[used..];
                }
                None => return (first, t),
            },
        }
    }
}

/// "Betrieb (30.11.2026)": Datum in Klammern hinter einer Tagesart. Nur ein blosses Datum,
/// "Urlaub (bis 11.12.2026)" oder "(Rückkehr am 14.12.)" nennen einen anderen Tag.
fn tail_date(c: &str) -> Option<(u32, u32, Option<i32>)> {
    let inner = c.trim().trim_end_matches('*').trim_end().strip_suffix(')')?;
    let open = inner.rfind('(')?;
    let before = inner[..open].trim_matches(|ch: char| is_sep(ch) || ch == '*');
    if !before.is_empty() && kind_only(before).is_none() {
        return None;
    }
    let inside = inner[open + 1..].trim();
    let inside = weekday_head(inside).map(|(_, r)| r).unwrap_or_else(|| inside.to_string());
    // "(Datum: 30.11.2026)", "(am 30.11.2026)", "(02.12.2026, ganztägig)": ein Datum, sonst nur Fuellwoerter
    const FILL: [&str; 9] = ["datum", "am", "den", "ganztägig", "ganztaegig", "halbtags", "ganzer", "tag", "vom"];
    let mut date = None;
    for w in inside.split(|ch: char| is_sep(ch) || ch == '/').filter(|w| !w.is_empty()) {
        match date_token(w).filter(|_| date.is_none()) {
            Some(d) => date = Some(d),
            None if FILL.contains(&w.to_lowercase().as_str()) => {}
            None => return None,
        }
    }
    date
}

/// Datum einer Tageszeile: am Anfang des Rests oder am Anfang einer Tabellenzelle
fn head_date(rest: &str, year: Option<i32>) -> Option<NaiveDate> {
    let (d, m, y) = rest.split('|').find_map(|c| lead_dates(c).0.or_else(|| tail_date(c)))?;
    NaiveDate::from_ymd_opt(y.or(year)?, m, d)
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
    if l.contains("http://") || l.contains("https://") || l.contains("www.") {
        return Some("einen Link");
    }
    if l.contains("\\\\") || l.split_whitespace().any(|w| w.len() > 3 && w.as_bytes()[1] == b':' && w.as_bytes()[2] == b'\\') {
        return Some("einen Datei- oder Freigabepfad");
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

/// Quellenverweise entfernen (Copilot haengt sie gern an): "[1]", "[^2]", "[2][3]" auch vor "[prüfen]",
/// "[6](https://…)", hochgestellte Ziffern und "(Quelle: …)" am Ende. "[prüfen]" bleibt.
fn strip_citations(s: &str) -> String {
    let mut t = strip_inline_refs(s).trim_end().to_string();
    let mut tail = String::new();
    let lt = t.to_lowercase();
    if let Some(m) = ["[prüfen]", "[pruefen]"].iter().find(|m| lt.ends_with(**m)) {
        let cut = t.len() - m.len();
        tail = t[cut..].to_string();
        t.truncate(cut);
    }
    loop {
        let before = t.len();
        t = t.trim_end().trim_end_matches(['¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹', '⁰']).trim_end().to_string();
        if let Some(open) = t.rfind('[') {
            let inner = t[open + 1..].strip_suffix(']').map(|x| x.trim_start_matches('^')).unwrap_or("");
            if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()) {
                t.truncate(open);
            }
        }
        if t.ends_with(')') {
            if let Some(open) = t.rfind('(') {
                let l = t[open + 1..].to_lowercase();
                if l.starts_with("quelle:") || l.starts_with("quellen:") {
                    t.truncate(open);
                }
            }
        }
        if t.len() == before {
            break;
        }
    }
    let t = t.trim_end();
    if tail.is_empty() {
        t.to_string()
    } else {
        format!("{} {}", t, tail)
    }
}

/// "[1]", "[^4]", "[5][7]" und "[6](https://…)" ueberall entfernen (Fliesstext im Thema, Eintraege)
fn strip_inline_refs(s: &str) -> String {
    if !s.contains('[') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        let inner = rest[i + 1..].trim_start_matches('^');
        let d = inner.chars().take_while(|c| c.is_ascii_digit()).count();
        if d > 0 && d <= 2 && inner[d..].starts_with(']') {
            out.push_str(rest[..i].trim_end_matches(' '));
            let mut r = &inner[d + 1..];
            // als Link: "[6](https://…)"
            if let Some(link) = r.strip_prefix('(') {
                if let Some(close) = link.find(')') {
                    r = &link[close + 1..];
                }
            }
            rest = r;
            continue;
        }
        out.push_str(&rest[..i + 1]);
        rest = &rest[i + 1..];
    }
    out.push_str(rest);
    out
}

/// Ist das nur eine Tagesart ("Berufsschule", "Urlaub – ganzer Tag", "Feiertag (Tag der Arbeit)")?
/// Neben der Tagesart duerfen nur Fuellwoerter stehen: "Drucker in Betrieb genommen" oder
/// "Krankheitsvertretung im Service Desk" sind Eintraege.
fn kind_only(c: &str) -> Option<DayKind> {
    if entry_line(c).1.is_some() {
        return None;
    }
    // Zusatz in Klammern zaehlt nicht, Text dahinter schon: "Urlaub (halber Tag), vormittags Patchday
    // vorbereitet" ist ein Eintrag
    let (core, inner): (String, String) = match c.find('(') {
        Some(i) if i > 0 => {
            let (mut core, mut inner) = (String::new(), String::new());
            let mut depth = 0;
            for ch in c.chars() {
                match ch {
                    '(' => {
                        depth += 1;
                        inner.push(' ');
                    }
                    ')' if depth > 0 => depth -= 1,
                    _ if depth > 0 => inner.push(ch),
                    _ => core.push(ch),
                }
            }
            (core, inner)
        }
        _ => (c.to_string(), String::new()),
    };
    // Stunden: in der Klammer nur als Tagessumme ("Betrieb (7,75 h, ganztägig)"), sonst ist es ein Eintrag
    // ("Betrieb (Tickets 3 h, Rollout 4,75 h)")
    const SUM: [&str; 8] = ["h", "std", "stunde", "stunden", "summe", "gesamt", "insgesamt", "ca"];
    let day_sum = inner.split(|ch: char| !ch.is_alphanumeric()).filter(|w| !w.is_empty()).all(|w| {
        let w = w.to_lowercase();
        SUM.contains(&w.as_str()) || KIND_FILL.contains(&w.as_str()) || w.chars().all(|ch| ch.is_ascii_digit())
    });
    if more_hours(&core) || (more_hours(&inner) && !day_sum) {
        return None;
    }
    let words: Vec<String> = core.split(|ch: char| !ch.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect();
    if words.len() > 6 {
        return None;
    }
    let kind = words.iter().find_map(|w| word_kind(w))?;
    words.iter().all(|w| word_kind(w) == Some(kind) || KIND_FILL.contains(&w.as_str()) || w.chars().all(|ch| ch.is_ascii_digit())).then_some(kind)
}

/// Woerter, die neben einer Tagesart stehen duerfen ("Urlaub, ganztägig laut Outlook")
const KIND_FILL: &[&str] = &[
    "ganztägig", "ganztaegig", "ganzer", "ganzen", "ganze", "ganz", "tag", "tage", "halber", "halbtags", "gesetzlicher", "gesetzlich", "an", "der", "die", "in", "im",
    "am", "und", "lf", "lernfeld", "abwesend", "frei", "keine", "kein", "einträge", "eintraege", "eintrag", "präsenz", "praesenz", "online", "nur", "laut",
    "kalender", "outlook", "gemeldet", "geschrieben",
];

/// Zusatz zu einer Abwesenheit, der nur ein Name oder Vermerk ist ("Heiligabend", "1. Weihnachtstag",
/// "AU liegt vor", "Tag der Deutschen Einheit", "bereits eingetragen"). Alles andere kann eine Taetigkeit sein.
fn label_only(z: &str) -> bool {
    const LABEL: &[&str] = &[
        // "- 0 h | Betriebsruhe (ganztägiger Kalendereintrag)", "(laut Abwesenheitsnotiz)"
        "ganztägiger", "ganztägige", "ganztaegiger", "ganztaegige", "kalendereintrag", "abwesenheitsnotiz", "abwesenheit",
        "heiligabend", "weihnachten", "weihnachtstag", "weihnachtsfeiertag", "silvester", "neujahr", "neujahrstag", "brückentag", "brueckentag", "deutschen", "einheit",
        "arbeit", "ostern", "ostermontag", "karfreitag", "pfingsten", "pfingstmontag", "christi", "himmelfahrt", "fronleichnam", "allerheiligen", "reformationstag", "mariä",
        "mariae", "heilige", "heiligen", "drei", "könige", "koenige", "buß", "buss", "bettag", "weltkindertag", "frauentag", "internationaler", "erster", "zweiter", "des",
        "das", "au", "liegt", "vor", "arbeitsunfähigkeitsbescheinigung", "arbeitsunfaehigkeitsbescheinigung", "attest", "krankmeldung", "eingereicht", "abgegeben",
        "ärztlich", "aerztlich", "bescheinigt", "geschlossen", "betriebsruhe", "betriebsferien", "gleitzeit", "zeitausgleich", "überstundenabbau", "ueberstundenabbau",
        "beantragt", "genehmigt", "bereits", "schon", "eingetragen", "ausgelassen", "weggelassen", "erfasst", "siehe", "cockpit", "vorhanden", "ganztags",
        // "Feiertag (1. Mai)", "Urlaub (Heiliger Abend)", "Urlaub (Gleittag)", "Krank (Erkältung)", "Urlaub (lt. Outlook)"
        "januar", "februar", "märz", "maerz", "april", "mai", "juni", "juli", "august", "september", "oktober", "november", "dezember", "heiliger", "abend",
        "dreikönigstag", "dreikoenigstag", "stephanstag", "augsburger", "hohes", "friedensfest", "gleittag", "erkältung", "erkaeltung", "grippe", "lt",
    ];
    z.split(|ch: char| !ch.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .all(|w| LABEL.contains(&w.as_str()) || KIND_FILL.contains(&w.as_str()) || word_kind(&w).is_some() || w.chars().all(|ch| ch.is_ascii_digit()))
}

/// Steht in Klammern nur ein Vermerk oder die Tagessumme ("Feiertag (Heiligabend)", "Betrieb (ganztägig, 7,75 h)")?
/// "Feiertag (Notdienst Firewall)" oder "Urlaub (vormittags Backup-Job geprüft)" kann eine Taetigkeit sein.
fn paren_note(c: &str) -> bool {
    let mut depth = 0;
    let mut inner = String::new();
    for ch in c.chars() {
        match ch {
            '(' => {
                depth += 1;
                inner.push(' ');
            }
            ')' if depth > 0 => {
                depth -= 1;
                inner.push(' ');
            }
            _ if depth > 0 => inner.push(ch),
            _ => {}
        }
    }
    const NOTE: [&str; 34] = [
        "h", "std", "stunde", "stunden", "summe", "gesamt", "insgesamt", "ca", "bis", "ab", "seit", "datum", "den", "vom", "homeoffice", "home", "office", "mobil", "mobiles",
        "arbeiten", "remote", "raum", "büro", "buero", "soll", "sollzeit", "tagessoll", "tagessumme", "arbeitszeit", "vor", "ort", "standort", "präsenz", "praesenz",
    ];
    inner.split(|ch: char| !ch.is_alphanumeric()).filter(|w| !w.is_empty()).all(|w| {
        let w = w.to_lowercase();
        NOTE.contains(&w.as_str()) || WEEKDAYS.iter().any(|(l, s)| *l == w || *s == w) || label_only(&w)
    })
}

/// "0 h – Urlaub", "Tag der Arbeit – 0 h": nur 0 Stunden und eine Tagesart oder ein Vermerk
fn zero_label(t: &str) -> bool {
    let words: Vec<String> = t.split(|ch: char| !(ch.is_alphanumeric() || ch == ',')).map(|w| w.trim_matches(',').to_lowercase()).filter(|w| !w.is_empty()).collect();
    let zero = |w: &str| w.starts_with(|ch: char| ch.is_ascii_digit()) && crate::util::parse_hours(w.trim_end_matches('h')) == Some(0.0);
    let unit = |w: &str| H_UNITS.contains(&w);
    let has_zero = words.iter().enumerate().any(|(i, w)| zero(w) && (w.ends_with('h') || words.get(i + 1).map(|u| unit(u)).unwrap_or(false)));
    has_zero && words.iter().all(|w| zero(w) || unit(w) || label_only(w))
}

/// Teil vor dem ersten Trennzeichen (":", "–", " - ", "(", ",") und ob danach noch etwas kommt
fn cell_head(c: &str) -> (&str, bool) {
    let cut = [":", "–", "—", " - ", "(", ","].iter().filter_map(|x| c.find(x)).min();
    match cut {
        Some(i) => (&c[..i], !c[i..].trim_matches(is_sep).is_empty()),
        None => (c, false),
    }
}

/// Lange Zelle, die mit der Schule beginnt ("Berufsschule: LF3 Subnetting, LF4 Schutzbedarf").
/// Nur Schule: "Urlaub der Kollegin vertreten", "Realschule: Notebooks ausgerollt" oder
/// "Schule am Lindenweg: iPads eingerichtet" bleiben Eintraege.
fn school_head(c: &str) -> bool {
    let (head, more) = cell_head(c);
    more && kind_only(head) == Some(DayKind::Schule)
}

/// Rest einer Tageszeile: (Tagesart, Text fuer einen Eintrag, verworfener Schultext, verworfener Zusatz
/// zur Abwesenheit). Word-Tabellen bringen den ersten Eintrag in derselben Zeile mit
/// ("Montag | Konten angelegt | 2,5 h"), knappe Antworten auch.
fn split_head(rest: &str) -> (Option<DayKind>, String, Option<String>, Option<String>) {
    let table = rest.contains('|');
    // stehen in der Zeile Stunden, ist eine Zelle mit Text ein Eintrag. In Tabellen auch als blosse Zahl
    // ("Feiertag – Notdienst Server | 2")
    let plain = |x: &str| !x.is_empty() && x.chars().all(|ch| ch.is_ascii_digit() || matches!(ch, ',' | '.' | ':')) && crate::util::parse_hours(x).map(|v| v > 0.0).unwrap_or(false);
    let row_unit = rest.split('|').map(|x| trim_cell(lead_dates(x).1)).any(|x| entry_line(x).1.is_some());
    let row_hours = row_unit || (table && rest.split('|').map(|x| trim_cell(lead_dates(x).1)).any(plain));
    let cells: Vec<&str> = rest.split('|').map(|x| trim_cell(lead_dates(x).1).trim_end_matches('.')).filter(|x| !x.is_empty()).collect();
    let mut kind = None;
    let mut dropped = None;
    let mut extra = None;
    let mut keep = vec![];
    for cell in rest.split('|') {
        let c = trim_cell(lead_dates(cell).1).trim_end_matches('.');
        if c.is_empty() {
            continue;
        }
        // "Urlaub [prüfen]": Copilot ist bei der Tagesart unsicher. Sie gilt, ein Hinweis sagt es.
        let lc = c.to_lowercase();
        // "Betrieb (Windows-11-Rollout) [prüfen] | 7,75": mit Stunden in der Zeile bleibt eine Taetigkeit in der Klammer Eintrag
        let unsure = ["[prüfen]", "[pruefen]"].iter().find_map(|m| lc.strip_suffix(m)).map(str::trim_end);
        if let Some(k) = unsure.and_then(|r| kind_only(r).filter(|k| *k == DayKind::Schule || paren_note(r) || !row_hours)) {
            kind = kind.or(Some(k));
            extra = Some(c.to_string());
            continue;
        }
        // "Betrieb, ganztägig (7,75 h)": Stunden hinter der blossen Tagesart sind die Tagessumme
        // Stunden in der Klammer mit einer Taetigkeit ("Feiertag (Notdienst 2 h)") sind keine Tagessumme
        let day_sum = || match entry_line(c) {
            (t, Some(_)) => kind_only(&t).filter(|_| paren_note(&t)),
            _ => None,
        };
        // ein Klammerzusatz, der eine Taetigkeit sein kann, wird mit Stunden in der Zeile ein Eintrag
        // ("Betrieb (Windows-11-Rollout) | 7,75") und kommt bei Abwesenheit als Hinweis (siehe unten).
        // Steht die Taetigkeit in einer eigenen Zelle, ist die Zelle die Tagesart ("Betrieb (Homeoffice) | Tickets | 7,75").
        let other_text = cells.iter().any(|x| *x != c && x.chars().any(char::is_alphabetic));
        let plain_kind = kind_only(c).filter(|k| *k == DayKind::Schule || paren_note(c) || other_text || !(k.is_absence() || row_hours));
        if let Some(k) = plain_kind.or_else(day_sum) {
            kind = kind.or(Some(k));
            // Zusatz in Klammern, der eine Taetigkeit sein kann ("Betrieb (Vor-Ort-Einsatz: Router getauscht)"):
            // wie beim Zusatz mit Strich nur mit Hinweis weglassen. Schulthemen traegt man ohnehin selbst ein.
            if k != DayKind::Schule && !paren_note(c) {
                extra = Some(c.to_string());
            }
            continue;
        }
        // "Berufsschule / LF 9 Netzwerke"; mit Stunden in der Zeile ist "Berufsschule / nachmittags Betrieb: …" ein Eintrag
        let slash = cell_head(c).0.split(" / ").next().unwrap_or("");
        // in Tabellen ist eine blosse Zahl bei "Berufsschule / LF 4 Netzwerke | 8" das Tagessoll
        // ("Berufsschule / nachmittags Notebooks aufgesetzt | 3" ist ein Eintrag)
        let cw: Vec<String> = c.split(|ch: char| !ch.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect();
        let later = cw.iter().any(|w| w.starts_with("nachmittag") || w.starts_with("vormittag") || ["mittags", "abends", "danach", "anschließend", "anschliessend"].contains(&w.as_str()))
            || cw.windows(2).any(|w| w[0] == "ab" && w[1].starts_with(|ch: char| ch.is_ascii_digit()));
        let slash_school = (!row_hours || (!row_unit && !later && !c.to_lowercase().contains("betrieb"))) && slash.len() < c.len() && kind_only(slash) == Some(DayKind::Schule);
        if school_head(c) || slash_school {
            kind = kind.or(Some(DayKind::Schule));
            dropped = Some(c.to_string());
            continue;
        }
        // "0 h" am Urlaubstag ist kein Eintrag
        // ("0 Fehler im Backupbericht | 0,5" ist ein Eintrag)
        let zero = c.trim_end_matches(|ch: char| ch.is_alphabetic() || ch == '.' || ch == ' ').trim();
        let zero_unit = c[zero.len()..].trim().trim_end_matches('.').to_lowercase();
        let only_unit = zero_unit.is_empty() || H_UNITS.contains(&zero_unit.as_str()) || M_UNITS.contains(&zero_unit.as_str());
        if hours_with_unit(c).is_none() && crate::util::parse_hours(zero) == Some(0.0) && only_unit {
            continue;
        }
        // Abwesenheit mit Zusatz ("Urlaub – Heiligabend", "Feiertag: 1. Weihnachtstag", "Krank – AU liegt vor"):
        // ohne Stunden in der Zeile zaehlt nur die Tagesart. Ein Zusatz, der eine Taetigkeit sein kann
        // ("Krank – vormittags Server-Updates eingespielt"), kommt als Hinweis, damit nichts still verschwindet.
        let head = cell_head(c).0;
        let head = head.split(" / ").next().unwrap_or(head);
        let absence = kind_only(head).filter(|k| k.is_absence());
        // In Tabellen ist eine blosse Zahl neben einem reinen Vermerk das Tagessoll ("Krank – AU liegt vor | 7,75").
        if let Some(k) = absence {
            let z = c[head.len()..].trim_matches(|ch: char| is_sep(ch) || ch == '/' || ch == '.');
            let label = label_only(z);
            if !row_hours || (label && !row_unit && !z.to_lowercase().contains("halb")) {
                kind = kind.or(Some(k));
                if !label {
                    extra = Some(c.to_string());
                }
                continue;
            }
        }
        keep.push(c.to_string());
    }
    (kind, keep.join(" | "), dropped, extra)
}

/// Trennzeichen an den Raendern weg, eine schliessende Klammer nur, wenn sie offen bleibt:
/// "(Betrieb)" -> "Betrieb", aber "Konten angelegt (7,75 h)" bleibt.
fn trim_cell(c: &str) -> &str {
    let mut c = c.trim_start_matches(is_sep);
    loop {
        let t = c.trim_end_matches(|ch: char| is_sep(ch) && ch != ')' && ch != ']');
        let (open, close) = if t.ends_with(')') {
            ('(', ')')
        } else if t.ends_with(']') {
            ('[', ']')
        } else {
            return t;
        };
        if t.matches(open).count() >= t.matches(close).count() {
            return t;
        }
        c = &t[..t.len() - 1];
    }
}

/// Tabellen-Trennzeile oder Kopfzeile ("|---|---|", "Tag | Tätigkeit | Stunden")?
fn table_noise(c: &str) -> bool {
    if !c.contains('|') && !c.starts_with("---") {
        return false;
    }
    if c.chars().all(|ch| matches!(ch, '|' | '-' | ':' | ' ' | '–')) {
        return true;
    }
    let heads = ["tag", "wochentag", "datum", "tätigkeit", "taetigkeit", "tätigkeiten", "beschreibung", "stunden", "std", "std.", "dauer", "h", "tagesart", "art", "zeit"];
    c.split('|').map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty()).all(|x| heads.contains(&x.as_str()))
}

/// "bereits eingetragen", "schon eingetragen, ausgelassen": Platzhalter fuer einen ausgelassenen Tag
fn left_out(lt: &str) -> bool {
    const MARK: [&str; 5] = ["eingetragen", "ausgelassen", "weggelassen", "übersprungen", "cockpit"];
    const FILL: [&str; 13] = ["bereits", "schon", "siehe", "im", "und", "daher", "deshalb", "wie", "gewünscht", "gewuenscht", "vorhanden", "erfasst", "tag"];
    let words: Vec<&str> = lt.split(|ch: char| !ch.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    words.iter().any(|w| MARK.contains(w)) && words.iter().all(|w| MARK.contains(w) || FILL.contains(w) || word_kind(w).is_some() || *w == "0" || *w == "h")
}

/// Summen- oder Gesamtzeile ("Summe: 7,75 h", "= 7,75 h", "Gesamtstunden | 29,5")?
/// Nur wenn neben dem Summenwort nichts als Wochentag, Zahl oder Einheit steht.
/// `bare`: auch die blosse Zahl gilt ("Summe: 7,75"); nicht bei Zeilen mit eigenen Stunden
/// ("- 2 h | Gesamt: 12/15 Notebooks registriert" ist ein Eintrag).
fn sum_line(t: &str, bare: bool) -> bool {
    const SUM: [&str; 13] = [
        "summe", "gesamt", "insgesamt", "gesamtstunden", "gesamtzeit", "gesamtarbeitszeit", "gesamtsumme", "stundensumme", "tagessumme", "wochensumme", "zwischensumme", "tagesgesamt",
        "wochengesamt",
    ];
    const FILL: [&str; 20] = [
        "h", "std", "stunde", "stunden", "arbeitszeit", "tag", "tages", "woche", "kw", "der", "des", "am", "bis", "für", "fuer", "von", "soll", "sollzeit", "ist", "heute",
    ];
    if !t.is_empty() && !t.chars().any(char::is_alphanumeric) {
        return t.contains(['=', 'Σ', '∑']);
    }
    let words: Vec<String> = t.split(|ch: char| !ch.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect();
    // "Summe: 4 h (Sollzeit 6 h, Rest trägst du selbst ein)"
    let first = t.trim_start_matches(|ch: char| !ch.is_alphanumeric());
    let w0: String = first.chars().take_while(|ch| ch.is_alphanumeric()).collect();
    // nach dem Doppelpunkt eine Zahl mit Stundeneinheit, auch 0 h ("Summe: 0 h (Urlaub)"), oder die blosse Zahl
    // am Ende oder vor einer Klammer ("Summe: 7,75 (Soll erreicht)"): "Gesamt: 3 Drucker inventarisiert" ist ein Eintrag
    let hours_next = |r: &str| {
        let r = r.trim_start();
        let n = r.find(|ch: char| !(ch.is_ascii_digit() || matches!(ch, ',' | '.' | ':'))).unwrap_or(r.len());
        let after = r[n..].trim_start();
        let unit: String = after.chars().take_while(|ch| ch.is_alphabetic() || *ch == '.').collect();
        let unit = unit.to_lowercase();
        n > 0
            && (hours_with_unit(&format!("{}{}", &r[..n], unit)).is_some()
                || (crate::util::parse_hours(r[..n].trim_end_matches(['.', ':'])).is_some()
                    && (H_UNITS.contains(&unit.as_str()) || (bare && (after.is_empty() || after.starts_with(['(', '[', '–', '—', '-', '|', '/', ';']))))))
    };
    if SUM.contains(&w0.to_lowercase().as_str()) && first[w0.len()..].trim_start().strip_prefix(':').map(hours_next).unwrap_or(false) {
        return true;
    }
    words.iter().any(|w| SUM.contains(&w.as_str()))
        && words.iter().all(|w| SUM.contains(&w.as_str()) || FILL.contains(&w.as_str()) || WEEKDAYS.iter().any(|(l, s)| w == l || w == s) || w.chars().all(|ch| ch.is_ascii_digit()))
}

/// Steht im Text noch eine Stundenangabe ("Tickets 2 h, Rollout 3 h")? Minuten zaehlen nicht.
fn more_hours(t: &str) -> bool {
    // "0 h" ist keine Stundenangabe
    let num = |s: &str| s.starts_with(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.') && s.chars().any(|c| matches!(c, '1'..='9'));
    let unit = |s: &str| ["h", "std", "stunde", "stunden"].contains(&s.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().as_str());
    let w: Vec<&str> = t.split_whitespace().map(|x| x.trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';' | '–' | '-' | '|'))).collect();
    (0..w.len()).any(|i| {
        let a = w[i];
        (num(a) && w.get(i + 1).map(|n| unit(n)).unwrap_or(false)) || (a.len() > 1 && (a.ends_with('h') || a.ends_with('H')) && num(&a[..a.len() - 1]))
    })
}

/// Copilots Schlussfrage ("Möchtest du, dass ich …?") gehoert nicht ins Berichtsheft
fn closing_line(raw: &str) -> bool {
    if raw.starts_with([' ', '\t']) || strip_bullet(raw).is_some() {
        return false;
    }
    let lc = clean(raw).to_lowercase();
    // ganzes Wort: "Falls durch ein Update …" ist Thementext
    let starts = |k: &&str| lc.strip_prefix(*k).map(|r| !r.starts_with(char::is_alphanumeric)).unwrap_or(false);
    let words: Vec<&str> = lc.split(|ch: char| !ch.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // diese auch in Zitaten ("Möchten Sie Ihr altes Notebook behalten?"): nur kurz oder wenn Copilot von sich spricht
    let about_me = words.len() <= 4 || words.iter().any(|w| ["ich", "mir", "mich"].contains(w));
    ([
        "möchtest du", "willst du", "soll ich", "wenn du möchtest", "wenn du willst", "falls du", "sag bescheid", "sag mir bescheid", "gib mir bescheid", "ich kann dir",
        "ich kann auch", "ich kann gern", "brauchst du", "wenn du magst", "lass mich wissen", "lass es mich wissen",
    ]
    .iter()
    .any(starts)
        || (about_me && ["sag einfach bescheid", "sag mir einfach bescheid", "gib bescheid", "gib einfach bescheid", "gib mir einfach bescheid", "möchten sie", "kann ich dir", "hast du noch"].iter().any(starts)))
        // mit Stunden ist "Ich kann auch … – 4,75 h" ein Eintrag, aber keine Frage oder Angebot
        // ("Soll ich den Tag füllen? Das wären 7,75 h", "Ich kann dir den Tag auffüllen – dann wären es 7,75 h")
        && !(entry_line(&lc).1.is_some()
            && !lc.contains('?')
            && ["ich kann auch", "ich kann dir", "ich kann gern"].iter().any(starts)
            && !["möchtest", "willst", "soll ich", "wenn du", "falls du", "bescheid", "wäre", "würde"].iter().any(|k| lc.contains(k))
            && !offer_verb(&entry_line(&lc).0))
}

/// Endet der Satz mit einem Angebot ("… die Rufbereitschaft noch eintragen")?
fn offer_verb(t: &str) -> bool {
    const VERBS: [&str; 14] = [
        "eintragen", "nachtragen", "ergänzen", "ergaenzen", "hinzufügen", "hinzufuegen", "aufnehmen", "übernehmen", "uebernehmen", "buchen", "erfassen", "auffüllen",
        "auffuellen", "mitzählen",
    ];
    t.split(|ch: char| !ch.is_alphanumeric()).filter(|w| !w.is_empty()).last().map(|w| VERBS.contains(&w.to_lowercase().as_str())).unwrap_or(false)
}

/// Kopf des Themas ("THEMA:", "Thema der Woche: …", "Arbeitsvorgang (…)")?
fn is_topic_head(line: &str) -> bool {
    let lc = clean(line).to_lowercase();
    strip_bullet(line).is_none()
        && ["thema der woche", "thema", "arbeitsvorgang", "wöchentlicher arbeitsvorgang", "woechentlicher arbeitsvorgang"]
            .iter()
            .any(|k| lc.starts_with(*k) && lc[k.len()..].trim_start().starts_with([':', '(', '-', '–']) || lc == *k)
}

/// Markdown-Ueberschrift ("### Ausgangslage") ohne die Rauten; "#1 Prioritaet" bleibt
fn strip_heading(t: &str) -> &str {
    let r = t.trim_start_matches('#');
    if r.len() < t.len() && (r.starts_with(' ') || r.is_empty()) {
        r.trim_start()
    } else {
        t
    }
}

/// Die Zeilen bis zum naechsten Tag, zum Thema oder zu ENDE
fn day_rest<'a>(below: &[&'a str]) -> Vec<&'a str> {
    below.iter().copied().take_while(|l| weekday_head(l).is_none() && !is_topic_head(l) && clean(l).trim_end_matches(['.', ':', '!']) != "ENDE").collect()
}

/// Abschnittskopf im Thema: Some(true) bei "Durchführung" ("Durchführung: Text", "2. Durchführung",
/// "### Durchführung (Mo–Mi)", "Vorgehensweise"), Some(false) bei anderen ("Ergebnis: …"), sonst None
fn topic_section(l: &str) -> Option<bool> {
    let c = clean(l).to_lowercase();
    let c = strip_bullet(&c).unwrap_or(&c);
    let w: String = c.chars().take_while(|ch| ch.is_alphabetic()).collect();
    let rest = c[w.len()..].trim_start();
    if !(rest.is_empty() || rest.starts_with([':', '(', '-', '–', '—'])) {
        return None;
    }
    match w.as_str() {
        "durchführung" | "durchfuehrung" | "umsetzung" | "vorgehen" | "vorgehensweise" | "ablauf" => Some(true),
        "ausgangslage" | "ergebnis" | "ergebnisse" | "fazit" | "ausblick" | "reflexion" | "auftrag" | "ziel" | "zielsetzung" => Some(false),
        _ => None,
    }
}

/// Eine Eintragszeile fuer Tag `i` aufnehmen (gemeinsam fuer Aufzaehlungen und Tageszeilen).
fn take_entry(p: &mut Parsed, i: usize, item: &str, open_days: &mut Vec<&'static str>, no_hours: &mut Vec<String>) {
    let (text, hours) = entry_line(item);
    // "| Montag | 0,75 | Tickets bearbeitet | 7,75 |": blosse Zahlen vor und hinter dem Text, uebernommen ist die erste
    let cells: Vec<&str> = item.split('|').map(str::trim).filter(|x| !x.is_empty()).collect();
    let num = |x: &str| x.chars().all(|ch| ch.is_ascii_digit() || matches!(ch, ',' | '.' | ':')).then(|| crate::util::parse_hours(x)).flatten().filter(|v| *v > 0.0);
    let first_num = cells.iter().position(|x| num(x).is_some());
    let first_text = cells.iter().position(|x| x.chars().any(char::is_alphabetic));
    let mut nums: Vec<f64> = cells.iter().filter_map(|x| num(x)).collect();
    nums.dedup_by(|a, b| (*a - *b).abs() < 0.001);
    let more_numbers = item.contains('|')
        && !cells.iter().any(|x| hours_with_unit(x).is_some())
        && nums.len() > 1
        && matches!((first_num, first_text), (Some(n), Some(t)) if n < t);
    let t = strip_citations(text.trim().trim_matches(['"', '„', '“']).trim());
    let t = t.trim().to_string();
    let lt = t.to_lowercase();
    let day = p.days[i].get_or_insert_with(ImportDay::default);
    // Platzhalter bei freien Tagen
    if t.is_empty() || ["–", "-", "—", "keine einträge", "keine", "frei"].contains(&lt.as_str()) {
        return;
    }
    // "- 0 h | Urlaub", "- 0 h | Tag der Arbeit" am Abwesenheitstag: kein Eintrag, der Tag zaehlt seine Sollzeit
    if hours.unwrap_or(0.0) == 0.0 && day.kind.map(|k| k.is_absence()).unwrap_or(false) && zero_label(item) {
        return;
    }
    // nur die Tagesart ("Urlaub", "Berufsschule"), ohne Stunden auch laenger ("- Urlaubstag",
    // "- Berufsschule (ganztägig)", "- Feiertag (Tag der Arbeit)"); "- Lernfeld 4" bleibt Eintrag.
    // "- krankgemeldet (AU) [prüfen]": Copilot ist bei der Tagesart unsicher, sie gilt mit Hinweis
    let unsure = ["[prüfen]", "[pruefen]"].iter().find_map(|m| lt.strip_suffix(m)).map(str::trim_end);
    let kt = unsure.unwrap_or(&lt);
    // "- 1. Weihnachtstag", "- AU liegt vor" am Abwesenheitstag: nur ein Vermerk, der Tag zaehlt seine Sollzeit
    // ("- halber Tag" oder eine andere Tagesart bleibt Eintrag)
    let absent = day.kind.filter(|k| k.is_absence());
    if hours.is_none()
        && absent.is_some()
        && !lt.contains("halb")
        && label_only(&lt)
        && lt.split(|ch: char| !ch.is_alphanumeric()).all(|w| word_kind(w).map(|k| Some(k) == absent).unwrap_or(true))
    {
        return;
    }
    let kind_line = hours
        .is_none()
        .then(|| kind_only(kt))
        .flatten()
        .filter(|_| kt.split(|ch: char| !ch.is_alphanumeric()).any(|w| w != "lernfeld" && word_kind(w).is_some()))
        // "- Urlaub (vormittags Backup-Job geprüft)": ein Klammerzusatz, der eine Taetigkeit sein kann, bleibt Eintrag
        .filter(|k| *k == DayKind::Schule || paren_note(kt))
        // eine andere Tagesart aus der Tageszeile bleibt ("Montag | Betrieb" mit "- Berufsschule (ausgefallen)"),
        // ausser die Zeile nennt nur die Tagesart, die Tageszeile hatte das vorgegebene Betrieb und der Tag noch
        // keinen Eintrag ("- Urlaub (ganztägig)", "- Urlaubstag"); "- halber Tag Urlaub" bleibt Eintrag
        .filter(|k| {
            let whole = day.entries.is_empty() && !kt.contains("halb") && label_only(kt);
            day.kind.map(|d| d == *k || (d == DayKind::Betrieb && whole)).unwrap_or(true)
        });
    if let Some(k) = DayKind::from_str(&lt).filter(|k| k.label().to_lowercase() == lt || lt == "berufsschule").or(kind_line) {
        day.kind = Some(k);
        if unsure.is_some() {
            p.notes.push(format!("{}: Bei „{}“ war sich Copilot unsicher. Prüf die Tagesart.", DAY_NAMES[i], short(&t)));
        }
        return;
    }
    // "- 8 h | Berufsschule (Unterricht laut Stundenplan)" am Schultag, "- 8 h | Urlaub" am Urlaubstag: nur die
    // Tagesart mit ihrer Sollzeit, kein Eintrag ("- 3 h | Lernfeld 4" oder "- 2 h | Berufsschule: LF 3 Subnetting" bleiben)
    if hours.is_some() {
        if let Some(k) = day.kind.filter(|k| *k == DayKind::Schule || k.is_absence()) {
            let named = kt.split(|ch: char| !ch.is_alphanumeric()).any(|w| w != "lernfeld" && word_kind(w).is_some());
            if named && kind_only(kt) == Some(k) {
                p.notes.push(format!("{}: „{}“ nennt nur die Tagesart und ist nicht übernommen.", DAY_NAMES[i], short(&t)));
                return;
            }
        }
    }
    // "bereits eingetragen": Copilot hat einen schon gefuellten Tag ausgelassen. Stunden daran sind nur
    // Copilots Platzhalter ("- 7,75 h | bereits eingetragen"), dann mit Hinweis
    if left_out(&lt) {
        if let Some(h) = hours.filter(|h| *h > 0.0) {
            p.notes.push(format!("{}: „{}“ mit {} h ist nur ein Platzhalter von Copilot und nicht übernommen.", DAY_NAMES[i], short(&t), crate::util::fmt_h(h)));
        }
        return;
    }
    // "OFFEN" als Platzhalter, aber nicht "Offene Tickets abgearbeitet"
    if hours.is_none() && lt.strip_prefix("offen").map(|r| !r.starts_with(char::is_alphabetic)).unwrap_or(false) {
        open_days.push(DAY_NAMES[i]);
        return;
    }
    // Summenzeile: die Summe rechnet das Cockpit selbst
    if sum_line(&t, hours.is_none()) {
        p.notes.push(format!("{}: Summenzeile „{}“ nicht übernommen, die Summe rechnet das Cockpit selbst.", DAY_NAMES[i], short(&t)));
        return;
    }
    // dieselbe Taetigkeit mehrmals (Termin und Recap, Antwort doppelt eingefuegt): einmal uebernehmen und
    // zaehlen (die Vorschau zeigt "2× im Text"), ein "[prüfen]" der spaeteren Zeile bleibt erhalten
    let key = dup_key(&t);
    let h0 = hours.unwrap_or(0.0);
    if let Some(e) = p.days[i].as_mut().and_then(|d| d.entries.iter_mut().find(|e| dup_key(&e.0) == key && (e.1 - h0).abs() < 0.001)) {
        let el = e.0.to_lowercase();
        if unsure.is_some() && !el.ends_with("[prüfen]") && !el.ends_with("[pruefen]") {
            e.0.push_str(" [prüfen]");
        }
        match p.repeats.iter_mut().find(|r| r.day == i && r.key == key && (r.hours - h0).abs() < 0.001) {
            Some(r) => r.times += 1,
            None => p.repeats.push(Repeat { day: i, key, hours: h0, times: 2 }),
        }
        return;
    }
    // gleicher Text mit anderen Stunden: bleibt doppelt, ein Hinweis sagt es
    if let Some(other) = p.days[i].as_ref().and_then(|d| d.entries.iter().find(|e| dup_key(&e.0) == key)).map(|e| e.1) {
        let note = format!(
            "{}: „{}“ steht mehrmals da, mit {} h und {} h. Übernommen sind beide Zeilen, lösch die falsche.",
            DAY_NAMES[i],
            short(t.trim_end_matches("[prüfen]").trim_end_matches("[pruefen]").trim_end()),
            crate::util::fmt_h(other),
            crate::util::fmt_h(h0)
        );
        if !p.notes.contains(&note) {
            p.notes.push(note);
        }
    }
    if hours.is_none() {
        let range = item.split('|').map(str::trim).find(|c| hour_range(c)).map(|r| format!(" (Copilot nennt {})", r)).unwrap_or_default();
        no_hours.push(format!("{}: „{}“{}", DAY_NAMES[i], short(&t), range));
    } else if more_hours(&t) || more_numbers {
        p.notes.push(format!(
            "{}: In „{}“ steht noch eine Stundenangabe, übernommen sind {} h. Prüf, ob das stimmt.",
            DAY_NAMES[i],
            short(&t),
            crate::util::fmt_h(hours.unwrap_or(0.0))
        ));
    }
    if let Some(what) = sensitive(&t) {
        p.notes.push(format!("{} enthält vielleicht {}: „{}“. Gehört so nicht ins Berichtsheft.", DAY_NAMES[i], what, short(&t)));
    }
    if t.chars().count() > 200 {
        p.notes.push(format!("{}: Ein Eintrag ist sehr lang ({} Zeichen). Kürzer ist besser lesbar.", DAY_NAMES[i], t.chars().count()));
    }
    let day = p.days[i].get_or_insert_with(ImportDay::default);
    day.entries.push((t, hours.unwrap_or(0.0)));
}

/// Steht unter einer Tageszeile ein Block mit Eintraegen? (Stunden, "? h", OFFEN, [prüfen])
fn block_has_entries(below: &[&str]) -> bool {
    below.iter().map(|l| l.trim()).skip_while(|l| l.is_empty()).take_while(|l| !l.is_empty() && weekday_head(l).is_none()).any(entry_like)
}

/// Eintragszeile mit Stunden, "? h", OFFEN oder [prüfen]?
fn entry_like(l: &str) -> bool {
    let l = l.trim();
    let item = strip_bullet(l).unwrap_or(l);
    let lt = item.to_lowercase();
    entry_line(item).1.is_some()
        || item.starts_with('?')
        || lt.contains("[prüfen]")
        || lt.contains("[pruefen]")
        || lt.strip_prefix("offen").map(|r| !r.starts_with(char::is_alphabetic)).unwrap_or(false)
}

/// Stunden der Eintraege bis zum naechsten Tag (ohne Summenzeilen)
fn block_hours(below: &[&str]) -> f64 {
    day_rest(below)
        .iter()
        .filter_map(|l| {
            let l = l.trim();
            let (t, h) = entry_line(strip_bullet(l).unwrap_or(l));
            h.filter(|_| !sum_line(&t, false))
        })
        .sum()
}

/// Steht unter einer Tageszeile eine Aufzaehlung?
fn block_has_bullets(below: &[&str]) -> bool {
    below.iter().map(|l| l.trim()).skip_while(|l| l.is_empty()).take_while(|l| !l.is_empty() && weekday_head(l).is_none()).any(|l| strip_bullet(l).is_some())
}

/// Text lesen. Err = darin ist keine Woche zu erkennen.
pub fn parse(text: &str) -> Result<Parsed, String> {
    if prompt_only(text) {
        return Err(EXAMPLE_ERR.into());
    }
    let r = relevant_all(text);
    let mut p = parse_body(&r.body)?;
    if r.copies.len() > 1 {
        combine(&mut p, &r);
    }
    if r.copies.len() < 2 {
        p.notes.extend(r.cut_notes);
    }
    if let Some(n) = r.doubt_note {
        if !p.notes.iter().any(|x| x.contains("erfundenes Beispiel") || x.contains("wie ein Beispiel")) {
            p.notes.insert(0, n);
        }
    }
    Ok(p)
}

/// Die Woche steht mehrmals im Text. Verwendet wird eine Fassung (die letzte vollstaendige), nie eine
/// Vereinigung: eine umformulierte Korrektur kaeme sonst doppelt in die Woche. Gezaehlt wird, wie oft
/// jede uebernommene Zeile in allen Fassungen steht; Tage, die nur eine andere Fassung hat, nennt ein Hinweis.
fn combine(p: &mut Parsed, r: &Relevant) {
    let others: Vec<(usize, Parsed)> = r.copies.iter().enumerate().filter(|(k, _)| *k != r.used).filter_map(|(k, c)| parse_body(c).ok().map(|q| (k, q))).collect();
    let same = |q: &Parsed| q.days == p.days && q.topic_title == p.topic_title && q.topic_text == p.topic_text && q.week == p.week;
    p.copies = r.copies.len();
    p.copy_used = r.used + 1;
    p.copies_same = others.len() + 1 == r.copies.len() && others.iter().all(|(_, q)| same(q));
    p.copy_text = r.copies[r.used].trim().to_string();
    let mut reps = vec![];
    for (i, d) in p.days.iter().enumerate() {
        let Some(d) = d else { continue };
        for (t, h) in &d.entries {
            let n = p.times(i, t, *h) + others.iter().map(|(_, q)| q.times(i, t, *h)).sum::<usize>();
            let key = dup_key(t);
            if n > 1 && !reps.iter().any(|x: &Repeat| x.day == i && x.key == key && (x.hours - h).abs() < 0.001) {
                reps.push(Repeat { day: i, key, hours: *h, times: n });
            }
        }
    }
    p.repeats = reps;
    if !p.copies_same {
        // ein Tag mit Inhalt (Eintraege oder eine Tagesart ausser Betrieb)
        let has = |q: &Parsed, i: usize| q.days[i].as_ref().map(|d| !d.entries.is_empty() || d.kind.map(|k| k != DayKind::Betrieb).unwrap_or(false)).unwrap_or(false);
        for i in 0..5 {
            if has(p, i) {
                continue;
            }
            if let Some((k, _)) = others.iter().find(|(_, q)| has(q, i)) {
                p.notes.push(format!("{} steht nur in Antwort {} und ist nicht übernommen. Gehört er dazu, trag ihn selbst ein.", DAY_NAMES[i], k + 1));
            }
        }
    }
}

/// Eine Fassung der Woche lesen (ab der Kennzeile bzw. dem relevanten Teil)
fn parse_body(body: &str) -> Result<Parsed, String> {
    let mut p = Parsed::default();
    let mut kw_line: Option<(Option<i32>, u32)> = None;
    let mut kw_weak: Option<(Option<i32>, u32)> = None;
    let mut first_date: Option<(usize, NaiveDate)> = None;
    // Wochen der Tagesabsaetze unter "Durchführung" im Thema (nur Thema, die Tage sind schon eingetragen)
    let mut topic_dates: Vec<(i32, u32)> = vec![];
    // Tagesabsaetze mit Stunden, die im Thema bleiben
    let mut topic_days: Vec<usize> = vec![];
    let mut cur: Option<usize> = None;
    let mut weekend = false;
    let mut in_topic = false;
    let mut topic: Vec<String> = vec![];
    let mut no_hours = vec![];
    let mut open_days: Vec<&'static str> = vec![];
    // mitten im Thema weggelassene Rueckfragen (zeigt ein Hinweis)
    let mut dropped_topic: Vec<String> = vec![];
    // eine Rueckfrage hat Tag oder Thema beendet
    let mut after_question = false;
    let mut saw_end = false;
    // Titel vor dem letzten Thema-Kopf (falls der Kopf nur "Thema: X" unter einem Tag war)
    let mut title_before_head: Option<Option<String>> = None;
    // der letzte Thema-Kopf war leer oder "OFFEN"
    let mut last_head_empty = false;
    let has_marker = body.to_ascii_uppercase().contains(MARKER);
    let lines: Vec<&str> = body.lines().collect();
    for (li, raw) in lines.iter().copied().enumerate() {
        let c = clean(raw);
        let up = c.to_uppercase();
        // Ende nur bei "ENDE" (gross), nicht bei "Ende der Woche ..."
        if c.trim_end_matches(['.', ':', '!']) == "ENDE" || c.starts_with("ENDE ") || up.starts_with(&format!("{} ENDE", MARKER)) {
            saw_end = true;
            break;
        }
        if table_noise(&c) {
            continue;
        }
        let before_days = p.day_count() == 0 && !in_topic;
        if up.starts_with(MARKER) || (before_days && (up.starts_with("KW") || up.starts_with("KALENDERWOCHE"))) {
            if kw_line.is_none() {
                kw_line = kw_in(&c);
            }
            p.kw = p.kw.or(kw_in(&c).map(|k| k.1));
            continue;
        }
        if before_days && weekday_head(raw).is_none() {
            // Einleitung oder Ueberschrift ("Hier ist dein Bericht für KW 49:", "## Berichtsheft KW 49", "… für KW 49."),
            // aber kein Satz ("Die Lieferung ist für KW 51 angekündigt.") und kein Thema ("Thema der Woche: Rollout
            // (Start KW 2)"). Gegen die Datumsangaben zaehlt sie nur am Ende oder mit Jahr ("Wie in KW 52 besprochen,
            // hier deine Woche:" nennt eine andere Woche), sonst nur, wenn kein Datum die Woche nennt.
            let h = c.trim_end_matches('*').trim_end();
            let hl = h.to_lowercase();
            let topic_line = ["thema", "arbeitsvorgang", "wöchentlicher", "woechentlicher"].iter().any(|k| hl.starts_with(k));
            if (!h.ends_with(['.', '!', '?']) || kw_last(h)) && !topic_line {
                p.kw = p.kw.or(kw_in(&c).map(|k| k.1));
            }
            if (kw_last(h) || kw_in(&c).map(|k| k.0.is_some()).unwrap_or(false)) && !topic_line {
                if kw_line.is_none() {
                    kw_line = kw_in(&c);
                }
            } else if kw_weak.is_none() {
                kw_weak = kw_in(&c);
            }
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
            // "THEMA: OFFEN" oder leeres "THEMA:" heisst: kein Thema gefunden
            let placeholder = title.is_empty() || ["offen", "?", "-", "–", "keins", "keines"].contains(&title.to_lowercase().as_str());
            // der vorige Kopf blieb ohne Text: war er nur "Thema: X" unter einem Schultag, gilt er nicht
            if in_topic && topic.is_empty() {
                if let Some(prev) = title_before_head.take() {
                    p.topic_title = prev;
                }
            }
            // direkt unter einem Schultag kann "Thema: X" das Schulthema sein (das grosse "THEMA:" aus dem Prompt nie)
            let school_day = cur.filter(|i| p.days[*i].as_ref().map(|d| d.kind == Some(DayKind::Schule)).unwrap_or(false));
            let under_school = school_day.is_some() && *k == "thema" && !c.starts_with("THEMA");
            if let (true, Some(i)) = (under_school, school_day) {
                // folgt kein Text, sondern ein Tag, Eintraege oder das Ende: es ist das Schulthema
                let next = lines[li + 1..].iter().map(|l| l.trim()).find(|l| !l.is_empty());
                let school = next
                    .map(|l| {
                        let lc = clean(l).to_lowercase();
                        weekday_head(l).is_some() || entry_line(strip_bullet(l).unwrap_or(l)).1.is_some() || lc.starts_with("thema") || lc.starts_with("arbeitsvorgang") || clean(l).trim_end_matches(['.', ':', '!']) == "ENDE"
                    })
                    .unwrap_or(true);
                if school {
                    if !placeholder {
                        p.notes.push(format!("{}: „{}“ ist das Schulthema und kommt nicht ins Thema der Woche. Schulthemen trägst du selbst ein.", DAY_NAMES[i], short(title)));
                    }
                    continue;
                }
            }
            title_before_head = under_school.then(|| p.topic_title.clone());
            if !placeholder {
                p.topic_title = Some(title.to_string());
            }
            last_head_empty = placeholder;
            in_topic = true;
            cur = None;
            continue;
        }
        if closing_line(raw) {
            // Mitten im Tag oder Thema ("Ich kann dir für Mittwoch nur die Termine nennen:" mit Eintraegen darunter,
            // "Falls du lieber ein anderes Thema willst, sag Bescheid." unter THEMA:) faellt nur diese Zeile weg.
            // Erst am Schluss beendet sie Tag oder Thema; Copilots Vorschlagsliste darunter gehoert nicht dazu.
            let below = &lines[li + 1..];
            // mitten in einer Aufzaehlung im Thema zaehlen auch die Punkte darunter, ausser die Bemerkung leitet sie ein ("Zum Beispiel:")
            let list = in_topic && !c.ends_with(':') && topic.iter().rev().find(|l| !l.trim().is_empty()).map(|l| strip_bullet(l).is_some()).unwrap_or(false);
            // weiter geht die Aufzaehlung nur nach einem Satz ("Falls du …, sag Bescheid."), nicht nach einer Frage oder
            // Einleitung ("Soll ich noch ein Ergebnis formulieren? Möglich wäre" mit Copilots Vorschlaegen darunter)
            let list_goes_on = list && c.trim_end().ends_with(['.', '!']) && !c.contains('?');
            let rest: Vec<String> = if in_topic {
                below
                    .iter()
                    .map(|l| clean(l))
                    .filter(|l| !l.is_empty())
                    .take_while(|l| weekday_head(l).is_none() && l.trim_end_matches(['.', ':', '!']) != "ENDE")
                    .filter(|l| (list || strip_bullet(l).is_none()) && !closing_line(l))
                    .collect()
            } else {
                vec![]
            };
            let inside = if in_topic {
                // nach dem Ergebnis ist das Thema fertig ("Soll ich den Text kürzen? Hier eine kürzere Fassung:")
                let done = topic.iter().any(|l| clean(l).to_lowercase().strip_prefix("ergebnis").map(|r| r.trim().is_empty() || r.trim_start().starts_with(':')).unwrap_or(false));
                // weiter geht das Thema mit einem Abschnitt darunter ("Ausgangslage: …"), mitten in einer Aufzaehlung mit
                // weiteren Punkten, oder unter einem Titel noch ohne Text mit einem Absatz, der nicht Copilot spricht
                // ("Wenn du mir sagst, …" gehoert nicht dazu)
                let to_user = |l: &str| l.split(|ch: char| !ch.is_alphanumeric()).any(|w| ["du", "dir", "dich", "dein", "deine", "deinen", "deinem", "deiner"].contains(&w.to_lowercase().as_str()));
                !done
                    && ((list_goes_on && rest.iter().any(|l| strip_bullet(l).is_some()))
                        || rest.iter().any(|l| topic_section(l).is_some())
                        || (topic.is_empty() && !last_head_empty && rest.first().map(|l| !to_user(l)).unwrap_or(false)))
            } else {
                // direkt unter der Tageszeile zaehlt auch eine Aufzaehlung ohne Stunden; nach den Eintraegen
                // ist sie Copilots Angebot ("Wenn du möchtest, kann ich noch:")
                let fresh = lines[..li].iter().rev().find(|l| !l.trim().is_empty()).map(|l| weekday_head(l).is_some()).unwrap_or(false);
                // "Ich kann dir für den Nachmittag nur die Termine nennen:" leitet Termine des Tages ein
                let info = lc.starts_with("ich kann dir") && lc.contains(" nur ") && !lc.contains('?') && !["möchtest", "willst", "soll ich", "wenn du", "falls du"].iter().any(|k| lc.contains(k));
                // Eintraege mit Stunden bis zum naechsten Tag, auch nach weiteren Saetzen von Copilot, aber nicht nach
                // Copilots Vorschlag ("Zum Beispiel könnte ich … ausführlicher beschreiben:" mit einer zweiten Fassung)
                let tail = day_rest(below);
                let offer = |l: &str| {
                    let l = clean(l).to_lowercase();
                    ["zum beispiel", "beispielsweise", "könnte", "alternativ", "fassung", "variante", "beleg"].iter().any(|k| l.contains(k))
                };
                let later = tail.iter().position(|l| entry_like(l)).map(|n| !tail[..n].iter().any(|l| offer(l))).unwrap_or(false);
                cur.is_some() && (later || ((fresh || info) && block_has_bullets(below)))
            };
            if inside {
                if in_topic {
                    if !topic.is_empty() {
                        dropped_topic.push(format!("„{}“", short(&c)));
                    }
                } else if let Some(i) = cur.filter(|i| p.days[*i].as_ref().map(|d| !d.entries.is_empty()).unwrap_or(false)) {
                    p.notes.push(format!("{}: Copilots Bemerkung „{}“ ist weggelassen, die Zeilen darunter sind übernommen. Prüf sie.", DAY_NAMES[i], short(&c)));
                }
                continue;
            }
            after_question = true;
            // stehen bis zum naechsten Tag noch Eintragszeilen, die nicht uebernommen werden: sichtbar machen
            if let Some(i) = cur {
                let left: Vec<&str> = day_rest(below).into_iter().filter(|l| entry_like(l)).collect();
                if let Some(r) = left.first() {
                    let more = if left.len() > 1 { format!(" und {} weitere Zeilen", left.len() - 1) } else { String::new() };
                    p.notes.push(format!(
                        "{}: Der Tag endet bei Copilots Bemerkung „{}“. Danach nicht übernommen: „{}“{}. Gehört das zum Tag, trag es selbst ein.",
                        DAY_NAMES[i],
                        short(&c),
                        short(&clean(r)),
                        more
                    ));
                } else if !in_topic && more_hours(&c) {
                    // "Soll ich den Rest mit Doku füllen? Das wären 3,75 h": Copilots Angebot, sichtbar statt still
                    p.notes.push(format!("{}: Copilots Bemerkung „{}“ nennt Stunden. Sie ist nicht übernommen. Gehört das zum Tag, trag es selbst ein.", DAY_NAMES[i], short(&c)));
                }
            }
            // steht darunter noch Text, der nicht ins Thema kommt: sichtbar machen
            if let Some(r) = rest.first() {
                let more = if rest.len() > 1 { format!(" und {} weitere Zeilen", rest.len() - 1) } else { String::new() };
                p.notes.push(format!(
                    "Das Thema endet bei Copilots Bemerkung „{}“. Danach nicht übernommen: „{}“{}. Gehört das zum Thema, ergänz es selbst.",
                    short(&c),
                    short(r),
                    more
                ));
            }
            if in_topic && topic.is_empty() {
                if let Some(prev) = title_before_head.take() {
                    p.topic_title = prev;
                }
            }
            in_topic = false;
            cur = None;
            continue;
        }
        if in_topic {
            // eine Tageszeile fuer einen noch nicht gelesenen Tag beendet das Thema. Absaetze wie
            // "Dienstag, 01.12.: Image verteilt." im Thementext gehoeren aber dazu, auch wenn Copilot
            // den Tag ausgelassen hat.
            let day_line = weekday_head(raw)
                .map(|(i, r)| {
                    if !p.days.get(i).map(|d| d.is_none()).unwrap_or(false) {
                        return false;
                    }
                    if r.contains('|') {
                        return true;
                    }
                    let (date, after) = lead_dates(&r);
                    let after = trim_cell(after.trim_matches('*'));
                    // Stunden im Kopf als Tagessumme: "**Montag (7,75 h)**", "Montag – Betrieb (7,75 h)"
                    let sum = match entry_line(after) {
                        (t, Some(_)) => Some(t),
                        _ => None,
                    };
                    // "Montag – Betrieb", "Dienstag, den 01.12.2026 – Berufsschule". Ohne Datum nur als
                    // Kopf: "Dienstag: Berufsschule." als Satz im Thementext gehoert zum Thema.
                    // "Freitag, 4. Dezember – Urlaub." als Satz im Abschnitt "Durchführung" bleibt Thema (siehe in_steps),
                    // ausser darunter folgt noch eine Tageszeile wie "Mittwoch, 2. Dezember – Betrieb"
                    let ends = |t: &str| t.ends_with(['.', '!', ';']);
                    let more_days = lines[li + 1..].iter().take_while(|l| clean(l).trim_end_matches(['.', ':', '!']) != "ENDE").find_map(|l| match weekday_head(l) {
                        Some((_, r)) => {
                            let a = trim_cell(lead_dates(&r).1.trim_matches('*'));
                            (r.contains('|') || (kind_only(a).is_some() && !ends(a))).then_some(true)
                        }
                        _ => (topic_section(l) == Some(false)).then_some(false),
                    });
                    let sentence = ends(after) && topic.iter().rev().find_map(|l| topic_section(l)) == Some(true) && more_days != Some(true);
                    if (kind_only(after).is_some() || sum.as_deref().map(|t| kind_only(t).is_some()).unwrap_or(false)) && (date.is_some() || !after.ends_with(['.', '!', ';'])) && !sentence {
                        return true;
                    }
                    // "**Montag (Datum: 30.11.2026)**" oder "**Montag (7,75 h)**": nur Datum oder Tagessumme im Kopf
                    let tail = date.is_none().then(|| tail_date(&r)).flatten();
                    let (date, after) = if tail.is_some() || sum.as_deref() == Some("") { (date.or(tail), "") } else { (date, after) };
                    let below = &lines[li + 1..];
                    // Im Abschnitt "Durchführung" mit "Ergebnis" darunter bleiben Tagesabsaetze im Thema, auch wenn noch
                    // kein Tag gelesen ist (alle Tage schon eingetragen, Copilot liefert nur das Thema). Kommt vorher eine
                    // Tageszeile wie "Mittwoch – Berufsschule" oder "Mittwoch" mit "Berufsschule" darunter, ist die Liste die Woche selbst.
                    let in_steps = topic.iter().rev().find_map(|l| topic_section(l)).unwrap_or(false)
                        && below
                            .iter()
                            .take_while(|l| clean(l).trim_end_matches(['.', ':', '!']) != "ENDE")
                            .scan(true, |head, l| {
                                let under_head = *head;
                                if !l.trim().is_empty() {
                                    *head = weekday_head(l).is_some();
                                }
                                Some((under_head, l))
                            })
                            .find_map(|(under_head, l)| match weekday_head(l) {
                                Some((_, r)) if r.contains('|') || kind_only(trim_cell(lead_dates(&r).1.trim_matches('*'))).is_some() => Some(false),
                                None if under_head && kind_only(trim_cell(clean(l).trim_matches('*'))).is_some() => Some(false),
                                _ => (topic_section(l) == Some(false)).then_some(true),
                            })
                            .unwrap_or(false);
                    if date.is_none() {
                        // Thema oben, noch kein Tag gelesen: "**Montag**" mit Stunden darunter
                        // (kommt derselbe Tag spaeter noch einmal, ist es ein Absatz im Thema)
                        return p.day_count() == 0 && !in_steps && after.is_empty() && block_has_entries(below) && !below.iter().any(|l| weekday_head(l).map(|(j, _)| j == i).unwrap_or(false));
                    }
                    // "Thema: X" unter einem Schultag, noch ohne Text
                    if topic.is_empty() && title_before_head.is_some() {
                        return true;
                    }
                    // Thema oben, noch kein Tag gelesen: "Montag, 30.11.2026" mit Aufzaehlung darunter
                    // (kommt derselbe Tag spaeter noch einmal, ist es ein Absatz im Thema)
                    if p.day_count() == 0 && !in_steps && after.is_empty() && block_has_bullets(below) && !below.iter().any(|l| weekday_head(l).map(|(j, _)| j == i).unwrap_or(false)) {
                        return true;
                    }
                    // Thema nach den Tagen: nach "Durchführung" (auch "### Durchführung") oder einem Absatz mit Tag oder
                    // Datum ("Am Montag (30.11.) habe ich …") geht es mit Tagesabsaetzen weiter. Steht das Thema oben,
                    // kommen nach "Meine Tätigkeiten:" die Tage selbst.
                    let in_list = in_steps
                        || p.day_count() > 0
                        && topic
                            .iter()
                            .rev()
                            .map(|l| l.trim())
                            .find(|l| !l.is_empty())
                            .map(|l| {
                                let head = clean(l).to_lowercase();
                                let head = head.trim_end_matches(':').trim();
                                l.ends_with(':')
                                    || ["durchführung", "durchfuehrung", "umsetzung", "vorgehen", "ablauf"].contains(&head)
                                    || weekday_head(l).is_some()
                                    || l.split_whitespace().any(|w| date_token(w).is_some())
                            })
                            .unwrap_or(false);
                    // Eintrag in der Zeile, oder darunter ein Block mit Stunden oder Platzhaltern
                    (!in_list && entry_line(after).1.is_some()) || block_has_entries(below)
                })
                .unwrap_or(false);
            if day_line {
                in_topic = false;
                // "Thema: X" stand ohne Text unter einem Tag: kein Thema der Woche
                if topic.is_empty() {
                    if let Some(prev) = title_before_head.take() {
                        p.topic_title = prev;
                    }
                }
            } else {
                let t = raw.trim_end();
                // Belege und Fragen nach dem Thema gehoeren nicht mehr dazu
                if !raw.starts_with([' ', '\t']) && (lc.starts_with("belege") || lc.starts_with("offene fragen") || lc.starts_with("quellen")) {
                    saw_end = true;
                    break;
                }
                if p.topic_title.is_none() && topic.is_empty() {
                    if let Some(r) = clean(t).strip_prefix("Titel:") {
                        p.topic_title = Some(r.trim().to_string());
                        continue;
                    }
                }
                if t.trim().is_empty() && topic.is_empty() {
                    continue;
                }
                // "THEMA:" allein, der Titel in der Zeile darunter, danach ein Abschnitt ("Ausgangslage: …")
                if p.topic_title.is_none() && topic.is_empty() && last_head_empty && strip_bullet(raw).is_none() {
                    let c2 = clean(t);
                    let next = lines[li + 1..].iter().map(|l| l.trim()).find(|l| !l.is_empty());
                    if c2.chars().count() <= 120 && !c2.ends_with(['.', '!', '?', ':']) && topic_section(&c2).is_none() && next.map(|l| topic_section(l).is_some()).unwrap_or(false) {
                        p.topic_title = Some(c2);
                        last_head_empty = false;
                        continue;
                    }
                }
                // nur Tagesabsaetze unter "Durchführung", kein Datum aus Ausgangslage oder Ausblick
                if let Some((i, r)) = weekday_head(raw).filter(|_| topic.iter().rev().find_map(|l| topic_section(l)) == Some(true)) {
                    if let Some(d) = head_date(&r, kw_line.and_then(|k| k.0)) {
                        topic_dates.push(iso_week_of(d - chrono::Duration::days(i as i64)));
                    }
                }
                // Tagesabsatz mit Stunden im Thema, noch kein Tag gelesen: bleibt Thementext, ein Hinweis sagt es
                if let Some((i, _)) = weekday_head(raw).filter(|(i, _)| *i < 5 && p.day_count() == 0 && block_has_entries(&lines[li + 1..])) {
                    if !topic_days.contains(&i) {
                        topic_days.push(i);
                    }
                }
                topic.push(strip_inline_refs(&strip_emphasis(&strip_heading(t.trim_start_matches('>').trim_start_matches(' ')).replace("**", ""))));
                continue;
            }
        }
        if let Some((i, rest)) = weekday_head(raw) {
            weekend = i >= 5;
            cur = if weekend { None } else { Some(i) };
            // nach einer Rueckfrage derselbe Tag noch einmal: Copilots zweite Fassung ("Falls du länger da warst, wäre der Tag so:")
            if let Some(i) = cur.filter(|i| after_question && p.days[*i].as_ref().map(|d| !d.entries.is_empty()).unwrap_or(false)) {
                p.notes.push(format!("{} steht nach Copilots Rückfrage noch einmal („{}“). Die Einträge darunter sind dazugekommen, prüf, ob sie doppelt sind.", DAY_NAMES[i], short(&c)));
            }
            if let Some(i) = cur {
                let (mut kind, mut content, dropped, mut extra) = split_head(&rest);
                // "Montag | Betrieb (Spätdienst, 7,75 h)" mit Eintraegen darunter, die zusammen 7,75 h ergeben:
                // die Stunden im Kopf sind die Tagessumme ("Betrieb (Schulung, 2 h)" mit 5,75 h darunter bleibt Eintrag)
                if kind.is_none() && extra.is_none() {
                    if let (t, Some(h)) = entry_line(&content) {
                        let below = block_hours(&lines[li + 1..]);
                        if let Some(k) = kind_only(&t).filter(|_| below > 0.0 && (below - h).abs() < 0.01) {
                            kind = Some(k);
                            extra = Some(std::mem::take(&mut content));
                        }
                    }
                }
                let day = p.days[i].get_or_insert_with(ImportDay::default);
                if let Some(k) = kind {
                    day.kind = Some(k);
                }
                if let Some(d) = dropped {
                    p.notes.push(format!("{} ist ein Schultag. „{}“ übernimmt der Import nicht, deine Schulthemen trägst du selbst ein.", DAY_NAMES[i], short(&d)));
                }
                if let Some(z) = extra {
                    let lz = z.to_lowercase();
                    if lz.ends_with("[prüfen]") || lz.ends_with("[pruefen]") {
                        p.notes.push(format!("{}: Bei „{}“ war sich Copilot unsicher. Prüf die Tagesart.", DAY_NAMES[i], short(&z)));
                    } else {
                        p.notes.push(format!("{}: Aus „{}“ ist nur die Tagesart übernommen. Steht darin eine Tätigkeit, trag sie selbst ein.", DAY_NAMES[i], short(&z)));
                    }
                }
                if first_date.is_none() {
                    let y = kw_line.and_then(|k| k.0);
                    if let Some(d) = head_date(&rest, y) {
                        first_date = Some((i, d));
                    }
                }
                if content.chars().any(char::is_alphabetic) {
                    if rest.contains('|') || entry_line(&content).1.is_some() {
                        take_entry(&mut p, i, &content, &mut open_days, &mut no_hours);
                    } else if kind.is_none() {
                        p.notes.push(format!("Text in der Zeile „{}“ nicht übernommen: „{}“", DAY_NAMES[i], short(&content)));
                    }
                }
            } else if weekend && rest.contains('|') && split_head(&rest).1.chars().any(char::is_alphabetic) {
                p.notes.push(format!("Einträge am Wochenende werden nicht übernommen: „{}“", short(&c)));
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
        take_entry(&mut p, i, item, &mut open_days, &mut no_hours);
    }
    // Thema: Leerzeilen am Ende weg, Absaetze behalten
    while topic.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        topic.pop();
    }
    if topic.len() == 1 && ["offen", "?", "-", "–"].contains(&topic[0].trim().to_lowercase().as_str()) {
        topic.clear();
    }
    // "THEMA:" oder "THEMA: OFFEN" ohne Text darunter: kein Thema der Woche
    if topic.is_empty() && last_head_empty {
        p.topic_title = None;
    }
    if !topic.is_empty() {
        p.topic_text = Some(topic.join("\n"));
        if let Some(what) = sensitive(&topic.join(" ")) {
            p.notes.push(format!("Das Thema der Woche enthält vielleicht {}. Gehört so nicht ins Berichtsheft.", what));
        }
    }
    // auch wenn danach noch Tage kommen ("Mittwoch | Schule"): genannt werden die Tage ohne eigene Zeile
    topic_days.retain(|i| p.days[*i].is_none());
    if !topic_days.is_empty() {
        p.notes.push(format!(
            "Im Thema stehen Tagesabsätze mit Stunden ({}). Sie sind nur als Thementext übernommen, nicht in die Tage. Fehlen sie dort, trag sie selbst ein.",
            topic_days.iter().map(|i| DAY_NAMES[*i]).collect::<Vec<_>>().join(", ")
        ));
    }
    if !dropped_topic.is_empty() {
        p.notes.push(format!(
            "Im Thema nicht übernommen, weil es nach einer Rückfrage von Copilot aussieht: {}. Gehört es zum Thema, ergänz es selbst.",
            dropped_topic.join(", ")
        ));
    }
    // Plan B: Copilot sieht keine Daten und bittet um Stichpunkte ("RÜCKFRAGE" laut Prompt, sonst an der
    // Bitte erkannt). Seine Tagesliste und Beispielzeile ("Mo: 3 h Notebooks …") sind keine Woche.
    // Eine echte Woche hat Stunden an mehr als einem Tag. Vor "keine Woche", damit die Meldung passt.
    // Plan B ohne Kennzeile: Bittet Copilot um Stichpunkte, statt zu antworten? Laut Prompt beginnt das mit
    // "RÜCKFRAGE" und hat kein Beispiel. Haelt sich Copilot nicht daran, ist es am Text nicht immer sicher zu
    // erkennen. Deshalb weist Eindeutiges ab: "RÜCKFRAGE"; nichts lesbar und eine Bitte; eine Bitte vor dem Tag,
    // ohne dass Copilot etwas gelesen hat; "Zum Beispiel so:" mit Bitte; eine Einleitung wie "…, dann schreibe ich
    // ihn so:" mit Bitte davor oder, wenn nichts gelesen ist, irgendwo. Zweifelhaftes uebernimmt mit Hinweis:
    // nichts lesbar ohne Bitte; "So könnte dein Dienstag aussehen:" oder "Ich sehe deinen Kalender nicht" mit
    // Bitte, wenn die Quellen-Zeile nichts Gelesenes nennt oder die Belege leer sind; "Zum Beispiel so:" auch ohne
    // Bitte; leere Belege; eine Bitte bei einem Ergebnis
    // ("Hier ist dein Dienstag. Wenn du mir sagst, was du gemacht hast, …"); eine ganze Woche, die sonst
    // abgewiesen wuerde. Fragen in der Pruefliste und Saetze nach der Antwort allein machen eine echte Antwort
    // weder zur Rueckfrage noch zweifelhaft.
    let low = |l: &str| clean(strip_bullet(l).unwrap_or(l)).to_lowercase();
    let is_check = |c: &str| ["quelle", "belege", "vorgang", "offene fragen"].iter().any(|k| c.starts_with(k));
    let formal = lines.iter().any(|l| (weekday_head(l).is_some() && l.contains('|')) || topic_line(l));
    // erster Tag: mit Zeilen im Format nur eine solche ("Dienstag habe ich nichts gefunden." ist kein Tag),
    // sonst Mo–Fr ("So könnte …" ist kein Sonntag)
    let first_day = lines.iter().position(|l| weekday_head(l).is_some_and(|(d, _)| l.contains('|') || (!formal && d < 5)) || topic_line(l)).unwrap_or(lines.len());
    let pre: Vec<String> = lines[..first_day].iter().map(|l| low(l)).collect();
    let pre_all = pre.join("\n");
    let check_at = pre.iter().position(|c| is_check(c)).unwrap_or(pre.len());
    let before_check = pre[..check_at].join("\n");
    let sources: Vec<&String> = pre.iter().filter(|c| c.starts_with("quelle")).collect();
    // Belege aus den eigenen Stichpunkten ("Belege: deine Stichpunkte"), keine Bitte darum
    let own_proof = pre.iter().any(|c| {
        c.starts_with("belege") && ["stichpunkt", "notiz", "angaben"].iter().any(|k| c.contains(k)) && !asks_for_notes(c) && !words_of(c).iter().any(|x| ["bitte", "schick", "gib", "nenn", "brauche"].contains(x))
    });
    // Quellen-Zeile nennt etwas Gelesenes
    let quellen_read = sources.iter().any(|c| source_line(c).0) || own_proof;
    let no_access = says_no_access(&before_check);
    // Copilot konnte nichts lesen: laut Quellen-Zeile, oder ohne sie ein Satz wie "Ich sehe deinen Kalender nicht",
    // wenn sonst nichts Gelesenes genannt ist
    let read_pos = quellen_read || read_something(&pre_all) || reads_a_source(&pre_all);
    let nothing_read = if sources.is_empty() { no_access && !read_pos } else { !own_proof && sources.iter().all(|c| reads_nothing(c)) };
    let all = lines.join("\n").to_lowercase();
    // Absatz direkt vor dem ersten Tag: leitet er ein erdachtes Beispiel ein? Fragt er?
    let para: Vec<&String> = pre.iter().rev().skip_while(|c| c.trim().is_empty()).take_while(|c| !c.trim().is_empty()).collect();
    let hypo = formal && para.first().is_some_and(|c| hypothetical_intro(c));
    let para_q = para.iter().any(|c| !is_check(c) && c.contains('?'));
    // ohne Zeile im Format (Copilot schreibt "Dienstag: 3 h …"): auch die Bitte wie in 2.1.1, irgendwo im Text
    let old_ask = !formal && all.contains("stichpunkt") && ["schick mir", "schreib mir", "gib mir", "nenn mir", "teil mir", "sobald ich", "sobald du"].iter().any(|k| all.contains(k));
    let asks_any = asks_back(body) || asks_for_notes(&all) || old_ask;
    let asks_before = asks_for_notes(&before_check);
    // die Bitte steht bei einem Ergebnis ("Hier ist dein Dienstag. Wenn du mir sagst, was du am Nachmittag gemacht
    // hast, ergänze ich ihn."): nicht abweisen, nur mit Hinweis
    let result_intro = ["hier ist", "hier sind", "so sieht", "sieht so aus", "sieht er so aus"].iter().any(|k| before_check.contains(k))
        && !words_of(&before_check).iter().any(|x| ["vorschlag", "beispiel", "beispielsweise", "muster", "vorlage", "entwurf", "zb"].contains(x));
    // laut Pruefliste nichts gefunden: alle Belege-Zeilen leer ("Belege: keine", "Belege: –", "Belege: keine für den
    // 15.12."), nicht "keine Termine am Nachmittag", "keine Termine; zwei Mails" oder "Belege Mo: keine" neben
    // "Belege Di: Termin 8:00" (teilweise etwas) und nicht, wenn die Quellen-Zeile die eigenen Stichpunkte nennt
    let from_notes = sources.iter().any(|c| ["stichpunkt", "notiz", "angaben"].iter().any(|k| c.contains(k)));
    let belege: Vec<&String> = pre.iter().filter(|c| c.starts_with("belege")).collect();
    let no_proof = !from_notes
        && !belege.is_empty()
        && belege.iter().all(|c| {
            let v = c.split_once(':').map(|x| x.1).unwrap_or("").trim();
            let v_nodate = v.split_whitespace().filter(|t| !(t.contains('.') && t.chars().all(|ch| ch.is_ascii_digit() || ch == '.'))).collect::<Vec<_>>().join(" ");
            let first = words_of(v).first().copied().unwrap_or("");
            !v_nodate.chars().any(|ch| ch.is_ascii_digit())
                && !["stichpunkt", "notiz", "angaben"].iter().any(|k| v.contains(k))
                && !v.contains(',')
                && !v.contains(';')
                && !v.contains(" aber ")
                && !words_of(v).iter().any(|x| ["vormittag", "nachmittag", "mittag", "mittags", "morgens", "abends", "vormittags", "nachmittags"].contains(x))
                && (["kein", "keine", "keinen", "nichts", "nicht", "ohne"].contains(&first) || ["-", "–", "—", "/", "leer", "(leer)"].contains(&v))
        });
    // ausdruecklich ein Beispiel ("Zum Beispiel so:", "Hier ein Muster:"), nicht "nach der Vorlage"
    let example = hypo && para.first().is_some_and(|c| {
        let c = drop_format_refs(c);
        let w = words_of(&c);
        c.contains("z. b") || c.contains("z.b") || w.iter().any(|x| ["zb", "beispiel", "beispielsweise", "muster", "vorlage"].contains(x))
    });
    let reject = asks_back(body)
        || old_ask
        || (nothing_read && (asks_any || hypo))
        || (asks_before && !read_pos && !result_intro)
        || (example && (asks_any || para_q) && !quellen_read)
        || (hypo && (asks_before || ((asks_any || para_q) && !read_pos)));
    let days_with_hours = p.days.iter().flatten().filter(|d| d.entries.iter().any(|e| e.1 > 0.0)).count();
    if !has_marker && reject && days_with_hours <= 1 {
        return Err("Copilot hat noch nichts fürs Cockpit geschrieben, sondern bittet um Stichpunkte oder ein paar Sätze. Antworte ihm im selben Chat mit dem, worum er bittet, und füge dann seine neue Antwort hier ein.".into());
    }
    // eine ganze Woche weist nichts ab (eine echte Woche hat Stunden an mehreren Tagen), sie bekommt aber den Hinweis
    let doubt = reject
        || nothing_read
        || (asks_before && !read_pos)
        || ((hypo || example) && (asks_any || para_q) && (!quellen_read || no_proof))
        || no_proof
        || example;
    if !has_marker && doubt {
        let n = if nothing_read {
            "Copilot schreibt, dass er deine Daten nicht lesen kann. Prüf, ob die Antwort wirklich aus deinen Daten stammt und kein erfundenes Beispiel ist."
        } else if (hypo || example) && no_proof {
            "Copilot hat laut Prüfliste keine Belege gefunden und leitet die Antwort wie ein Beispiel ein. Prüf, ob sie wirklich aus deinen Daten stammt."
        } else if no_proof && asks_any && !example {
            "Copilot hat laut Prüfliste keine Belege gefunden und bittet um Stichpunkte. Prüf, ob die Antwort wirklich aus deinen Daten stammt und kein erfundenes Beispiel ist."
        } else if example {
            "Copilot leitet die Antwort wie ein Beispiel ein. Prüf, ob sie wirklich aus deinen Daten stammt."
        } else if no_proof {
            "Copilot hat laut Prüfliste keine Belege gefunden. Prüf, ob die Antwort wirklich aus deinen Daten stammt und kein erfundenes Beispiel ist."
        } else {
            "Copilot bittet im Text noch um Stichpunkte. Prüf, ob die Antwort wirklich aus deinen Daten stammt und kein erfundenes Beispiel ist."
        };
        p.notes.insert(0, n.to_string());
    }
    // "THEMA:" ohne Text und keine Tage: Antwort auf den Prompt fuers Thema, Copilot fand keinen Vorgang
    if p.day_count() == 0 && p.topic_title.is_none() && p.topic_text.is_none() && last_head_empty {
        return Err("Copilot hat keinen passenden Arbeitsvorgang fürs Thema der Woche gefunden (leeres „THEMA:“). Nenn ihm im selben Chat einen Vorgang oder schreib das Thema selbst.".into());
    }
    if p.day_count() == 0 && p.topic_title.is_none() && p.topic_text.is_none() {
        return Err("Darin ist keine Woche zu erkennen. Füge die ganze Antwort von Copilot ein, mit den Zeilen „Montag …“ bis „Freitag …“.".into());
    }
    let all: Vec<&String> = p.days.iter().flatten().flat_map(|d| d.entries.iter().map(|e| &e.0)).collect();
    if (!all.is_empty() && all.iter().all(|t| *t == EXAMPLE_ENTRY)) || (all.is_empty() && p.topic_title.as_deref() == Some(EXAMPLE_TITLE)) {
        return Err(EXAMPLE_ERR.into());
    }
    let marked = |t: &str| t.to_lowercase().contains("[prüfen]") || t.to_lowercase().contains("[pruefen]");
    let check = all.iter().filter(|t| marked(t)).count();
    if p.topic_title.as_deref().is_some_and(marked) || p.topic_text.as_deref().is_some_and(marked) {
        p.notes.push("Im Thema der Woche hat Copilot etwas mit [prüfen] markiert. Prüf es und lösch danach die Markierung.".into());
    }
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
    // ohne gelesene Tage nennen die Tagesabsaetze im Thema die Woche, wenn sie alle in derselben liegen
    let topic_week = topic_dates.first().copied().filter(|w| p.day_count() == 0 && topic_dates.iter().all(|x| x == w));
    let from_date = first_date.map(|(i, d)| iso_week_of(d - chrono::Duration::days(i as i64))).or(topic_week);
    let kw_line = kw_line.or(kw_weak.filter(|_| from_date.is_none()));
    p.week = match (kw_line, from_date) {
        (Some((Some(y), kw)), Some(fd)) => {
            if fd != (y, kw) {
                p.notes.push(format!("Die Datumsangaben passen zu KW {} ({}), oben steht KW {} ({}). Übernommen wird KW {}.", fd.1, fd.0, kw, y, kw));
            }
            Some((y, kw))
        }
        (Some((Some(y), kw)), None) => Some((y, kw)),
        (Some((None, kw)), Some(fd)) => {
            // das Jahr der KW, die am naechsten an den Daten liegt: "KW 1" ueber 28.12.2026–01.01.2027 ist 2027
            let y = [fd.0 - 1, fd.0, fd.0 + 1]
                .into_iter()
                .filter(|y| kw <= weeks_in_year(*y))
                .min_by_key(|y| (monday_of(*y, kw) - monday_of(fd.0, fd.1)).num_days().abs())
                .unwrap_or(fd.0);
            if fd.1 != kw {
                p.notes.push(format!("Die Datumsangaben passen zu KW {} ({}), oben steht KW {}. Übernommen wird KW {} ({}).", fd.1, fd.0, kw, kw, y));
            }
            Some((y, kw))
        }
        (Some((None, _)), None) => None,
        (None, Some(fd)) => Some(fd),
        (None, None) => None,
    };
    // KW 53 gibt es nicht in jedem Jahr
    if let Some((y, kw)) = p.week {
        if kw > weeks_in_year(y) {
            p.notes.push(format!("KW {} gibt es {} nicht.", kw, y));
            p.week = from_date.filter(|w| *w != (y, kw));
        }
    }
    // jeder Hinweis nur einmal
    let mut seen = std::collections::HashSet::new();
    p.notes.retain(|n| seen.insert(n.clone()));
    Ok(p)
}

/// Fehlende Jahreszahl ergaenzen: die naechstgelegene Woche mit dieser Nummer.
pub fn resolve_week(p: &Parsed, kw_hint: Option<u32>, fallback: (i32, u32)) -> (i32, u32) {
    if let Some(w) = p.week {
        return w;
    }
    match kw_hint.or(p.kw) {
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
    relevant(text).lines().take_while(|l| weekday_head(l).is_none()).find_map(|l| {
        let u = clean(l).to_uppercase();
        // nur eine KW-Zeile ("KW 49/2026", "Kalenderwoche 49 (30.11.–04.12.)") oder Ueberschrift ("KW 49 – Berichtsheft"),
        // kein Satz wie "KW 48 hast du schon eingetragen."
        let lead = u.trim_start_matches("KALENDERWOCHE").trim_start_matches("KW").trim_start_matches([' ', '.', ':', '-']);
        let heading = lead.starts_with(|ch: char| ch.is_ascii_digit()) && !clean(l).trim_end_matches('*').trim_end().ends_with(['.', '!', '?']);
        (u.starts_with(MARKER) || ((u.starts_with("KW") || u.starts_with("KALENDERWOCHE")) && (kw_last(&clean(l)) || heading))).then(|| kw_in(&clean(l)).map(|k| k.1)).flatten()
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
                    // "Dienstag | Schule" ohne Eintraege: Themen traegt man selbst ein, die bleiben.
                    // Ein blosses "Betrieb" (OFFEN) sagt nichts und aendert den Tag nicht.
                    if let Some(k) = d.kind.filter(|k| *k != DayKind::Betrieb) {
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
            Mode::Ergaenzen | Mode::Thema => {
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
    // Thema der Woche als Einheit aus Titel und Fliesstext; Anlagen bleiben immer.
    // Ersetzen und "Thema ersetzen" tauschen es ganz aus (die Vorschau fragt vorher). Ergaenzen fuellt nur,
    // wenn die Woche noch kein Thema hat oder der Titel gleich ist, und dann nur leere Teile: sonst stuende
    // ein fremder Text unter dem eigenen Titel.
    if p.topic_title.is_some() || p.topic_text.is_some() {
        let (body, atts) = crate::attach::split(&w.topic_text);
        let text = |atts: Vec<crate::attach::Att>, t: &str| {
            let (nb, na) = imported_atts(t);
            crate::attach::join(&nb, &crate::attach::union(atts, na))
        };
        match mode {
            // dasselbe Thema ohne Text in der Antwort: der eigene Text bleibt
            Mode::Ersetzen | Mode::Thema if same_topic_no_text(week, p) => {}
            Mode::Ersetzen | Mode::Thema => {
                w.topic_title = p.topic_title.clone().unwrap_or_default();
                w.topic_text = text(atts, p.topic_text.as_deref().unwrap_or(""));
            }
            Mode::Ergaenzen if topic_fits(week, p) => {
                if let Some(t) = p.topic_title.as_ref().filter(|_| w.topic_title.trim().is_empty()) {
                    w.topic_title = t.clone();
                }
                if let Some(t) = p.topic_text.as_deref().filter(|_| body.trim().is_empty()) {
                    w.topic_text = text(atts, t);
                }
            }
            Mode::Ergaenzen => {}
        }
    }
    w.status = Status::Entwurf;
    w
}

/// Anlage-Zeilen aus einem eingefuegten Text: Nur Dateien im Repository werden zu Anlagen. Ein
/// Link (Webadresse oder anderes Schema) kann aus fremden Mails oder Chats stammen, die Copilot
/// gelesen hat; er bleibt als lesbare Zeile im Text, ohne Kachel und ohne Klick.
/// Zurueck: (Fliesstext, Anlagen). Die Vorschau zeigt das Thema damit so, wie `apply` es uebernimmt.
pub fn imported_atts(text: &str) -> (String, Vec<crate::attach::Att>) {
    let (body, atts) = crate::attach::split(text);
    let (files, links): (Vec<_>, Vec<_>) = atts.into_iter().partition(|a| !a.is_link());
    if links.is_empty() {
        return (body, files);
    }
    let lines: Vec<String> = links
        .iter()
        .map(|a| match a.title() {
            t if t == a.dest() => format!("Link aus dem Import: {}", t),
            t => format!("Link aus dem Import: {} – {}", t, a.dest()),
        })
        .collect();
    let body = if body.trim().is_empty() { lines.join("\n") } else { format!("{}\n\n{}", body.trim_end(), lines.join("\n")) };
    (body, files)
}

/// Steht dieser Eintrag schon an dem Tag? ("Ergänzen" laesst ihn dann weg)
pub fn already_in(week: &Week, day: usize, text: &str) -> bool {
    week.days[day].entries.iter().any(|e| norm(&e.text) == norm(text))
}

/// Stunden des gleich lautenden Eintrags in der Woche
pub fn hours_in(week: &Week, day: usize, text: &str) -> Option<f64> {
    week.days[day].entries.iter().find(|e| norm(&e.text) == norm(text)).map(|e| e.hours)
}

/// Wuerde "Ersetzen" vom vorhandenen Thema der Woche etwas wegnehmen oder aendern? Das Thema wird als
/// Ganzes getauscht, also zaehlt jeder gefuellte Teil, der danach anders waere. (Nur der Fliesstext
/// zaehlt, Anlagen bleiben.)
pub fn topic_replaced(week: &Week, p: &Parsed) -> bool {
    if p.topic_title.is_none() && p.topic_text.is_none() {
        return false;
    }
    if same_topic_no_text(week, p) {
        return false;
    }
    let lost = |cur: &str, new: Option<&str>| !cur.trim().is_empty() && norm(cur) != norm(new.unwrap_or(""));
    let body = crate::attach::body(&week.topic_text);
    // so, wie apply den Text uebernimmt (Links als Zeile "Link aus dem Import: …")
    let new_body = p.topic_text.as_deref().map(|t| imported_atts(t).0);
    lost(&week.topic_title, p.topic_title.as_deref()) || lost(&body, new_body.as_deref())
}

/// Bringt die Antwort nur den Titel, und der ist gleich dem eigenen? Dann aendert sich am Thema nichts.
fn same_topic_no_text(week: &Week, p: &Parsed) -> bool {
    p.topic_text.is_none() && !week.topic_title.trim().is_empty() && p.topic_title.as_deref().is_some_and(|t| norm(t) == norm(&week.topic_title))
}

/// Haben beide Wochen dieselben Tage (Tagesart, Eintraege mit Stunden)? IDs, Reihenfolge und Schreibweise
/// zaehlen nicht.
pub fn same_days(a: &Week, b: &Week) -> bool {
    let list = |d: &crate::week::Day| {
        let mut v: Vec<(String, i64)> = d.entries.iter().map(|e| (norm(&e.text), (e.hours * 1000.0).round() as i64)).collect();
        v.sort();
        v
    };
    a.days.iter().zip(&b.days).all(|(x, y)| x.kind == y.kind && list(x) == list(y))
}

/// Darf "Ergänzen" das Thema aus dem Import einsetzen? Nur, wenn die Woche noch keins hat oder der Titel
/// gleich ist (dann fuellt es nur die leeren Teile).
pub fn topic_fits(week: &Week, p: &Parsed) -> bool {
    let empty = week.topic_title.trim().is_empty() && crate::attach::body(&week.topic_text).trim().is_empty();
    empty || (!week.topic_title.trim().is_empty() && p.topic_title.as_deref().is_some_and(|t| norm(t) == norm(&week.topic_title)))
}

/// Bringt der Import beim Ergaenzen nichts Neues? (Status und Zeitstempel zaehlen nicht)
pub fn changes_nothing(before: &Week, after: &Week) -> bool {
    let mut a = after.clone();
    a.status = before.status;
    a.updated = before.updated.clone();
    &a == before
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

/// Textdatei lesen: UTF-8 (mit oder ohne BOM), UTF-16 mit BOM, sonst Windows-1252
/// (so speichert der alte Windows-Editor).
pub fn decode_text(b: &[u8]) -> String {
    if let Some(r) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(r).into_owned();
    }
    if b.len() >= 2 && (b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF])) {
        let le = b[0] == 0xFF;
        let u: Vec<u16> = b[2..]
            .chunks_exact(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        return String::from_utf16_lossy(&u);
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| cp1252(c)).collect(),
    }
}

fn cp1252(c: u8) -> char {
    const HI: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ',
        '\u{9d}', 'ž', 'Ÿ',
    ];
    match c {
        0x80..=0x9F => HI[(c - 0x80) as usize],
        _ => c as char,
    }
}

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
    /// Tage, die schon Eintraege haben: Copilot laesst sie weg
    pub filled: [bool; 5],
}

/// Platzhalter im Beispiel des Prompts: wer nur den Prompt einfuegt, bekommt einen Hinweis.
pub const EXAMPLE_ENTRY: &str = "Tätigkeit";
pub const EXAMPLE_TITLE: &str = "Titel des Arbeitsvorgangs";

/// Platzhalter der Vorlage mit Bedeutung (so stehen sie auch im Editor). Gross-/Kleinschreibung
/// ist egal. Das Cockpit setzt sie beim Kopieren fuer die gewaehlte Woche ein.
pub const PLACEHOLDERS: [(&str, &str); 9] = [
    ("kw", "Kalenderwoche, z. B. 50"),
    ("jahr", "Jahr der Woche, z. B. 2026"),
    ("montag", "Datum des Montags, z. B. 07.12.2026"),
    ("freitag", "Datum des Freitags, z. B. 11.12.2026"),
    ("beruf", "Beruf aus den Einstellungen"),
    ("ausbildungsjahr", "Ausbildungsjahr als Zahl, z. B. 1"),
    ("sollzeit", "Sollzeit je Tag, z. B. „Mo 8 h, Di 8 h, …“"),
    ("fest", "Zeilen „Steht schon fest: …“ und „Schon eingetragen, bitte weglassen: …“, wenn es solche Tage gibt"),
    ("format", "Antwortformat mit Beispiel als Codeblock, danach richtet sich der Import"),
];

/// ZUGRIFF bis "… und bittest mich um " (alle Prompts, danach folgt, worum Copilot bittet)
macro_rules! zugriff_anfang {
    () => {
        "Prüf zuerst, welche Quellen aus der Liste unten du lesen kannst. Arbeite mit allem, was du lesen kannst, und mit meinen Stichpunkten. Fehlt eine Quelle, arbeite mit dem Rest und nenne die Lücke in der Prüfliste. Siehst du gar keine Arbeitsdaten und stehen unten keine Stichpunkte, schreib in die erste Zeile nur das Wort RÜCKFRAGE. Darunter sagst du in einem Satz, was du nicht lesen kannst, und bittest mich um "
    };
}
/// EINTRÄGE ab "Sachliche Stichpunkte" ohne Datenschutz und Sprache (Woche und Tag)
macro_rules! eintraege_regeln {
    () => {
        "- Sachliche Stichpunkte mit Fachbegriffen: was, womit, mit welchem Ergebnis. Also „Notebook mit Intune bereitgestellt und übergeben“, nicht „IT-Support“. Höchstens etwa 120 Zeichen je Eintrag.
- Kurze Absprachen gehören zur Tätigkeit. Regeltermine (z. B. Teamrunde) kurz, Inhalt nur aus Notizen oder Transkript.
- Unterweisungen und Schulungen als eigener Eintrag, beginnend mit „Unterweisung:“ oder „Schulung:“.
- Bist du unsicher (z. B. nur ein Termin ohne Notizen), häng „[prüfen]“ an den Eintrag.
"
    };
}
/// Keine Namen, Adressen, Pfade … (alle Prompts)
macro_rules! datenschutz {
    () => {
        "- Keine Namen von Personen, Kunden oder Firmen (schreib „für die Buchhaltung“), keine E-Mail- oder IP-Adressen, Rechnernamen, Ticketnummern, Telefonnummern, Links, Datei- oder Freigabepfade, Passwörter oder Lizenzschlüssel, nichts Vertrauliches. Zitiere keine Mails oder Chats wörtlich.
"
    };
}
/// Sprache der Antwort (alle Prompts)
macro_rules! deutsch {
    () => {
        "- Schreib auf Deutsch, auch wenn Belege englisch sind."
    };
}
/// Abschnitt STUNDEN UND TAGESART (Woche und Tag)
macro_rules! stunden_tagesart {
    () => {
        "STUNDEN UND TAGESART
- Stunden immer als eine Zahl in Viertelstunden mit h, z. B. „1,5 h“, ohne „ca.“, „~“, Minuten oder Spannen wie „1–2 h“. Termine mit ihrer Dauer, Überschneidungen nur einmal. Bei Mails, Chats und Dateien schätz vorsichtig, die Zeitspanne der Nachrichten ist nur eine Obergrenze. Grob geschätzt: deine beste Schätzung und „[prüfen]“.
- Ein Tag hat höchstens seine Sollzeit. Reichen die Belege nicht, bleibt die Summe kleiner, den Rest trage ich selbst ein. Füll nichts auf.
- Was oben feststeht, gilt. Sonst erkennst du Schule, Urlaub, Krank oder Feiertag an ganztägigen Kalendereinträgen oder einer Abwesenheitsnotiz. Schreib dann „[prüfen]“ hinter die Tagesart.
- An Schul-, Urlaubs-, Krank- und Feiertagen steht unter der Tageszeile nichts, auch keine Zeile mit 0 h oder mit der Sollzeit. Die Schulthemen trage ich selbst ein."
    };
}
/// Was das Thema der Woche ist und wie es aussieht (Woche und Thema)
macro_rules! thema_regel {
    () => {
        "Ein Arbeitsvorgang der Woche mit möglichst viel eigenem Anteil, den die Belege gut abdecken. Den Titel schreibst du in dieselbe Zeile wie „THEMA:“, darunter bis 1200 Zeichen in den Absätzen Ausgangslage, Durchführung, Ergebnis. Keine Zeile beginnt mit einem Wochentag. Was ich dabei gelernt habe, schreibe ich selbst. Gibt es keinen solchen Vorgang, schreib nur „THEMA:“ ohne Text darunter."
    };
}
/// Satz vor dem Beispiel im Abschnitt AUSGABE (alle Prompts)
macro_rules! codeblock_satz {
    () => {
        "Danach genau ein Codeblock in diesem Format, ohne Fettschrift, Sternchen, Links und Quellenverweise (wie [1], hochgestellte Zahlen oder „Quelle:“). Das Beispiel zeigt nur das Format, übernimm keine Inhalte daraus:"
    };
}
/// Nummerierte Liste der Quellen (alle Prompts)
macro_rules! quellen_liste {
    () => {
        "1. Kalender: Termine, die ich organisiert oder angenommen habe, mit Dauer. Abgesagte, abgelehnte und private weglassen. Eine Einladung allein beweist nicht, dass ich dabei war.
2. Teams-Besprechungen: Transkripte, Zusammenfassungen (Recap), Notizen, Besprechungschats.
3. Outlook: Gesendete Elemente (geschrieben, beantwortet, weitergeleitet) und Mails, die ich bearbeitet habe. Newsletter und automatische Mails nur, wenn sie meine Arbeit belegen.
4. Teams-Chats und Kanalbeiträge, in denen ich geschrieben habe.
5. Dateien in OneDrive, SharePoint und Teams (Word, Excel, PowerPoint, OneNote, PDF), die ich erstellt oder bearbeitet habe.
6. Aufgaben in Planner und To Do, die ich erledigt oder bearbeitet habe.
7. Alles Weitere, was du erreichst (z. B. Loop, Ticketsystem, Wiki)."
    };
}
/// Schlussabschnitt: der Import erkennt daran, wo im kopierten Chat der Prompt endet (PROMPT_TAIL)
macro_rules! stichpunkte_kopf {
    () => {
        "MEINE STICHPUNKTE (haben Vorrang, falls ich welche ergänze)
- "
    };
}

/// Abschnitt AUSGABE mit dem Antwortformat. So steht er in der Standard-Vorlage, und so haengt
/// das Cockpit ihn an eine eigene Vorlage ohne {format} an: Ohne ihn versteht der Import die
/// Antwort nicht.
macro_rules! ausgabe {
    () => {
        concat!(
            "AUSGABE
Zuerst, außerhalb des Codeblocks, eine Prüfliste mit höchstens 12 Zeilen (Quellenverweise erlaubt):
Quellen: gelesen …, nicht oder nur teilweise lesbar …
Belege Mo: … bis Belege Fr: … (Art und Uhrzeit, ohne Namen)
Offene Fragen: …
",
            codeblock_satz!(),
            "

{format}

Tagesart ist Betrieb, Schule, Urlaub, Krank oder Feiertag. Prüf vor der Ausgabe: alle übrigen Tage da, keine Zeile doppelt (Termin und Recap derselben Besprechung sind ein Eintrag), kein Tag über der Sollzeit, keine Namen, letzte Zeile ENDE. Nach dem Codeblock nichts mehr, Fragen gehören in die Prüfliste."
        )
    };
}
pub const FORMAT_SECTION: &str = ausgabe!();

/// Standard-Vorlage des Prompts. Er enthaelt nur Woche, Beruf, Sollzeiten und schon bekannte
/// Tagesarten - nichts aus dem Repo.
pub const DEFAULT_TEMPLATE: &str = concat!(
    "Du hilfst mir, meinen Ausbildungsnachweis (Berichtsheft) zu schreiben. Ziel: meine Arbeit dieser Woche möglichst vollständig aus meinen Microsoft-365-Daten zusammentragen und so ausgeben, dass ich sie direkt in mein Berichtsheft übernehmen kann. Arbeite gründlich, auch wenn es länger dauert.

ZEITRAUM
KW {kw}/{jahr}: Montag {montag} bis Freitag {freitag}, Zeitzone Europe/Berlin. Nur diese fünf Tage. Rechne mit diesen Daten, nicht mit „letzte Woche“.

ÜBER MICH
Auszubildende/r {beruf}, {ausbildungsjahr}. Ausbildungsjahr. Sollzeit: {sollzeit}.
{fest}

ZUGRIFF
",
    zugriff_anfang!(),
    "Stichpunkte je Tag (was, womit, wie lange), ohne Beispielzeilen mit Wochentag oder Stunden und ohne Codeblock. Aus meiner Antwort schreibst du dann die Woche nach diesen Regeln.

EINTRÄGE
- Nur, was die Belege oder meine Stichpunkte hergeben. Erfinde nichts. Findest du zu einem Tag nichts, schreib dort nur „- ? h | OFFEN“.
- Was zur selben Tätigkeit gehört (Termin, Mails, Chat, Datei), wird ein Eintrag. Läuft etwas über mehrere Tage, schreib je Tag nur den Teil dieses Tages.
",
    eintraege_regeln!(),
    datenschutz!(),
    deutsch!(),
    "\n\n",
    stunden_tagesart!(),
    "\n\nTHEMA\n",
    thema_regel!(),
    "\n\n",
    ausgabe!(),
    "\n\n",
    "QUELLEN
Geh Tag für Tag vor, Montag bis Freitag, und durchsuch an jedem Tag jede Quelle einzeln. Zeigt eine Suche nicht alle Treffer, such enger, statt Treffer wegzulassen.
",
    quellen_liste!(),
    "\n\n",
    stichpunkte_kopf!()
);

/// Umfang des Prompts: die ganze Woche, ein einzelner Tag (0 = Montag) oder nur das Thema der Woche.
/// Die Antwort hat immer dasselbe Format; uebernommen wird, was darin steht (`apply` aendert nur die
/// Tage aus der Antwort, das Thema nur, wenn eines darin steht).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Woche,
    Tag(usize),
    Thema,
}

/// Prompt fuer einen einzelnen Tag. Feste Regeln wie in der Standard-Vorlage (gemeinsame Bausteine);
/// eine eigene Vorlage gilt nur fuer den Wochen-Prompt.
pub const DAY_TEMPLATE: &str = concat!(
    "Du hilfst mir, meinen Ausbildungsnachweis (Berichtsheft) zu schreiben. Ziel: meine Arbeit an einem einzelnen Tag möglichst vollständig aus meinen Microsoft-365-Daten zusammentragen und so ausgeben, dass ich sie direkt in mein Berichtsheft übernehmen kann. Arbeite gründlich, auch wenn es länger dauert.

ZEITRAUM
Nur {tag}, {datum} (KW {kw}/{jahr}), Zeitzone Europe/Berlin. Rechne mit diesem Datum, nicht mit „gestern“ oder „heute“. Andere Tage lässt du weg.

ÜBER MICH
Auszubildende/r {beruf}, {ausbildungsjahr}. Ausbildungsjahr. Sollzeit an diesem Tag: {tagsoll}.
{tagfest}

ZUGRIFF
",
    zugriff_anfang!(),
    "Stichpunkte für diesen Tag (was, womit, wie lange), ohne Beispielzeilen mit Wochentag oder Stunden und ohne Codeblock. Aus meiner Antwort schreibst du dann den Tag nach diesen Regeln.

EINTRÄGE
- Nur, was die Belege oder meine Stichpunkte hergeben. Erfinde nichts. Findest du nichts, schreib unter die Tageszeile nur „- ? h | OFFEN“.
- Was zur selben Tätigkeit gehört (Termin, Mails, Chat, Datei), wird ein Eintrag. Läuft etwas über mehrere Tage, schreib nur den Teil dieses Tages.
",
    eintraege_regeln!(),
    datenschutz!(),
    deutsch!(),
    "\n\n",
    stunden_tagesart!(),
    "

AUSGABE
Zuerst, außerhalb des Codeblocks, eine Prüfliste mit höchstens 8 Zeilen (Quellenverweise erlaubt):
Quellen: gelesen …, nicht oder nur teilweise lesbar …
Belege: … (Art und Uhrzeit, ohne Namen)
Offene Fragen: …
",
    codeblock_satz!(),
    "

{format}

Tagesart ist Betrieb, Schule, Urlaub, Krank oder Feiertag. Prüf vor der Ausgabe: erste Zeile im Codeblock „COCKPIT-WOCHE KW {kw}/{jahr}“ (auch für einen einzelnen Tag), nur dieser eine Tag, kein THEMA, keine Zeile doppelt (Termin und Recap derselben Besprechung sind ein Eintrag), nicht über der Sollzeit, keine Namen, letzte Zeile ENDE. Nach dem Codeblock nichts mehr, Fragen gehören in die Prüfliste.

QUELLEN
Durchsuch für diesen Tag jede Quelle einzeln. Zeigt eine Suche nicht alle Treffer, such enger, statt Treffer wegzulassen.
",
    quellen_liste!(),
    "\n\n",
    stichpunkte_kopf!()
);

/// Prompt nur fuer das Thema der Woche (ein Arbeitsvorgang, keine Tage, keine Stunden)
pub const TOPIC_TEMPLATE: &str = concat!(
    "Du hilfst mir, meinen Ausbildungsnachweis (Berichtsheft) zu schreiben. Ziel: aus meinen Microsoft-365-Daten einen Arbeitsvorgang dieser Woche als Thema der Woche beschreiben, so dass ich ihn direkt in mein Berichtsheft übernehmen kann. Arbeite gründlich, auch wenn es länger dauert.

ZEITRAUM
KW {kw}/{jahr}: Montag {montag} bis Freitag {freitag}, Zeitzone Europe/Berlin. Nur diese fünf Tage. Rechne mit diesen Daten, nicht mit „letzte Woche“.

ÜBER MICH
Auszubildende/r {beruf}, {ausbildungsjahr}. Ausbildungsjahr.
{fest}

ZUGRIFF
",
    zugriff_anfang!(),
    "ein paar Sätze zu einem Arbeitsvorgang der Woche (was, womit, mit welchem Ergebnis), ohne Codeblock. Aus meiner Antwort schreibst du dann das Thema nach diesen Regeln.

THEMA
",
    thema_regel!(),
    "
- Nenne ich unten bei meinen Stichpunkten einen Vorgang, beschreib genau den.
- Sonst nimm den Vorgang, zu dem du die meisten Belege findest (Termine, Mails, Chats, Dateien), am liebsten einen, der über mehrere Tage läuft.
- Nur, was die Belege oder meine Stichpunkte hergeben. Erfinde nichts. Bist du bei einer Aussage unsicher, nenn sie in der Prüfliste unter „Offene Fragen“.
- Nur das Thema: keine Tageszeilen, keine Stunden.
",
    datenschutz!(),
    deutsch!(),
    "

AUSGABE
Zuerst, außerhalb des Codeblocks, eine Prüfliste mit höchstens 8 Zeilen (Quellenverweise erlaubt):
Quellen: gelesen …, nicht oder nur teilweise lesbar …
Vorgang: welcher und warum (ein Satz, ohne Namen)
Offene Fragen: …
",
    codeblock_satz!(),
    "

{format}

Prüf vor der Ausgabe: erste Zeile im Codeblock „COCKPIT-WOCHE KW {kw}/{jahr}“ (auch nur fürs Thema), keine Tageszeilen, keine Stunden, keine Zeile beginnt mit einem Wochentag, höchstens 1200 Zeichen unter „THEMA:“, keine Namen, letzte Zeile ENDE. Nach dem Codeblock nichts mehr, Fragen gehören in die Prüfliste.

QUELLEN
Durchsuch jeden Tag von Montag bis Freitag und an jedem Tag jede Quelle einzeln. Zeigt eine Suche nicht alle Treffer, such enger, statt Treffer wegzulassen.
",
    quellen_liste!(),
    "\n\n",
    stichpunkte_kopf!()
);

/// Stunden auf Viertelstunden runden
fn quarter(h: f64) -> f64 {
    (h / 0.25).round() * 0.25
}

/// Beispiel fuer einen einzelnen Tag: Kennzeile, die Tageszeile und (an einem Betriebstag) Eintraege
/// unter der Sollzeit, damit Copilot nichts auffuellt
fn format_day_block(i: &PromptInfo, d: usize) -> String {
    let kind = i.known[d].unwrap_or(DayKind::Betrieb);
    let mut example = format!("{} {} | {}\n", DAY_NAMES[d], de_date(day_date(i.year, i.kw, d)), kind.label());
    let t = i.targets[d];
    if kind == DayKind::Betrieb && t > 0.0 {
        let (a, b) = (quarter(t * 0.4), quarter(t * 0.2));
        if a > 0.0 && b > 0.0 && a + b < t {
            example.push_str(&format!("- {} h | {}\n- {} h | {}\n", fmt_h(a), EXAMPLE_ENTRY, fmt_h(b), EXAMPLE_ENTRY));
        } else if a > 0.0 && a < t {
            example.push_str(&format!("- {} h | {}\n", fmt_h(a), EXAMPLE_ENTRY));
        } else {
            example.push_str(&format!("- {} h | {}\n", fmt_h(t), EXAMPLE_ENTRY));
        }
    }
    format!("```text\n{} KW {}/{}\n\n{}ENDE\n```", MARKER, i.kw, i.year, example)
}

/// Beispiel nur mit dem Thema der Woche
fn format_topic_block(i: &PromptInfo) -> String {
    format!("```text\n{} KW {}/{}\n\nTHEMA: {}\nAusgangslage: …\n\nDurchführung: …\n\nErgebnis: …\nENDE\n```", MARKER, i.kw, i.year, EXAMPLE_TITLE)
}

/// Werte fuer den Tages-Prompt
fn day_values(i: &PromptInfo, d: usize) -> Vec<(&'static str, String)> {
    let mut fest = vec![];
    if let Some(k) = i.known[d].filter(|k| *k != DayKind::Betrieb) {
        fest.push(format!("Steht schon fest: {} {}.", DAY_NAMES[d], k.label()));
    }
    if i.filled[d] {
        fest.push("Für diesen Tag habe ich schon Einträge. Schreib trotzdem alles, was du findest. Beim Übernehmen entscheide ich, ob ich ergänze oder den Tag ersetze.".to_string());
    }
    let mut vals: Vec<(&'static str, String)> = placeholder_values(i).into_iter().filter(|(k, _)| matches!(*k, "kw" | "jahr" | "beruf" | "ausbildungsjahr")).collect();
    vals.push(("tag", DAY_NAMES[d].to_string()));
    vals.push(("datum", de_date(day_date(i.year, i.kw, d))));
    vals.push(("tagsoll", format!("{} h", fmt_h(i.targets[d]))));
    vals.push(("tagfest", fest.join("\n")));
    vals.push(("format", format_day_block(i, d)));
    vals
}

/// Werte fuer den Themen-Prompt: wie die Woche, aber ohne Sollzeit und ohne "schon eingetragen"
fn topic_values(i: &PromptInfo) -> Vec<(&'static str, String)> {
    let known: Vec<String> = (0..5)
        .filter_map(|d| i.known[d].filter(|k| *k != DayKind::Betrieb).map(|k| format!("{} {}", DAY_NAMES[d], k.label())))
        .collect();
    let fest = if known.is_empty() { String::new() } else { format!("Steht schon fest: {}.", known.join(", ")) };
    let mut vals: Vec<(&'static str, String)> =
        placeholder_values(i).into_iter().filter(|(k, _)| matches!(*k, "kw" | "jahr" | "montag" | "freitag" | "beruf" | "ausbildungsjahr")).collect();
    vals.push(("fest", fest));
    vals.push(("format", format_topic_block(i)));
    vals
}

/// Der Prompt fuer den gewaehlten Umfang. Die eigene Vorlage gilt fuer die Woche; Tag und Thema
/// haben feste Fassungen mit denselben Regeln wie der Standard.
pub fn scope_prompt(i: &PromptInfo, scope: Scope, vorlage: Option<&str>) -> String {
    match scope {
        Scope::Woche => copilot_prompt(i, vorlage),
        Scope::Tag(d) => fill_template(DAY_TEMPLATE, &day_values(i, d.min(4))),
        Scope::Thema => fill_template(TOPIC_TEMPLATE, &topic_values(i)),
    }
}

/// Codeblock mit dem Beispiel: genau das Format, das `parse` erwartet
fn format_block(i: &PromptInfo) -> String {
    let date = |d: usize| de_date(day_date(i.year, i.kw, d));
    let mut example = String::new();
    let mut short_day = true;
    for d in (0..5).filter(|d| !i.filled[*d]) {
        let kind = i.known[d].unwrap_or(DayKind::Betrieb);
        example.push_str(&format!("{} {} | {}\n", DAY_NAMES[d], date(d), kind.label()));
        let t = i.targets[d];
        if kind == DayKind::Betrieb && t > 0.0 {
            let a = ((t * 0.4) / 0.25).round() * 0.25;
            if a > 0.0 && a < t && short_day {
                // ein Tag unter Soll: Copilot soll nichts auffuellen
                example.push_str(&format!("- {} h | {}\n", fmt_h(a), EXAMPLE_ENTRY));
                short_day = false;
            } else if a > 0.0 && a < t {
                example.push_str(&format!("- {} h | {}\n- {} h | {}\n", fmt_h(a), EXAMPLE_ENTRY, fmt_h(t - a), EXAMPLE_ENTRY));
            } else {
                example.push_str(&format!("- {} h | {}\n", fmt_h(t), EXAMPLE_ENTRY));
            }
        }
        example.push('\n');
    }
    format!(
        "```text\n{} KW {}/{}\n\n{}THEMA: {}\nAusgangslage: …\n\nDurchführung: …\n\nErgebnis: …\nENDE\n```",
        MARKER, i.kw, i.year, example, EXAMPLE_TITLE
    )
}

/// Werte der Platzhalter fuer eine Woche (Namen wie in `PLACEHOLDERS`)
fn placeholder_values(i: &PromptInfo) -> Vec<(&'static str, String)> {
    let date = |d: usize| de_date(day_date(i.year, i.kw, d));
    let soll: Vec<String> = (0..5).map(|d| format!("{} {} h", &DAY_NAMES[d][..2], fmt_h(i.targets[d]))).collect();
    let beruf = if i.profession.trim().is_empty() { "Fachinformatiker/-in für Systemintegration" } else { i.profession.trim() };
    let mut fest = vec![];
    let known: Vec<String> = (0..5)
        .filter_map(|d| i.known[d].filter(|k| *k != DayKind::Betrieb).map(|k| format!("{} {}", DAY_NAMES[d], k.label())))
        .collect();
    if !known.is_empty() {
        fest.push(format!("Steht schon fest: {}.", known.join(", ")));
    }
    let filled: Vec<&str> = (0..5).filter(|d| i.filled[*d]).map(|d| DAY_NAMES[d]).collect();
    if !filled.is_empty() {
        fest.push(format!("Schon eingetragen, bitte weglassen: {}.", filled.join(", ")));
    }
    vec![
        ("kw", i.kw.to_string()),
        ("jahr", i.year.to_string()),
        ("montag", date(0)),
        ("freitag", date(4)),
        ("beruf", beruf.to_string()),
        ("ausbildungsjahr", i.training_year.max(1).to_string()),
        ("sollzeit", soll.join(", ")),
        ("fest", fest.join("\n")),
        ("format", format_block(i)),
    ]
}

/// Der Prompt fuer den Copilot im Betrieb. `vorlage`: eigene Vorlage aus dem Repository
/// (None oder leer: Standard). Fehlt darin {format}, kommt der Abschnitt AUSGABE vor die letzte Zeile
/// "MEINE STICHPUNKTE …", egal wo sie steht (meist der Schlussabschnitt, in dem man den Prompt ergaenzt),
/// ohne sie ans Ende.
/// Die Stelle steht in der Vorlage fest, beide Teile werden fuer sich ausgefuellt: So haengt sie nicht
/// von der Woche ab und passt immer zum Hinweis im Editor.
pub fn copilot_prompt(i: &PromptInfo, vorlage: Option<&str>) -> String {
    let tpl = vorlage.filter(|v| !v.trim().is_empty()).unwrap_or(DEFAULT_TEMPLATE);
    let vals = placeholder_values(i);
    if has_format(tpl) {
        return fill_template(tpl, &vals);
    }
    let section = fill_template(FORMAT_SECTION, &vals);
    match notes_line(tpl) {
        // fill_template arbeitet zeilenweise, und `at` ist ein Zeilenanfang
        Some(at) => {
            let head = fill_template(&tpl[..at], &vals);
            let head = head.trim_end_matches(['\n', '\r']);
            let gap = if head.is_empty() { "" } else { "\n\n" };
            format!("{}{}{}\n\n{}", head, gap, section, fill_template(&tpl[at..], &vals))
        }
        None => {
            let mut out = fill_template(tpl, &vals);
            let keep = out.trim_end_matches(['\n', '\r']).len();
            out.truncate(keep);
            out.push_str("\n\n");
            out.push_str(&section);
            out
        }
    }
}

/// Anfang der letzten Zeile, die mit "MEINE STICHPUNKTE" beginnt (Gross-/Kleinschreibung und
/// Markdown-Schmuck wie "## ", "**" oder "_" egal). Auch fuer den Hinweis im Editor.
pub fn notes_line(t: &str) -> Option<usize> {
    let mut pos = 0;
    let mut found = None;
    for l in t.split_inclusive('\n') {
        // erst billig vorsortieren (ASCII, ohne Allokation fuer clean): Das laeuft bei jedem Tastendruck
        if l.to_ascii_lowercase().contains("stichpunkte") && clean(l).trim_start_matches('_').to_uppercase().starts_with("MEINE STICHPUNKTE") {
            found = Some(pos);
        }
        pos += l.len();
    }
    found
}

/// Platzhalter ersetzen, in einem Durchgang: Eingesetzte Werte werden nicht noch einmal ersetzt.
/// Unbekannte Namen bleiben als Text stehen. Steht ein leerer Platzhalter allein in einer Zeile,
/// faellt die ganze Zeile weg (z. B. {fest}, wenn noch nichts feststeht).
pub fn fill_template(tpl: &str, vals: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(tpl.len() + 2048);
    for line in tpl.split_inclusive('\n') {
        let t = line.trim();
        if t.len() > 2 && t.starts_with('{') && t.ends_with('}') && placeholder_value(&t[1..t.len() - 1], vals).is_some_and(str::is_empty) {
            continue;
        }
        let mut rest = line;
        while let Some(i) = rest.find('{') {
            out.push_str(&rest[..i]);
            let after = &rest[i + 1..];
            if let Some(j) = after.find(['}', '{', '\n']) {
                if after.as_bytes()[j] == b'}' {
                    if let Some(v) = placeholder_value(&after[..j], vals) {
                        out.push_str(v);
                        rest = &after[j + 1..];
                        continue;
                    }
                }
            }
            out.push('{');
            rest = after;
        }
        out.push_str(rest);
    }
    out
}

fn placeholder_value<'a>(name: &str, vals: &'a [(&str, String)]) -> Option<&'a str> {
    let n = name.trim().to_lowercase();
    vals.iter().find(|(k, _)| *k == n).map(|(_, v)| v.as_str())
}

/// Alles in geschweiften Klammern (ohne Zeilenumbruch dazwischen), wie es im Text steht
fn braced(tpl: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut rest = tpl;
    while let Some(i) = rest.find('{') {
        let after = &rest[i + 1..];
        match after.find(['}', '{', '\n']) {
            Some(j) if after.as_bytes()[j] == b'}' => {
                out.push(&after[..j]);
                rest = &after[j + 1..];
            }
            _ => rest = after,
        }
    }
    out
}

/// Steht {format} in der Vorlage?
pub fn has_format(tpl: &str) -> bool {
    braced(tpl).iter().any(|n| n.trim().eq_ignore_ascii_case("format"))
}

/// Namen in geschweiften Klammern, die das Cockpit nicht kennt (Hinweis im Editor): Sie bleiben
/// als Text stehen. Jeder Name einmal, in der Reihenfolge im Text.
pub fn unknown_placeholders(tpl: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for n in braced(tpl) {
        let n = n.trim();
        let known = PLACEHOLDERS.iter().any(|(k, _)| k.eq_ignore_ascii_case(n));
        if !n.is_empty() && n.chars().count() <= 30 && !known && !out.iter().any(|o| o == n) {
            out.push(n.to_string());
        }
    }
    out
}

/// Gleich der Standard-Vorlage? Leerzeichen und Zeilenumbrueche am Ende zaehlen nicht.
pub fn is_default_template(t: &str) -> bool {
    t.replace("\r\n", "\n").trim_end() == DEFAULT_TEMPLATE.trim_end()
}

/// Text fuer die Vorlagendatei: Zeilenenden LF. Leer heisst Standard (auch wenn der Text gleich
/// dem Standard ist).
pub fn template_file(t: &str) -> String {
    let t = t.replace("\r\n", "\n").replace('\r', "\n");
    if t.trim().is_empty() || is_default_template(&t) {
        String::new()
    } else {
        t
    }
}

/// Inhalt der Vorlagendatei lesen (UTF-8 mit oder ohne BOM, auch CRLF). None: leer oder gleich
/// dem Standard, dann gilt der Standard.
pub fn read_template(bytes: &[u8]) -> Option<String> {
    Some(template_file(&decode_text(bytes))).filter(|t| !t.is_empty())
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
        assert_eq!(e.topic_title, "", "Ergänzen setzt keinen fremden Titel über den eigenen Text");
        assert_eq!(e.topic_text, "Schon da", "Ergänzen lässt ein vorhandenes Thema stehen");
        assert!(topic_replaced(&w, &p), "Ersetzen fragt vorher");
        assert!(!topic_replaced(&Week::empty(2026, 49, &T), &p));
        // noch einmal dasselbe ergaenzen: nichts Neues
        assert!(changes_nothing(&e, &apply(&e, &p, Mode::Ergaenzen, ids())));
        assert!(!changes_nothing(&w, &e));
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
        // Anlagen am Thema: „Ersetzen“ ersetzt nur den Text, „Ergänzen“ fuellt einen leeren Text
        let att = "- Anlage: [Netzplan](../../04_Assets_Screenshots/netz.png)";
        let mut a = w.clone();
        a.topic_text = format!("Schon da\n\n{}", att);
        let ra = apply(&a, &p, Mode::Ersetzen, ids());
        assert_eq!(crate::attach::body(&ra.topic_text), r.topic_text);
        assert!(ra.topic_text.ends_with(&format!("\n\n{}", att)), "{}", ra.topic_text);
        assert!(topic_replaced(&a, &p));
        a.topic_text = att.to_string();
        assert!(!topic_replaced(&a, &p), "nur Anlagen: nichts zu ueberschreiben");
        let ea = apply(&a, &p, Mode::Ergaenzen, ids());
        assert_eq!(ea.topic_text, format!("{}\n\n{}", r.topic_text, att));
        // "Betrieb" mit OFFEN macht aus Urlaub keinen Betriebstag
        let mut u = Week::empty(2026, 49, &T);
        u.days[2].kind = DayKind::Urlaub;
        let o = parse("KW 49/2026\nMittwoch 02.12.2026 | Betrieb\n- ? h | OFFEN").unwrap();
        assert_eq!(apply(&u, &o, Mode::Ersetzen, ids()).days[2].kind, DayKind::Urlaub);
        // in Markdown und zurueck verlustfrei
        let meta = Meta { name: "", profession: "FISI", company: "", start: parse_start("2026-09-01") };
        let back = parse_markdown(&to_markdown(&r, &meta), 2026, 49, &T);
        assert_eq!(back, r);
        assert_eq!(day_sum_note(p.days[0].as_ref().unwrap(), 7.75), None);
        assert_eq!(day_sum_note(p.days[1].as_ref().unwrap(), 7.75).as_deref(), Some("nur 6 h von 7,75 h"));
        assert_eq!(day_sum_note(p.days[2].as_ref().unwrap(), 7.75), None);
    }

    #[test]
    fn mehrzeilig_eingefuegt() {
        let p = pasted_lines("Switch-Ports dokumentiert\nPatchkabel getauscht\nTicket 4711 geschlossen\n");
        assert_eq!(p.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(), ["Switch-Ports dokumentiert", "Patchkabel getauscht", "Ticket 4711 geschlossen"]);
        assert!(p.iter().all(|(_, h)| h.is_none()));
        // Aufzaehlung, Leerzeilen, Stunden vorne oder hinten
        let p = pasted_lines("\r\n- 2 h | Drucker eingerichtet\r\n\r\n• Monitor getauscht (0,5 h)\r\n1. Doku – 1,5 h\r\n   \r\n");
        assert_eq!(p, vec![("Drucker eingerichtet".into(), Some(2.0)), ("Monitor getauscht".into(), Some(0.5)), ("Doku".into(), Some(1.5))]);
        // nur Leerraum: nichts
        assert!(pasted_lines(" \n\t\n").is_empty());
        // Stunden in einer eigenen Zeile unter dem Text: gehoeren zum Eintrag davor
        let p = pasted_lines("Drucker eingerichtet\n2 h\nMonitor getauscht\n1 h");
        assert_eq!(p, vec![("Drucker eingerichtet".into(), Some(2.0)), ("Monitor getauscht".into(), Some(1.0))]);
        // nur, wenn der Eintrag davor noch keine Stunden hat; die zweite Stundenzeile faellt weg
        let p = pasted_lines("Drucker eingerichtet (1 h)\n0,5 h\nMonitor getauscht\n2 h\n3 h\n");
        assert_eq!(p, vec![("Drucker eingerichtet".into(), Some(1.0)), ("Monitor getauscht".into(), Some(2.0))]);
        // Stunden ueber dem Text: gehoeren zum Eintrag danach, keine faellt weg oder verrutscht
        let p = pasted_lines("2 h\nDrucker eingerichtet\n1 h\nMonitor getauscht");
        assert_eq!(p, vec![("Drucker eingerichtet".into(), Some(2.0)), ("Monitor getauscht".into(), Some(1.0))]);
        let p = pasted_lines("- 2 h\n\n- Drucker eingerichtet\n- 1,5 h\n- Monitor getauscht\n- Doku\n");
        assert_eq!(p, vec![("Drucker eingerichtet".into(), Some(2.0)), ("Monitor getauscht".into(), Some(1.5)), ("Doku".into(), None)]);
        // auch hier nur, wenn der Eintrag keine eigenen Stunden hat; am Ende uebrige fallen weg
        let p = pasted_lines("3 h\nDrucker eingerichtet (1 h)\n0,5 h\nMonitor getauscht\n4 h\n");
        assert_eq!(p, vec![("Drucker eingerichtet".into(), Some(1.0)), ("Monitor getauscht".into(), Some(0.5))]);
        // Uhrzeiten ohne Einheit sind keine Stunden: bleiben Text
        let p = pasted_lines("09:00\nDrucker eingerichtet\n");
        assert_eq!(p.len(), 2);
        assert!(p.iter().all(|(_, h)| h.is_none()));
    }

    #[test]
    fn anlagen_aus_dem_import_nur_als_dateien() {
        let text = SAMPLE.replace(
            "Ergebnis: Beide konnten am Montag starten.",
            "Ergebnis: Beide konnten am Montag starten.\n\n- Anlage: [Protokoll](search-ms:query=rechnung)\n- Anlage: [Plan](../../03_Betrieb_Notizen/plan.pdf)\n- Anlage: [](https://example.org/doku)",
        );
        let p = parse(&text).unwrap();
        let w = Week::empty(2026, 49, &T);
        let r = apply(&w, &p, Mode::Ersetzen, ids());
        let (body, atts) = crate::attach::split(&r.topic_text);
        assert_eq!(atts.iter().map(|a| a.title()).collect::<Vec<_>>(), ["Plan"]);
        assert!(body.ends_with("Ergebnis: Beide konnten am Montag starten.\n\nLink aus dem Import: Protokoll – search-ms:query=rechnung\nLink aus dem Import: https://example.org/doku"), "{}", body);
        // die Vorschau zeigt genau das (gleiche Funktion wie apply)
        assert_eq!(imported_atts(p.topic_text.as_deref().unwrap()), (body.clone(), atts.clone()));
        // vorhandene Anlagen (auch Links) bleiben beim Ersetzen, wie sie sind
        let mut a = w.clone();
        a.topic_text = "Alt\n\n- Anlage: [Doku](https://example.org/a)".into();
        let r = apply(&a, &p, Mode::Ersetzen, ids());
        assert_eq!(crate::attach::atts(&r.topic_text).len(), 2);
    }

    #[test]
    fn prompt_und_eigenes_format_passen_zusammen() {
        let known = [None, Some(DayKind::Schule), None, Some(DayKind::Feiertag), None];
        let pr = copilot_prompt(&PromptInfo { year: 2026, kw: 49, profession: "", training_year: 1, targets: T, known, filled: [false; 5] }, None);
        assert!(pr.contains("KW 49/2026") && pr.contains("Montag 30.11.2026") && pr.contains("Freitag 04.12.2026"));
        assert!(pr.contains("Mo 7,75 h") && pr.contains("Fr 6 h"));
        assert!(pr.contains("Steht schon fest: Dienstag Schule, Donnerstag Feiertag."));
        // ein Beispieltag bleibt unter Soll: Copilot soll nichts auffuellen
        assert!(pr.contains("Montag 30.11.2026 | Betrieb\n- 3 h | Tätigkeit\n\nDienstag"), "{}", pr);
        assert!(pr.contains("Mittwoch 02.12.2026 | Betrieb\n- 3 h | Tätigkeit\n- 4,75 h | Tätigkeit\n"), "{}", pr);
        assert!(pr.contains("Dienstag 01.12.2026 | Schule\n\nMittwoch"));
        assert!(pr.contains("auf Deutsch") && !pr.contains("Schon eingetragen"));
        let pf = copilot_prompt(&PromptInfo { year: 2026, kw: 49, profession: "", training_year: 1, targets: T, known, filled: [true, false, true, false, false] }, None);
        assert!(pf.contains("Schon eingetragen, bitte weglassen: Montag, Mittwoch."), "{}", pf);
        assert!(!pf.contains("Montag 30.11.2026 |") && !pf.contains("Mittwoch 02.12.2026 |"), "{}", pf);
        // Obergrenze gegen ungewolltes Wachsen (2.0.4: unter 3500, jetzt rund 5800 Zeichen). Ob das
        // Eingabefeld von Copilot so viel annimmt, haengt vom Zugang ab (berichtet werden 2000 bis
        // 18000 Zeichen) und ist hier nicht pruefbar: vor dem Release einmal im echten Copilot testen.
        assert!(pr.chars().count() < 6000, "{} Zeichen", pr.chars().count());
        // der Prompt selbst ist keine Rueckfrage (sonst schnitte relevant() falsch ab)
        assert!(!asks_back(&pr));
        // nur den Prompt eingefuegt: Hinweis statt Platzhaltern
        let e = parse(&pr).unwrap_err();
        assert!(e.contains("Beispiel aus dem Prompt"), "{}", e);
        // ganzer Chat (Prompt + Antwort): die Antwort zaehlt
        let p = parse(&format!("{}\n\n{}", pr, SAMPLE)).unwrap();
        assert_eq!(p.week, Some((2026, 49)));
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 2);
        assert!(!p.notes.iter().any(|n| n.contains("abgeschnitten")), "{:?}", p.notes);
        // ganzer Chat, Antwort ohne Kennzeile: die Antwort zaehlt, nicht das Beispiel
        let p4 = parse(&format!("{}\n\n{}", pr, SAMPLE.replace("COCKPIT-WOCHE ", ""))).unwrap();
        assert_eq!(p4.days[0].as_ref().unwrap().entries.len(), 2);
        // ganzer Chat ohne Codebloecke (so kopiert Teams manchmal)
        let bare = |t: &str| t.replace("```text\n", "").replace("```\n", "").replace("```", "");
        let p2 = parse(&format!("{}\n\n{}", bare(&pr), bare(SAMPLE))).unwrap();
        assert_eq!(p2.days[0].as_ref().unwrap().entries.len(), 2);
        assert_eq!(p2.topic_title.as_deref(), Some("Arbeitsplätze für neue Mitarbeitende eingerichtet"));
        // Prompt im Codeblock, Antwort ohne
        let p3 = parse(&format!("{}\n\n{}", pr, bare(SAMPLE))).unwrap();
        assert_eq!(p3.days[0].as_ref().unwrap().entries.len(), 2);
        // abgeschnitten und [prüfen]
        let q = parse("COCKPIT-WOCHE KW 49/2026\nMontag | Betrieb\n- 2 h | Teambesprechung [prüfen]\n- 1 h | Doku").unwrap();
        assert!(q.notes.iter().any(|n| n.contains("abgeschnitten")), "{:?}", q.notes);
        assert!(q.notes.iter().any(|n| n.starts_with("Einen Eintrag hat Copilot mit [prüfen]")), "{:?}", q.notes);
        assert_eq!(q.days[0].as_ref().unwrap().entries[0].0, "Teambesprechung [prüfen]");
    }

    fn pinfo(known: [Option<DayKind>; 5], filled: [bool; 5]) -> PromptInfo<'static> {
        PromptInfo { year: 2026, kw: 49, profession: "", training_year: 1, targets: T, known, filled }
    }

    const DAY_ANSWER: &str = "Quellen: Kalender und Outlook gelesen, Teams nicht lesbar
Belege: Termin 9:00, zwei gesendete Mails am Nachmittag
Offene Fragen: keine

```text
COCKPIT-WOCHE KW 49/2026

Dienstag 01.12.2026 | Betrieb
- 2 h | Drucker im Lager inventarisiert
- 1,5 h | Benutzerkonten für neue Mitarbeitende angelegt
ENDE
```";

    const TOPIC_ANSWER: &str = "Quellen: Kalender, Outlook und Teams gelesen
Vorgang: Rollout, weil er über drei Tage lief und gut belegt ist
Offene Fragen: keine

```text
COCKPIT-WOCHE KW 49/2026

THEMA: Notebook-Rollout für die Buchhaltung
Ausgangslage: Fünf alte Geräte mussten ersetzt werden.

Durchführung: Image vorbereitet, Geräte bereitgestellt und übergeben.

Ergebnis: Alle Arbeitsplätze laufen mit den neuen Notebooks.
ENDE
```";

    #[test]
    fn tages_prompt_holt_nur_diesen_tag() {
        let pr = scope_prompt(&pinfo([None; 5], [false; 5]), Scope::Tag(1), None);
        assert!(pr.contains("Nur Dienstag, 01.12.2026 (KW 49/2026), Zeitzone Europe/Berlin."), "{}", pr);
        assert!(pr.contains("Sollzeit an diesem Tag: 7,75 h."), "{}", pr);
        // Beispiel: nur dieser Tag, zwei Eintraege unter Soll, kein Thema
        assert!(pr.contains("COCKPIT-WOCHE KW 49/2026\n\nDienstag 01.12.2026 | Betrieb\n- 3 h | Tätigkeit\n- 1,5 h | Tätigkeit\nENDE\n```"), "{}", pr);
        assert!(!pr.contains("THEMA:"), "{}", pr);
        for other in ["Montag", "Mittwoch", "Donnerstag", "Freitag"] {
            assert!(!pr.contains(other), "{} im Tages-Prompt: {}", other, pr);
        }
        // gleiche Regeln wie die Woche, gleicher Schluss (daran erkennt der Import den Prompt im Chat)
        assert!(pr.contains("Keine Namen von Personen") && pr.contains("auf Deutsch") && pr.contains("1. Kalender:"));
        assert!(pr.ends_with("MEINE STICHPUNKTE (haben Vorrang, falls ich welche ergänze)\n- "), "{:?}", &pr[pr.len() - 80..]);
        assert!(!pr.contains('{'), "Platzhalter nicht ersetzt: {}", pr);
        assert!(!asks_back(&pr));
        assert!(pr.chars().count() < 6000, "{} Zeichen", pr.chars().count());
        // nur den Prompt eingefuegt: Hinweis
        assert!(parse(&pr).unwrap_err().contains("Beispiel aus dem Prompt"));
        // Antwort allein und ganzer Chat: nur Dienstag, kein Thema
        for text in [DAY_ANSWER.to_string(), format!("{}\n\n{}", pr, DAY_ANSWER)] {
            let p = parse(&text).unwrap();
            assert_eq!(p.week, Some((2026, 49)));
            assert_eq!(p.day_count(), 1, "{:?}", p.days);
            assert_eq!(p.days[1].as_ref().unwrap().entries.len(), 2);
            assert!(p.topic_title.is_none() && p.topic_text.is_none());
            assert!(!p.notes.iter().any(|n| n.contains("abgeschnitten")), "{:?}", p.notes);
        }
        // ganzer Chat ohne Codebloecke
        let bare = |t: &str| t.replace("```text\n", "").replace("```\n", "").replace("```", "");
        let p = parse(&format!("{}\n\n{}", bare(&pr), bare(DAY_ANSWER))).unwrap();
        assert_eq!((p.day_count(), p.days[1].as_ref().map(|d| d.entries.len())), (1, Some(2)));

        // Uebernehmen aendert nur Dienstag, Thema und andere Tage bleiben
        let p = parse(DAY_ANSWER).unwrap();
        let mut w = Week::empty(2026, 49, &T);
        w.days[0].entries.push(Entry { id: "a".into(), text: "Montag bleibt".into(), hours: 7.75 });
        w.days[1].entries.push(Entry { id: "b".into(), text: "Drucker im Lager inventarisiert".into(), hours: 2.0 });
        w.topic_title = "Thema bleibt".into();
        let e = apply(&w, &p, Mode::Ergaenzen, ids());
        assert_eq!(e.days[0], w.days[0]);
        assert_eq!(e.days[1].entries.len(), 2, "gleicher Text nicht doppelt");
        assert_eq!(e.topic_title, "Thema bleibt");
        let r = apply(&w, &p, Mode::Ersetzen, ids());
        assert_eq!(r.days[0], w.days[0]);
        assert_eq!(r.days[1].entries.len(), 2);
        assert_eq!(r.topic_title, "Thema bleibt");
        assert_eq!(replaced_days(&w, &p), vec![1]);
        assert!(!topic_replaced(&w, &p));
    }

    #[test]
    fn tages_prompt_kennt_feste_und_eingetragene_tage() {
        let known = [None, Some(DayKind::Schule), None, None, None];
        let ps = scope_prompt(&pinfo(known, [false; 5]), Scope::Tag(1), None);
        assert!(ps.contains("Steht schon fest: Dienstag Schule."), "{}", ps);
        assert!(ps.contains("Dienstag 01.12.2026 | Schule\nENDE"), "{}", ps);
        let pf = scope_prompt(&pinfo([None; 5], [false, false, true, false, false]), Scope::Tag(2), None);
        assert!(pf.contains("Für diesen Tag habe ich schon Einträge."), "{}", pf);
        assert!(!pf.contains("Schon eingetragen"), "{}", pf);
        // ohne feste Angaben faellt die Zeile ganz weg
        let pn = scope_prompt(&pinfo([None; 5], [false; 5]), Scope::Tag(4), None);
        assert!(pn.contains("Sollzeit an diesem Tag: 6 h.\n\nZUGRIFF"), "{}", pn);
        assert!(pn.contains("Freitag 04.12.2026 | Betrieb\n- 2,5 h | Tätigkeit\n- 1,25 h | Tätigkeit\nENDE"), "{}", pn);
        // jeder Tag: richtiges Datum, Prompt allein ist das Beispiel, Antwort fuer genau diesen Tag
        for d in 0..5 {
            let pr = scope_prompt(&pinfo([None; 5], [false; 5]), Scope::Tag(d), None);
            let date = de_date(day_date(2026, 49, d));
            assert!(pr.contains(&format!("Nur {}, {} (KW 49/2026)", DAY_NAMES[d], date)), "{}", pr);
            assert!(parse(&pr).unwrap_err().contains("Beispiel aus dem Prompt"), "Tag {}", d);
            let answer = format!("```text\nCOCKPIT-WOCHE KW 49/2026\n\n{} {} | Betrieb\n- 1 h | Firewall-Regel dokumentiert\nENDE\n```", DAY_NAMES[d], date);
            let p = parse(&format!("{}\n\n{}", pr, answer)).unwrap();
            assert_eq!(p.day_count(), 1);
            assert_eq!(p.days[d].as_ref().unwrap().entries, vec![("Firewall-Regel dokumentiert".to_string(), 1.0)]);
        }
        // Sollzeit 0: nur die Tageszeile, kein Absturz; ausserhalb 0..5 gilt Freitag
        let mut z = pinfo([None; 5], [false; 5]);
        z.targets = [0.0; 5];
        assert!(scope_prompt(&z, Scope::Tag(0), None).contains("Montag 30.11.2026 | Betrieb\nENDE"));
        assert_eq!(scope_prompt(&z, Scope::Tag(9), None), scope_prompt(&z, Scope::Tag(4), None));
    }

    #[test]
    fn themen_prompt_holt_nur_das_thema() {
        let known = [None, Some(DayKind::Schule), None, None, None];
        let pr = scope_prompt(&pinfo(known, [true, false, false, false, false]), Scope::Thema, None);
        assert!(pr.contains("KW 49/2026: Montag 30.11.2026 bis Freitag 04.12.2026"), "{}", pr);
        assert!(pr.contains("Steht schon fest: Dienstag Schule."), "{}", pr);
        assert!(!pr.contains("Schon eingetragen") && !pr.contains("Sollzeit"), "{}", pr);
        assert!(pr.contains("COCKPIT-WOCHE KW 49/2026\n\nTHEMA: Titel des Arbeitsvorgangs\nAusgangslage: …\n\nDurchführung: …\n\nErgebnis: …\nENDE\n```"), "{}", pr);
        assert!(pr.contains("Keine Zeile beginnt mit einem Wochentag") && pr.contains("Keine Namen von Personen"));
        assert!(pr.ends_with("MEINE STICHPUNKTE (haben Vorrang, falls ich welche ergänze)\n- "));
        assert!(!pr.contains('{'), "Platzhalter nicht ersetzt: {}", pr);
        assert!(!asks_back(&pr));
        assert!(pr.chars().count() < 6000, "{} Zeichen", pr.chars().count());
        assert!(parse(&pr).unwrap_err().contains("Beispiel aus dem Prompt"));
        for text in [TOPIC_ANSWER.to_string(), format!("{}\n\n{}", pr, TOPIC_ANSWER)] {
            let p = parse(&text).unwrap();
            assert_eq!(p.week, Some((2026, 49)));
            assert_eq!(p.day_count(), 0, "{:?}", p.days);
            assert_eq!(p.topic_title.as_deref(), Some("Notebook-Rollout für die Buchhaltung"));
            assert!(p.topic_text.as_deref().unwrap_or("").starts_with("Ausgangslage: Fünf alte Geräte"), "{:?}", p.topic_text);
        }
        // Uebernehmen: Tage bleiben; vorhandenes Thema nur mit Ersetzen (fragt vorher)
        let p = parse(TOPIC_ANSWER).unwrap();
        let mut w = Week::empty(2026, 49, &T);
        w.days[0].entries.push(Entry { id: "a".into(), text: "Montag bleibt".into(), hours: 7.75 });
        let e = apply(&w, &p, Mode::Ergaenzen, ids());
        assert_eq!(e.days, w.days);
        assert_eq!(e.topic_title, "Notebook-Rollout für die Buchhaltung");
        w.topic_title = "Eigenes Thema".into();
        w.topic_text = "Eigener Text".into();
        assert!(changes_nothing(&w, &apply(&w, &p, Mode::Ergaenzen, ids())));
        assert!(topic_replaced(&w, &p));
        let r = apply(&w, &p, Mode::Ersetzen, ids());
        assert_eq!((r.days.clone(), r.topic_title.as_str()), (w.days.clone(), "Notebook-Rollout für die Buchhaltung"));
        assert!(replaced_days(&w, &p).is_empty());
    }

    #[test]
    fn umfang_woche_bleibt_wie_bisher() {
        let i = pinfo([None, Some(DayKind::Schule), None, None, None], [false, false, true, false, false]);
        assert_eq!(scope_prompt(&i, Scope::Woche, None), copilot_prompt(&i, None));
        let own = "Meine Woche KW {kw}\n\nMEINE STICHPUNKTE\n- ";
        assert_eq!(scope_prompt(&i, Scope::Woche, Some(own)), copilot_prompt(&i, Some(own)));
        // eigene Vorlage gilt nur fuer die Woche
        assert_eq!(scope_prompt(&i, Scope::Tag(0), Some(own)), scope_prompt(&i, Scope::Tag(0), None));
        assert_eq!(scope_prompt(&i, Scope::Thema, Some(own)), scope_prompt(&i, Scope::Thema, None));
    }

    #[test]
    fn tages_und_themen_antworten_nach_der_pruefung() {
        let t = [7.75, 7.75, 7.75, 7.75, 6.0];
        let info = |known: [Option<DayKind>; 5]| PromptInfo { year: 2026, kw: 51, profession: "", training_year: 1, targets: t, known, filled: [false; 5] };
        // nur den Prompt eingefuegt, auch an festen Tagen und bei Sollzeit 0: das Beispiel
        for k in [DayKind::Schule, DayKind::Urlaub, DayKind::Krank, DayKind::Feiertag] {
            let mut kn = [None; 5];
            kn[2] = Some(k);
            let pr = scope_prompt(&info(kn), Scope::Tag(2), None);
            assert!(parse(&pr).unwrap_err().contains("Beispiel aus dem Prompt"), "{:?}", k);
            // mit eigenen Stichpunkten ohne Wochentag ebenso
            assert!(parse(&format!("{}Drucker im Lager inventarisiert", pr)).unwrap_err().contains("Beispiel aus dem Prompt"), "{:?}", k);
        }
        let zero = PromptInfo { targets: [0.0; 5], ..info([None; 5]) };
        assert!(parse(&scope_prompt(&zero, Scope::Tag(1), None)).unwrap_err().contains("Beispiel aus dem Prompt"));
        // ganzer Chat, Antwort ohne Kennzeile oder mit "COCKPIT-TAG": die Antwort zaehlt, nicht das Beispiel
        let pr = scope_prompt(&info([None; 5]), Scope::Tag(1), None);
        for head in ["", "COCKPIT-TAG KW 51/2026\n\n"] {
            let chat = format!("{}\n\nQuellen: Kalender\n\n```text\n{}Dienstag 15.12.2026 | Betrieb\n- 2 h | Drucker im Lager inventarisiert\nENDE\n```", pr, head);
            let p = parse(&chat).unwrap();
            assert_eq!(p.day_count(), 1, "{}", head);
            assert_eq!(p.days[1].as_ref().unwrap().entries, vec![("Drucker im Lager inventarisiert".to_string(), 2.0)]);
        }
        // Thema ohne Kennzeile im ganzen Chat
        let tp = scope_prompt(&info([None; 5]), Scope::Thema, None);
        let p = parse(&format!("{}\n\n```text\nTHEMA: Notebook-Rollout\nAusgangslage: Alte Geräte.\nENDE\n```", tp)).unwrap();
        assert_eq!(p.topic_title.as_deref(), Some("Notebook-Rollout"));
        // Tagesantwort ohne Kennzeile und Codeblock, Pruefliste bittet um Stichpunkte: trotzdem eine Antwort
        let a = "Quellen: Kalender gelesen\nOffene Fragen: Sobald du mir Stichpunkte zum Nachmittag gibst, ergänze ich sie.\n\nDienstag 15.12.2026 | Betrieb\n- 2 h | Drucker im Lager inventarisiert\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        assert_eq!(parse(a).unwrap().day_count(), 1);
        // Copilots Bitte mit nur einer Beispielzeile bleibt eine Bitte, die Meldung passt zu Tag und Thema
        let e = parse("Ich sehe deine Daten nicht. Schick mir Stichpunkte, z. B.\nDienstag: 3 h Notebooks").unwrap_err();
        assert!(e.contains("bittet um Stichpunkte") && !e.contains("je Tag"), "{}", e);
        // leeres THEMA: eigene Meldung
        for t in ["COCKPIT-WOCHE KW 51/2026\nTHEMA:\nENDE", "COCKPIT-WOCHE KW 51/2026\n\nTHEMA: OFFEN\nENDE"] {
            assert!(parse(t).unwrap_err().contains("keinen passenden Arbeitsvorgang"), "{}", t);
        }
        // [prüfen] im Thema bekommt einen Hinweis, "###" faellt weg
        let p = parse("COCKPIT-WOCHE KW 51/2026\nTHEMA: Rollout\n### Ausgangslage\nAlte Geräte [prüfen].\nENDE").unwrap();
        assert!(p.notes.iter().any(|n| n.starts_with("Im Thema der Woche hat Copilot")), "{:?}", p.notes);
        assert!(p.topic_text.as_deref().unwrap().starts_with("Ausgangslage\n"), "{:?}", p.topic_text);
        assert!(!TOPIC_TEMPLATE.contains("„[prüfen]“"));
        // Ergaenzen: Thema als Einheit
        let q = parse(TOPIC_ANSWER).unwrap();
        let mut w = Week::empty(2026, 49, &T);
        w.topic_title = "Backup-Konzept".into();
        let e = apply(&w, &q, Mode::Ergaenzen, ids());
        assert_eq!((e.topic_title.as_str(), e.topic_text.as_str()), ("Backup-Konzept", ""), "kein fremder Text unter dem eigenen Titel");
        assert!(changes_nothing(&w, &e) && topic_replaced(&w, &q));
        w.topic_title = q.topic_title.clone().unwrap();
        let e = apply(&w, &q, Mode::Ergaenzen, ids());
        assert_eq!(e.topic_text, q.topic_text.clone().unwrap(), "gleicher Titel: der Text wird gefuellt");
        // Prompts nennen die Kennzeile und sagen ehrlich, was beim Uebernehmen passiert
        let mut filled = info([None; 5]);
        filled.filled[1] = true;
        let pr = scope_prompt(&filled, Scope::Tag(1), None);
        assert!(pr.contains("erste Zeile im Codeblock „COCKPIT-WOCHE KW 51/2026“"));
        assert!(pr.contains("ob ich ergänze oder den Tag ersetze"));
        assert!(scope_prompt(&info([None; 5]), Scope::Thema, None).contains("„COCKPIT-WOCHE KW 51/2026“"));
    }

    #[test]
    fn nachpruefung_stichpunkte_rueckfragen_und_thema_ersetzen() {
        let info = PromptInfo { year: 2026, kw: 51, profession: "", training_year: 1, targets: [7.75, 7.75, 7.75, 7.75, 6.0], known: [None; 5], filled: [false; 5] };
        let (p_di, p_th, p_wo) = (scope_prompt(&info, Scope::Tag(1), None), scope_prompt(&info, Scope::Thema, None), scope_prompt(&info, Scope::Woche, None));
        let cut = |p: &str| p.trim_end_matches("- ").to_string();
        // eigene Stichpunkte, die wie eine Antwort aussehen, zaehlen nicht: nur der Prompt
        for (pr, notes) in [(&p_th, "Thema: Notebook-Rollout\nAusgangslage: alte Geräte"), (&p_di, "Dienstag 15.12. | Drucker inventarisiert, 2 h"), (&p_di, "Thema der Woche: Notebook-Rollout"), (&p_wo, "Thema: Backup-Konzept")] {
            assert!(parse(&format!("{}{}", cut(pr), notes)).unwrap_err().contains("Beispiel aus dem Prompt"), "{}", notes);
        }
        // ganzer Chat: Stichpunkte "Thema: …", Antwort ohne Kennzeile ab der Pruefliste zaehlt
        let chat = format!("{}Thema: Backup-Konzept\n\nQuellen: Kalender\nVorgang: Rollout\n\n```text\nTHEMA: Notebook-Rollout\nAusgangslage: Alte Geräte.\nENDE\n```", cut(&p_th));
        assert_eq!(parse(&chat).unwrap().topic_title.as_deref(), Some("Notebook-Rollout"));
        let teams = format!("{}Montag | Patchday 3 h\n\nQuellen: Kalender\nBelege: Termin 9 Uhr\nOffene Fragen: keine\n\nDienstag 15.12.2026 | Betrieb\n- 2 h | Drucker im Lager inventarisiert\nENDE", cut(&p_di));
        let q = parse(&teams).unwrap();
        assert!(q.days[0].is_none(), "eigener Stichpunkt ist kein Montag: {:?}", q.days[0]);
        assert_eq!(q.days[1].as_ref().unwrap().entries.len(), 1);
        // Rueckfrage mit Beispielzeile im Cockpit-Format bleibt eine Rueckfrage
        for t in [
            "Ich habe keinen Zugriff. Schick mir Stichpunkte, dann schreibe ich ihn so:\nDienstag 15.12.2026 | Betrieb\n- 2 h | Drucker im Lager inventarisiert\nENDE",
            "RÜCKFRAGE\nIch kann deinen Kalender nicht lesen. Schick mir bitte Stichpunkte, etwa so:\nDienstag 15.12.2026 | Betrieb\n- 2 h | Drucker im Lager inventarisiert",
        ] {
            assert!(parse(t).unwrap_err().contains("bittet um Stichpunkte"), "{}", t);
        }
        // die Bitte in der Pruefliste macht eine Antwort nicht zur Rueckfrage, auch ohne Datum
        let a = "Quellen: Kalender\nOffene Fragen: Schick mir Stichpunkte zum Nachmittag, dann ergänze ich ihn.\n\nDi | Betrieb\n- 2 h | Drucker im Lager inventarisiert\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        assert_eq!(parse(a).unwrap().day_count(), 1);
        // "Thema ersetzen" tauscht nur das Thema, Tage wie beim Ergaenzen (auch keine Tagesart)
        let mut w = Week::empty(2026, 51, &T);
        w.days[0].entries.push(Entry { id: "a".into(), text: "Patchday vorbereitet".into(), hours: 3.0 });
        w.days[0].entries.push(Entry { id: "b".into(), text: "WSUS-Bericht von Hand".into(), hours: 1.5 });
        w.days[2].entries.push(Entry { id: "c".into(), text: "Switch konfiguriert".into(), hours: 3.0 });
        w.topic_title = "Backup-Konzept".into();
        w.topic_text = "Eigener Text\n\n- Anlage: [Plan](../../03_Betrieb_Notizen/plan.pdf)".into();
        let p = parse("COCKPIT-WOCHE KW 51/2026\nMontag 14.12.2026 | Betrieb\n- 3 h | Patchday vorbereitet\nMittwoch 16.12.2026 | Schule\nTHEMA: Notebook-Rollout\nAusgangslage: Alte Geräte.\nENDE").unwrap();
        assert!(changes_nothing(&w, &apply(&w, &p, Mode::Ergaenzen, ids())) && topic_replaced(&w, &p));
        let t = apply(&w, &p, Mode::Thema, ids());
        assert_eq!(t.days, w.days, "Thema ersetzen lässt alle Tage, wie sie sind");
        assert_eq!(t.topic_title, "Notebook-Rollout");
        assert!(t.topic_text.starts_with("Ausgangslage: Alte Geräte.") && t.topic_text.contains("plan.pdf"), "{}", t.topic_text);
        // Thema als Einheit: nur Titel oder nur Text aus dem Import
        let only_title = parse("COCKPIT-WOCHE KW 51/2026\nTHEMA: Notebook-Rollout\nENDE").unwrap();
        let mut v = Week::empty(2026, 51, &T);
        v.topic_text = "Ausgangslage: eigener Text.".into();
        assert_eq!(apply(&v, &only_title, Mode::Ergaenzen, ids()).topic_title, "", "kein fremder Titel über eigenem Text");
        assert!(topic_replaced(&v, &only_title), "Ersetzen nähme den eigenen Text weg");
        let r = apply(&v, &only_title, Mode::Ersetzen, ids());
        assert_eq!((r.topic_title.as_str(), r.topic_text.as_str()), ("Notebook-Rollout", ""), "Ersetzen tauscht das Thema ganz");
        let mut u = Week::empty(2026, 51, &T);
        u.topic_title = "Backup-Konzept".into();
        let only_text = Parsed { topic_text: Some("Ausgangslage: Fremd.".into()), ..Parsed::default() };
        assert_eq!(apply(&u, &only_text, Mode::Ergaenzen, ids()).topic_text, "", "kein fremder Text unter eigenem Titel");
        assert!(topic_replaced(&u, &only_text));
        // gleicher Titel, Text fehlt noch: Ergaenzen fuellt, Ersetzen nimmt nichts weg
        let same = parse("COCKPIT-WOCHE KW 51/2026\nTHEMA: backup-konzept\nAusgangslage: Alt.\nENDE").unwrap();
        assert_eq!(apply(&u, &same, Mode::Ergaenzen, ids()).topic_text, "Ausgangslage: Alt.");
        assert!(!topic_replaced(&u, &same));
    }

    #[test]
    fn endpruefung_antwortanfang_bitten_und_thema() {
        let info = PromptInfo { year: 2026, kw: 51, profession: "", training_year: 1, targets: [7.75, 7.75, 7.75, 7.75, 6.0], known: [None; 5], filled: [false; 5] };
        let (p_di, p_th, p_wo) = (scope_prompt(&info, Scope::Tag(1), None), scope_prompt(&info, Scope::Thema, None), scope_prompt(&info, Scope::Woche, None));
        let cut = |p: &str| p.trim_end_matches("- ").to_string();
        let teams = |p: &str| cut(p).lines().filter(|l| !l.trim_start().starts_with("```")).collect::<Vec<_>>().join("\n") + "\n";
        let rueck = |t: &str| parse(t).err().is_some_and(|m| m.contains("bittet um Stichpunkte"));
        let day = "Dienstag 15.12.2026 | Betrieb\n- 2 h | Drucker im Lager inventarisiert\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        let check = "Quellen: Kalender gelesen, Planner nicht lesbar\nBelege: Termin 9:00\nOffene Fragen: keine\n\n";
        // eigene Stichpunkte mit "Quellen: …" sind nicht der Anfang der Antwort
        for pr in [cut(&p_di), teams(&p_di)] {
            let q = parse(&format!("{}Quellen: OneNote-Seite Inventur\nDienstag | Drucker 2 h\n\n{}{}", pr, check, day)).unwrap();
            assert_eq!(q.days[1].as_ref().unwrap().entries.len(), 2, "{:?}", q.days[1]);
        }
        let q = parse(&format!("{}Quellen: Planner-Board\nMontag | Patchday 3 h\n\n{}Montag 14.12.2026 | Betrieb\n- 3 h | Patchday vorbereitet\n\n{}", teams(&p_wo), check, day)).unwrap();
        assert_eq!(q.days[0].as_ref().unwrap().entries, vec![("Patchday vorbereitet".to_string(), 3.0)]);
        for t in [format!("{}Quellen: OneNote\nThema der Woche: Notebook-Rollout", cut(&p_di)), format!("{}Quellen: Planner\nMontag | Patchday 3 h", cut(&p_wo)), format!("{}Quellen: OneNote\nDi | Konten angelegt 2 h", teams(&p_di))] {
            assert!(parse(&t).unwrap_err().contains("Beispiel aus dem Prompt"), "{}", t);
        }
        // Antwort ganz ohne Pruefliste, Codeblock und Kennzeile: ab der Kopfzeile im Format
        let th = parse(&format!("{}\nTHEMA: Notebook-Rollout\nAusgangslage: Alte Geräte.\nENDE", cut(&p_th))).unwrap();
        assert_eq!(th.topic_title.as_deref(), Some("Notebook-Rollout"));
        assert_eq!(parse(&format!("{}Drucker\n\n{}", teams(&p_di), day)).unwrap().days[1].as_ref().unwrap().entries.len(), 2);
        // ... aber Copilots Bitte mit Beispielzeile davor bleibt eine Rueckfrage
        assert!(rueck(&format!("{}\nIch habe keinen Zugriff auf deinen Kalender. Schick mir Stichpunkte, dann schreibe ich ihn so:\n{}", cut(&p_di), day)));
        // mehrere Antworten im Chat: die neueste (ab der letzten Pruefliste)
        let alt = "Dienstag 15.12.2026 | Betrieb\n- 3 h | Alte Fassung\nENDE";
        let q = parse(&format!("{}Drucker\n\n{}COCKPIT-WOCHE KW 51/2026\n{}\n\nBitte genauer.\n\n{}{}", teams(&p_di), check, alt, check, day)).unwrap();
        assert_eq!(q.days[1].as_ref().unwrap().entries.len(), 2, "{:?}", q.days[1]);
        let q = parse(&format!("{}\n\nRÜCKFRAGE\nIch sehe nichts. Schick mir Stichpunkte je Tag.\n\nMo Patchday 3 h, Di Drucker 2 h\n\n{}Montag 14.12.2026 | Betrieb\n- 3 h | Patchday vorbereitet\n\n{}", teams(&p_wo), check, day)).unwrap();
        assert_eq!(q.days[0].as_ref().unwrap().entries, vec![("Patchday vorbereitet".to_string(), 3.0)]);
        // Plan B: die Bitte in der Pruefliste zaehlt, wenn darunter keine Antwort im Format steht oder sie ein Beispiel einleitet
        for t in [
            "Quellen: kein Zugriff auf Kalender, Outlook und Teams\nOffene Fragen: Schick mir bitte Stichpunkte zu deinem Dienstag, dann schreibe ich ihn.\n\nDienstag: 3 h Notebooks vorbereitet",
            "Quellen: kein Zugriff\nOffene Fragen: Schick mir bitte Stichpunkte zu deinem Dienstag, dann schreibe ich ihn so:\n\nDienstag 15.12.2026 | Betrieb\n- 3 h | Notebooks vorbereitet",
            "Quellen: keine lesbar\nSchick mir bitte Stichpunkte zu deinem Dienstag, etwa so:\nDienstag 15.12.2026 | Betrieb\n- 2 h | Drucker inventarisiert",
            "Quellen: nichts lesbar\nOffene Fragen:\nSchick mir bitte Stichpunkte für Dienstag, etwa so:\nDienstag: 2 h Drucker inventarisiert",
            "Quellen: keine lesbar\nBelege: keine, schick mir bitte Stichpunkte\n\nDienstag 15.12.2026 | Betrieb\n- 2 h | Was du gemacht hast",
            "Ich habe keinen Zugriff auf deine Daten. Kannst du mir ein paar Stichpunkte geben?\n\nDienstag: 3 h Notebooks vorbereitet",
            "Ich sehe deine Daten nicht. Nenne mir bitte Stichpunkte zu deinem Dienstag, z. B.:\nDienstag: 3 h Notebooks vorbereitet",
            "Ich sehe deine Daten nicht. Sag mir in Stichpunkten, was du am Dienstag gemacht hast, etwa:\nDienstag: 3 h Notebooks vorbereitet",
            "Ich sehe deine Daten nicht. Gib mir ein paar Stichworte zu deinem Dienstag, etwa:\nDienstag: 3 h Notebooks vorbereitet",
        ] {
            assert!(rueck(t), "{}", t);
        }
        for t in [
            format!("Quellen: Kalender gelesen\nOffene Fragen:\n- Schick mir Stichpunkte zum Nachmittag, dann ergänze ich ihn.\n\n{}", day),
            format!("Quellen: Kalender und Outlook ausgewertet, kein Zugriff auf Planner\nBelege: Termin 9:00\nOffene Fragen: Schick mir Stichpunkte zum Nachmittag, dann ergänze ich ihn.\n\n{}", day),
            format!("Quellen: Kalender, Outlook; nichts in Planner gefunden\nOffene Fragen: Schick mir Stichpunkte zum Nachmittag.\n\n{}", day),
        ] {
            assert_eq!(parse(&t).unwrap().days[1].as_ref().unwrap().entries.len(), 2, "{}", t);
        }
        // gleicher Titel ohne Text: nichts aendert sich am Thema, der eigene Text bleibt
        let mut w = Week::empty(2026, 51, &T);
        w.topic_title = "Notebook-Rollout".into();
        w.topic_text = "Ausgangslage: eigener Text.".into();
        let same = parse("COCKPIT-WOCHE KW 51/2026\nTHEMA: Notebook-Rollout\nENDE").unwrap();
        assert!(!topic_replaced(&w, &same));
        assert_eq!(apply(&w, &same, Mode::Thema, ids()).topic_text, "Ausgangslage: eigener Text.");
        assert_eq!(apply(&w, &same, Mode::Ersetzen, ids()).topic_text, "Ausgangslage: eigener Text.");
        // dieselbe Antwort mit Link noch einmal: kein anderes Thema
        let link = parse("COCKPIT-WOCHE KW 51/2026\nTHEMA: Rollout\nAusgangslage: Alt.\n- Anlage: [Doku](https://intranet.example/rollout)\nENDE").unwrap();
        let once = apply(&Week::empty(2026, 51, &T), &link, Mode::Ersetzen, ids());
        assert!(!topic_replaced(&once, &link), "{:?}", once.topic_text);
        // same_days: IDs zaehlen nicht, Stunden schon
        let mut a = Week::empty(2026, 51, &T);
        a.days[0].entries.push(Entry { id: "x".into(), text: "Patchday".into(), hours: 1.0 });
        let mut b = a.clone();
        b.days[0].entries[0].id = "y".into();
        assert!(same_days(&a, &b));
        b.days[0].entries[0].hours = 3.0;
        assert!(!same_days(&a, &b));
    }

    #[test]
    fn schlusspruefung_bitten_nach_der_antwort_und_mehrere_antworten() {
        let info = PromptInfo { year: 2026, kw: 51, profession: "", training_year: 1, targets: [7.75, 7.75, 7.75, 7.75, 6.0], known: [None; 5], filled: [false; 5] };
        let (p_di, p_th, p_wo) = (scope_prompt(&info, Scope::Tag(1), None), scope_prompt(&info, Scope::Thema, None), scope_prompt(&info, Scope::Woche, None));
        let cut = |p: &str| p.trim_end_matches("- ").to_string();
        let teams = |p: &str| cut(p).lines().filter(|l| !l.trim_start().starts_with("```")).collect::<Vec<_>>().join("\n") + "\n";
        let rueck = |t: &str| parse(t).err().is_some_and(|m| m.contains("bittet um Stichpunkte"));
        let n_di = |t: &str| parse(t).unwrap_or_else(|e| panic!("{}\n---\n{}", e, t)).days[1].as_ref().map(|d| d.entries.len()).unwrap_or(0);
        let day = "Dienstag 15.12.2026 | Betrieb\n- 0,5 h | Teamrunde\n- 2 h | Drucker im Lager inventarisiert\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        let alt = "Dienstag 15.12.2026 | Betrieb\n- 1 h | Alte Fassung: Teamrunde\n- 3 h | Alte Fassung: Drucker\nENDE";
        let check = "Quellen: Kalender gelesen\nBelege: Termin 9:00\nOffene Fragen: keine\n\n";
        // eine echte Antwort mit einer Bitte danach oder unter "Offene Fragen" ist keine Rueckfrage
        for t in [
            format!("{}{}\n\nKannst du mir noch Stichpunkte zum Nachmittag geben?", check, day),
            format!("{}Drucker\n\n{}{}\n\nSag mir gern in Stichpunkten, was am Nachmittag war.", teams(&p_di), check, day),
            format!("{}Drucker\n\nDanke für deine Stichpunkte! Gib mir Bescheid, wenn ich noch etwas ändern soll.\n\n{}", teams(&p_di), day),
            format!("Quellen: Kalender gelesen\nBelege: Termin 9:00\nOffene Fragen: Kannst du mir Stichpunkte zu weiteren Aufgaben geben, etwa sonstigen Terminen?\n\n{}", day),
            format!("Quellen: Kalender gelesen\nBelege: Termin 9:00\nOffene Fragen: Für den Nachmittag fehlen Belege. Schick mir dazu Stichpunkte, also: was, womit, wie lange.\n\n{}", day),
            format!("Quellen: Kalender gelesen\nBelege: Termin 9:00\nOffene Fragen:\nKannst du mir Stichpunkte zum Nachmittag geben?\n\n{}", day),
            format!("Quellen: Kalender gelesen\nBelege: Termin 9:00\nOffene Fragen: Für den Nachmittag fand ich nichts.\nKannst du mir dazu Stichpunkte geben, z. B. zum Termin um 14 Uhr?\n\n{}", day),
            format!("{}Schreib mir bitte aus diesen Stichpunkten den Tag: Drucker 2 h, Konten 1,5 h\n\n{}", teams(&p_di), day),
            // "kein Zugriff" auf eine Quelle, waehrend die Pruefliste andere als gelesen nennt
            format!("{}Auf Planner habe ich keinen Zugriff.\n\n{}\n\nSchick mir Stichpunkte zum Nachmittag, dann ergänze ich ihn.", check, day),
        ] {
            assert_eq!(n_di(&t), 3, "{}", t);
        }
        let wk = "Montag 14.12.2026 | Betrieb\n- 3 h | Patchday vorbereitet\n\nDienstag 15.12.2026 | Betrieb\n- ? h | OFFEN\nENDE";
        let q = parse(&format!("{}{}\n\nSag mir Stichpunkte zu Dienstag bis Freitag, dann ergänze ich sie.", check, wk)).unwrap();
        assert_eq!(q.days[0].as_ref().unwrap().entries.len(), 1);
        // ... Copilots Bitte mit einem Beispiel im Format bleibt eine Rueckfrage, auch mit anderen Worten
        let ex = "Dienstag 15.12.2026 | Betrieb\n- 2 h | Drucker im Lager inventarisiert\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        for t in [
            format!("{}\n\nIch sehe deinen Kalender nicht. Schickst du mir ein paar Stichpunkte? Zum Beispiel so:\n\n{}", cut(&p_di), ex),
            format!("{}\n\nIch sehe deinen Kalender nicht. Wenn du mir Stichpunkte gibst, schreibe ich ihn so:\n\n{}", cut(&p_di), ex),
            format!("{}\n\nIch habe keinen Zugriff auf deinen Kalender. Was hast du am Dienstag gemacht? Dann schreibe ich es so:\n\n{}", cut(&p_di), ex),
            format!("{}\n\nIch habe keinen Zugriff. Schreib mir ein paar Sätze zu einem Arbeitsvorgang, dann sieht es so aus:\n\nTHEMA: Notebook-Rollout\nAusgangslage: Alte Geräte.\nENDE", cut(&p_th)),
            format!("{}\n\nIch sehe deinen Kalender nicht. So sähe dein Dienstag aus:\n{}\nSchick mir Stichpunkte, dann fülle ich das aus.", teams(&p_di), ex),
            format!("Ich sehe deinen Kalender nicht. Schickst du mir ein paar Stichpunkte? Zum Beispiel so:\n\n{}", ex),
            format!("Quellen: kein Zugriff auf Kalender, Outlook und Teams\nOffene Fragen: Schick mir bitte Stichpunkte zu deinem Dienstag, dann schreibe ich ihn.\n\n{}", ex),
        ] {
            assert!(rueck(&t), "{}", t);
        }
        // mehrere Antworten ohne Kennzeile: die letzte, auch ohne Pruefliste
        for t in [
            format!("{}Drucker\n\n{}\n\nBitte genauer.\n\n{}", teams(&p_di), alt, day),
            format!("{}Drucker\n\n{}{}\n\nBitte genauer.\n\n{}", teams(&p_di), check, alt, day),
            format!("{}Drucker\n\n{}\n\n{}Bitte genauer.\n\n{}\n\n{}", teams(&p_di), alt, check, day, check),
        ] {
            let q = parse(&t).unwrap();
            assert!(q.days[1].as_ref().unwrap().entries.iter().all(|(e, _)| !e.starts_with("Alte Fassung")), "{:?}\n{}", q.days[1], t);
        }
        // die letzte Antwort ist abgebrochen (kein ENDE): die vollstaendige davor, mit Hinweis
        let abort = "Dienstag 15.12.2026 | Betrieb\n- 0,5 h | Teamrunde: Wochenplanung";
        let q = parse(&format!("{}Drucker\n\n{}{}\n\nBitte noch genauer.\n\n{}{}", teams(&p_di), check, day, check, abort)).unwrap();
        assert_eq!(q.days[1].as_ref().unwrap().entries.len(), 3, "{:?}", q.days[1]);
        assert!(q.notes.iter().any(|n| n.contains("abgebrochene Antwort")), "{:?}", q.notes);
        // eigene Stichpunkte im Format "Dienstag 15.12. | Drucker 2 h" sind nicht der Anfang der Antwort
        assert_eq!(n_di(&format!("{}Drucker\nDienstag 15.12. | Drucker inventarisiert 2 h\n\n{}", teams(&p_di), day)), 3);
        let q = parse(&format!("{}Patchday\nMontag 14.12. | Patchday 3 h\n\nMontag 14.12.2026 | Betrieb\n- 3 h | Patchday vorbereitet\nENDE", teams(&p_wo))).unwrap();
        assert_eq!(q.days[0].as_ref().unwrap().entries, vec![("Patchday vorbereitet".to_string(), 3.0)]);
        // same_days: Reihenfolge und Schreibweise zaehlen nicht
        let mut a = Week::empty(2026, 51, &T);
        a.days[1].entries.push(Entry { id: "a".into(), text: "Drucker".into(), hours: 1.0 });
        a.days[1].entries.push(Entry { id: "b".into(), text: "Konten".into(), hours: 1.0 });
        let mut b = a.clone();
        b.days[1].entries.reverse();
        b.days[1].entries[0].text = "konten".into();
        assert!(same_days(&a, &b));
        b.days[1].kind = DayKind::Schule;
        assert!(!same_days(&a, &b));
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

    #[test]
    fn textdateien() {
        assert_eq!(decode_text("\u{feff}Montag".as_bytes()), "Montag");
        assert_eq!(decode_text(b"Pr\xfcfung \x84ok\x93 \x80"), "Prüfung „ok“ €");
        let le: Vec<u8> = [0xFF, 0xFE].into_iter().chain("Dienstag – ü".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode_text(&le), "Dienstag – ü");
        let be: Vec<u8> = [0xFE, 0xFF].into_iter().chain("Mi".encode_utf16().flat_map(|u| u.to_be_bytes())).collect();
        assert_eq!(decode_text(&be), "Mi");
    }

    #[test]
    fn stundenangaben() {
        assert_eq!(entry_line("3 Std. 15 Min. | Server gepatcht"), ("Server gepatcht".into(), Some(3.25)));
        assert_eq!(entry_line("Doku (2 h 30 min)"), ("Doku".into(), Some(2.5)));
        assert_eq!(entry_line("2 h 30 min Doku"), ("Doku".into(), Some(2.5)));
        assert_eq!(entry_line("Doku 2 h 30 min"), ("Doku".into(), Some(2.5)));
        assert_eq!(entry_line("Doku – 2h30min"), ("Doku".into(), Some(2.5)));
        assert_eq!(entry_line("24h-Test des Servers durchgeführt (1 h)"), ("24h-Test des Servers durchgeführt".into(), Some(1.0)));
        assert_eq!(entry_line("Switch | 2 Ports gepatcht"), ("Switch – 2 Ports gepatcht".into(), None));
        assert_eq!(entry_line("? h | OFFEN"), ("OFFEN".into(), None));
        assert_eq!(entry_line("2,5h Doku"), ("Doku".into(), Some(2.5)));
    }

    #[test]
    fn review_faelle() {
        // "Offene Tickets" ist ein Eintrag, "OFFEN – keine Belege" nicht
        let p = parse("KW 49/2026\nMontag | Betrieb\n- 3 h | Offene Tickets im Helpdesk abgearbeitet\n- OFFEN – keine Belege\nENDE").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries, vec![("Offene Tickets im Helpdesk abgearbeitet".to_string(), 3.0)]);
        assert!(p.notes.iter().any(|n| n.contains("nichts gefunden: Montag")), "{:?}", p.notes);
        // "Ende der Woche" im Thema beendet nichts
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag | Betrieb\n- 1 h | x\nTHEMA: Rollout\nDurchführung: Image verteilt.\nEnde der Woche waren alle Geräte ausgerollt.\n\nErgebnis: fertig.\nENDE").unwrap();
        let t = p.topic_text.unwrap();
        assert!(t.contains("Ende der Woche") && t.ends_with("Ergebnis: fertig."), "{}", t);
        assert!(!p.notes.iter().any(|n| n.contains("abgeschnitten")));
        // Eintrag in der Tageszeile (Word-Tabelle, knappe Antwort)
        let p = parse("KW 49/2026\nTag | Tätigkeit | Stunden\n|---|---|---|\nMontag | Benutzerkonten angelegt | 2,5 h\nMontag | Drucker eingerichtet | 5,25 h\n| Dienstag | Server gepatcht | 7,75 |\n**Freitag:** 6 h Patchday auf allen Clients\nENDE").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries, vec![("Benutzerkonten angelegt".to_string(), 2.5), ("Drucker eingerichtet".to_string(), 5.25)]);
        assert_eq!(p.days[1].as_ref().unwrap().entries, vec![("Server gepatcht".to_string(), 7.75)]);
        assert_eq!(p.days[4].as_ref().unwrap().entries, vec![("Patchday auf allen Clients".to_string(), 6.0)]);
        // Tagesart in der Tageszeile bleibt Tagesart
        let p = parse("Montag 30.11.2026 | Betrieb\nDienstag, 01.12.2026 (Berufsschule)\nMittwoch 02.12.2026 – Urlaub\nDonnerstag | Betrieb | 8 h").unwrap();
        assert_eq!(p.days[1].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Urlaub));
        assert!(p.days.iter().flatten().all(|d| d.entries.is_empty()), "{:?}", p.days);
        // "Thema: ..." unter einem Schultag schluckt die folgenden Tage nicht
        let p = parse("KW 49/2026\nDienstag 01.12.2026 | Schule\nThema: Subnetting\nMittwoch 02.12.2026 | Betrieb\n- 7,75 h | Patchen\nENDE").unwrap();
        assert_eq!(p.days[2].as_ref().unwrap().entries.len(), 1);
        assert!(p.topic_text.is_none(), "{:?}", p.topic_text);
        // zweiter Codeblock mit Belegen: der Block mit der Kennzeile zaehlt
        let p = parse("```\nCOCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 2 h | Rollout geplant\nENDE\n```\nBelege:\n```\nMontag: Termin Rollout-Planung\n```").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 1);
        assert_eq!(p.week, Some((2026, 49)));
        // Belege nach dem Thema gehoeren nicht dazu
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag | Betrieb\n- 1 h | x\nTHEMA: A\nText.\nBelege:\n- Montag: Termin").unwrap();
        assert_eq!(p.topic_text.as_deref(), Some("Text."));
        // THEMA: OFFEN und leeres THEMA heissen: kein Thema
        let p = parse("KW 49/2026\nMontag | Betrieb\n- 1 h | x\nTHEMA: OFFEN\nENDE").unwrap();
        assert_eq!((p.topic_title, p.topic_text), (None, None));
        let p = parse("KW 49/2026\nMontag | Betrieb\n- 1 h | x\nTHEMA:\nENDE").unwrap();
        assert_eq!((p.topic_title, p.topic_text), (None, None));
        // Dezimalzahlen sind keine Datumsangaben
        let p = parse("KW 49/2026\nMontag | Benutzerkonten angelegt | 2.5\nDienstag | Server auf Version 1.2 aktualisiert | 3.5 h\nMittwoch | PowerShell 7.4 verteilt | 3 h\n**Freitag:** 2.5 h Patchday\nENDE").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries, vec![("Benutzerkonten angelegt".to_string(), 2.5)]);
        assert_eq!(p.days[1].as_ref().unwrap().entries, vec![("Server auf Version 1.2 aktualisiert".to_string(), 3.5)]);
        assert_eq!(p.days[2].as_ref().unwrap().entries, vec![("PowerShell 7.4 verteilt".to_string(), 3.0)]);
        assert_eq!(p.days[4].as_ref().unwrap().entries, vec![("Patchday".to_string(), 2.5)]);
        assert_eq!(p.week, Some((2026, 49)));
        assert!(!p.notes.iter().any(|n| n.contains("Datumsangaben")), "{:?}", p.notes);
        // Tagesart am Zellanfang, 0 h am Urlaubstag
        let p = parse("Dienstag | 01.12.2026 | Berufsschule: LF3 Subnetting, LF4 Schutzbedarf | 8\nMittwoch | Urlaub | 0 h\nDonnerstag 03.12.2026 | Berufsschule – Lernfeld 3: Subnetting und VLSM\nFreitag | Krankmeldungen der Abteilung erfasst | 1 h").unwrap();
        assert_eq!(p.days[1].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert!(p.days[1].as_ref().unwrap().entries.is_empty(), "{:?}", p.days[1]);
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Urlaub));
        assert!(p.days[2].as_ref().unwrap().entries.is_empty(), "{:?}", p.days[2]);
        assert_eq!(p.days[3].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert!(p.days[3].as_ref().unwrap().entries.is_empty(), "{:?}", p.days[3]);
        assert_eq!(p.days[4].as_ref().unwrap().entries, vec![("Krankmeldungen der Abteilung erfasst".to_string(), 1.0)]);
        assert_eq!(p.days[4].as_ref().unwrap().kind, None);
        // Absaetze mit Wochentag und Datum gehoeren zum Thema
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 2 h | x\nTHEMA: Rollout\nAusgangslage: Alte Geräte.\n\nDurchführung:\nMontag, 30.11.: Planung mit der Fachabteilung.\nDienstag, 01.12.: Image verteilt.\n\nErgebnis: Alle Geräte laufen.\nENDE").unwrap();
        let t = p.topic_text.as_deref().unwrap();
        assert!(t.contains("Dienstag, 01.12.: Image verteilt.") && t.ends_with("Alle Geräte laufen."), "{}", t);
        assert!(p.days[1].is_none(), "{:?}", p.days[1]);
        // "Thema: Subnetting" unter dem Schultag ist kein Thema der Woche
        let p = parse("COCKPIT-WOCHE KW 49/2026\nDienstag 01.12.2026 | Schule\nThema: Subnetting\nMittwoch 02.12.2026 | Betrieb\n- 7,75 h | Patchen\nTHEMA:\nENDE").unwrap();
        assert_eq!(p.topic_title, None);
        assert_eq!(p.days[2].as_ref().unwrap().entries.len(), 1);
        // zusammengesetzte Tagesarten
        let p = parse("Montag | 30.11.2026 | Erholungsurlaub | 0\nDienstag | 01.12.2026 | Blockunterricht | 8\nMittwoch | 02.12.2026 | krankgeschrieben |\nDonnerstag | 03.12.2026 | Gesetzlicher Feiertag |\nFreitag | 04.12.2026 | Arbeitsunfähigkeit |").unwrap();
        let kinds: Vec<_> = p.days.iter().map(|d| d.as_ref().unwrap().kind).collect();
        assert_eq!(kinds, vec![Some(DayKind::Urlaub), Some(DayKind::Schule), Some(DayKind::Krank), Some(DayKind::Feiertag), Some(DayKind::Krank)]);
        assert!(p.days.iter().all(|d| d.as_ref().unwrap().entries.is_empty()), "{:?}", p.days);
        let p = parse("Montag 30.11.2026: Lernfeld 3 – Subnetting\nDienstag 01.12.2026: krankgeschrieben\nMittwoch 02.12.2026 – Resturlaub\nDonnerstag 03.12.2026: ganztägig Berufsschule\nFreitag 04.12.2026 (Sonderurlaub)").unwrap();
        let kinds: Vec<_> = p.days.iter().map(|d| d.as_ref().unwrap().kind).collect();
        assert_eq!(kinds, vec![Some(DayKind::Schule), Some(DayKind::Krank), Some(DayKind::Urlaub), Some(DayKind::Schule), Some(DayKind::Urlaub)]);
        assert!(!p.notes.iter().any(|n| n.contains("nicht übernommen")), "{:?}", p.notes);
        // lange Zellen mit Feiertag/Urlaub/Schule vorne bleiben Eintraege
        let p = parse("Montag | 30.11.2026 | Schule am Lindenweg: 25 iPads per MDM eingerichtet | 4 h\nDienstag | Urlaub der Kollegin vertreten, Tickets bearbeitet | 7,75 h\nDonnerstag | 03.12.2026 | Feiertag: Rufbereitschaft, Ausfall des Mailservers behoben | 2 h").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries, vec![("Schule am Lindenweg: 25 iPads per MDM eingerichtet".to_string(), 4.0)]);
        assert_eq!(p.days[1].as_ref().unwrap().entries, vec![("Urlaub der Kollegin vertreten, Tickets bearbeitet".to_string(), 7.75)]);
        assert_eq!(p.days[3].as_ref().unwrap().entries, vec![("Feiertag: Rufbereitschaft, Ausfall des Mailservers behoben".to_string(), 2.0)]);
        assert!(p.days.iter().flatten().all(|d| d.kind.is_none()), "{:?}", p.days);
        // Datum ohne Schlusspunkt, Versionsnummern bleiben
        let p = parse("KW 49/2026\nMontag | 30.11 | Server gepatcht | 2 h\nDienstag | 01.12 | Berufsschule | 8 h\nMi, 02.12 – Betrieb\n- 7,75 h | Tickets\nDonnerstag | Firmware 1.4.2 eingespielt | 1 h\nFreitag | Server auf Ubuntu 22.04 aktualisiert | 2 h").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries, vec![("Server gepatcht".to_string(), 2.0)]);
        assert_eq!(p.days[1].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert!(p.days[1].as_ref().unwrap().entries.is_empty(), "{:?}", p.days[1]);
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Betrieb));
        assert_eq!(p.days[2].as_ref().unwrap().entries.len(), 1);
        assert_eq!(p.days[3].as_ref().unwrap().entries, vec![("Firmware 1.4.2 eingespielt".to_string(), 1.0)]);
        assert_eq!(p.days[4].as_ref().unwrap().entries, vec![("Server auf Ubuntu 22.04 aktualisiert".to_string(), 2.0)]);
        assert_eq!(p.week, Some((2026, 49)));
        assert!(!p.notes.iter().any(|n| n.contains("Datumsangaben") || n.contains("nicht übernommen")), "{:?}", p.notes);
        // Tagesbloecke nach "Thema: X" unter dem Schultag und nach einem Thema mit Text
        let p = parse("Dienstag 01.12.2026 – Berufsschule\nThema: Subnetting\nMittwoch 02.12.2026 – Mobiles Arbeiten\n- 3 h | Patchen\n- 4,75 h | Tickets\nDonnerstag 03.12.2026 | Betrieb\n- 7,75 h | Rollout\nTHEMA:\nENDE").unwrap();
        assert_eq!(p.days[2].as_ref().unwrap().entries.len(), 2);
        assert_eq!(p.topic_title, None);
        assert_eq!(p.topic_text, None);
        let p = parse("THEMA: Rollout\nAusgangslage: alte Geräte.\nMittwoch 02.12.2026 (Homeoffice)\n- 3 h | Patchen\nDonnerstag 03.12.2026: 2,5 h Benutzerkonten angelegt\nENDE").unwrap();
        assert_eq!(p.topic_text.as_deref(), Some("Ausgangslage: alte Geräte."));
        assert_eq!(p.days[2].as_ref().unwrap().entries.len(), 1);
        assert_eq!(p.days[3].as_ref().unwrap().entries, vec![("Benutzerkonten angelegt".to_string(), 2.5)]);
        // Thema-Titel vor den Tagen bleibt, auch wenn gleich die Tabelle folgt
        let p = parse("Ausbildungsnachweis KW 49/2026\nThema der Woche: Notebook-Rollout für die Buchhaltung\nTag | Datum | Tätigkeit | Stunden\nMontag | 30.11.2026 | Notebooks vorbereitet | 4 h").unwrap();
        assert_eq!(p.topic_title.as_deref(), Some("Notebook-Rollout für die Buchhaltung"));
        // THEMA mitten im Text unter einem Betriebstag bleibt
        let p = parse("Montag 30.11.2026 | Betrieb\n- 2 h | x\nTHEMA: Rollout\nDienstag 01.12.2026 | Betrieb\n- 3 h | y\nENDE").unwrap();
        assert_eq!(p.topic_title.as_deref(), Some("Rollout"));
        assert_eq!(p.days[1].as_ref().unwrap().entries.len(), 1);
        // letzter Tag Schule mit "Thema: X", danach leeres THEMA
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 2 h | x\nFreitag 04.12.2026 | Schule\nThema: Subnetting\n\nTHEMA:\nENDE").unwrap();
        assert_eq!(p.topic_title, None);
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 2 h | x\nFreitag 04.12.2026 | Schule\nThema: Subnetting\nTHEMA: OFFEN\nENDE").unwrap();
        assert_eq!(p.topic_title, None);
        // Schultext in der Tabelle: Hinweis statt still weg
        let p = parse("Dienstag | 01.12.2026 | Berufsschule: LF3 Subnetting, LF4 Schutzbedarf | 8").unwrap();
        assert!(p.notes.iter().any(|n| n.contains("Schultag")), "{:?}", p.notes);
        // Kurzform mit Punkt
        let p = parse("Ausbildungsnachweis Nr. 12\nTag | Tätigkeit | Stunden\nMo., 30.11.2026 | Benutzerkonten im Active Directory angelegt | 2,5 h\n | Drucker im Netzwerk eingerichtet | 5,25 h\nDi., 01.12.2026 | Berufsschule | 8 h\nDo., 03.12.2026 | Urlaub | 7,75 h\nFr. 04.12. | Patchday vorbereitet | 6 h").unwrap();
        assert_eq!(p.week, Some((2026, 49)));
        assert_eq!(p.days[0].as_ref().unwrap().entries[0].0, "Benutzerkonten im Active Directory angelegt");
        assert!(p.days[1].as_ref().unwrap().entries.is_empty() && p.days[3].as_ref().unwrap().entries.is_empty(), "{:?}", p.days);
        assert_eq!(p.days[4].as_ref().unwrap().entries, vec![("Patchday vorbereitet".to_string(), 6.0)]);
        let p = parse("Montag | .NET Runtime aktualisiert | 2 h").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries[0].0, ".NET Runtime aktualisiert");
        // "Montag, den 30.11.2026" mit Thema oben
        let p = parse("Hier ist dein Wochenbericht für KW 49:\n\n**Thema der Woche:** Notebook-Rollout für die Buchhaltung\nAusgangslage: Neue Notebooks.\n\n**Montag, den 30.11.2026** – Betrieb\n- 3 h | Notebooks mit Intune vorbereitet\n- 4,75 h | Notebooks übergeben\n\n**Dienstag, den 01.12.2026** – Berufsschule\n\n**Mittwoch, den 02.12.2026** – Betrieb\n- 7,75 h | Tickets bearbeitet\n\n**Donnerstag – Betrieb (03.12.2026)**\n- 7,75 h | Rollout").unwrap();
        assert_eq!(p.week, Some((2026, 49)));
        assert_eq!(p.topic_text.as_deref(), Some("Ausgangslage: Neue Notebooks."));
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 2);
        assert_eq!(p.days[1].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert_eq!(p.days[3].as_ref().unwrap().entries.len(), 1);
        // Einsatzorte und Woerter mit Tagesart-Teil bleiben Eintraege
        let p = parse("KW 49/2026\nTag | Datum | Tätigkeit | Stunden\nMontag | 30.11.2026 | Realschule: 30 Notebooks mit Intune ausgerollt | 4 h\n | | Drucker in Betrieb genommen | 1,5 h\nDienstag | 01.12.2026 | Grundschule – Access Points getauscht | 3 h\nMittwoch | 02.12.2026 | Server-Updates am Feiertag eingespielt | 3 h\nDonnerstag | 03.12.2026 | Krankheitsvertretung im Service Desk | 7,75 h\nFreitag | 04.12.2026 | Urlaub im Teamkalender eingetragen | 0,5 h").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 2);
        assert!(p.days.iter().flatten().all(|d| d.kind.is_none() && d.entries.len() >= 1), "{:?}", p.days);
        assert!(!p.notes.iter().any(|n| n.contains("Schultag")), "{:?}", p.notes);
        // Tageszeilen ohne Tabelle mit laengerer Tagesart
        let p = parse("COCKPIT-WOCHE KW 18/2026\n\nMontag 27.04.2026: Betrieb\n- 7,75 h | Tickets bearbeitet\n\nDienstag 28.04.2026: Unterricht an der Berufsschule (LF 3 und LF 4)\n\nMittwoch 29.04.2026: Urlaub – ganzer Tag, keine Einträge\n\nDonnerstag 30.04.2026: Feiertag – Betrieb geschlossen\n\nFreitag 01.05.2026: Gesetzlicher Feiertag (Tag der Arbeit)\n\nTHEMA:\nENDE").unwrap();
        let kinds: Vec<_> = p.days.iter().map(|d| d.as_ref().unwrap().kind).collect();
        assert_eq!(kinds, vec![Some(DayKind::Betrieb), Some(DayKind::Schule), Some(DayKind::Urlaub), Some(DayKind::Feiertag), Some(DayKind::Feiertag)]);
        assert!(!p.notes.iter().any(|n| n.contains("nicht übernommen")), "{:?}", p.notes);
        // Tagesblock mit Platzhaltern nach dem Thema
        let p = parse("**Thema der Woche: Notebook-Rollout**\nAusgangslage: Neue Notebooks.\n\n**Montag, 30.11.2026 – Homeoffice**\n- ? h | OFFEN\n**Dienstag, 01.12.2026 – Betrieb (Rollout vorbereitet)**\n- Image auf Testgerät eingespielt [prüfen]\n- 3 h Notebooks vorbereitet\n**Mittwoch, 02.12.2026 – Berufsschule**").unwrap();
        assert_eq!(p.topic_text.as_deref(), Some("Ausgangslage: Neue Notebooks."));
        assert_eq!(p.days[1].as_ref().unwrap().entries.len(), 2);
        assert!(p.notes.iter().any(|n| n.contains("Montag")), "{:?}", p.notes);
        // leerer Kopf mit Text darunter behaelt den Titel von oben
        let p = parse("Ausbildungsnachweis KW 49/2026\nThema der Woche: Notebook-Rollout\nTag | Datum | Tätigkeit | Stunden\nMontag | 30.11.2026 | Notebooks vorbereitet | 4 h\nWöchentlicher Arbeitsvorgang:\nAusgangslage: Neue Notebooks.\nErgebnis: Alles läuft.").unwrap();
        assert_eq!(p.topic_title.as_deref(), Some("Notebook-Rollout"));
        assert_eq!(p.topic_text.as_deref(), Some("Ausgangslage: Neue Notebooks.\nErgebnis: Alles läuft."));
        // "Thema: X" unter dem Schultag mit Eintraegen oder undatiertem Folgetag
        let p = parse("Montag – Betrieb\n- 7,75 h | Server gepatcht\nDienstag – Berufsschule\nThema: Subnetting\nMittwoch – Betrieb\n- 3 h | Tickets\n- 4,75 h | Rollout").unwrap();
        assert_eq!(p.topic_title, None);
        assert_eq!(p.days[2].as_ref().unwrap().entries.len(), 2);
        let p = parse("COCKPIT-WOCHE KW 49/2026\nDienstag 01.12.2026 | Schule\nThema: Subnetting\n- 3 h | LF3: Subnetting mit IPv4\n- 3 h | LF4: Schutzbedarf\nMittwoch 02.12.2026 | Betrieb\n- 7,75 h | Tickets\nTHEMA:\nENDE").unwrap();
        assert_eq!(p.topic_title, None);
        assert_eq!(p.topic_text, None);
        assert_eq!(p.days[1].as_ref().unwrap().entries.len(), 2);
        // ausgelassene Tage als Absaetze im Thema
        let p = parse("COCKPIT-WOCHE KW 49/2026\n\nDienstag 01.12.2026 | Betrieb\n- 7,75 h | Image verteilt\n\nTHEMA: Notebook-Rollout\nAusgangslage: Alte Geräte.\n\nDurchführung:\nMontag, 30.11.2026:\nBedarf mit der Buchhaltung abgestimmt.\nDienstag, 01.12.2026:\nImage verteilt.\n\nErgebnis: Alle Geräte laufen.\nENDE").unwrap();
        assert!(p.days[0].is_none(), "{:?}", p.days[0]);
        assert_eq!(p.days[1].as_ref().unwrap().entries.len(), 1);
        assert_eq!(p.topic_title.as_deref(), Some("Notebook-Rollout"));
        assert!(p.topic_text.as_deref().unwrap().ends_with("Ergebnis: Alle Geräte laufen."));
        // Abwesenheit mit Zusatz im Prompt-Format
        let p = parse("COCKPIT-WOCHE KW 52/2026\n\nMontag 21.12.2026 | Betrieb\n- 7,75 h | Tickets bearbeitet\n\nDienstag 22.12.2026 | Krank – AU liegt vor\n\nMittwoch 23.12.2026 | Urlaub laut Kalender\n\nDonnerstag 24.12.2026 | Urlaub – Heiligabend\n\nFreitag 25.12.2026 | Feiertag / 1. Weihnachtstag\n\nTHEMA:\nENDE").unwrap();
        let kinds: Vec<_> = p.days.iter().map(|d| d.as_ref().unwrap().kind).collect();
        assert_eq!(kinds, vec![Some(DayKind::Betrieb), Some(DayKind::Krank), Some(DayKind::Urlaub), Some(DayKind::Urlaub), Some(DayKind::Feiertag)]);
        assert!(p.days[1..].iter().all(|d| d.as_ref().unwrap().entries.is_empty()), "{:?}", p.days);
        let p = parse("Donnerstag | 03.12.2026 | Feiertag – Server-Updates eingespielt | 3 h\nFreitag 04.12.2026: Feiertag – Betrieb geschlossen\nMontag 30.11.2026: Betrieb – Notebooks vorbereitet und übergeben").unwrap();
        assert_eq!(p.days[3].as_ref().unwrap().entries.len(), 1);
        assert_eq!(p.days[4].as_ref().unwrap().kind, Some(DayKind::Feiertag));
        assert_eq!(p.days[0].as_ref().unwrap().kind, None);
        assert!(p.notes.iter().any(|n| n.contains("Montag") && n.contains("nicht übernommen")), "{:?}", p.notes);
        // Summenzeilen und Platzhalter fuer ausgelassene Tage
        let p = parse("COCKPIT-WOCHE KW 49/2026\n\nMontag 30.11.2026 | bereits eingetragen\n\nDienstag 01.12.2026 | Betrieb\n- 2,5 h | Konten angelegt\n- 5,25 h | Drucker eingerichtet\nSumme: 7,75 h\n\nMittwoch 02.12.2026 | – (schon eingetragen, ausgelassen)\n\nDonnerstag 03.12.2026 | Betrieb\n- 4 h | Notebooks bereitgestellt\n- 3,75 h | Inventar eingetragen\n= 7,75 h\nGesamt: 7,75 h von 7,75 h\n\nTHEMA:\nENDE").unwrap();
        assert!(p.days[0].as_ref().map(|d| d.entries.is_empty() && d.kind.is_none()).unwrap_or(true), "{:?}", p.days[0]);
        assert_eq!(p.days[1].as_ref().unwrap().entries.len(), 2);
        assert!(p.days[2].as_ref().map(|d| d.entries.is_empty()).unwrap_or(true), "{:?}", p.days[2]);
        assert_eq!(p.days[3].as_ref().unwrap().entries.len(), 2);
        assert!(!p.notes.iter().any(|n| n.contains("Ohne Stundenangabe")), "{:?}", p.notes);
        let p = parse("Montag | Summe der offenen Tickets an Teamleitung gemeldet | 1 h\nDienstag | Insgesamt 12 Rechner neu aufgesetzt | 6 h").unwrap();
        assert_eq!(p.entry_count(), 2);
        // Aufzaehlungen mit Tab
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n•\t2,5 h | Benutzerkonten angelegt\n·\t1 h | Doku\no\t2 h | Drucker\n1.\t2 h | Patchday\n-\t0,25 h | Inventur [prüfen]\nENDE").unwrap();
        let e = &p.days[0].as_ref().unwrap().entries;
        assert_eq!(e.iter().map(|x| x.1).collect::<Vec<_>>(), vec![2.5, 1.0, 2.0, 2.0, 0.25]);
        assert_eq!(e[0].0, "Benutzerkonten angelegt");
        // Tagesart als Aufzaehlung
        let p = parse("KW 18/2026\n**Mittwoch, 29.04.2026**\n- Urlaubstag\n\n**Donnerstag, 30.04.2026**\n- Berufsschule (ganztägig)\n\n**Freitag, 01.05.2026**\n- Feiertag (Tag der Arbeit)\n\n**Dienstag, 28.04.2026**\n- Lernfeld 4").unwrap();
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Urlaub));
        assert_eq!(p.days[3].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert_eq!(p.days[4].as_ref().unwrap().kind, Some(DayKind::Feiertag));
        assert!(p.days[2..].iter().all(|d| d.as_ref().unwrap().entries.is_empty()));
        assert_eq!(p.days[1].as_ref().unwrap().entries.len(), 1);
        // Stunden in Klammern in der Tageszeile, mehrere Angaben mit Hinweis
        let p = parse("KW 49/2026\nMontag: Benutzerkonten im Active Directory angelegt (7,75 h)\n**Dienstag:** Tickets im Helpdesk bearbeitet (7,75 Std.)\nMi., 02.12.: Notebooks mit Intune bereitgestellt (7,75 h)\nDonnerstag – Server-Updates eingespielt (2 h)\nFreitag: Tickets 2 h, Rollout 4 h").unwrap();
        assert_eq!(p.days[..4].iter().map(|d| d.as_ref().unwrap().entries.iter().map(|e| e.1).sum::<f64>()).collect::<Vec<_>>(), vec![7.75, 7.75, 7.75, 2.0]);
        assert!(p.notes.iter().any(|n| n.contains("noch eine Stundenangabe")), "{:?}", p.notes);
        assert!(!p.notes.iter().any(|n| n.contains("nicht übernommen")), "{:?}", p.notes);
        // KW aus der Einleitung, ohne Jahr
        let p = parse("Hier ist dein Wochenbericht für KW 49:\n\n### Montag (30.11.)\n- Tickets im Helpdesk bearbeitet – 3 Std.\n- Doku im Wiki aktualisiert – 4,75 Std.\n\n### Dienstag (01.12.)\nBerufsschule\n").unwrap();
        assert_eq!(p.kw, Some(49));
        assert_eq!(resolve_week(&p, kw_hint("x"), (2026, 50)), (2026, 49));
        // Schlussfrage
        let p = parse("**Montag, 30.11.2026 – Betrieb**\n- 7,75 h: Benutzerkonten angelegt\n\n### Thema der Woche: Notebook-Rollout\n\n**Ausgangslage:** Neue Notebooks.\n\n**Ergebnis:** Alle Geräte liefen.\n\nMöchtest du, dass ich den Text noch kürzer formuliere?\n").unwrap();
        assert!(p.topic_text.as_deref().unwrap().ends_with("Alle Geräte liefen."), "{:?}", p.topic_text);
        let p = parse("Montag 30.11.2026 | Betrieb\n- 7,75 h | Firewall-Regeln dokumentiert\nSoll ich noch etwas ergänzen?").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 1);
        // Tagesabsaetze ohne Datum, mit Punkt, und datierte Absaetze mit Stunden bleiben im Thema
        let p = parse("COCKPIT-WOCHE KW 49/2026\n\nMontag 30.11.2026 | Betrieb\n- 7,75 h | Bedarf abgestimmt\n\nMittwoch 02.12.2026 | Betrieb\n- 7,75 h | Image verteilt\n\nTHEMA: Notebook-Rollout\nAusgangslage: Alte Geräte.\n\nDurchführung:\nMontag: Bedarf abgestimmt.\nDienstag: Berufsschule (kein Projektfortschritt).\nMittwoch: Image auf 12 Geräte verteilt.\n\nErgebnis: Alle Geräte laufen.\nENDE").unwrap();
        assert!(p.days[1].is_none(), "{:?}", p.days[1]);
        assert!(p.topic_text.as_deref().unwrap().ends_with("Alle Geräte laufen."));
        let p = parse("COCKPIT-WOCHE KW 49/2026\n\nDienstag 01.12.2026 | Schule\n\nDonnerstag 03.12.2026 | Betrieb\n- 3 h | Notebooks übergeben\n\nTHEMA: Notebook-Rollout\nAusgangslage: Neue Geräte.\n\nDurchführung:\nMontag, 30.11.2026: Bedarf mit der Buchhaltung abgestimmt – 1 h\nMittwoch, 02.12.2026: Notebooks in Intune registriert – 4 h\n\nErgebnis: Alle Geräte laufen.\nENDE").unwrap();
        assert!(p.days[0].is_none() && p.days[2].is_none(), "{:?}", p.days);
        assert!(p.topic_text.as_deref().unwrap().ends_with("Alle Geräte laufen."));
        let p = parse("COCKPIT-WOCHE KW 49/2026\n\nDienstag 01.12.2026 | Schule\n\nTHEMA: Notebook-Rollout\nAusgangslage: Neue Geräte.\n\nDurchführung:\nAm Montag (30.11.) habe ich den Bedarf abgestimmt (1 h).\nMittwoch, 02.12.: Notebooks registriert (4 h)\n\nErgebnis: Alle Geräte laufen.\nENDE").unwrap();
        assert!(p.days[2].is_none(), "{:?}", p.days[2]);
        assert!(p.topic_text.as_deref().unwrap().ends_with("Alle Geräte laufen."));
        let p = parse("Freitag 04.12.2026 | Betrieb\n- 4 h | Doku\nSumme: 4 h (Sollzeit 6 h, Rest trägst du selbst ein)\nENDE").unwrap();
        assert_eq!(p.days[4].as_ref().unwrap().entries.len(), 1);
        // Thema oben, Tage mit Aufzaehlung ohne Stunden
        let p = parse("Thema der Woche: Notebook-Rollout\nAusgangslage: Neue Notebooks.\n\nMontag, 30.11.2026\n- Notebooks vorbereitet\n- Image eingespielt\n\nDienstag, 01.12.2026\n- Tickets bearbeitet").unwrap();
        assert_eq!(p.week, Some((2026, 49)));
        assert_eq!(p.topic_text.as_deref(), Some("Ausgangslage: Neue Notebooks."));
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 2);
        // Datum in Klammern nur, wenn es das Datum des Tages ist
        let p = parse("Montag – Betrieb\n- 7,75 h | Tickets bearbeitet\nFreitag – Urlaub (Rückkehr am 14.12.2026)\nDonnerstag – Urlaub (bis 11.12.2026)").unwrap();
        assert_eq!(p.week, None);
        let p = parse("Donnerstag – Betrieb (10.12.2026)\n- 7,75 h | Rollout").unwrap();
        assert_eq!(p.week, Some((2026, 50)));
        // Gegenpruefung 6acfc86: nichts verschwindet still
        // Abwesenheit mit Taetigkeit und Stunden als blosse Zahl
        let p = parse("Tag | Datum | Tätigkeit | Stunden\nMontag | 30.11.2026 | Benutzerkonten im Active Directory angelegt | 2,5\nDonnerstag | 03.12.2026 | Feiertag – Notdienst Server | 2\n| Freitag | 04.12.2026 | Krank (ab 10 Uhr) – vorher Druckerstörung im Lager behoben | 1,5 |").unwrap();
        assert_eq!(p.days[3].as_ref().unwrap().entries, vec![("Feiertag – Notdienst Server".to_string(), 2.0)]);
        assert_eq!(p.days[4].as_ref().unwrap().entries.iter().map(|e| e.1).sum::<f64>(), 1.5);
        // Zusatz zur Abwesenheit, der eine Taetigkeit sein kann: Hinweis
        let p = parse("COCKPIT-WOCHE KW 49/2026\n\nDienstag 01.12.2026 | Krank – vormittags Server-Updates eingespielt, ab 11 Uhr krank\n\nMittwoch 02.12.2026: Urlaub – vorher offene Tickets an Kollegen übergeben\n\nDonnerstag 03.12.2026 | Urlaub – Heiligabend\n\nFreitag 04.12.2026 | Krank – AU liegt vor\n\nTHEMA:\nENDE").unwrap();
        assert_eq!(p.days[1].as_ref().unwrap().kind, Some(DayKind::Krank));
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Urlaub));
        assert!(p.notes.iter().any(|n| n.starts_with("Dienstag: Aus „Krank – vormittags") && n.contains("nur die Tagesart")), "{:?}", p.notes);
        assert!(p.notes.iter().any(|n| n.starts_with("Mittwoch: Aus „Urlaub – vorher") && n.contains("nur die Tagesart")), "{:?}", p.notes);
        assert!(!p.notes.iter().any(|n| n.starts_with("Donnerstag") || n.starts_with("Freitag")), "{:?}", p.notes);
        // Aufzaehlung mit Tagesart und Taetigkeit dahinter bleibt Eintrag, die Tagesart der Tageszeile bleibt
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- Urlaub (halber Tag), vormittags Patchday vorbereitet\n- 3 h | Tickets\nDienstag 01.12.2026 | Betrieb\n- Berufsschule (ausgefallen), stattdessen Notebooks mit Intune bereitgestellt\n- Betriebsunterricht (IT-Sicherheit)\nDonnerstag 03.12.2026 | Betrieb\n- 4 h | Notebooks mit Intune bereitgestellt\n- Krank (ab 13 Uhr), vorher Firewall-Regeln dokumentiert\nFreitag 04.12.2026 | Betrieb\n- Berufsschule (ausgefallen)\nENDE").unwrap();
        for i in [0, 1, 3, 4] {
            assert_eq!(p.days[i].as_ref().unwrap().kind, Some(DayKind::Betrieb), "{}", i);
        }
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 2);
        assert_eq!(p.days[1].as_ref().unwrap().entries.len(), 2);
        assert_eq!(p.days[3].as_ref().unwrap().entries.len(), 2);
        assert_eq!(p.days[4].as_ref().unwrap().entries.len(), 1);
        // "Gesamt: 3 Drucker inventarisiert" ist keine Summenzeile
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 2 h | Gesamt: 3 Drucker im Lager inventarisiert\n- 5,75 h | Tickets\nSumme: 7,75 h\nENDE").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries.iter().map(|e| e.1).sum::<f64>(), 7.75);
        // Copilot-Bemerkung mitten im Tag oder direkt unter THEMA:
        let p = parse("COCKPIT-WOCHE KW 49/2026\n\nMittwoch 02.12.2026 | Betrieb\nIch kann dir für Mittwoch nur die Kalendertermine nennen:\n- 1 h | Unterweisung: Datenschutz [prüfen]\n- 4 h | Firewall-Regeln überprüft [prüfen]\n\nDonnerstag 03.12.2026 | Betrieb\n- 3 h | Notebooks bereitgestellt\nFalls du nachmittags im Serverraum warst: Dazu gibt es nur einen Kalendertermin.\n- 2 h | Switch getauscht\n\nTHEMA: Patchday\nFalls du ein anderes Thema willst, sag Bescheid.\nAusgangslage: Updates fehlten.\n\nFalls durch ein Update ein Server nicht startet, hilft der Snapshot.\n\nErgebnis: Alles aktuell.\n\nMöchtest du, dass ich den Text kürzer formuliere?\n- kürzer\n- länger\nENDE").unwrap();
        assert_eq!(p.days[2].as_ref().unwrap().entries.len(), 2);
        assert_eq!(p.days[3].as_ref().unwrap().entries.len(), 2);
        let tt = p.topic_text.as_deref().unwrap();
        assert!(tt.starts_with("Ausgangslage") && tt.contains("Falls durch") && tt.ends_with("Alles aktuell."), "{:?}", tt);
        // KW aus einem Satz der Einleitung gilt nicht, die KW-Zeile schon
        let p = parse("Gerne! Hier ist deine Woche. Die Lieferung der Notebooks ist für KW 51 angekündigt.\n\n### Montag (07.12.)\n- Image vorbereitet – 4 Std.\n").unwrap();
        assert_eq!(resolve_week(&p, kw_hint("x"), (2026, 50)), (2026, 50));
        let t = "Gerne! Ich habe deine Notizen aus KW 48 mit dem Kalender abgeglichen.\n\nKW 49\nMontag (30.11.)\n- Tickets bearbeitet – 7,75 Std.";
        assert_eq!(resolve_week(&parse(t).unwrap(), kw_hint(t), (2026, 50)), (2026, 49));
        // Thema oben: echte Tage nach "Meine Tätigkeiten:" oder nach einem Datum im Text
        let p = parse("Thema der Woche: Intune\nAusgangslage: Die Notebooks bekommen bis 04.12.2026 ein neues Profil.\n\nMeine Tätigkeiten:\nMontag, 30.11.2026: Notebooks in Intune registriert – 7,75 h\nDienstag, 01.12.2026: Profile erstellt – 7,75 h\nMittwoch, 02.12.2026: Berufsschule").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 1);
        assert_eq!(p.days[1].as_ref().unwrap().entries.len(), 1);
        // Thema oben, Tage ohne Datum mit Stunden
        let p = parse("KW 49\nThema der Woche: Benutzerverwaltung\nAusgangslage: Fünf neue Kollegen.\n\n**Montag**\n- Benutzerkonten im AD angelegt (3 h)\n- Gruppen zugewiesen (4,75 h)\n\n**Dienstag**\n- Berufsschule").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 2);
        assert_eq!(p.days[1].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert_eq!(p.topic_text.as_deref(), Some("Ausgangslage: Fünf neue Kollegen."));
        // "Durchführung" ohne Doppelpunkt im Thema nach den Tagen
        let p = parse("COCKPIT-WOCHE KW 49/2026\n\nDienstag 01.12.2026 | Schule\n\nTHEMA: Rollout\nAusgangslage: Neue Geräte.\n\n### Durchführung\nMontag, 30.11.2026: Bedarf abgestimmt (1 h)\nMittwoch, 02.12.2026: Notebooks registriert (4 h)\n\nErgebnis: Alle Geräte laufen.\nENDE").unwrap();
        assert!(p.days[0].is_none() && p.days[2].is_none(), "{:?}", p.days);
        // Tagessumme hinter der Tagesart
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb, ganztägig (7,75 h)\n- 3 h | Server-Updates eingespielt\n- 4,75 h | Tickets bearbeitet\nMittwoch 02.12.2026 | Urlaub, ganztägig (7,75 h)\nENDE").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().kind, Some(DayKind::Betrieb));
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 2);
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Urlaub));
        assert!(p.days[2].as_ref().unwrap().entries.is_empty());
        // Angebotsliste nach dem letzten Tag, Stunden in der Klammer hinter der Tagesart, " / " im Schultext
        let p = parse("**Montag, 30.11.2026**\n- Tickets bearbeitet – 7,75 Std.\n\n**Dienstag, 01.12.2026**\n- Berufsschule\n\nWenn du möchtest, kann ich noch:\n- die Stunden prüfen\n- ein Thema formulieren\n").unwrap();
        assert!(p.days[1].as_ref().unwrap().entries.is_empty(), "{:?}", p.days[1]);
        let p = parse("KW 49/2026\nDienstag – Betrieb (Tickets 3 h, Rollout 4,75 h)\nMittwoch | 02.12.2026 | Berufsschule / nachmittags Betrieb: Drucker eingerichtet | 3 h\nFreitag 04.12.2026 | Feiertag / Rufbereitschaft: Firewall-Alarm geprüft |").unwrap();
        assert_eq!(p.days[1].as_ref().unwrap().entries.len(), 1);
        assert_eq!(p.days[2].as_ref().unwrap().entries.iter().map(|e| e.1).sum::<f64>(), 3.0);
        assert_eq!(p.days[4].as_ref().unwrap().kind, Some(DayKind::Feiertag));
        assert!(p.notes.iter().any(|n| n.starts_with("Freitag: Aus „Feiertag / Rufbereitschaft")), "{:?}", p.notes);
        let p = parse("**Freitag, 04.12.2026 – Feiertag, ganztägig (0 h)**\nMontag, 30.11.2026 – Betrieb (7,75 h, ganztägig)\n- 2,5 h | Konten angelegt\n- 5,25 h | Drucker eingerichtet\nDienstag 01.12.2026 | Berufsschule / LF 9 Netzwerke").unwrap();
        assert_eq!(p.days[4].as_ref().unwrap().kind, Some(DayKind::Feiertag));
        assert_eq!(p.days[0].as_ref().unwrap().kind, Some(DayKind::Betrieb));
        assert_eq!(p.days[1].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert!(p.days[1].as_ref().unwrap().entries.is_empty());
        assert!(!p.notes.iter().any(|n| n.starts_with("Freitag") || n.contains("Zeile „Montag“")), "{:?}", p.notes);
        // Zweite Gegenpruefung: Klammerzusatz hinter der Tagesart
        let h = |p: &Parsed, i: usize| p.days[i].as_ref().map(|d| d.entries.iter().map(|e| e.1).sum::<f64>()).unwrap_or(0.0);
        let p = parse("COCKPIT-WOCHE KW 52/2026\nFreitag 25.12.2026 | Feiertag (Notdienst 2 h)\nENDE").unwrap();
        assert_eq!(h(&p, 4), 2.0, "{:?}", p.days[4]);
        let p = parse("| Tag | Tätigkeit | Stunden |\n|---|---|---|\n| Montag | Betrieb (Windows-11-Rollout Buchhaltung) | 7,75 |\n").unwrap();
        assert_eq!(h(&p, 0), 7.75, "{:?}", p.days[0]);
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Urlaub (vormittags noch Backup-Job geprüft)\nMittwoch 02.12.2026 | Betrieb (Vor-Ort-Einsatz: Router getauscht)\nENDE").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().kind, Some(DayKind::Urlaub));
        assert!(p.notes.iter().any(|n| n.starts_with("Montag: Aus „Urlaub (vormittags")), "{:?}", p.notes);
        assert!(p.notes.iter().any(|n| n.starts_with("Mittwoch: Aus „Betrieb (Vor-Ort")), "{:?}", p.notes);
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb (Homeoffice)\n- 7,75 h | Tickets\nDienstag 01.12.2026 | Urlaub (ganztägig)\nENDE").unwrap();
        assert!(p.notes.is_empty(), "{:?}", p.notes);
        // Tagessoll als blosse Zahl neben einem Vermerk, Zelle mit "0 " am Anfang
        let p = parse("| Tag | Datum | Tätigkeit | Stunden |\n|---|---|---|---|\n| Mittwoch | 02.12.2026 | Krank – AU liegt vor | 7,75 |\n| Freitag | 04.12.2026 | 0 Fehler bei der Datensicherung festgestellt | 0,5 |\n").unwrap();
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Krank));
        assert!(p.days[2].as_ref().unwrap().entries.is_empty());
        assert_eq!(h(&p, 4), 0.5);
        // Abwesenheit als Punkt unter dem vorgegebenen Betrieb; neben Eintraegen oder halb bleibt sie Eintrag
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMittwoch 02.12.2026 | Betrieb\n- Urlaubstag\nDonnerstag 03.12.2026 | Betrieb\n- Urlaub (ganztägig)\nFreitag 04.12.2026 | Betrieb\n- 3 h | Tickets\n- halber Tag Urlaub\nENDE").unwrap();
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Urlaub));
        assert_eq!(p.days[3].as_ref().unwrap().kind, Some(DayKind::Urlaub));
        assert_eq!(p.days[4].as_ref().unwrap().kind, Some(DayKind::Betrieb));
        assert_eq!(p.days[4].as_ref().unwrap().entries.len(), 2);
        // ausgeschriebenes Datum
        let p = parse("Montag, 30. November 2026 | Betrieb\n- 2 h | Tickets bearbeitet\nDienstag, 1. Dezember 2026 | Schule\n").unwrap();
        assert_eq!(p.week, Some((2026, 49)));
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 1);
        assert!(p.days[1].as_ref().unwrap().entries.is_empty());
        // Copilots Bemerkung ueber zwei Absaetze, Termine nach einer Rueckfrage, "Ich kann auch …" mit Stunden
        let p = parse("COCKPIT-WOCHE KW 49/2026\n\nMittwoch 02.12.2026 | Betrieb\nIch kann dir für Mittwoch nur die Kalendertermine nennen.\n\nMails und Chats konnte ich für diesen Tag nicht lesen.\n\n- 1 h | Unterweisung: Datenschutz [prüfen]\n- 4 h | Firewall-Regeln überprüft\n- 2,75 h | Veeam-Rücksicherung getestet\n\nDonnerstag 03.12.2026 | Betrieb\n- 3 h | Server gepatcht\nIch kann dir für den Nachmittag nur die Termine nennen, die Dauer fehlt:\n- Abstimmung mit dem Netzwerkteam zu VLANs\n- Einweisung eines neuen Kollegen in das Ticketsystem\n\nFreitag 04.12.2026 | Betrieb\nTickets im Helpdesk bearbeitet – 3 h\nIch kann auch Notebooks mit Intune bereitstellen, das habe ich heute zum ersten Mal gemacht – 3 h\nENDE").unwrap();
        assert_eq!(h(&p, 2), 7.75, "{:?}", p.days[2]);
        assert_eq!(p.days[3].as_ref().unwrap().entries.len(), 3, "{:?}", p.days[3]);
        assert_eq!(h(&p, 4), 6.0, "{:?}", p.days[4]);
        // Rueckfrage mitten im Thema: Zeile weg mit Hinweis; mitten in der Aufzaehlung geht es weiter
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 7,75 h | Druckerwarteschlangen migriert\nTHEMA: Druckserver migriert\nDurchführung:\n- Warteschlangen exportiert\nFalls du die Schritte anders gewichten willst, sag Bescheid.\n- GPO angepasst\n- alte Freigaben deaktiviert\nIch kann auch die Treiber jetzt per GPO verteilen, das habe ich getestet.\nErgebnis: Alle 25 Drucker laufen.\nENDE").unwrap();
        let text = p.topic_text.clone().unwrap();
        assert!(text.contains("alte Freigaben deaktiviert") && text.contains("Ergebnis"), "{}", text);
        assert!(p.notes.iter().any(|n| n.starts_with("Im Thema nicht übernommen") && n.contains("Ich kann auch")), "{:?}", p.notes);
        // nach dem Ergebnis oder unter leerem THEMA ist Copilots Nachsatz nicht Thema, aber sichtbar
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 7,75 h | Tickets\nTHEMA: Druckserver\nErgebnis: Alle 25 Drucker laufen.\n\nSoll ich den Text noch kürzen? Hier eine kürzere Fassung:\n\nErgebnis: 25 Drucker.\nENDE").unwrap();
        assert_eq!(p.topic_text.as_deref(), Some("Ergebnis: Alle 25 Drucker laufen."));
        assert!(p.notes.iter().any(|n| n.starts_with("Das Thema endet bei Copilots Bemerkung")), "{:?}", p.notes);
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 7,75 h | Tickets\nSag einfach Bescheid, falls ich noch etwas ändern soll.\nTHEMA:\nIch kann dir leider kein passendes Thema vorschlagen.\nWenn du mir sagst, woran du gearbeitet hast, formuliere ich es gern.\nENDE").unwrap();
        assert_eq!(p.topic_text, None);
        assert_eq!(p.days[0].as_ref().unwrap().entries.len(), 1);
        // derselbe Tag nach einer Rueckfrage noch einmal
        let p = parse("COCKPIT-WOCHE KW 49/2026\nFreitag 04.12.2026 | Betrieb\n- 6 h | Drucker migriert\nTHEMA: Druckserver\nErgebnis: Läuft.\n\nFalls du am Freitag länger da warst, wäre der Tag so:\nFreitag 04.12.2026 | Betrieb\n- 1,75 h | Doku ergänzt\nENDE").unwrap();
        assert!(p.notes.iter().any(|n| n.starts_with("Freitag steht nach Copilots Rückfrage noch einmal")), "{:?}", p.notes);
        // nur das Thema: Tagesabsaetze unter "Durchführung" bleiben im Thema, die Woche kommt aus ihrem Datum
        let t = "Thema der Woche: Notebook-Rollout\nAusgangslage: Neue Geräte.\n\nDurchführung:\nMontag, 30.11.2026\n- Bedarf abgestimmt\n\nMittwoch, 02.12.2026\n- Notebooks registriert\n\nErgebnis: Alle Geräte laufen.";
        let p = parse(t).unwrap();
        assert_eq!(p.day_count(), 0);
        assert!(p.topic_text.as_deref().unwrap_or("").contains("Notebooks registriert"));
        assert_eq!(resolve_week(&p, kw_hint(t), (2026, 50)), (2026, 49));
        // KW aus der Einleitung mit Punkt, nicht aus einem Satz mittendrin; KW 1 ueber den Jahreswechsel
        let t = "Hier ist dein Wochenbericht für KW 49.\nMo 30.11. | Betrieb\n- 7,75 h | Tickets";
        assert_eq!(resolve_week(&parse(t).unwrap(), kw_hint(t), (2026, 50)), (2026, 49));
        let t = "Gerne! Wie in KW 52 besprochen, hier deine Woche:\nMontag, 04.01.2027 – Betrieb\n- Tickets (7,75 h)";
        assert_eq!(resolve_week(&parse(t).unwrap(), kw_hint(t), (2026, 50)), (2027, 1));
        let p = parse("KW 1\nMontag 28.12.2026 | Betrieb\n- 7,75 h | Tickets").unwrap();
        assert_eq!(p.week, Some((2027, 1)));
        assert_eq!(kw_hint("KW 48 hast du schon eingetragen.\nCOCKPIT-WOCHE KW 49/2026\nMontag | Betrieb"), Some(49));
        // Summen, Platzhalter, 0 h und [prüfen] an der Tagesart
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 7,75 h | bereits eingetragen\nDienstag 01.12.2026 | Urlaub\n- 0 h | Urlaub\nSumme: 0 h (Urlaub)\nMittwoch 02.12.2026 | Urlaub [prüfen]\nDonnerstag 03.12.2026 | Betrieb\n- ? h | krankgemeldet (AU) [prüfen]\nENDE").unwrap();
        assert!(p.days[0].as_ref().unwrap().entries.is_empty());
        assert!(p.notes.iter().any(|n| n.contains("nur ein Platzhalter von Copilot")), "{:?}", p.notes);
        assert!(p.days[1].as_ref().unwrap().entries.is_empty(), "{:?}", p.days[1]);
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Urlaub));
        assert_eq!(p.days[3].as_ref().unwrap().kind, Some(DayKind::Krank), "{:?}", p.days[3]);
        assert_eq!(p.notes.iter().filter(|n| n.contains("war sich Copilot unsicher")).count(), 2, "{:?}", p.notes);
        // Datum in Klammern mit Fuellwort
        let p = parse("Montag – Betrieb (Datum: 30.11.2026)\n- 7,75 h | Tickets\nMittwoch – Urlaub (02.12.2026, ganztägig)").unwrap();
        assert_eq!(p.week, Some((2026, 49)));
        // KW 53 gibt es 2027 nicht
        let p = parse("COCKPIT-WOCHE KW 53/2027\nMontag | Betrieb\n- 1 h | x").unwrap();
        assert_eq!(p.week, None);
        assert!(p.notes.iter().any(|n| n.contains("KW 53 gibt es 2027 nicht")), "{:?}", p.notes);
        // KW-Hinweis nur aus dem Kopf, nicht aus dem Thema
        assert_eq!(kw_hint("Montag | Betrieb\n- 1 h | x\nTHEMA: A\nKW 50 folgt Teil zwei."), None);
        // Quellenverweise weg, Links und Pfade melden
        let p = parse("Montag | Betrieb\n- 2 h | Server gepatcht [1][^2]\n- 1 h | Anleitung unter https://wiki.firma.de gelesen\n- 1 h | Freigabe \\\\fs01\\it angelegt").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries[0].0, "Server gepatcht");
        assert!(p.notes.iter().any(|n| n.contains("einen Link")), "{:?}", p.notes);
        assert!(p.notes.iter().any(|n| n.contains("Freigabepfad")), "{:?}", p.notes);
        // Zeichen, die beim Grossschreiben laenger oder kuerzer werden, bringen nichts zum Absturz
        for t in ["ﬁ ﬁ ı İ COCKPIT-WOCHE KW 49/2026\nMontag | Betrieb\n- 1 h | x", "ﬁ ıı Montag | Betrieb\n- 1 h | x", "İİİ\nMontag\n- 1 h | x"] {
            let _ = parse(t);
            let _ = kw_hint(t);
        }
    }

    #[test]
    fn letzte_pruefung() {
        let h = |p: &Parsed, i: usize| p.days[i].as_ref().map(|d| d.entries.iter().map(|e| e.1).sum::<f64>()).unwrap_or(0.0);
        // "(vor Ort)" ist wie "(Homeoffice)" nur ein Vermerk zur Tagesart
        let p = parse("| Tag | Tagesart | Stunden |\n|---|---|---|\n| Montag | Betrieb (vor Ort) | 7,75 |\n\nMontag:\n- Tickets bearbeitet (7,75 h)\n").unwrap();
        assert_eq!(h(&p, 0), 7.75, "{:?}", p.days[0]);
        assert_eq!(p.days[0].as_ref().unwrap().kind, Some(DayKind::Betrieb));
        // Angebot mit Stunden: kein Eintrag, aber ein Hinweis
        let p = parse("COCKPIT-WOCHE KW 49/2026\nFreitag 04.12.2026 | Betrieb\n- 4 h | Tickets bearbeitet\nIch kann dir noch die Rufbereitschaft vom Wochenende eintragen – 3 h\n\nTHEMA:\nENDE").unwrap();
        assert_eq!(h(&p, 4), 4.0, "{:?}", p.days[4]);
        assert!(p.notes.iter().any(|n| n.starts_with("Freitag: Copilots Bemerkung „Ich kann dir noch")), "{:?}", p.notes);
        let p = parse("COCKPIT-WOCHE KW 49/2026\nFreitag 04.12.2026 | Betrieb\n- 4 h | Tickets bearbeitet\nSoll ich den Rest mit Doku füllen? Das wären 3,75 h\nENDE").unwrap();
        assert_eq!(h(&p, 4), 4.0, "{:?}", p.days[4]);
        assert!(p.notes.iter().any(|n| n.starts_with("Freitag: Copilots Bemerkung „Soll ich")), "{:?}", p.notes);
        // eine eigene Taetigkeit mit "Ich kann auch …" bleibt Eintrag
        let p = parse("COCKPIT-WOCHE KW 49/2026\nFreitag 04.12.2026 | Betrieb\n- 4 h | Tickets bearbeitet\nIch kann auch Notebooks mit Intune bereitstellen, das habe ich heute gemacht – 3 h\nENDE").unwrap();
        assert_eq!(h(&p, 4), 7.0, "{:?}", p.days[4]);
        // Tage im Thema mit Stunden, danach noch andere Tage: Hinweis fuer die Tage ohne eigene Zeile
        let p = parse("COCKPIT-WOCHE KW 49/2026\nTHEMA: Rollout\nDurchführung:\nMontag\n7,75 h – Geräte registriert\nDienstag\n7,75 h – Profile zugewiesen\nErgebnis: Fertig.\n\nMittwoch 02.12.2026 | Schule\nFreitag 04.12.2026 | Betrieb\n- 6 h | Tickets\nENDE").unwrap();
        assert_eq!(h(&p, 4), 6.0, "{:?}", p.days[4]);
        assert!(p.notes.iter().any(|n| n.starts_with("Im Thema stehen Tagesabsätze mit Stunden (Montag, Dienstag)")), "{:?}", p.notes);
    }

    #[test]
    fn gegenpruefung_rueckfragen() {
        let h = |p: &Parsed, i: usize| p.days[i].as_ref().map(|d| d.entries.iter().map(|e| e.1).sum::<f64>()).unwrap_or(0.0);
        // Rueckfrage mit Stundenzahl am Ende ist kein Eintrag, "Ich kann auch … – 3 h" schon
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMittwoch 02.12.2026 | Betrieb\n- ? h | OFFEN\nSoll ich den Mittwoch mit der Sollzeit füllen? Das wären 7,75 h\nFreitag 04.12.2026 | Betrieb\n- 1 h | Abstimmung\nFalls du das Teammeeting mitzählen willst: 1 h\nTHEMA:\nMöchtest du den Notebook-Rollout als Thema? Er lief über 12,5 h\nENDE").unwrap();
        assert_eq!(h(&p, 2), 0.0, "{:?}", p.days[2]);
        assert_eq!(h(&p, 4), 1.0, "{:?}", p.days[4]);
        assert_eq!(p.topic_text, None);
        // Copilots zweite Fassung nach einer Rueckfrage kommt nicht dazu, ein Hinweis nennt sie
        let p = parse("COCKPIT-WOCHE KW 49/2026\nFreitag 04.12.2026 | Betrieb\n- 4 h | Tickets bearbeitet\n- 2 h | Notebooks vorbereitet\n\nMöchtest du, dass ich noch etwas anpasse?\n\nZum Beispiel könnte ich die Tätigkeiten ausführlicher beschreiben:\n\n- 4 h | Tickets zu Druckern bearbeitet\n- 2 h | Notebooks mit Intune vorbereitet\n").unwrap();
        assert_eq!(h(&p, 4), 6.0, "{:?}", p.days[4]);
        assert!(p.notes.iter().any(|n| n.starts_with("Freitag: Der Tag endet bei Copilots Bemerkung")), "{:?}", p.notes);
        // Vorschlagsliste nach einer Frage im Thema gehoert nicht dazu
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 7,75 h | Tickets\nTHEMA: Druckerumzug\nDurchführung:\n- Drucker abgebaut\n\nMöchtest du, dass ich noch ein Ergebnis formuliere? Möglich wäre\n- Alle Drucker laufen\nENDE").unwrap();
        assert_eq!(p.topic_text.as_deref(), Some("Durchführung:\n- Drucker abgebaut"));
        assert!(p.notes.iter().any(|n| n.starts_with("Das Thema endet bei Copilots Bemerkung")), "{:?}", p.notes);
        // KW-Ueberschrift mit Zusatz zaehlt, die KW aus der Einleitung nicht
        let t = "Gerne, wie bei KW 48:\nKalenderwoche 49 – Fachinformatiker Systemintegration\nMontag | Betrieb\n- 7,75 h | Tickets";
        assert_eq!(resolve_week(&parse(t).unwrap(), kw_hint(t), (2026, 50)), (2026, 49));
        let t = "Hier ist dein Bericht für KW 49:\n\nKW-Ziel: Rollout bis KW 51 abschließen\n\n**Montag**\n- Tickets – 7,75 h";
        assert_eq!(resolve_week(&parse(t).unwrap(), kw_hint(t), (2026, 50)), (2026, 49));
        // nur Thema: ein Datum aus Ausgangslage oder Ausblick legt keine Woche fest, Tage aus zwei Wochen auch nicht
        let p = parse("Thema der Woche: Störung VPN\nAusgangslage:\nFreitag, 27.11.2026: Außendienst meldet Abbrüche.\nDurchführung: Zertifikat erneuert.\nErgebnis: VPN stabil.").unwrap();
        assert_eq!(p.week, None);
        let p = parse("Thema der Woche: Inventur\nDurchführung:\nDonnerstag, 26.11.2026: Scanner vorbereitet.\nMontag, 30.11.2026: Geräte gescannt.\nErgebnis: Liste aktuell.").unwrap();
        assert_eq!(p.week, None);
        let p = parse("COCKPIT-WOCHE KW 49/2026\nTHEMA: Mailserver\nAusgangslage:\nFreitag, 27.11.2026: Mails verzögert.\nDurchführung:\nMontag, 30.11.2026: Warteschlangen geprüft.\nErgebnis: Läuft.\nENDE").unwrap();
        assert!(p.notes.is_empty(), "{:?}", p.notes);
        // Tage unter "Durchführung": mit einer Tagesart darunter ist es die Woche, sonst Thema mit Hinweis
        let p = parse("Thema der Woche: Drucker\nDurchführung:\nMontag\nDrucker abgebaut – 3 h\nMittwoch\nBerufsschule\nDonnerstag\nTestdrucke – 7,75 h\nErgebnis: Läuft.").unwrap();
        assert_eq!(h(&p, 0), 3.0, "{:?}", p.days);
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Schule));
        let p = parse("COCKPIT-WOCHE KW 49/2026\nTHEMA: Drucker\nDurchführung:\nMontag\n- 3 h | Drucker abgebaut\nErgebnis: Fertig.\nENDE").unwrap();
        assert_eq!(p.day_count(), 0);
        assert!(p.notes.iter().any(|n| n.starts_with("Im Thema stehen Tagesabsätze mit Stunden (Montag)")), "{:?}", p.notes);
    }

    const V2_ANSWER: &str = "Quellen: gelesen Kalender, Outlook, Teams-Chats, OneDrive; nicht lesbar: Planner [1]
Belege Mo: 09:00–09:15 Teamrunde (Termin), 10:12 Mail gesendet an max@firma.de, 13:00–15:30 Chat und Datei [2]
Belege Di: Berufsschule laut Kalender
Belege Mi: ganztägig Urlaub im Kalender
Belege Do: keine
Belege Fr: 08:30–10:00 Besprechung mit Transkript, Server 10.0.0.5
Offene Fragen: Was war am Donnerstag?

```text
COCKPIT-WOCHE KW 50/2026

Montag 07.12.2026 | Betrieb
- 0,25 h | Teamrunde: Wochenplanung im Service Desk
- 2,5 h | Benutzerkonten im Active Directory angelegt und Gruppen zugewiesen [2]
- 1,5 h | Druckerwarteschlange geprüft und Treiber aktualisiert [prüfen]

Dienstag 08.12.2026 | Schule

Mittwoch 09.12.2026 | Urlaub [prüfen]

Donnerstag 10.12.2026 | Betrieb
- ? h | OFFEN

Freitag 11.12.2026 | Betrieb
- 1,5 h | Schulung: Grundlagen Microsoft Intune
- 2 h | Notebooks mit Intune registriert und Richtlinien zugewiesen

THEMA: Notebooks mit Intune bereitgestellt
Ausgangslage: Für zwei neue Mitarbeitende in der Buchhaltung mussten Notebooks bereitgestellt werden.

Durchführung: Geräte in Intune registriert, Profile und Apps zugewiesen, Anmeldung getestet.

Ergebnis: Beide Geräte waren einsatzbereit und wurden übergeben.
ENDE
```";

    fn check_v2(p: &Parsed) {
        assert_eq!(p.week, Some((2026, 50)), "{:?}", p);
        let mo = &p.days[0].as_ref().unwrap().entries;
        assert_eq!(mo.len(), 3, "{:?}", mo);
        assert_eq!(mo[0], ("Teamrunde: Wochenplanung im Service Desk".to_string(), 0.25));
        assert_eq!(mo[1], ("Benutzerkonten im Active Directory angelegt und Gruppen zugewiesen".to_string(), 2.5));
        assert_eq!(mo[2], ("Druckerwarteschlange geprüft und Treiber aktualisiert [prüfen]".to_string(), 1.5));
        assert_eq!(p.days[1].as_ref().unwrap().kind, Some(DayKind::Schule));
        assert!(p.days[1].as_ref().unwrap().entries.is_empty());
        assert_eq!(p.days[2].as_ref().unwrap().kind, Some(DayKind::Urlaub));
        assert!(p.days[2].as_ref().unwrap().entries.is_empty());
        assert!(p.notes.iter().any(|n| n.starts_with("Mittwoch: Bei „Urlaub [prüfen]“")), "{:?}", p.notes);
        assert!(p.days[3].as_ref().unwrap().entries.is_empty());
        assert!(p.notes.iter().any(|n| n.contains("nichts gefunden") && n.contains("Donnerstag")), "{:?}", p.notes);
        assert_eq!(p.days[4].as_ref().unwrap().entries.len(), 2);
        assert_eq!(p.topic_title.as_deref(), Some("Notebooks mit Intune bereitgestellt"));
        let t = p.topic_text.as_deref().unwrap();
        assert!(t.starts_with("Ausgangslage:") && t.ends_with("übergeben."), "{}", t);
        // Pruefliste vor dem Block zaehlt nicht: keine Hinweise auf E-Mail- oder IP-Adresse
        assert!(!p.notes.iter().any(|n| n.contains("abgeschnitten") || n.contains("IP-Adresse") || n.contains("E-Mail-Adresse") || n.contains("mehrmals")), "{:?}", p.notes);
    }

    fn prompt_kw50() -> String {
        let known = [None, Some(DayKind::Schule), None, None, None];
        copilot_prompt(&PromptInfo { year: 2026, kw: 50, profession: "", training_year: 1, targets: [8.0; 5], known, filled: [false; 5] }, None)
    }

    #[test]
    fn v2_antworten() {
        let pr = prompt_kw50();
        assert!(parse(&pr).unwrap_err().contains("Beispiel aus dem Prompt"));
        let bare = |t: &str| t.replace("```text\n", "").replace("```\n", "").replace("```", "");
        assert!(parse(&bare(&pr)).unwrap_err().contains("Beispiel aus dem Prompt"));
        // nur die Antwort, ganzer Chat, ganzer Chat ohne Codebloecke, Prompt im Block und Antwort ohne
        check_v2(&parse(V2_ANSWER).unwrap());
        check_v2(&parse(&format!("{}\n\n{}", pr, V2_ANSWER)).unwrap());
        check_v2(&parse(&format!("{}\n\n{}", bare(&pr), bare(V2_ANSWER))).unwrap());
        check_v2(&parse(&format!("{}\n\n{}", pr, bare(V2_ANSWER))).unwrap());
        // nur der Codeblock (Kopieren-Knopf)
        let block = V2_ANSWER.split("```").nth(1).unwrap().trim_start_matches("text\n");
        check_v2(&parse(block).unwrap());
        // Copilot haengt trotzdem eine Rueckfrage und Quellen an
        check_v2(&parse(&format!("{}\n\nMöchtest du, dass ich den Donnerstag aus deinem Kalender ergänze?\n[1]: https://example.invalid/a", V2_ANSWER)).unwrap());
        // Pruefliste landet im Block hinter dem Thema: das Thema endet bei „Quellen“/„Belege“
        let inside = V2_ANSWER.replace("übergeben.\nENDE", "übergeben.\nQuellen: gelesen Kalender, Outlook\nBelege Mo: Termin 09:00\nENDE");
        let q = parse(&inside).unwrap();
        assert!(q.topic_text.as_deref().unwrap().ends_with("übergeben."), "{:?}", q.topic_text);
        // Plan B ohne RÜCKFRAGE-Zeile: an der Bitte erkannt
        let b = parse("Ich sehe in diesem Chat keine Arbeitsdaten (Kalender, Mails, Teams). Schick mir bitte Stichpunkte je Tag:\n- Montag:\n- Dienstag:\n- Mittwoch:\n- Donnerstag:\n- Freitag:");
        assert!(b.unwrap_err().contains("bittet um Stichpunkte"));
        let b2 = parse("Ich sehe keine Arbeitsdaten. Schick mir bitte Stichpunkte je Tag:\nMontag: …\nDienstag: …\nMittwoch: …\nDonnerstag: …\nFreitag: …");
        assert!(b2.unwrap_err().contains("bittet um Stichpunkte"));
        // Stichpunkte nach Plan B: Copilot schreibt die Woche, der ganze Chat zaehlt
        let chat = format!("{}\n\nIch sehe keine Arbeitsdaten. Schick mir bitte Stichpunkte je Tag.\n\nMo Benutzer angelegt 3h, Mi Drucker 2h\n\n{}", pr, V2_ANSWER);
        check_v2(&parse(&chat).unwrap());
        // Antwort doppelt eingefuegt: einmal uebernommen, jede Zeile "2× im Text"
        let twice = parse(&format!("{}\n\n{}", V2_ANSWER, V2_ANSWER)).unwrap();
        check_v2(&twice);
        assert_eq!((twice.copies, twice.copy_used, twice.copies_same), (2, 2, true));
        assert_eq!(twice.times(0, "Teamrunde: Wochenplanung im Service Desk", 0.25), 2);
        assert_eq!(twice.times(4, "Schulung: Grundlagen Microsoft Intune", 1.5), 2);
        assert!(twice.copy_text.starts_with("COCKPIT-WOCHE KW 50/2026") && twice.copy_text.ends_with("ENDE"), "{}", twice.copy_text);
        // nur einmal: keine Fassungen, jede Zeile einmal
        let once = parse(V2_ANSWER).unwrap();
        assert_eq!((once.copies, once.repeats.len()), (0, 0));
        assert_eq!(once.times(0, "Teamrunde: Wochenplanung im Service Desk", 0.25), 1);
        assert_eq!(once.times(0, "Gibt es nicht", 1.0), 0);
    }

    /// Bild 11 aus der Bestandsaufnahme: dieselbe Tabelle dreimal ohne Zeilenumbruch dazwischen eingefuegt
    const BILD11: &str = "KW 50/2026\nTag | Datum | Tätigkeit | Stunden\nMontag | 07.12 | Server gepatcht | 2 h\nDienstag | 08.12.2026 | Berufsschule: LF3 Subnetting, LF4 Schutzbedarf | 8\nMittwoch | 09.12. | Erholungsurlaub | 0\nDonnerstag | 10.12.2026 | Feiertag: Rufbereitschaft, Mailserver neu gestartet | 2 h\nFreitag | Server auf Ubuntu 22.04 aktualisiert | 3 h";

    #[test]
    fn mehrfach_eingefuegt() {
        let one = parse(BILD11).unwrap();
        let three = parse(&BILD11.repeat(3)).unwrap();
        // "3 hKW 50/2026" wird getrennt, jede Zeile einmal mit "3× im Text"
        assert!(split_seams(&BILD11.repeat(2)).contains("| 3 h\nKW 50/2026\n"));
        assert_eq!(three.days, one.days);
        assert_eq!(three.week, Some((2026, 50)));
        let mo = three.days[0].as_ref().unwrap();
        assert_eq!(mo.entries, vec![("Server gepatcht".to_string(), 2.0)]);
        assert_eq!(three.times(0, "Server gepatcht", 2.0), 3);
        assert_eq!(three.times(4, "Server auf Ubuntu 22.04 aktualisiert", 3.0), 3);
        assert_eq!(day_sum_note(mo, 8.0).as_deref(), Some("nur 2 h von 8 h"));
        assert_eq!((three.copies, three.copy_used, three.copies_same), (3, 3, true));
        assert_eq!(three.copy_text, BILD11);
        // Hinweise nur einmal, nichts zu "0 h" oder "hKW"
        assert_eq!(three.notes, one.notes);
        assert!(!three.notes.iter().any(|n| n.contains("hKW") || n.contains("0 h übernommen")), "{:?}", three.notes);
        // mit Zeilenumbruch dazwischen dasselbe
        let nl = parse(&format!("{}\n{}\n\n{}", BILD11, BILD11, BILD11)).unwrap();
        assert_eq!((nl.days.clone(), nl.copies, nl.times(0, "Server gepatcht", 2.0)), (one.days.clone(), 3, 3));
        // verschiedene Fassungen: die letzte gilt, nichts wird vereinigt
        let v2 = BILD11.replace("Server gepatcht | 2 h", "Server gepatcht und neu gestartet | 2,5 h").replace("Montag | 07.12 | ", "Montag | 07.12 | ");
        let mixed = parse(&format!("{}{}", BILD11, v2)).unwrap();
        assert_eq!(mixed.days[0].as_ref().unwrap().entries, vec![("Server gepatcht und neu gestartet".to_string(), 2.5)]);
        assert_eq!((mixed.copies, mixed.copy_used, mixed.copies_same), (2, 2, false));
        assert_eq!(mixed.times(4, "Server auf Ubuntu 22.04 aktualisiert", 3.0), 2);
        assert_eq!(mixed.times(0, "Server gepatcht und neu gestartet", 2.5), 1);
        // die letzte Fassung ohne Montag: ein Hinweis nennt ihn
        let no_mo = BILD11.replace("Montag | 07.12 | Server gepatcht | 2 h\n", "");
        let m2 = parse(&format!("{}\n{}", BILD11, no_mo)).unwrap();
        assert!(m2.days[0].is_none(), "{:?}", m2.days[0]);
        assert!(m2.notes.iter().any(|n| n.starts_with("Montag steht nur in Antwort 1")), "{:?}", m2.notes);
        // ein Wochenkopf mit Text danach ("KW 50/2026 – Zusammenfassung") ist keine neue Fassung
        let summary = parse(&format!("{}\nKW 50/2026 – Zusammenfassung\nMontag | 07.12 | Doku | 1 h", BILD11)).unwrap();
        assert_eq!(summary.copies, 0);
    }

    #[test]
    fn nahtstellen() {
        assert_eq!(split_seams("Freitag | Server | 3 hKW 50/2026\nTag"), "Freitag | Server | 3 h\nKW 50/2026\nTag");
        assert_eq!(split_seams("Ergebnis: übergeben.ENDECOCKPIT-WOCHE KW 50/2026"), "Ergebnis: übergeben.\nENDE\nCOCKPIT-WOCHE KW 50/2026");
        assert_eq!(split_seams("- 2 h | Doku| 8KW50/2026"), "- 2 h | Doku| 8\nKW50/2026");
        // kein Umbruch: Leerzeichen davor, keine Jahreszahl, Grossbuchstabe vor ENDE, Satzanfang
        for t in ["Doku zu KW 50/2026 geschrieben", "Tickets aus KW 49 nachgetragen", "LEGENDE", "ENDE", "COCKPIT-WOCHE KW 50/2026", "„COCKPIT-WOCHE KW 50/2026“", "- 1 h | PKW-Flotte geprüft", "Wochenende"] {
            assert_eq!(split_seams(t), t);
        }
        // "COCKPIT-WOCHE ENDE" beendet die Woche und beginnt keine neue Fassung
        let p = parse("COCKPIT-WOCHE KW 49/2026\nMontag | Betrieb\n- 2 h | Server gepatcht\nCOCKPIT-WOCHE ENDE\nMöchtest du mehr?").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries, vec![("Server gepatcht".to_string(), 2.0)]);
        assert_eq!(p.copies, 0);
        assert!(!p.notes.iter().any(|n| n.contains("abgeschnitten")), "{:?}", p.notes);
        // zwei Fassungen mit Kennzeile hintereinander geklebt, die erste abgebrochen: die vollstaendige gilt
        let cut = "COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 2 h | Server gep";
        let full = "COCKPIT-WOCHE KW 49/2026\nMontag 30.11.2026 | Betrieb\n- 2 h | Server gepatcht\n- 1 h | Doku\nENDE";
        let q = parse(&format!("{}{}", cut, full)).unwrap();
        assert_eq!(q.days[0].as_ref().unwrap().entries.len(), 2, "{:?}", q);
        assert_eq!((q.copies, q.copy_used), (2, 2));
        let q2 = parse(&format!("{}\n{}", full, cut)).unwrap();
        assert_eq!(q2.days[0].as_ref().unwrap().entries.len(), 2, "{:?}", q2);
        assert_eq!((q2.copies, q2.copy_used), (2, 1));
    }

    #[test]
    fn dubletten_in_einer_antwort() {
        // Termin und Recap: einmal uebernommen, "2× im Text", ein spaeteres [prüfen] bleibt
        let p = parse("COCKPIT-WOCHE KW 50/2026\nMontag | Betrieb\n- 1 h | Teamrunde\n- 2 h | Server gepatcht\n- 1 h | Teamrunde [prüfen]\nENDE").unwrap();
        assert_eq!(p.days[0].as_ref().unwrap().entries, vec![("Teamrunde [prüfen]".to_string(), 1.0), ("Server gepatcht".to_string(), 2.0)]);
        assert_eq!(p.times(0, "Teamrunde", 1.0), 2);
        assert_eq!(p.times(0, "Teamrunde [prüfen]", 1.0), 2);
        assert!(!p.notes.iter().any(|n| n.contains("mehrmals")), "{:?}", p.notes);
        // "schon eingetragen" wie beim Ergaenzen: gleicher Text, Leerraum und Gross-/Kleinschreibung egal
        let mut w = Week::empty(2026, 50, &T);
        w.days[0].entries.push(Entry { id: "a".into(), text: "server  Gepatcht".into(), hours: 1.0 });
        assert!(already_in(&w, 0, "Server gepatcht") && !already_in(&w, 1, "Server gepatcht") && !already_in(&w, 0, "Teamrunde"));
        // gleicher Text mit anderen Stunden: beide bleiben, ein Hinweis
        let q = parse("COCKPIT-WOCHE KW 50/2026\nMontag | Betrieb\n- 1 h | Teamrunde\n- 1,5 h | Teamrunde\nENDE").unwrap();
        assert_eq!(q.days[0].as_ref().unwrap().entries.len(), 2);
        assert!(q.notes.iter().any(|n| n.starts_with("Montag: „Teamrunde“ steht mehrmals da, mit 1 h und 1,5 h")), "{:?}", q.notes);
    }

    #[test]
    fn v21_rueckfrage() {
        let pr = prompt_kw50();
        assert!(pr.contains("schreib in die erste Zeile nur das Wort RÜCKFRAGE."));
        let plan_b = "RÜCKFRAGE\nIch kann in diesem Chat weder Kalender noch Mails oder Teams lesen. Schreib mir bitte je Tag, was du gemacht hast, womit und wie lange.";
        let cases = [
            plan_b.to_string(),
            plan_b.replace("RÜCKFRAGE\n", "**RÜCKFRAGE**\n\n"),
            plan_b.replace("RÜCKFRAGE\n", "RÜCKFRAGE: "),
            plan_b.replace("RÜCKFRAGE\n", "### RÜCKFRAGE\n"),
            plan_b.replace("Schreib mir bitte je Tag", "Bitte nenne je Tag"),
            // trotz Prompt eine Tagesliste darunter
            format!("{}\n\nMontag 07.12.2026:\nDienstag 08.12.2026: Schule\nMittwoch 09.12.2026:\nDonnerstag 10.12.2026:\nFreitag 11.12.2026:", plan_b),
            // ganzer Chat: Prompt und Rueckfrage, auch ohne Codebloecke
            format!("{}\n\n{}", pr, plan_b),
            format!("{}\n\n{}", pr.replace("```text\n", "").replace("```\n", ""), plan_b),
        ];
        for t in &cases {
            let e = parse(t).unwrap_err();
            assert!(e.contains("bittet um Stichpunkte"), "{}\n---\n{}", e, t);
        }
        // ganzer Chat: Prompt, Rueckfrage, meine Stichpunkte, dann die Woche
        let chat = format!("{}\n\n{}\n\nMo 3 h Benutzer angelegt, 1,5 h Drucker\nFr Schulung Intune\n\n{}", pr, plan_b, V2_ANSWER);
        check_v2(&parse(&chat).unwrap());
        // Woche mit Kennzeile und RÜCKFRAGE dahinter: die Woche zaehlt
        check_v2(&parse(&format!("{}\n\nRÜCKFRAGE: Soll ich den Donnerstag ergänzen?", V2_ANSWER)).unwrap());
        // Woche ohne Kennzeile mit Stunden an mehreren Tagen: keine Rueckfrage
        let p = parse("RÜCKFRAGE: Kalender fehlt, ich habe mit deinen Stichpunkten gearbeitet.\n\nMontag 07.12.2026 | Betrieb\n- 3 h | Tickets bearbeitet\n\nDienstag 08.12.2026 | Betrieb\n- 4 h | Notebooks vorbereitet").unwrap();
        assert_eq!(p.entry_count(), 2, "{:?}", p);
        // „Rückfrage“ in normaler Schreibweise ist keine Plan-B-Antwort
        assert!(!asks_back("Rückfrage: Soll ich den Mittwoch ergänzen?"));
    }

    // -----------------------------------------------------------------------
    // Vorlage fuer den Copilot-Prompt
    // -----------------------------------------------------------------------

    /// Der Prompt bis 2.1.0, unveraendert: Massstab fuer die Standard-Vorlage
    fn alter_prompt(i: &PromptInfo) -> String {
        let date = |d: usize| de_date(day_date(i.year, i.kw, d));
        let soll: Vec<String> = (0..5).map(|d| format!("{} {} h", &DAY_NAMES[d][..2], fmt_h(i.targets[d]))).collect();
        let beruf = if i.profession.trim().is_empty() { "Fachinformatiker/-in für Systemintegration" } else { i.profession.trim() };
        let known: Vec<String> = (0..5)
            .filter_map(|d| i.known[d].filter(|k| *k != DayKind::Betrieb).map(|k| format!("{} {}", DAY_NAMES[d], k.label())))
            .collect();
        let known = if known.is_empty() { String::new() } else { format!("\nSteht schon fest: {}.", known.join(", ")) };
        let filled: Vec<&str> = (0..5).filter(|d| i.filled[*d]).map(|d| DAY_NAMES[d]).collect();
        let filled = if filled.is_empty() { String::new() } else { format!("\nSchon eingetragen, bitte weglassen: {}.", filled.join(", ")) };
        let mut example = String::new();
        let mut short_day = true;
        for d in (0..5).filter(|d| !i.filled[*d]) {
            let kind = i.known[d].unwrap_or(DayKind::Betrieb);
            example.push_str(&format!("{} {} | {}\n", DAY_NAMES[d], date(d), kind.label()));
            let t = i.targets[d];
            if kind == DayKind::Betrieb && t > 0.0 {
                let a = ((t * 0.4) / 0.25).round() * 0.25;
                if a > 0.0 && a < t && short_day {
                    // ein Tag unter Soll: Copilot soll nichts auffuellen
                    example.push_str(&format!("- {} h | {}\n", fmt_h(a), EXAMPLE_ENTRY));
                    short_day = false;
                } else if a > 0.0 && a < t {
                    example.push_str(&format!("- {} h | {}\n- {} h | {}\n", fmt_h(a), EXAMPLE_ENTRY, fmt_h(t - a), EXAMPLE_ENTRY));
                } else {
                    example.push_str(&format!("- {} h | {}\n", fmt_h(t), EXAMPLE_ENTRY));
                }
            }
            example.push('\n');
        }
        format!(
            "Du hilfst mir, meinen Ausbildungsnachweis (Berichtsheft) zu schreiben. Ziel: meine Arbeit dieser Woche möglichst vollständig aus meinen Microsoft-365-Daten zusammentragen und so ausgeben, dass ich sie direkt in mein Berichtsheft übernehmen kann. Arbeite gründlich, auch wenn es länger dauert.

ZEITRAUM
KW {kw}/{year}: Montag {von} bis Freitag {bis}, Zeitzone Europe/Berlin. Nur diese fünf Tage. Rechne mit diesen Daten, nicht mit „letzte Woche“.

ÜBER MICH
Auszubildende/r {beruf}, {jahr}. Ausbildungsjahr. Sollzeit: {soll}.{known}{filled}

ZUGRIFF
Prüf zuerst, welche Quellen aus der Liste unten du lesen kannst. Arbeite mit allem, was du lesen kannst, und mit meinen Stichpunkten. Fehlt eine Quelle, arbeite mit dem Rest und nenne die Lücke in der Prüfliste. Siehst du gar keine Arbeitsdaten und stehen unten keine Stichpunkte, schreib in die erste Zeile nur das Wort RÜCKFRAGE. Darunter sagst du in einem Satz, was du nicht lesen kannst, und bittest mich um Stichpunkte je Tag (was, womit, wie lange), ohne Beispielzeilen mit Wochentag oder Stunden und ohne Codeblock. Aus meiner Antwort schreibst du dann die Woche nach diesen Regeln.

EINTRÄGE
- Nur, was die Belege oder meine Stichpunkte hergeben. Erfinde nichts. Findest du zu einem Tag nichts, schreib dort nur „- ? h | OFFEN“.
- Was zur selben Tätigkeit gehört (Termin, Mails, Chat, Datei), wird ein Eintrag. Läuft etwas über mehrere Tage, schreib je Tag nur den Teil dieses Tages.
- Sachliche Stichpunkte mit Fachbegriffen: was, womit, mit welchem Ergebnis. Also „Notebook mit Intune bereitgestellt und übergeben“, nicht „IT-Support“. Höchstens etwa 120 Zeichen je Eintrag.
- Kurze Absprachen gehören zur Tätigkeit. Regeltermine (z. B. Teamrunde) kurz, Inhalt nur aus Notizen oder Transkript.
- Unterweisungen und Schulungen als eigener Eintrag, beginnend mit „Unterweisung:“ oder „Schulung:“.
- Bist du unsicher (z. B. nur ein Termin ohne Notizen), häng „[prüfen]“ an den Eintrag.
- Keine Namen von Personen, Kunden oder Firmen (schreib „für die Buchhaltung“), keine E-Mail- oder IP-Adressen, Rechnernamen, Ticketnummern, Telefonnummern, Links, Datei- oder Freigabepfade, Passwörter oder Lizenzschlüssel, nichts Vertrauliches. Zitiere keine Mails oder Chats wörtlich.
- Schreib auf Deutsch, auch wenn Belege englisch sind.

STUNDEN UND TAGESART
- Stunden immer als eine Zahl in Viertelstunden mit h, z. B. „1,5 h“, ohne „ca.“, „~“, Minuten oder Spannen wie „1–2 h“. Termine mit ihrer Dauer, Überschneidungen nur einmal. Bei Mails, Chats und Dateien schätz vorsichtig, die Zeitspanne der Nachrichten ist nur eine Obergrenze. Grob geschätzt: deine beste Schätzung und „[prüfen]“.
- Ein Tag hat höchstens seine Sollzeit. Reichen die Belege nicht, bleibt die Summe kleiner, den Rest trage ich selbst ein. Füll nichts auf.
- Was oben feststeht, gilt. Sonst erkennst du Schule, Urlaub, Krank oder Feiertag an ganztägigen Kalendereinträgen oder einer Abwesenheitsnotiz. Schreib dann „[prüfen]“ hinter die Tagesart.
- An Schul-, Urlaubs-, Krank- und Feiertagen steht unter der Tageszeile nichts, auch keine Zeile mit 0 h oder mit der Sollzeit. Die Schulthemen trage ich selbst ein.

THEMA
Ein Arbeitsvorgang der Woche mit möglichst viel eigenem Anteil, den die Belege gut abdecken. Den Titel schreibst du in dieselbe Zeile wie „THEMA:“, darunter bis 1200 Zeichen in den Absätzen Ausgangslage, Durchführung, Ergebnis. Keine Zeile beginnt mit einem Wochentag. Was ich dabei gelernt habe, schreibe ich selbst. Gibt es keinen solchen Vorgang, schreib nur „THEMA:“ ohne Text darunter.

AUSGABE
Zuerst, außerhalb des Codeblocks, eine Prüfliste mit höchstens 12 Zeilen (Quellenverweise erlaubt):
Quellen: gelesen …, nicht oder nur teilweise lesbar …
Belege Mo: … bis Belege Fr: … (Art und Uhrzeit, ohne Namen)
Offene Fragen: …
Danach genau ein Codeblock in diesem Format, ohne Fettschrift, Sternchen, Links und Quellenverweise (wie [1], hochgestellte Zahlen oder „Quelle:“). Das Beispiel zeigt nur das Format, übernimm keine Inhalte daraus:

```text
{marker} KW {kw}/{year}

{example}THEMA: {title}
Ausgangslage: …

Durchführung: …

Ergebnis: …
ENDE
```

Tagesart ist Betrieb, Schule, Urlaub, Krank oder Feiertag. Prüf vor der Ausgabe: alle übrigen Tage da, keine Zeile doppelt (Termin und Recap derselben Besprechung sind ein Eintrag), kein Tag über der Sollzeit, keine Namen, letzte Zeile ENDE. Nach dem Codeblock nichts mehr, Fragen gehören in die Prüfliste.

QUELLEN
Geh Tag für Tag vor, Montag bis Freitag, und durchsuch an jedem Tag jede Quelle einzeln. Zeigt eine Suche nicht alle Treffer, such enger, statt Treffer wegzulassen.
1. Kalender: Termine, die ich organisiert oder angenommen habe, mit Dauer. Abgesagte, abgelehnte und private weglassen. Eine Einladung allein beweist nicht, dass ich dabei war.
2. Teams-Besprechungen: Transkripte, Zusammenfassungen (Recap), Notizen, Besprechungschats.
3. Outlook: Gesendete Elemente (geschrieben, beantwortet, weitergeleitet) und Mails, die ich bearbeitet habe. Newsletter und automatische Mails nur, wenn sie meine Arbeit belegen.
4. Teams-Chats und Kanalbeiträge, in denen ich geschrieben habe.
5. Dateien in OneDrive, SharePoint und Teams (Word, Excel, PowerPoint, OneNote, PDF), die ich erstellt oder bearbeitet habe.
6. Aufgaben in Planner und To Do, die ich erledigt oder bearbeitet habe.
7. Alles Weitere, was du erreichst (z. B. Loop, Ticketsystem, Wiki).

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
            filled = filled,
            marker = MARKER,
            example = example,
            title = EXAMPLE_TITLE,
        )
    }
    fn info<'a>(year: i32, kw: u32, profession: &'a str, training_year: u32, targets: [f64; 5], known: [Option<DayKind>; 5], filled: [bool; 5]) -> PromptInfo<'a> {
        PromptInfo { year, kw, profession, training_year, targets, known, filled }
    }

    #[test]
    fn vorlage_standard_gleich_altem_prompt() {
        let profs = ["", "Fachinformatiker/-in für Daten- und Prozessanalyse", "  IT-System-Elektroniker/-in  ", "Beruf {kw} mit {format} und {fest}", "{", "}{"];
        let targets = [[8.0; 5], T, [0.0, 8.0, 8.0, 8.0, 4.0], [4.0; 5], [10.0, 0.0, 0.25, 7.5, 8.0], [0.0; 5]];
        let kinds = [None, Some(DayKind::Betrieb), Some(DayKind::Schule), Some(DayKind::Urlaub), Some(DayKind::Feiertag), Some(DayKind::Krank)];
        let weeks = [(2025, 1), (2025, 52), (2026, 1), (2026, 9), (2026, 49), (2026, 50), (2026, 53), (2027, 1), (2027, 26), (2028, 52), (2029, 30), (2020, 53)];
        // feste Faelle aus den uebrigen Tests
        let known49 = [None, Some(DayKind::Schule), None, Some(DayKind::Feiertag), None];
        let mut cases = vec![
            info(2026, 49, "", 1, T, known49, [false; 5]),
            info(2026, 49, "", 1, T, known49, [true, false, true, false, false]),
            info(2026, 50, "", 1, [8.0; 5], [None, Some(DayKind::Schule), None, None, None], [false; 5]),
            info(2026, 50, "", 1, [8.0; 5], [None; 5], [true; 5]),
            info(2026, 50, "", 0, [8.0; 5], [Some(DayKind::Urlaub); 5], [false; 5]),
        ];
        // dazu viele Mischungen (feste Zufallsfolge)
        let mut seed: u64 = 0x2b1d_2026;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as usize) % n
        };
        for _ in 0..800 {
            let (y, k) = weeks[next(weeks.len())];
            let known: [Option<DayKind>; 5] = std::array::from_fn(|_| kinds[next(kinds.len())]);
            let filled: [bool; 5] = std::array::from_fn(|_| next(3) == 0);
            cases.push(info(y, k, profs[next(profs.len())], next(5) as u32, targets[next(targets.len())], known, filled));
        }
        for i in &cases {
            let old = alter_prompt(i);
            assert_eq!(copilot_prompt(i, None), old, "KW {}/{}", i.kw, i.year);
            assert_eq!(copilot_prompt(i, Some(DEFAULT_TEMPLATE)), old);
            // leere oder nur aus Leerzeichen bestehende Vorlage: Standard
            assert_eq!(copilot_prompt(i, Some("")), old);
            assert_eq!(copilot_prompt(i, Some(" \n\n ")), old);
        }
        // die Liste im Editor nennt jeden Platzhalter der Standard-Vorlage, und die kennt alle
        for (k, _) in PLACEHOLDERS {
            assert!(DEFAULT_TEMPLATE.contains(&format!("{{{}}}", k)), "{}", k);
        }
        assert!(unknown_placeholders(DEFAULT_TEMPLATE).is_empty());
        assert!(has_format(DEFAULT_TEMPLATE) && has_format(FORMAT_SECTION));
        assert!(DEFAULT_TEMPLATE.contains(FORMAT_SECTION));
    }

    #[test]
    fn vorlage_platzhalter() {
        let known = [None, Some(DayKind::Schule), None, None, None];
        let i = info(2026, 50, "Fachinformatiker/-in für Systemintegration", 2, [8.0, 8.0, 8.0, 8.0, 6.5], known, [true, false, false, false, false]);
        let p = copilot_prompt(&i, Some("KW {kw}/{jahr}, {Montag} bis {FREITAG}\n{ beruf } im {ausbildungsjahr}. Jahr\nSoll: {sollzeit}\n{fest}\n{format}\nENDE der Vorlage"));
        assert!(p.starts_with("KW 50/2026, 07.12.2026 bis 11.12.2026\nFachinformatiker/-in für Systemintegration im 2. Jahr\nSoll: Mo 8 h, Di 8 h, Mi 8 h, Do 8 h, Fr 6,5 h\n"), "{}", p);
        assert!(p.contains("\nSoll: Mo 8 h, Di 8 h, Mi 8 h, Do 8 h, Fr 6,5 h\nSteht schon fest: Dienstag Schule.\nSchon eingetragen, bitte weglassen: Montag.\n```text\n"), "{}", p);
        assert!(p.contains("```text\nCOCKPIT-WOCHE KW 50/2026\n\nDienstag 08.12.2026 | Schule\n\nMittwoch 09.12.2026 | Betrieb\n- 3,25 h | Tätigkeit\n\n"), "{}", p);
        assert!(p.ends_with("ENDE\n```\nENDE der Vorlage"), "{}", p);
        // genau ein Codeblock, nichts angehaengt
        assert_eq!(p.matches("```text").count(), 1);
        assert!(!p.contains("AUSGABE"));
        // unbekannte Namen, einzelne Klammern, doppelte Klammern und Umbrueche bleiben Text
        let w = copilot_prompt(&i, Some("{foo} {kw {} } { {{kw}} {k\nw} {jahr}{kw} {format}"));
        assert!(w.starts_with("{foo} {kw {} } { {50} {k\nw} 202650 ```text\n"), "{}", w);
        // eingesetzte Werte werden nicht noch einmal ersetzt
        let j = info(2026, 50, "Azubi {kw} {format}", 1, [8.0; 5], [None; 5], [false; 5]);
        let b = copilot_prompt(&j, Some("{beruf}|{format}"));
        assert!(b.starts_with("Azubi {kw} {format}|```text\n"), "{}", b);
        assert_eq!(b.matches("```text").count(), 1);
        // unbekannte Platzhalter fuer den Hinweis im Editor, jeder einmal
        assert_eq!(unknown_placeholders("{kw} {foo} {Foo} {foo} {} {FORMAT} { bar } {fest}\n{\n}"), vec!["foo", "Foo", "bar"]);
        assert!(unknown_placeholders(&"x".repeat(40).replace('x', "{x}")).len() == 1);
        assert!(unknown_placeholders(&format!("{{{}}}", "y".repeat(31))).is_empty());
    }

    #[test]
    fn vorlage_leere_zeile_faellt_weg() {
        let vals = vec![("fest", String::new()), ("kw", "50".to_string())];
        assert_eq!(fill_template("A\n{fest}\nB", &vals), "A\nB");
        assert_eq!(fill_template("A\n  { Fest }  \nB\n{fest}", &vals), "A\nB\n");
        // mitten im Satz bleibt die Zeile, nur der Platzhalter ist leer
        assert_eq!(fill_template("A {fest} B\n{kw}", &vals), "A  B\n50");
        // CRLF in der Vorlage (sollte nicht vorkommen, read_template macht LF daraus)
        assert_eq!(fill_template("A\r\n{fest}\r\nB", &vals), "A\r\nB");
        let full = vec![("fest", "Steht schon fest: Dienstag Schule.\nSchon eingetragen, bitte weglassen: Montag.".to_string())];
        assert_eq!(fill_template("A\n{fest}\nB", &full), "A\nSteht schon fest: Dienstag Schule.\nSchon eingetragen, bitte weglassen: Montag.\nB");
    }

    #[test]
    fn vorlage_ohne_format_bekommt_ausgabe() {
        let pr = prompt_kw50();
        let i = info(2026, 50, "", 1, [8.0; 5], [None, Some(DayKind::Schule), None, None, None], [false; 5]);
        let own = "Ich arbeite im 2nd-Level-Support.\nSchreib meine Woche KW {kw}/{jahr} auf.\n\n\n";
        let p = copilot_prompt(&i, Some(own));
        let tail = format!("\n\n{}", &pr[pr.find("AUSGABE\n").unwrap()..pr.find("\n\nQUELLEN\n").unwrap()]);
        assert_eq!(p, format!("Ich arbeite im 2nd-Level-Support.\nSchreib meine Woche KW 50/2026 auf.{}", tail));
        assert!(p.ends_with("Nach dem Codeblock nichts mehr, Fragen gehören in die Prüfliste."));
        // der Import erkennt das Beispiel und liest die Antwort aus dem ganzen Chat
        assert!(parse(&p).unwrap_err().contains("Beispiel aus dem Prompt"));
        check_v2(&parse(&format!("{}\n\n{}", p, V2_ANSWER)).unwrap());
        // Leerzeichen am Ende der Vorlage bleiben, Umbrueche werden zu einer Leerzeile
        let s = copilot_prompt(&i, Some("Stichpunkte:\n- "));
        assert!(s.starts_with("Stichpunkte:\n- \n\nAUSGABE\n"), "{}", s);
        // mit "MEINE STICHPUNKTE": AUSGABE davor, die Stichpunkte bleiben am Ende
        let n = copilot_prompt(&i, Some("Ich arbeite im 2nd-Level-Support.\n\n\nMeine Stichpunkte:\n- "));
        assert!(n.starts_with("Ich arbeite im 2nd-Level-Support.\n\nAUSGABE\n"), "{}", n);
        assert!(n.ends_with("Fragen gehören in die Prüfliste.\n\nMeine Stichpunkte:\n- "), "{}", n);
        let d = copilot_prompt(&i, Some(&DEFAULT_TEMPLATE.replace("{format}", "")));
        assert!(d.ends_with("Fragen gehören in die Prüfliste.\n\nMEINE STICHPUNKTE (haben Vorrang, falls ich welche ergänze)\n- "), "{}", d);
        assert!(copilot_prompt(&i, Some("MEINE STICHPUNKTE\n- ")).starts_with("AUSGABE\n"));
        // Markdown-Schreibweisen, Beispiel-Stichpunkte, Tageszeilen und {fest} im Abschnitt: AUSGABE
        // steht immer vor der Zeile
        for tpl in [
            "Text.\n\n## Meine Stichpunkte\n- ",
            "Text.\n\n**Meine Stichpunkte:**\n- Mo …\n-\n\n",
            "Text.\n> MEINE STICHPUNKTE (haben Vorrang)\n1. \n• ",
            "Text.\n\n_Meine Stichpunkte:_\nMontag:\n- \nDienstag:\n- \n\n---\n",
        ] {
            let at = notes_line(tpl).unwrap();
            let m = copilot_prompt(&i, Some(tpl));
            assert!(m.starts_with("Text.\n\nAUSGABE\n"), "{}", m);
            assert!(m.ends_with(&tpl[at..]), "{}", m);
            check_v2(&parse(&format!("{}\n\n{}", m, V2_ANSWER)).unwrap());
        }
        // Stichpunkte zuerst, danach weitere Anweisungen: AUSGABE trotzdem vor die Zeile
        let first = "MEINE STICHPUNKTE\n- \n\nDu hilfst mir beim Berichtsheft KW {kw}.";
        assert_eq!(notes_line(first), Some(0));
        let f = copilot_prompt(&i, Some(first));
        assert!(f.starts_with("AUSGABE\n") && f.ends_with("\n\nMEINE STICHPUNKTE\n- \n\nDu hilfst mir beim Berichtsheft KW 50."), "{}", f);
        check_v2(&parse(&format!("{}\n\n{}", f, V2_ANSWER)).unwrap());
        assert_eq!(notes_line("Text ohne Abschnitt.\n- a\nStichpunkte: meine"), None);
        // {fest} im Abschnitt: Die Stelle haengt nicht von der Woche ab
        let fest = "Text.\nMEINE STICHPUNKTE\n{fest}\n- ";
        let leer = info(2026, 50, "", 1, [8.0; 5], [None; 5], [false; 5]);
        for w in [&i, &leer] {
            let p = copilot_prompt(w, Some(fest));
            assert!(p.starts_with("Text.\n\nAUSGABE\n") && p.contains("Prüfliste.\n\nMEINE STICHPUNKTE\n"), "{}", p);
        }
        assert!(copilot_prompt(&i, Some(fest)).ends_with("MEINE STICHPUNKTE\nSteht schon fest: Dienstag Schule.\n- "));
        assert!(copilot_prompt(&leer, Some(fest)).ends_with("MEINE STICHPUNKTE\n- "));
        check_v2(&parse(&format!("{}\n\n{}", n, V2_ANSWER)).unwrap());
        check_v2(&parse(&format!("{}Mo 3 h Benutzer angelegt\n\n{}", d, V2_ANSWER)).unwrap());
        // {format} in anderer Schreibweise zaehlt
        assert!(!copilot_prompt(&i, Some("x { Format } y")).contains("AUSGABE"));
        // eigene Vorlage mit {format}: Prompt und Antwort passen weiter zusammen
        let mine = DEFAULT_TEMPLATE.replace("ÜBER MICH\n", "ÜBER MICH\nIch arbeite im 2nd-Level-Support.\n");
        let q = copilot_prompt(&i, Some(&mine));
        assert_eq!(q, pr.replace("ÜBER MICH\n", "ÜBER MICH\nIch arbeite im 2nd-Level-Support.\n"));
        assert!(parse(&q).unwrap_err().contains("Beispiel aus dem Prompt"));
        check_v2(&parse(&format!("{}\n\n{}", q, V2_ANSWER)).unwrap());
    }

    #[test]
    fn vorlage_datei() {
        // fehlt, leer oder gleich dem Standard: Standard
        assert_eq!(read_template(b""), None);
        assert_eq!(read_template(b" \n\r\n\t"), None);
        assert_eq!(read_template(DEFAULT_TEMPLATE.as_bytes()), None);
        assert_eq!(read_template(format!("{}\n", DEFAULT_TEMPLATE).as_bytes()), None);
        assert_eq!(read_template(DEFAULT_TEMPLATE.replace('\n', "\r\n").as_bytes()), None);
        assert_eq!(read_template(format!("\u{feff}{}", DEFAULT_TEMPLATE).as_bytes()), None);
        // BOM weg, Zeilenenden LF (Windows-Editor, alter Mac)
        assert_eq!(read_template(b"\xEF\xBB\xBFHallo {kw}\r\nZeile 2\r\n").as_deref(), Some("Hallo {kw}\nZeile 2\n"));
        assert_eq!(read_template(b"a\rb").as_deref(), Some("a\nb"));
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("Grüße {kw}\r\n".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(read_template(&utf16).as_deref(), Some("Grüße {kw}\n"));
        assert_eq!(read_template("Grüße {kw}".as_bytes()).as_deref(), Some("Grüße {kw}"));
        // gelesen und eingesetzt: kein CR im Prompt
        let i = info(2026, 50, "", 1, [8.0; 5], [None; 5], [false; 5]);
        let t = read_template(b"KW {kw}\r\n{fest}\r\n{format}\r\n").unwrap();
        let p = copilot_prompt(&i, Some(&t));
        assert!(!p.contains('\r') && p.starts_with("KW 50\n```text\n") && p.ends_with("ENDE\n```\n"), "{:?}", p);
        // Datei schreiben: LF, Standard heisst leer
        assert_eq!(template_file("x\r\ny\r"), "x\ny\n");
        assert_eq!(template_file(DEFAULT_TEMPLATE), "");
        assert_eq!(template_file(&format!("{}  \n\n", DEFAULT_TEMPLATE)), "");
        assert_eq!(template_file("  \n "), "");
        assert!(is_default_template(&DEFAULT_TEMPLATE.replace('\n', "\r\n")));
        assert!(!is_default_template(&DEFAULT_TEMPLATE.replace("Du hilfst", "Sie helfen")));
    }

    #[test]
    fn vorlage_ohne_format_rueckfrage() {
        let i = info(2026, 50, "", 1, [8.0; 5], [None, Some(DayKind::Schule), None, None, None], [false; 5]);
        let plan_b = "RÜCKFRAGE\nIch kann deine Kalender- und Maildaten nicht lesen. Schick mir bitte Stichpunkte je Tag (was, womit, wie lange).";
        let bare = |t: &str| t.replace("```text\n", "").replace("```\n", "").replace("```", "");
        // ohne {format} steht das Beispiel vor der Zeile MEINE STICHPUNKTE (Standard ohne {format},
        // kurze Vorlage mit dem Abschnitt) oder am Ende (kurze Vorlage ohne ihn)
        let templates = [
            DEFAULT_TEMPLATE.replace("{format}", ""),
            "Schreib meine Woche KW {kw}/{jahr} auf.".to_string(),
            "Ich arbeite im 2nd-Level-Support.\nMEINE STICHPUNKTE (haben Vorrang)\n- ".to_string(),
        ];
        for tpl in &templates {
            let p = copilot_prompt(&i, Some(tpl));
            assert!(!has_format(tpl) && p.contains(EXAMPLE_TITLE), "{}", p);
            // nur der Prompt: weiter der Hinweis auf das Beispiel
            assert!(parse(&p).unwrap_err().contains("Beispiel aus dem Prompt"));
            assert!(parse(&bare(&p)).unwrap_err().contains("Beispiel aus dem Prompt"));
            // ganzer Chat mit Copilots Rueckfrage, auch ohne Codebloecke oder fett: Plan B
            let asks = [
                format!("{}\n\n{}", p, plan_b),
                format!("{}\n\n{}", bare(&p), plan_b),
                format!("{}\n\n{}", p, plan_b.replace("RÜCKFRAGE\n", "**RÜCKFRAGE**\n\n")),
            ];
            for t in &asks {
                let e = parse(t).unwrap_err();
                assert!(e.contains("bittet um Stichpunkte"), "{}\n---\n{}", e, t);
            }
            // danach Stichpunkte und die Woche, oder gleich die Woche: die Woche zaehlt
            check_v2(&parse(&format!("{}\n\n{}\n\nMo 3 h Benutzer angelegt, 1,5 h Drucker\n\n{}", p, plan_b, V2_ANSWER)).unwrap());
            check_v2(&parse(&format!("{}\n\n{}", p, V2_ANSWER)).unwrap());
            check_v2(&parse(&format!("{}\n\n{}", bare(&p), bare(V2_ANSWER))).unwrap());
            check_v2(&parse(&format!("{}\n\n{}\n\nRÜCKFRAGE: Soll ich den Donnerstag ergänzen?", p, V2_ANSWER)).unwrap());
            // abgeschnittene Antwort: gelesen bis zum Schnitt
            let cut = &V2_ANSWER[..V2_ANSWER.find("Freitag 11.12.").unwrap()];
            let c = parse(&format!("{}\n\n{}", p, cut)).unwrap();
            assert_eq!((c.week, c.day_count()), (Some((2026, 50)), 4), "{:?}", c);
        }
        // eigene Vorlage mit {format}, aber ohne MEINE STICHPUNKTE: genauso
        let f = copilot_prompt(&i, Some("Schreib meine Woche KW {kw}/{jahr} auf.\n{format}\nDanke."));
        assert!(parse(&f).unwrap_err().contains("Beispiel aus dem Prompt"));
        assert!(parse(&format!("{}\n\n{}", f, plan_b)).unwrap_err().contains("bittet um Stichpunkte"));
        check_v2(&parse(&format!("{}\n\n{}", f, V2_ANSWER)).unwrap());
        // Copilot uebernimmt den Platzhalter-Titel, schreibt aber echte Eintraege und fragt danach
        // zurueck: das ist seine Woche, nicht das Beispiel
        let p = copilot_prompt(&i, Some("Schreib meine Woche KW {kw}/{jahr} auf."));
        let echo = V2_ANSWER.replace("THEMA: Notebooks mit Intune bereitgestellt", &format!("THEMA: {}", EXAMPLE_TITLE));
        let q = parse(&format!("{}\n\n{}\n\nRÜCKFRAGE: Soll ich den Donnerstag ergänzen?", p, echo)).unwrap();
        assert_eq!((q.week, q.day_count(), q.entry_count()), (Some((2026, 50)), 5, 5), "{:?}", q);
    }

    #[test]
    fn runde6_drei_stufen_quellen_und_ganze_chats() {
        let info = PromptInfo { year: 2026, kw: 51, profession: "", training_year: 1, targets: [7.75, 7.75, 7.75, 7.75, 6.0], known: [None; 5], filled: [false; 5] };
        let p_di = scope_prompt(&info, Scope::Tag(1), None);
        let cut = |p: &str| p.trim_end_matches("- ").to_string();
        let teams = |p: &str| cut(p).lines().filter(|l| !l.trim_start().starts_with("```")).collect::<Vec<_>>().join("\n") + "\n";
        let rueck = |t: &str| parse(t).err().is_some_and(|m| m.contains("bittet um Stichpunkte"));
        let ok = |t: &str| parse(t).unwrap_or_else(|e| panic!("{}\n---\n{}", e, t));
        let n_di = |p: &Parsed| p.days[1].as_ref().map(|d| d.entries.len()).unwrap_or(0);
        let doubt = |p: &Parsed| p.notes.iter().any(|n| n.contains("erfundenes Beispiel") || n.contains("wie ein Beispiel"));
        let note = |p: &Parsed, k: &str| p.notes.iter().any(|n| n.contains(k));
        let day = "Dienstag 15.12.2026 | Betrieb\n- 0,5 h | Teamrunde\n- 2 h | Drucker im Lager inventarisiert\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        let ex = "Dienstag 15.12.2026 | Betrieb\n- 2 h | Notebooks vorbereitet\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        let of = "Belege: keine\nOffene Fragen: Schick mir bitte Stichpunkte zu deinem Dienstag, dann schreibe ich ihn.";
        let real = |q: &str| format!("Quellen: {}\nBelege: Termin 9:00\nOffene Fragen: Kannst du mir noch Stichpunkte zum Nachmittag geben?\n\n{}", q, day);
        // Quellen-Zeile: nichts gelesen, auch mit Verneinung hinten oder im Wortlaut des Prompts -> Rueckfrage
        for q in [
            "Kalender, Outlook und Teams nicht lesbar",
            "Kalender und Outlook: kein Zugriff",
            "Outlook, Kalender, Teams – kein Zugriff",
            "kein Zugriff auf Kalender, Outlook und Teams",
            "gelesen: keine; nicht lesbar: Kalender, Outlook, Teams-Chats",
            "gelesen –, nicht oder nur teilweise lesbar: Kalender, Outlook",
            "deine Stichpunkte (keine vorhanden); Kalender nicht lesbar",
        ] {
            let t = format!("Quellen: {}\n{}\n\n{}", q, of, ex);
            assert!(rueck(&t), "{}\n---\n{:?}", t, parse(&t));
        }
        // ... etwas gelesen: echte Antwort ohne Zweifel-Hinweis
        for q in [
            "Kalender ✅ | Outlook ✅ | Teams-Chats ❌",
            "Kalender ✅ Outlook ✅ Teams ❌",
            "Kalender: kein Zugriff, Outlook: 3 gesendete Mails",
            "Kalender: 3 Termine | Outlook: 4 Mails | Teams-Chats: kein Zugriff",
            "Kalender ✔️, Outlook ✔️, Teams-Chats ✖️",
            "Kalender, Outlook; Teams nicht lesbar",
            "Kalender – kein Zugriff, Outlook – 5 gesendete Mails",
        ] {
            let p = ok(&real(q));
            assert_eq!(n_di(&p), 3, "{}", q);
            assert!(!doubt(&p), "{}: {:?}", q, p.notes);
        }
        // Copilot konnte nichts lesen und bittet (auch mit "Danke", "diese Stichpunkte", "Ich brauche", Satz mit "Dienstag")
        for t in [
            format!("Ich habe versucht, deinen Kalender zu lesen, habe aber keinen Zugriff. Hier ist ein Vorschlag:\n\n{}\n\nSchick mir Stichpunkte, dann trage ich sie ein.", ex),
            format!("Ich habe in deinem Postfach gesucht, aber keinen Zugriff bekommen.\n\n{}\n\nSchick mir bitte Stichpunkte.", ex),
            format!("Ich habe keine Mails gefunden und sehe deinen Kalender nicht.\n\n{}\n\nSchick mir bitte Stichpunkte.", ex),
            format!("Danke, schick mir bitte noch Stichpunkte, dann schreibe ich ihn so:\n\n{}", ex),
            format!("Ich sehe deinen Kalender nicht. Schick mir bitte diese Stichpunkte: was, womit, wie lange.\n\n{}", ex),
            format!("Ich brauche von dir Stichpunkte zu deinem Dienstag.\n\n{}", ex),
            format!("Dienstag habe ich in deinem Kalender keine Termine gefunden. Schick mir bitte Stichpunkte, dann schreibe ich ihn so:\n\n{}", ex),
            format!("Ich kann nicht auf deine Termine zugreifen. Erzähl mir, was du gemacht hast, dann sieht er etwa so aus:\n\n{}", ex),
            format!("Ich habe keinen Zugang zu deinem Kalender. Hier ein Muster:\n\n{}\n\nSchick mir Stichpunkte, dann fülle ich das aus.", ex),
            format!("{}Drucker\n\nIch sehe deinen Kalender nicht. Erzähl mir kurz, was du gemacht hast, dann schreibe ich es etwa so:\n\n{}", teams(&p_di), ex),
        ] {
            assert!(rueck(&t), "{}\n---\n{:?}", t, parse(&t));
        }
        // echte Antworten mit vorsichtiger Einleitung: uebernehmen
        for t in [
            format!("Quellen: Kalender und Outlook gelesen\nBelege: Termin 9:00\nOffene Fragen: Kannst du mir noch Stichpunkte geben?\n\nDein Dienstag sieht etwa so aus:\n{}", day),
            format!("Quellen: Kalender und Outlook gelesen\nBelege: Termin 9:00\nOffene Fragen: Kannst du mir noch Stichpunkte geben?\n\nSo würde ich deinen Dienstag eintragen:\n{}", day),
            format!("Ich habe Kalender und Mails gelesen, dann die Teams-Chats. Hier ist dein Dienstag:\n\n{}\n\nKannst du mir noch Stichpunkte geben?", day),
            format!("Ich habe deinen Kalender ausgewertet. Wenn du mir noch Stichpunkte gibst, ergänze ich den Tag. Bis dahin sieht er so aus:\n\n{}", day),
            format!("Deinen Kalender kann ich nicht öffnen, deine Mails aber schon.\n\n{}\n\nKannst du mir noch Stichpunkte geben?", day),
            format!("Den Kalender konnte ich nicht lesen, konnte aber deine Mails lesen.\n\n{}\n\nKannst du mir noch Stichpunkte geben?", day),
        ] {
            let p = ok(&t);
            assert_eq!(n_di(&p), 3, "{}", t);
            assert!(!doubt(&p), "{}: {:?}", t, p.notes);
        }
        // zweifelhaft: uebernehmen, aber mit Hinweis
        for (t, k) in [
            (format!("Quellen: kein Zugriff auf Kalender, Outlook und Teams\nBelege: keine\nOffene Fragen: keine\n\n{}", ex), "nicht lesen"),
            (format!("Ich habe deinen Kalender ausgewertet. Hier ist ein Vorschlag, wie dein Dienstag aussehen könnte:\n\n{}\n\nWenn du mir noch Stichpunkte gibst, ergänze ich ihn.", day), "Stichpunkte"),
        ] {
            let p = ok(&t);
            assert!(n_di(&p) >= 2 && doubt(&p) && note(&p, k), "{}: {:?}", t, p.notes);
        }
        // ganzer Chat: Copilots Beispielabsatz ist keine eigene Stichpunkte
        let rf = format!("{}\n\nRÜCKFRAGE\nIch kann deinen Kalender und deine Mails nicht lesen. Schick mir bitte Stichpunkte für Dienstag (was, womit, wie lange).", cut(&p_di));
        for mid in ["**Beispiel**", "So in der Art.", "Zum Beispiel so.", "So könnte das dann aussehen.", "Etwa so: Drucker 2 h, Konten 1,5 h."] {
            let t = format!("{}\n\n{}\n\n{}", rf, mid, ex);
            assert!(rueck(&t), "{}\n---\n{:?}", t, parse(&t));
        }
        // ... echte Stichpunkte (auch mit "ungefähr" oder "Danke! Hier ist dein Dienstag:") -> Antwort darunter, mit Hinweis
        for stp in ["Drucker inventarisiert 2 h, Konten angelegt 1,5 h, Teamrunde halbe Stunde", "Drucker ungefähr 2 h, Konten 1,5 h", "Drucker 2 h, Konten 1,5 h\n\nDanke! Hier ist dein Dienstag:"] {
            let p = ok(&format!("{}\n\n{}\n\n{}", rf, stp, day));
            assert_eq!(n_di(&p), 3, "{}", stp);
            assert!(note(&p, "Rückfrage"), "{}: {:?}", stp, p.notes);
        }
        let g12 = format!("{}\n\nQuellen: kein Zugriff auf Kalender, Outlook und Teams\nBelege: keine\nOffene Fragen: siehe unten\n\nRÜCKFRAGE\nIch sehe deinen Kalender nicht. Was hast du am Dienstag gemacht?\n\nDrucker 2 h, Konten 2 h, Teamrunde halbe Stunde\n\n{}", cut(&p_di), day);
        assert_eq!(n_di(&ok(&g12)), 3);
        // Rueckfrage mit Beispiel im Codeblock: uebernommen, aber mit Hinweis
        let zaun = format!("RÜCKFRAGE\nIch sehe deinen Kalender nicht. Schick mir Stichpunkte, etwa so:\n\n```text\n{}\n```", ex);
        assert!(note(&ok(&zaun), "Rückfrage von Copilot"));
        // spaetere Nachrichten unter der fertigen Antwort: Hinweis
        let p = ok(&format!("{}Drucker\n\n{}\n\nMach bitte auch den Mittwoch.\n\nRÜCKFRAGE\nFür Mittwoch sehe ich nichts.", teams(&p_di), day));
        assert!(n_di(&p) == 3 && note(&p, "fragt Copilot"), "{:?}", p.notes);
        let p = ok(&format!("```text\n{}\n```\n\nRÜCKFRAGE\nFür Mittwoch sehe ich nichts.", day));
        assert!(n_di(&p) == 3 && note(&p, "fragt Copilot"), "{:?}", p.notes);
        let p = ok(&format!("{}Drucker\n\n{}\n\nBitte noch einmal.\n\nDienstag 15.12.2026 | Betrieb\n- 1 h | Abgebrochen", teams(&p_di), day));
        assert!(n_di(&p) == 3 && note(&p, "abgebrochene Antwort"), "{:?}", p.notes);
        // ein Tag zweimal: die untere Fassung, mit Hinweis; in Teilen (Nachmittag) zaehlt beides
        let p = ok(&format!("{}Drucker\n\nDienstag 15.12.2026 | Betrieb\n- 1 h | Abgebrochen\n\nBitte noch einmal vollständig.\n\n{}", teams(&p_di), day));
        assert!(n_di(&p) == 3 && note(&p, "zweimal"), "{:?}", p.notes);
        let p = ok(&format!("{}Drucker\n\nDienstag 15.12.2026 | Betrieb\n- 0,5 h | Teamrunde\n\nDienstag 15.12.2026 | Betrieb (Nachmittag)\n- 2 h | Drucker\n- 2 h | Konten\nENDE", teams(&p_di)));
        assert_eq!(n_di(&p), 3, "{:?}", p.notes);
    }

    #[test]
    fn quellen_mit_etikett_am_strich_details_und_bitten_mit_anpassen() {
        // Quellen-Zeile: Etikett vor einem Gedankenstrich gilt fuer die Liste dahinter, "fehlt"/"verweigert" und
        // Verneinungen eines Details (Transkript, Loop) nicht fuer die Quellen davor
        for (l, want) in [
            ("Quellen: kein Zugriff – Kalender, Outlook, Teams", (false, true)),
            ("Quellen: keine Berechtigung – Kalender, Outlook", (false, true)),
            ("Quellen: gelesen – keine, nicht oder nur teilweise lesbar – Kalender, Outlook, Teams-Chats", (false, true)),
            ("Quellen: Kalender, Outlook – Zugriff verweigert", (false, true)),
            ("Quellen: Zugriff auf Kalender und Outlook fehlt", (false, true)),
            ("Quellen: gelesen – Kalender, Outlook, Teams-Chats, nicht oder nur teilweise lesbar – Transkript der Teamrunde", (true, false)),
            ("Quellen: gelesen – Kalender, Outlook, nicht oder nur teilweise lesbar – Loop, Ticketsystem", (true, false)),
            ("Quellen: Kalender, Outlook – Loop nicht lesbar", (true, false)),
            ("Quellen: Kalender, Outlook, Teams – Zugriff teilweise verweigert", (true, false)),
            ("Quellen: Kalender und Outlook – kein Zugriff auf Teams-Chats", (true, false)),
            ("Quellen: gelesen – Kalender, Outlook; nicht lesbar – Teams-Chats", (true, false)),
        ] {
            assert_eq!(source_line(&l.to_lowercase()), want, "{}", l);
        }
        let ok = |t: &str| parse(t).unwrap_or_else(|e| panic!("{}\n---\n{}", e, t));
        let rueck = |t: &str| parse(t).err().is_some_and(|m| m.contains("bittet um Stichpunkte"));
        let n_di = |p: &Parsed| p.days[1].as_ref().map(|d| d.entries.len()).unwrap_or(0);
        let day = "Dienstag 15.12.2026 | Betrieb\n- 0,5 h | Teamrunde: Wochenplanung\n- 2 h | Drucker im Lager inventarisiert\n- 2 h | Benutzerkonten angelegt\nENDE";
        let ex = "Dienstag 15.12.2026 | Betrieb\n- 2 h | Notebooks vorbereitet\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        // echte Antworten mit Detail-Luecke und Frage: uebernommen, ohne Hinweis
        for q in [
            "Kalender, Outlook, Teams-Chats – Transkript der Teamrunde fehlt",
            "Kalender, Outlook, Teams-Chats, nur das Transkript fehlt",
            "Kalender, Outlook (Zugriff auf Gesendete Elemente fehlt)",
            "Kalender, Outlook, Teams (Transkript fehlt)",
            "Kalender, Outlook, Teams – Zugriff teilweise verweigert",
            "gelesen – Kalender, Outlook, Teams-Chats, nicht oder nur teilweise lesbar – Transkript der Teamrunde",
        ] {
            let t = format!("Quellen: {}\nBelege: Termin 9:00, Termin 13:00\nOffene Fragen: Kannst du mir Stichpunkte zur Teamrunde geben?\n\n{}", q, day);
            let p = ok(&t);
            assert_eq!(n_di(&p), 3, "{}", t);
            assert!(p.notes.is_empty(), "{}: {:?}", t, p.notes);
        }
        // Belege aus den eigenen Stichpunkten, "Quellen: –": keine Rueckfrage
        let t = format!("Quellen: –\nBelege: deine Stichpunkte\nOffene Fragen: Kannst du mir noch Stichpunkte zum Nachmittag geben?\n\n{}", day);
        assert_eq!(n_di(&ok(&t)), 3);
        // erfundenes Beispiel hinter "kein Zugriff – …": abgewiesen oder mit Hinweis
        for t in [
            format!("Quellen: kein Zugriff – Kalender, Outlook, Teams\nBelege: keine, da kein Zugriff\nOffene Fragen: Schick mir bitte Stichpunkte zu deinem Dienstag.\n\n{}", ex),
            format!("Quellen: kein Zugriff – Kalender, Outlook, Teams\nBelege: keine für den 15.12.2026\nOffene Fragen: Schick mir bitte Stichpunkte.\n\nSo könnte dein Dienstag aussehen:\n\n{}", ex),
        ] {
            assert!(rueck(&t) || parse(&t).is_ok_and(|p| !p.notes.is_empty()), "{}", t);
        }
        // Bitte um Stichpunkte mit "anpassen", "korrigieren", "ändern" und "woran du gesessen hast": Beispiel abgewiesen
        for a in [
            "In deinem Kalender finde ich für Dienstag keine Termine. Schick mir bitte Stichpunkte, dann kann ich die Einträge anpassen. So könnte dein Dienstag aussehen:",
            "Ich sehe keine Termine. Gib mir kurz Stichpunkte, dann korrigiere ich die Einträge. So könnte er aussehen:",
            "Ich finde nichts. Gib mir Stichpunkte, dann ändere ich ihn. Bis dahin sieht er etwa so aus:",
        ] {
            let t = format!("{}\n\n{}", a, ex);
            assert!(rueck(&t), "{:?}\n{}", parse(&t).map(|p| p.notes), t);
        }
        // "kein Zugriff, aber mit deinen Stichpunkten …" ist kein Gelesenes
        let t = format!("Auf deinen Kalender und deine Mails habe ich keinen Zugriff, aber mit deinen Stichpunkten erstelle ich dir den Tag gern. Schick mir bitte Stichpunkte, was du am Dienstag gemacht hast.\n\n{}", ex);
        assert!(rueck(&t), "{}", t);
        // Verweise aufs Format und teilweise leere Belege: kein Hinweis
        let q = "Quellen: Kalender, Outlook und Teams gelesen, Planner nicht lesbar\nBelege: Termin 9:00–9:30, drei gesendete Mails am Vormittag\nOffene Fragen: keine\n\n";
        for intro in ["Hier ist dein Dienstag gemäß Vorlage:", "Hier ist dein Dienstag, genau wie in deinem Beispiel aufgebaut:", "Hier ist dein Dienstag nach Vorlage:", "Hier ist dein Dienstag laut Vorlage:", "Hier ist dein Dienstag (wie im Prompt-Beispiel):"] {
            let t = format!("{}{}\n\n{}", q, intro, day);
            assert!(ok(&t).notes.is_empty(), "{}", t);
        }
        for b in ["keine Termine; gesendete Mails am Vormittag", "keine Termine am Nachmittag"] {
            let t = format!("Quellen: Kalender, Outlook gelesen\nBelege: {}\nOffene Fragen: Kannst du mir Stichpunkte zum Nachmittag geben?\n\n{}", b, day);
            assert!(ok(&t).notes.is_empty(), "{}", t);
        }
        // Belege je Tag: eine leere Zeile neben einer mit Inhalt ist kein leerer Beleg; alle leer: Hinweis
        let t = format!("Quellen: Kalender und Outlook gelesen\nBelege Mo: keine\nBelege Di: Termin 8:00 bis 10:00\nOffene Fragen: keine\n\n{}", day);
        assert!(ok(&t).notes.is_empty(), "{}", t);
        let t = format!("Quellen: Kalender und Outlook – Termine und Mails nicht lesbar\nBelege: keine\nOffene Fragen: keine\n\n{}", ex);
        assert!(ok(&t).notes.iter().any(|n| n.contains("keine Belege")), "{}", t);
        // ganzer Chat: eigene Stichpunkte mit "keinen Zugriff" sind kein Zweifel am Codeblock darunter
        let info = PromptInfo { year: 2026, kw: 51, profession: "", training_year: 1, targets: [7.75, 7.75, 7.75, 7.75, 6.0], known: [None; 5], filled: [false; 5] };
        let p_di = scope_prompt(&info, Scope::Tag(1), None);
        let t = format!("{}Kollegin hatte keinen Zugriff aufs Postfach der Buchhaltung, Berechtigung gesetzt 1 h\n\nHier ist dein Dienstag:\n\n```text\n{}\n```", p_di.trim_end_matches("- ").to_string() + "- ", day);
        let p = ok(&t);
        assert_eq!(n_di(&p), 3, "{}", t);
        assert!(p.notes.is_empty(), "{}: {:?}", t, p.notes);
    }

    #[test]
    fn ganzer_chat_ende_hinter_dem_block_und_abgebrochene_nachfrage() {
        // "ENDE" auch hinter dem Codeblock, dann eine Bitte und eine abgebrochene neue Antwort mit Pruefliste:
        // der Anfang darf nicht hinter die abgebrochene Antwort rutschen (frueher: Absturz beim Schneiden)
        let info = PromptInfo { year: 2026, kw: 51, profession: "", training_year: 1, targets: [7.75, 7.75, 7.75, 7.75, 6.0], known: [None; 5], filled: [false; 5] };
        let cut = |p: &str| p.trim_end_matches("- ").to_string();
        let a1 = "Quellen: Kalender, Outlook und Teams gelesen, Planner nicht lesbar\nBelege: Termin 9:00–9:30, drei gesendete Mails\nOffene Fragen: keine\n\n```text\nCOCKPIT-WOCHE KW 51/2026\n\nDienstag 15.12.2026 | Betrieb\n- 0,5 h | Teamrunde: Wochenplanung\n- 2 h | Drucker im Lager inventarisiert\n- 2 h | Benutzerkonten im Active Directory angelegt\nENDE\n```\nENDE\n\n";
        let a1_ohne = "Quellen: Kalender und Outlook gelesen\nBelege: Termin 9:00\nOffene Fragen: keine\n\n```text\nDienstag 15.12.2026 | Betrieb\n- 0,5 h | Teamrunde: Wochenplanung\n- 2 h | Drucker im Lager inventarisiert\n- 2 h | Benutzerkonten im Active Directory angelegt\nENDE\n```\nENDE\n\n";
        let a3 = "Quellen: Kalender gelesen\nBelege: Termin 9:00\nOffene Fragen: keine\n\n```text\nMittwoch 16.12.2026 | Betrieb\n- 2 h | Tickets im Service Desk bearbeitet\n";
        for p in [scope_prompt(&info, Scope::Tag(1), None), scope_prompt(&info, Scope::Woche, None)] {
            for first in [a1, a1_ohne] {
                for bitte in ["Mach bitte noch den Mittwoch.", "> - 0,5 h | Teamrunde: Wochenplanung\n> ENDE\n\nMach bitte noch den Mittwoch.", "Die Teamrunde habe ich auf 1 h gesetzt.\nENDE"] {
                    for tail in [a3.to_string(), format!("{}```\n", a3), a3.replace("```text\n", "")] {
                        let t = format!("{}\n{}{}\n\n{}", cut(&p), first, bitte, tail);
                        let r = parse(&t).unwrap_or_else(|e| panic!("{}\n---\n{}", e, t));
                        assert_eq!(r.days[1].as_ref().map(|d| d.entries.len()), Some(3), "{}", t);
                        assert!(r.days[2].is_none(), "{}", t);
                        assert!(r.notes.iter().any(|n| n.contains("abgebrochene Antwort")), "{}: {:?}", t, r.notes);
                    }
                }
            }
        }
    }

    #[test]
    fn runde7_quellen_mit_strich_bitten_und_doppelte_tage() {
        let info = PromptInfo { year: 2026, kw: 51, profession: "", training_year: 1, targets: [7.75, 7.75, 7.75, 7.75, 6.0], known: [None; 5], filled: [false; 5] };
        let p_di = scope_prompt(&info, Scope::Tag(1), None);
        let p_wo = scope_prompt(&info, Scope::Woche, None);
        let cut = |p: &str| p.trim_end_matches("- ").to_string();
        let teams = |p: &str| cut(p).lines().filter(|l| !l.trim_start().starts_with("```")).collect::<Vec<_>>().join("\n") + "\n";
        let rueck = |t: &str| parse(t).err().is_some_and(|m| m.contains("bittet um Stichpunkte"));
        let ok = |t: &str| parse(t).unwrap_or_else(|e| panic!("{}\n---\n{}", e, t));
        let n_di = |p: &Parsed| p.days[1].as_ref().map(|d| d.entries.len()).unwrap_or(0);
        let n_all = |p: &Parsed| p.days.iter().flatten().map(|d| d.entries.len()).sum::<usize>();
        let doubt = |p: &Parsed| p.notes.iter().any(|n| n.contains("erfundenes Beispiel") || n.contains("wie ein Beispiel"));
        let note = |p: &Parsed, k: &str| p.notes.iter().any(|n| n.contains(k));
        let day = "Dienstag 15.12.2026 | Betrieb\n- 0,5 h | Teamrunde\n- 2 h | Drucker im Lager inventarisiert\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        let ex = "Dienstag 15.12.2026 | Betrieb\n- 2 h | Notebooks vorbereitet\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        // Quellen-Zeile mit Gelesenem und einer Verneinung ohne Komma: echte Antwort, auch mit Frage, ohne Hinweis
        for q in [
            "Kalender und Outlook gelesen – Teams nicht lesbar",
            "Kalender und Outlook gelesen - Teams nicht lesbar",
            "Kalender und Outlook gelesen — Teams nicht lesbar",
            "Outlook gelesen und Kalender nicht lesbar",
            "Kalender, Outlook nicht lesbar – Teams-Chats gelesen",
            "Outlook (Gesendete Elemente) gelesen, Kalender nicht lesbar",
            "Kalender (Termine) gelesen, Outlook nicht lesbar",
            "gelesen Kalender und Outlook – Teams-Chats und Planner nicht lesbar",
            "gelesen Kalender und Outlook – nicht oder nur teilweise lesbar Teams",
            "Gelesen: Kalender und Outlook – nicht lesbar: Teams",
            "Kalender, Outlook gelesen – kein Zugriff auf Teams",
            "Kalender und Outlook – kein Zugriff auf Teams-Chats",
            "Kalender, Outlook – Teams-Chats nicht lesbar",
            "Kalender und Outlook vollständig, Teams-Chats nicht",
            "Kalender – ja, Outlook – ja, Teams – kein Zugriff",
            "nur deine Stichpunkte (Kalender, Outlook, Teams nicht lesbar)",
            "nur deine Stichpunkte, Kalender und Outlook nicht lesbar",
            "deine Stichpunkte – Kalender, Outlook, Teams nicht lesbar",
            "gelesen: keine (nur deine Stichpunkte); nicht lesbar: Kalender, Outlook, Teams",
        ] {
            for of in ["Kannst du mir Stichpunkte zum Nachmittag geben?", "keine"] {
                let t = format!("Quellen: {}\nBelege: Termin 9:00\nOffene Fragen: {}\n\n{}", q, of, day);
                let p = ok(&t);
                assert_eq!(n_di(&p), 3, "{}", t);
                assert!(!note(&p, "nicht lesen"), "{}: {:?}", t, p.notes);
            }
        }
        // ... nichts gelesen bleibt nichts gelesen (auch mit ✖️, ⛔, "fehlt", "verweigert")
        for q in [
            "Outlook, Kalender, Teams – kein Zugriff",
            "Kalender und Outlook nicht lesbar",
            "kein Zugriff auf Kalender, Outlook und Teams",
            "gelesen: keine; nicht lesbar: Kalender, Outlook, Teams-Chats",
            "deine Stichpunkte: keine; Kalender, Outlook und Teams nicht lesbar",
            "Kalender ✖️, Outlook ✖️",
            "Kalender ⛔, Outlook ⛔",
            "Kalender fehlt, Outlook fehlt",
            "Zugriff verweigert",
        ] {
            let t = format!("Quellen: {}\nBelege: keine\nOffene Fragen: Schick mir bitte Stichpunkte zu deinem Dienstag.\n\n{}", q, ex);
            assert!(rueck(&t), "{}\n---\n{:?}", t, parse(&t));
        }
        // Bitten um Aenderung und "keine weiteren Stichpunkte" sind keine Bitte um Stichpunkte
        for t in [
            format!("Danke! Gib mir Bescheid, was du noch ändern möchtest.\n\n{}", day),
            format!("Deine Stichpunkte reichen, ich brauche keine weiteren. Hier ist dein Dienstag:\n\n{}", day),
            format!("Ich sehe deinen Kalender nicht. Aus deinen Notizen habe ich den Tag so geschrieben:\n\n{}\n\nSag mir, was du noch ändern möchtest.", day),
            format!("So würde ich deinen Dienstag eintragen:\n\n{}\n\nSag mir, was du anders haben möchtest.", day),
            format!("{}\n\nIch brauche keine weiteren Stichpunkte.", day),
        ] {
            let p = ok(&t);
            assert_eq!(n_di(&p), 3, "{}", t);
            assert!(!note(&p, "bittet im Text"), "{}: {:?}", t, p.notes);
        }
        // Bitte bei einem Ergebnis: uebernehmen mit Hinweis
        let p = ok(&format!("Hier ist dein Dienstag. Wenn du mir sagst, was du am Nachmittag gemacht hast, ergänze ich ihn.\n\n{}", day));
        assert!(n_di(&p) == 3 && note(&p, "bittet im Text"), "{:?}", p.notes);
        // gelesen, aber keine Belege, Bitte und "So könnte …": Hinweis
        let p = ok(&format!("Quellen: Kalender und Outlook gelesen\nBelege: keine\nOffene Fragen: Schick mir bitte Stichpunkte, was du am Dienstag gemacht hast.\n\nSo könnte dein Dienstag aussehen:\n{}", ex));
        assert!(doubt(&p) && note(&p, "keine Belege"), "{:?}", p.notes);
        // ... "nach der Vorlage" ist kein Beispiel
        let p = ok(&format!("Quellen: Kalender und Outlook gelesen\nBelege: Termin 9:00\nOffene Fragen: Kannst du mir noch Stichpunkte geben?\n\nHier ist dein Dienstag nach der Vorlage:\n{}", day));
        assert!(n_di(&p) == 3 && !doubt(&p), "{:?}", p.notes);
        // Beispiel-Woche mit Bitte: nicht abgewiesen, aber mit Hinweis
        let week = "Montag 14.12.2026 | Betrieb\n- 3 h | Notebooks vorbereitet\n\nDienstag 15.12.2026 | Betrieb\n- 2 h | Benutzerkonten angelegt\n\nMittwoch 16.12.2026 | Schule\n\nDonnerstag 17.12.2026 | Betrieb\n- 4 h | Drucker eingerichtet\n\nFreitag 18.12.2026 | Betrieb\n- 3 h | Tickets bearbeitet\n\nTHEMA: Druckerinventur\nText\nENDE";
        let p = ok(&format!("Ich habe keinen Zugriff auf deine Daten. Schick mir Stichpunkte je Tag, dann sieht deine Woche etwa so aus:\n\n{}", week));
        assert!(doubt(&p), "{:?}", p.notes);
        // Codeblock ohne Kennzeile mit "kein Zugriff" und Bitte darueber: Hinweis
        for t in [
            format!("Quellen: Kalender und Outlook: kein Zugriff\nSchick mir bitte Stichpunkte zu deinem Dienstag. Ein Beispiel:\n\n```text\n{}\n```", ex),
            format!("{}\n\nIch habe keinen Zugriff auf deinen Kalender. So könnte dein Dienstag aussehen:\n\n```text\n{}\n```", cut(&p_di), ex),
        ] {
            let p = ok(&t);
            assert!(doubt(&p), "{}: {:?}", t, p.notes);
        }
        let p = ok(&format!("Quellen: Kalender und Outlook gelesen\nBelege: Termin 9:00\nOffene Fragen: Kannst du mir noch Stichpunkte geben?\n\n```text\n{}\n```", day));
        assert!(n_di(&p) == 3 && !doubt(&p), "{:?}", p.notes);
        // ein Tag zweimal ohne vollstaendige zweite Fassung (geteilter Tag, Nachtrag): alles behalten
        let w1 = format!(
            "{}Patchday\n\nQuellen: Kalender gelesen\nBelege: Termin 9:00\nOffene Fragen: keine\n\nCOCKPIT-WOCHE KW 51/2026\nMontag 14.12.2026 | Betrieb\n- 2 h | Patchday\n- 1 h | Tickets\n\nDienstag 15.12.2026 | Betrieb\n- 2 h | Drucker\n- 1 h | Konten\n\nMittwoch 16.12.2026 | Schule\n\nMittwoch 16.12.2026 | Betrieb\n- 3 h | Server\n\nDonnerstag 17.12.2026 | Betrieb\n- 4 h | Netzwerk\n\nFreitag 18.12.2026 | Betrieb\n- 3 h | Doku\n\nTHEMA: Patchday\nText\nENDE",
            teams(&p_wo)
        );
        let p = ok(&w1);
        assert!(n_all(&p) == 7 && !note(&p, "zweimal"), "{:?}", p.notes);
        let w2 = format!(
            "{}Patchday\n\nQuellen: Kalender gelesen\nBelege: Termin 9:00\nOffene Fragen: keine\n\nMontag 14.12.2026 | Betrieb\n- 2 h | Patchday\n\nDienstag 15.12.2026 | Betrieb\n- 2 h | Drucker\n\nMittwoch 16.12.2026 | Betrieb\n- 3 h | Server\n\nDonnerstag 17.12.2026 | Betrieb\n- 4 h | Netzwerk\n\nFreitag 18.12.2026 | Betrieb\n- 3 h | Doku\n\nDienstag 15.12.2026 | Betrieb\n- 1 h | Nachtrag: Rückruf\n\nTHEMA: Patchday\nText\nENDE",
            teams(&p_wo)
        );
        let p = ok(&w2);
        assert!(p.days[0].as_ref().is_some_and(|d| !d.entries.is_empty()) && !note(&p, "zweimal"), "{:?}", p.notes);
        // ... abgebrochene Antwort und darunter die vollstaendige: der doppelte Tag steht im Hinweis
        let p = ok(&format!("{}Drucker\n\nMontag 14.12.2026 | Betrieb\n- 1 h | Abgebrochen\n\nDienstag 15.12.2026 | Betrieb\n- 1 h | Abgebrochen\n\nBitte noch einmal.\n\nMontag 14.12.2026 | Betrieb\n- 2 h | Patchday\n\n{}", teams(&p_di), day));
        assert!(note(&p, "Der Dienstag steht im Text zweimal") || note(&p, "Der Montag steht im Text zweimal"), "{:?}", p.notes);
        assert!(!p.days.iter().flatten().any(|d| d.entries.iter().any(|e| e.0.contains("Abgebrochen"))), "{:?}", p.days);
        // RUECKFRAGE-Chat: "Z. B." ist kein eigener Stichpunkt; "sag Bescheid" in der Einleitung stoert nicht
        let rf = format!("{}\n\nRÜCKFRAGE\nIch kann deinen Kalender und deine Mails nicht lesen. Schick mir bitte Stichpunkte für Dienstag.", cut(&p_di));
        assert!(rueck(&format!("{}\n\nZ. B. Drucker 2 h, Konten 1,5 h\n\n{}", rf, ex)));
        let p = ok(&format!("{}\n\nDrucker 2 h, Konten 1,5 h, Teamrunde halbe Stunde\n\nDanke! Hier ist dein Dienstag. Wenn du noch etwas ändern willst, sag Bescheid.\n\n{}", rf, day));
        assert!(n_di(&p) == 3 && note(&p, "Rückfrage"), "{:?}", p.notes);
        // ... Kennzeile direkt ueber dem Tag: KW bleibt
        let p = ok(&format!("{}\n\nDrucker 2 h, Konten 1,5 h, Teamrunde halbe Stunde\n\nCOCKPIT-WOCHE KW 51/2026\nDienstag | Betrieb\n- 0,5 h | Teamrunde\n- 2 h | Drucker\n- 1,5 h | Konten\nENDE", rf));
        assert_eq!(p.week, Some((2026, 51)), "{:?}", p.notes);
        // Zitat hinter ENDE ist keine abgebrochene Antwort
        let p = ok(&format!("{}Drucker\n\n{}\n\n> Dienstag 15.12.2026 | Betrieb\nWarum steht da Teamrunde?", teams(&p_di), day));
        assert!(n_di(&p) == 3 && !note(&p, "abgebrochene"), "{:?}", p.notes);
        // ausdrueckliches Beispiel ohne Bitte, leere Belege mit Bitte, "Quellen: –": Hinweis bzw. Rueckfrage
        let p = ok(&format!("Hier ein Beispiel, wie dein Dienstag aussehen kann:\n{}", ex));
        assert!(doubt(&p), "{:?}", p.notes);
        let p = ok(&format!("Quellen: Kalender gelesen, keine Termine am Dienstag\nBelege: keine\nOffene Fragen: Schick mir bitte Stichpunkte zu deinem Dienstag.\n\n{}", ex));
        assert!(doubt(&p) && note(&p, "keine Belege"), "{:?}", p.notes);
        let p = ok(&format!("Quellen: Kalender gelesen\nBelege: keine (nur deine Stichpunkte)\nOffene Fragen: Kannst du mir noch Stichpunkte zum Nachmittag geben?\n\n{}", day));
        assert!(n_di(&p) == 3 && !doubt(&p), "{:?}", p.notes);
        assert!(rueck(&format!("Quellen: –\nBelege: keine\nOffene Fragen: Schick mir bitte Stichpunkte zu deinem Dienstag.\n\n{}", ex)));
        // aus einer Quelle entstanden: echte Antwort
        let p = ok(&format!("Auf deinen Kalender habe ich keinen Zugriff. Aus deinen gesendeten Mails ergibt sich folgender Dienstag:\n\n{}\n\nKannst du mir noch Stichpunkte geben?", day));
        assert!(n_di(&p) == 3 && !doubt(&p), "{:?}", p.notes);
        // verkuerzter Gegensatz: "…, aber deine gesendeten Mails."
        let p = ok(&format!("Deinen Kalender kann ich nicht öffnen, aber deine gesendeten Mails.\n\n{}\n\nKannst du mir noch Stichpunkte geben?", day));
        assert!(n_di(&p) == 3 && !doubt(&p), "{:?}", p.notes);
    }

    #[test]
    fn runde5_quellen_beispiele_und_ganze_chats() {
        let info = PromptInfo { year: 2026, kw: 51, profession: "", training_year: 1, targets: [7.75, 7.75, 7.75, 7.75, 6.0], known: [None; 5], filled: [false; 5] };
        let p_di = scope_prompt(&info, Scope::Tag(1), None);
        let cut = |p: &str| p.trim_end_matches("- ").to_string();
        let teams = |p: &str| cut(p).lines().filter(|l| !l.trim_start().starts_with("```")).collect::<Vec<_>>().join("\n") + "\n";
        let rueck = |t: &str| parse(t).err().is_some_and(|m| m.contains("bittet um Stichpunkte"));
        let di = |t: &str| parse(t).unwrap_or_else(|e| panic!("{}\n---\n{}", e, t)).days[1].clone().map(|d| d.entries.iter().map(|e| e.0.clone()).collect::<Vec<_>>()).unwrap_or_default();
        let day = "Dienstag 15.12.2026 | Betrieb\n- 0,5 h | Teamrunde\n- 2 h | Drucker im Lager inventarisiert\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        let ex = "Dienstag 15.12.2026 | Betrieb\n- 2 h | Drucker im Lager inventarisiert\n- 1,5 h | Benutzerkonten angelegt\nENDE";
        // echte Antworten: Quellen teils lesbar, Dank fuer Stichpunkte, Frage vor dem Tag, "aus deinen Mails"
        for t in [
            format!("Quellen: Kalender (3 Termine), Outlook (5 gesendete Mails); Teams-Chats nicht lesbar\nBelege: Termin 9:00\nOffene Fragen: Wenn du mir Stichpunkte zum Nachmittag gibst, ergänze ich ihn.\n\n{}", day),
            format!("Quellen: Kalender ✓, Outlook ✓, Teams-Chats: kein Zugriff\nBelege: Termin 9:00\nOffene Fragen: keine\n\n{}\n\nWenn du mir noch Stichpunkte gibst, ergänze ich ihn.", day),
            format!("Quellen: Kalender, Outlook und Teams, kein Zugriff auf Planner\nBelege: Termin 9:00\nOffene Fragen: Kannst du mir Stichpunkte zum Nachmittag geben?\n\n{}", day),
            format!("Danke, dass du mir deine Stichpunkte geschickt hast! Hier ist dein Dienstag:\n\n{}", day),
            format!("Aus den Stichpunkten, die du mir gegeben hast, habe ich deinen Dienstag erstellt:\n\n{}", day),
            format!("Ich habe deinen Kalender ausgewertet. Auf Teams-Chats habe ich keinen Zugriff.\n\n{}\n\nWenn du mir noch Stichpunkte gibst, ergänze ich ihn.", day),
            format!("Hinweis: Planner kann ich nicht öffnen.\n\n{}\n\nWenn du mir noch Stichpunkte gibst, ergänze ich ihn.", day),
            format!("Ich habe drei Termine gefunden. Fehlt noch etwas? So sieht dein Dienstag bisher aus:\n\n{}", day),
            format!("Deinen Kalender kann ich nicht sehen. Aus deinen Mails habe ich den Tag so zusammengestellt:\n\n{}\n\nKannst du mir noch Stichpunkte zum Nachmittag geben?", day),
            format!("Quellen: Kalender gelesen\nBelege: Termin 9:00\nOffene Fragen:\n\nKannst du mir Stichpunkte zum Nachmittag geben?\n\n{}", day),
            format!("Quellen: Kalender gelesen\n\nBelege: Termin 9:00\n\nOffene Fragen: keine\n\nKannst du mir noch Stichpunkte zum Nachmittag geben?\n\n{}", day),
            // ganzer Chat: Rueckfrage, eigene Stichpunkte, neue Antwort ohne Pruefliste
            format!("{}\n\nRÜCKFRAGE\nIch kann deinen Kalender und deine Mails nicht lesen. Schick mir bitte Stichpunkte für Dienstag.\n\nTeamrunde, Drucker 2 h, Konten 1,5 h\n\n{}", cut(&p_di), day),
            // eigene Bitte des Nutzers, dann die Antwort
            format!("{}Drucker 2 h, Konten 1,5 h\nSchreib mir aus diesen Stichpunkten den Dienstag bitte so wie letzte Woche:\n\n{}", teams(&p_di), day),
        ] {
            assert_eq!(di(&t).len(), 3, "{}", t);
        }
        // ganzer Chat mit zwei Antworten: die vollstaendige zaehlt, nichts doppelt
        let abgebrochen = format!("{}\n\nDienstag 15.12.2026 | Betrieb\n- 1 h | Abgebrochen: Teamrunde\n\nBitte noch einmal vollständig.\n\n{}", teams(&p_di), day);
        assert_eq!(di(&abgebrochen), vec!["Teamrunde", "Drucker im Lager inventarisiert", "Benutzerkonten angelegt"]);
        let stp = format!("{}Dienstag 15.12.2026 | Betrieb\n- 2 h | Drucker\n\n{}", teams(&p_di), day);
        assert_eq!(di(&stp).len(), 3, "eigene Stichpunkte im Format zaehlen nicht mit");
        let danach_abgebrochen = format!("{}\n\n{}\n\nBitte genauer.\n\nQuellen: Kalender gelesen\nBelege: Termin 9:00\nOffene Fragen: keine\n\nDienstag 15.12.2026 | Betrieb\n- 0,5 h | Teamrunde", teams(&p_di), day);
        let q = parse(&danach_abgebrochen).unwrap();
        assert_eq!(q.days[1].as_ref().unwrap().entries.len(), 3);
        assert!(q.notes.iter().any(|n| n.contains("abgebrochene Antwort")), "{:?}", q.notes);
        let danach_rueckfrage = format!("{}Drucker\n\nQuellen: Kalender gelesen\nBelege: Termin 9:00\nOffene Fragen: keine\n\n{}\n\nMach bitte auch den Mittwoch.\n\nQuellen: für Mittwoch kein Zugriff\nRÜCKFRAGE\nFür Mittwoch sehe ich nichts. Schick mir Stichpunkte.", teams(&p_di), day);
        let q = parse(&danach_rueckfrage).unwrap();
        assert_eq!(q.days[1].as_ref().unwrap().entries.len(), 3);
        assert!(q.notes.iter().any(|n| n.contains("fragt Copilot noch etwas zurück")), "{:?}", q.notes);
        // Copilots Bitte mit erdachtem Beispiel bleibt eine Rueckfrage, auch mit "ca." oder "z. B." im Satz
        for t in [
            "Ich habe keinen Zugriff auf deinen Kalender. Gib mir bitte ca. 3 bis 5 Stichpunkte zu deinem Dienstag, etwa:\nDienstag: 3 h Notebooks vorbereitet".to_string(),
            "Ich sehe deinen Kalender nicht. Schick mir bitte, z. B. per Chat, ein paar Stichpunkte zu deinem Dienstag:\nDienstag: 3 h Notebooks vorbereitet".to_string(),
            format!("{}\n\nSo könnte dein Dienstag aussehen:\n{}\nSchick mir Stichpunkte, dann fülle ich das aus.", teams(&p_di), ex),
            format!("Für Dienstag finde ich in deinen Daten nichts. Hier ein Beispiel, wie der Tag aussehen könnte:\n\n{}\n\nSchick mir Stichpunkte, dann trage ich sie so ein.", ex),
            format!("Ich habe keinen Zugriff auf deinen Kalender. Ein Dienstag sähe dann so aus:\n\n{}", ex),
            format!("{}\n\nRÜCKFRAGE\nIch sehe deinen Kalender nicht. Schick mir Stichpunkte, etwa so:\n\n{}", cut(&p_di), ex),
        ] {
            assert!(rueck(&t), "{}\n---\n{:?}", t, parse(&t));
        }
    }
}
