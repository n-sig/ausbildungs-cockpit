//! Material zu einem Tag im Berichtsheft: Fotos, Sprachnachrichten und Notizen, die der
//! Handy-Bot (oder du selbst) in die Notiz-Ordner gelegt hat. Datum und Uhrzeit stehen im
//! Dateinamen (img_2026-12-11_094213_a3f1.jpg). Hier nur die Logik ohne Oberflaeche, damit
//! sie sich ohne Browser pruefen laesst; die Ansicht steht in `ui/material.rs`.
//!
//! Datum und Uhrzeit kommen 1:1 aus dem Namen, also mit der Uhr des Geraets, das die Datei
//! angelegt hat: Namen aus dem Cockpit (Screenshot einfuegen) in Ortszeit, der Handy-Bot bisher
//! mit der Serveruhr in UTC (im Winter 1 h, im Sommer 2 h vor der Ortszeit; Dateien kurz nach
//! Mitternacht landen dann am Vortag). Umgerechnet wird bewusst nicht: nach der Korrektur im
//! Bot waere sonst doppelt verschoben, und die alten Namen bleiben, wie sie sind. Deshalb
//! schreibt „Ans Thema“ nur das Datum dauerhaft ins Berichtsheft, keine Uhrzeit.

use crate::fs::FileEntry;
use crate::md::{md_dest, relative_path, resolve};
use crate::ui::notes::{folder_label, is_note, Kind, NoteItem};
use crate::util::{de_date, de_short, iso_date};
use chrono::{Datelike, NaiveDate, Timelike};
use std::cmp::Ordering;
use std::collections::HashMap;

/// So viele Tage davor und danach gelten als „nahe Tage“.
pub const NEAR_DAYS: i64 = 7;
/// Ohne Suche: die Dateien des Tages selbst bis zu dieser Zahl …
pub const MAX_DAY: usize = 100;
/// … und mit den nahen Tagen zusammen hoechstens so viele Zeilen (sofern der Tag nicht mehr hat).
pub const MAX_LIST: usize = 40;
/// … und mit Suche.
pub const MAX_HITS: usize = 60;

const WD_LONG: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
const WD_SHORT: [&str; 7] = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
/// Titel, die das Cockpit aus Bot-Namen ohne eigenen Text macht
const AUTO_TITLES: [&str; 6] = ["Foto", "Sprachnotiz", "Notiz", "Dokument", "Screenshot", "Bild"];

fn wd(d: NaiveDate) -> usize {
    d.weekday().num_days_from_monday() as usize
}

/// Alle Dateien, die in den Notizen erscheinen.
pub fn items(files: &[FileEntry]) -> Vec<NoteItem> {
    files.iter().filter(|e| is_note(&e.path)).map(NoteItem::from).collect()
}

/// Wie viele Notiz-Dateien tragen dieses Datum im Namen?
pub fn count_on(files: &[FileEntry], day: NaiveDate) -> usize {
    let iso = iso_date(day);
    files
        .iter()
        .filter(|e| e.path.contains(&iso) && is_note(&e.path))
        .filter(|e| NoteItem::from(e).date == Some(day))
        .count()
}

fn by_time(a: &NoteItem, b: &NoteItem) -> Ordering {
    // ohne Uhrzeit ans Ende des Tages
    (a.time.is_none(), a.time).cmp(&(b.time.is_none(), b.time)).then_with(|| a.path.cmp(&b.path))
}

fn distance(i: &NoteItem, day: NaiveDate) -> Option<i64> {
    i.date.map(|d| (d - day).num_days().abs())
}

/// Nach Abstand zum Tag; bei gleichem Abstand zuerst der fruehere Tag, dann nach Uhrzeit.
/// Dateien ohne Datum ans Ende.
fn by_distance(a: &NoteItem, b: &NoteItem, day: NaiveDate) -> Ordering {
    let k = |i: &NoteItem| (i.date.is_none(), distance(i, day).unwrap_or(i64::MAX), i.date);
    k(a).cmp(&k(b)).then_with(|| by_time(a, b))
}

/// Ohne Suche: (Dateien dieses Tages nach Uhrzeit, hoechstens `max_day`; Dateien der nahen
/// Tage nach Abstand, bis zusammen `max` Zeilen erreicht sind; Zahl aller Dateien des Tages).
/// Die Dateien des Tages gehen vor, ein voller Tag wird nicht auf `max` gekuerzt.
pub fn day_and_near(items: &[NoteItem], day: NaiveDate, max_day: usize, max: usize) -> (Vec<NoteItem>, Vec<NoteItem>, usize) {
    let mut on: Vec<NoteItem> = items.iter().filter(|i| i.date == Some(day)).cloned().collect();
    let total = on.len();
    on.sort_by(by_time);
    on.truncate(max_day);
    let mut near: Vec<NoteItem> =
        items.iter().filter(|i| matches!(distance(i, day), Some(n) if (1..=NEAR_DAYS).contains(&n))).cloned().collect();
    near.sort_by(|a, b| by_distance(a, b, day));
    near.truncate(max.saturating_sub(on.len()));
    (on, near, total)
}

/// Fuer den Vergleich: klein, „ß“ als „ss“, Unterstrich und Bindestrich wie ein Leerzeichen,
/// mehrere Leerzeichen wie eins. Umlaute mit `ae` als „ae“, „oe“, „ue“; sonst als „a“, „o“,
/// „u“ – dann werden auch geschriebene „ae“, „oe“, „ue“ (Bot-Namen wie „Loetstelle“) zu
/// „a“, „o“, „u“.
pub fn fold(s: &str, ae: bool) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' => o.push_str(if ae { "ae" } else { "a" }),
            'ö' => o.push_str(if ae { "oe" } else { "o" }),
            'ü' => o.push_str(if ae { "ue" } else { "u" }),
            'ß' => o.push_str("ss"),
            // zerlegter Umlaut (z. B. vom Mac): die Punkte stehen als eigenes Zeichen dahinter
            '\u{308}' => {
                if ae {
                    o.push('e')
                }
            }
            '_' | '-' | ' ' => {
                if !o.ends_with(' ') {
                    o.push(' ')
                }
            }
            c => o.push(c),
        }
    }
    if ae {
        o
    } else {
        o.replace("ae", "a").replace("oe", "o").replace("ue", "u")
    }
}

/// Suchwoerter: jeweils (mit ae, ohne Punkte). Getrennt wird nur an Leerraum; ein Wort mit
/// Binde- oder Unterstrich („2026-12-11“, „Port-Security“) muss als Ganzes vorkommen.
fn words(query: &str) -> Vec<(String, String)> {
    query
        .split_whitespace()
        .map(|w| (fold(w, true).trim().to_string(), fold(w, false).trim().to_string()))
        .filter(|(a, _)| !a.is_empty())
        .collect()
}

/// Steht im Suchfeld etwas, wonach sich suchen laesst?
pub fn has_words(query: &str) -> bool {
    !words(query).is_empty()
}

/// Wonach eine Datei gefunden wird: Titel, Pfad, Ordner, Art, Datum, Wochentag, Uhrzeit (und die
/// Zusammenfassung, wenn sie schon geladen ist).
fn haystack(i: &NoteItem, extra: Option<&str>) -> String {
    let mut h = vec![i.title.clone(), i.path.clone(), folder_label(&i.top)];
    h.push(
        match i.kind {
            Kind::Image => "Bild Foto",
            Kind::Audio => "Audio Sprachnachricht",
            Kind::Pdf => "PDF Dokument",
            Kind::Text => "Text Notiz",
            Kind::Other => "Datei",
        }
        .into(),
    );
    if let Some(d) = i.date {
        h.extend([iso_date(d), de_date(d), WD_LONG[wd(d)].to_string()]);
    }
    if let Some(t) = i.time {
        h.push(format!("{:02}:{:02} {:02}.{:02} Uhr", t.hour(), t.minute(), t.hour(), t.minute()));
    }
    if let Some(x) = extra {
        h.push(x.to_string());
    }
    h.join("\n")
}

/// Suche ueber alle Notiz-Dateien: jedes Wort muss vorkommen (Gross/klein egal, „Löt“ findet
/// „Loet“, „lot“ findet „Löt“). Ein Suchwort mit „ae“, „oe“, „ue“ wird nicht zusaetzlich ohne
/// das „e“ gesucht, sonst faende „PoE“ auch „Port“. Sortiert nach Abstand zum Tag, ohne Datum
/// ans Ende.
/// Zurueck: (hoechstens `max` Treffer, Zahl aller Treffer).
pub fn search(items: &[NoteItem], day: NaiveDate, query: &str, extra: &HashMap<String, String>, max: usize) -> (Vec<NoteItem>, usize) {
    let w = words(query);
    if w.is_empty() {
        return (vec![], 0);
    }
    let mut hits: Vec<NoteItem> = items
        .iter()
        .filter(|i| {
            let h = haystack(i, extra.get(&i.sha).map(String::as_str));
            let (ha, hb) = (fold(&h, true), fold(&h, false));
            w.iter().all(|(a, b)| ha.contains(a.as_str()) || (a == b && hb.contains(b.as_str())))
        })
        .cloned()
        .collect();
    let total = hits.len();
    hits.sort_by(|a, b| by_distance(a, b, day));
    hits.truncate(max);
    (hits, total)
}

// ---------------------------------------------------------------------------
// Texte fuer die Anzeige
// ---------------------------------------------------------------------------

/// „Freitag, 11.12.“
pub fn day_title(d: NaiveDate) -> String {
    format!("{}, {}", WD_LONG[wd(d)], de_short(d))
}

/// Beschriftung des Knopfs an der Tageskarte (aria-label und title).
pub fn button_label(d: NaiveDate, n: usize) -> String {
    format!("Material vom {} ({} {})", day_title(d), n, if n == 1 { "Datei" } else { "Dateien" })
}

/// Wann: „Fr 09:42“ am Tag selbst, sonst „Do 10.12. 14:05“ (anderes Jahr: mit Jahr).
pub fn when(i: &NoteItem, day: NaiveDate) -> String {
    let Some(d) = i.date else { return String::new() };
    let mut s = if d == day {
        WD_SHORT[wd(d)].to_string()
    } else if d.year() == day.year() {
        format!("{} {}", WD_SHORT[wd(d)], de_short(d))
    } else {
        format!("{} {}", WD_SHORT[wd(d)], de_date(d))
    };
    if let Some(t) = i.time {
        s.push_str(&format!(" {:02}:{:02}", t.hour(), t.minute()));
    }
    s
}

/// Titel, den das Cockpit nur aus dem Kennwort gemacht hat („Foto“, „Sprachnotiz“ …)?
pub fn is_auto_title(t: &str) -> bool {
    AUTO_TITLES.contains(&t.trim())
}

/// Vorschlag fuer einen Eintrag: Zusammenfassung, sonst der Titel. Ein blosses „Foto“
/// ist keine Taetigkeit, dann bleibt das Feld leer.
pub fn entry_text(i: &NoteItem, summary: Option<&str>) -> String {
    match summary.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => s.to_string(),
        None if is_auto_title(&i.title) => String::new(),
        None => i.title.clone(),
    }
}

// ---------------------------------------------------------------------------
// Anlagen im Thema der Woche
// ---------------------------------------------------------------------------

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

/// Name der Anlage. Bot-Dateien ohne eigenen Titel bekommen das Datum dazu („Foto vom
/// 11.12.2026“); haengt am Thema schon eine Anlage mit dem Namen, wird gezaehlt („Foto 2 vom
/// 11.12.2026“), sonst hiessen drei Fotos gleich. Ohne Uhrzeit, siehe Modulkopf.
pub fn attachment_name(i: &NoteItem, topic: &str) -> String {
    let t: String = i.title.chars().filter(|c| !matches!(c, '[' | ']')).collect();
    let t = t.trim();
    match i.date {
        Some(d) if is_auto_title(t) => {
            let mut name = format!("{} vom {}", t, de_date(d));
            let mut n = 2;
            while topic.contains(&format!("[{}]", name)) {
                name = format!("{} {} vom {}", t, n, de_date(d));
                n += 1;
            }
            name
        }
        _ if t.is_empty() => i.path.rsplit('/').next().unwrap_or("Anlage").replace(['[', ']'], ""),
        _ => t.to_string(),
    }
}

/// Zeile fuer das Thema der Woche: „- Anlage: [Titel](../../04_Assets_Screenshots/…)“,
/// relativ zur Wochendatei, damit der Link auch auf GitHub stimmt.
/// `topic`: das bisherige Thema (fuer die Zaehlung gleicher Namen).
pub fn attachment_line(i: &NoteItem, week_path: &str, topic: &str) -> String {
    format!("- Anlage: [{}]({})", attachment_name(i, topic), md_dest(&relative_path(dir_of(week_path), &i.path)))
}

/// Ziel eines Markdown-Links direkt hinter „](“ und wo es endet: `<ziel>` oder ein Ziel ohne
/// Leerraum, in dem Klammern paarweise stehen duerfen (wie in CommonMark: `Datei_(1).png`).
fn link_dest(after: &str) -> Option<(&str, usize)> {
    if let Some(inner) = after.strip_prefix('<') {
        let e = inner.find(['>', '\n'])?;
        return (inner.as_bytes()[e] == b'>').then(|| (&inner[..e], e + 2));
    }
    let mut depth = 0usize;
    let mut escaped = false;
    for (i, c) in after.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '(' => depth += 1,
            ')' if depth == 0 => return Some((&after[..i], i)),
            ')' => depth -= 1,
            c if c.is_whitespace() => return Some((&after[..i], i)),
            _ => {}
        }
    }
    Some((after, after.len()))
}

/// Schliessende Klammer des Links hinter dem Ziel (ein Titel in Anfuehrungszeichen davor zaehlt nicht).
fn close_paren(tail: &str) -> Option<usize> {
    let t = tail.trim_start();
    let off = tail.len() - t.len();
    let skip = match t.chars().next() {
        Some(q @ ('"' | '\'')) => t[1..].find(q)? + 2,
        _ => 0,
    };
    t[skip..].find(')').map(|e| off + skip + e)
}

/// Ziele aller Markdown-Links im Text (`[..](ziel)` und `[..](<ziel>)`).
fn link_dests(text: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(i) = rest.find("](") {
        let after = &rest[i + 2..];
        if let Some((dest, _)) = link_dest(after).filter(|(d, _)| !d.is_empty()) {
            out.push(dest);
        }
        rest = after;
    }
    out
}

/// Haengt die Datei schon als Link im Thema? (Auch von Hand geschrieben, mit %20 oder <…>.)
pub fn has_attachment(topic: &str, path: &str, week_path: &str) -> bool {
    let dir = dir_of(week_path);
    let lower = path.to_lowercase();
    link_dests(topic).into_iter().any(|d| resolve(dir, d).is_some_and(|p| p == path || p.to_lowercase() == lower))
}

/// „Anlage: …“, „- Anlage 2: …“, „Anlagen:“ (auch fett) – nicht „Anlagenbau …“ oder „Anlage des Netzes“.
pub fn is_attachment_line(l: &str) -> bool {
    let t = l.trim_start_matches(['-', '*', '+', ' ', '\t']).to_lowercase();
    let Some(r) = t.strip_prefix("anlage") else { return false };
    let r = r.strip_prefix('n').unwrap_or(r);
    r.trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ' || c == '.').starts_with(':')
}

/// Anlage-Zeile ans Thema haengen: direkt unter andere Anlagen, sonst mit einer Leerzeile.
pub fn append_attachment(topic: &str, line: &str) -> String {
    let body = topic.trim_end_matches(['\n', '\r', ' ', '\t']);
    if body.trim().is_empty() {
        return line.to_string();
    }
    let sep = if body.lines().last().is_some_and(is_attachment_line) { "\n" } else { "\n\n" };
    format!("{}{}{}", body, sep, line)
}

/// %XX im Dateinamen zurueck in Zeichen (fuer den Ausdruck).
fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%' && i + 2 < b.len())
            .then(|| std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()))
            .flatten();
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn print_line(l: &str) -> String {
    if !is_attachment_line(l) {
        return l.to_string();
    }
    let (Some(open), Some(mid)) = (l.find('['), l.find("](")) else { return l.to_string() };
    if mid < open {
        return l.to_string();
    }
    let after = &l[mid + 2..];
    let Some((dest, end)) = link_dest(after) else { return l.to_string() };
    let Some(close) = close_paren(&after[end..]) else { return l.to_string() };
    let rest = &after[end + close + 1..];
    // Weblink: nur der Text (der Dateiname einer Adresse sagt auf Papier nichts)
    let web = dest.contains("://") || dest.to_lowercase().starts_with("mailto:");
    let file = if web { String::new() } else { pct_decode(dest.rsplit('/').next().unwrap_or(dest)) };
    let name = l[open + 1..mid].trim();
    let shown = match (name.is_empty(), file.is_empty()) {
        (true, true) => dest.to_string(),
        (true, false) => file,
        (false, true) => name.to_string(),
        (false, false) if name == file => file,
        (false, false) => format!("{} ({})", name, file),
    };
    format!("{}{}{}", &l[..open], shown, rest)
}

/// Fuer den Ausdruck: „- Anlage: [Foto vom …](../../04_Assets_Screenshots/img_….svg)“ wird zu
/// „- Anlage: Foto vom … (img_….svg)“. Andere Zeilen bleiben, wie sie sind.
pub fn print_text(topic: &str) -> String {
    topic.split('\n').map(print_line).collect::<Vec<_>>().join("\n")
}

// ---------------------------------------------------------------------------
// Zusammenfassung einer Notiz
// ---------------------------------------------------------------------------

/// Kopfzeilen, die der Handy-Bot schreibt: „# 📝 Notiz vom …“, „# 🎙️ Sprachnotiz (…)“,
/// „**Dauer:** …“, „## Transkription“.
fn bot_head(t: &str) -> bool {
    if t.starts_with("**Dauer:**") {
        return true;
    }
    if !t.starts_with('#') {
        return false;
    }
    // Rauten, Leerzeichen und das Emoji davor weg
    let h = t.trim_start_matches('#').trim_start_matches(|c: char| !c.is_alphanumeric());
    let stamp = |r: &str| r.trim_start_matches([' ', '(']).starts_with(|c: char| c.is_ascii_digit());
    h.trim().eq_ignore_ascii_case("Transkription")
        || h.strip_prefix("Notiz vom").is_some_and(stamp)
        || h.strip_prefix("Sprachnotiz").is_some_and(|r| r.trim().is_empty() || (r.starts_with(" (") && stamp(r)))
}

/// Eine Markdown-Zeile als schlichter Text: ohne Aufzaehlungszeichen, Zitat, Fett, Code
/// und Link-Ziele.
fn plain(line: &str) -> String {
    let t = line.trim().trim_start_matches(['#', '-', '*', '+', '>', ' ']);
    let t = ["[ ] ", "[x] ", "[X] "].iter().find_map(|p| t.strip_prefix(p)).unwrap_or(t);
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find('[') {
        let close = rest[i..].find("](").map(|j| i + j);
        let end = close.and_then(|j| rest[j + 2..].find(')').map(|k| j + 2 + k));
        match (close, end) {
            (Some(j), Some(k)) => {
                out.push_str(rest[..i].strip_suffix('!').unwrap_or(&rest[..i]));
                out.push_str(&rest[i + 1..j]);
                rest = &rest[k + 1..];
            }
            _ => {
                out.push_str(&rest[..=i]);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "").replace("__", "").replace('`', "").trim().to_string()
}

/// Erste sinnvolle Zeile einer Notiz: leere Zeilen, Kopfzeilen des Handy-Bots, Code-Bloecke
/// und reine Bilder zaehlen nicht; bei einer Umschrift kommt der Text hinter „> “.
/// `skip_headings`: Ueberschriften nur, wenn sonst nichts kommt (fuer die Zusammenfassung
/// unter dem Titel); ohne nimmt sie auch eine Ueberschrift (fuer „→ Berichtsheft“).
pub fn meaningful_line(text: &str, skip_headings: bool) -> String {
    let mut heading = String::new();
    let mut fence = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            fence = !fence;
            continue;
        }
        if fence || t.is_empty() || bot_head(t) || t.starts_with("![") {
            continue;
        }
        let c = plain(t);
        if c.chars().count() < 3 {
            continue;
        }
        if skip_headings && t.starts_with('#') {
            if heading.is_empty() {
                heading = c;
            }
            continue;
        }
        return c.chars().take(200).collect();
    }
    heading.chars().take(200).collect()
}

/// Zusammenfassung unter dem Titel einer Textnotiz.
pub fn summary_line(text: &str) -> String {
    meaningful_line(text, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveTime;

    fn fe(path: &str) -> FileEntry {
        FileEntry { path: path.into(), sha: format!("sha-{}", path), size: 10 }
    }
    fn d(s: &str) -> NaiveDate {
        crate::util::parse_iso_date(s).unwrap()
    }
    fn t(h: u32, m: u32, s: u32) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(h, m, s)
    }
    fn item(path: &str) -> NoteItem {
        NoteItem::from(&fe(path))
    }
    fn paths(v: &[NoteItem]) -> Vec<&str> {
        v.iter().map(|i| i.path.rsplit('/').next().unwrap()).collect()
    }

    #[test]
    fn bot_namen_mit_datum_und_uhrzeit() {
        let i = item("04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg");
        assert_eq!((i.date, i.time, i.title.as_str(), i.kind), (Some(d("2026-12-11")), t(9, 42, 13), "Foto", Kind::Image));
        let i = item("05_Transfer_Inbox/voice_2026-12-11_101502_4f2a.oga");
        assert_eq!((i.date, i.time, i.title.as_str(), i.kind), (Some(d("2026-12-11")), t(10, 15, 2), "Sprachnotiz", Kind::Audio));
        let i = item("03_Betrieb_Notizen/voice_2026-12-11_101502_4f2b.md");
        assert_eq!((i.time, i.title.as_str()), (t(10, 15, 2), "Sprachnotiz"));
        let i = item("03_Betrieb_Notizen/note_2026-12-11_120001_bb01.md");
        assert_eq!((i.time, i.title.as_str()), (t(12, 0, 1), "Notiz"));
        let i = item("05_Transfer_Inbox/doc_2026-12-11_131500_Datenblatt_Elko.pdf");
        assert_eq!((i.time, i.title.as_str()), (t(13, 15, 0), "Dokument: Datenblatt Elko"));
        // kuenftiges Schema: Kennwort_Datum_Zeit_lesbar_hex
        let i = item("04_Assets_Screenshots/loeten_2026-12-11_141000_Platine_rechts_c0de.jpg");
        assert_eq!((i.date, i.time), (Some(d("2026-12-11")), t(14, 10, 0)));
        // vom Cockpit: Datum und HHMM, nur Datum, gar nichts
        let i = item("03_Betrieb_Notizen/2026-12-11_0930_VLAN.md");
        assert_eq!((i.date, i.time), (Some(d("2026-12-11")), t(9, 30, 0)));
        let i = item("03_Betrieb_Notizen/2026-12-11_vlan.md");
        assert_eq!((i.date, i.time), (Some(d("2026-12-11")), None));
        let i = item("02_Berufsschule/LF02/Zahlensysteme.md");
        assert_eq!((i.date, i.time), (None, None));
        // keine Uhrzeit, die es nicht gibt
        assert_eq!(item("03_Betrieb_Notizen/2026-12-11_2599_x.md").time, None);
        assert_eq!(item("03_Betrieb_Notizen/2026-12-11_2024.12 Bericht.md").time, None);
    }

    #[test]
    fn zaehlt_nur_notizen_dieses_tages() {
        let files = vec![
            fe("04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg"),
            fe("05_Transfer_Inbox/voice_2026-12-11_101502_4f2a.oga"),
            fe("05_Transfer_Inbox/voice_2026-12-10_101502_4f2a.oga"),
            fe("01_Berichtsheft/Ausbildungsjahr_1/2026-12-11_x.md"),
            fe("rust/2026-12-11_x.md"),
            fe("03_Betrieb_Notizen/.versteckt/2026-12-11_x.md"),
        ];
        assert_eq!(count_on(&files, d("2026-12-11")), 2);
        assert_eq!(count_on(&files, d("2026-12-10")), 1);
        assert_eq!(count_on(&files, d("2026-12-09")), 0);
    }

    #[test]
    fn tag_nach_uhrzeit_nahe_tage_nach_abstand() {
        let all = items(&[
            fe("04_Assets_Screenshots/img_2026-12-11_140000_aaa1.jpg"),
            fe("03_Betrieb_Notizen/2026-12-11_ohne-zeit.md"),
            fe("04_Assets_Screenshots/img_2026-12-11_094213_aaa2.jpg"),
            fe("05_Transfer_Inbox/voice_2026-12-11_073000_aaa3.oga"),
            fe("04_Assets_Screenshots/img_2026-12-12_080000_bbb1.jpg"),
            fe("04_Assets_Screenshots/img_2026-12-10_160000_bbb2.jpg"),
            fe("04_Assets_Screenshots/img_2026-12-10_080000_bbb3.jpg"),
            fe("04_Assets_Screenshots/img_2026-12-04_080000_ccc1.jpg"),
            fe("04_Assets_Screenshots/img_2026-12-03_080000_ccc2.jpg"),
            fe("04_Assets_Screenshots/img_2026-12-18_080000_ccc3.jpg"),
            fe("02_Berufsschule/ohne-datum.md"),
        ]);
        let day = d("2026-12-11");
        let (on, near, total) = day_and_near(&all, day, MAX_DAY, MAX_LIST);
        assert_eq!(total, 4);
        assert_eq!(
            paths(&on),
            ["voice_2026-12-11_073000_aaa3.oga", "img_2026-12-11_094213_aaa2.jpg", "img_2026-12-11_140000_aaa1.jpg", "2026-12-11_ohne-zeit.md"]
        );
        // ±1 Tag: erst der Tag davor (nach Uhrzeit), dann danach; 7 Tage gehoeren dazu, 8 nicht
        assert_eq!(
            paths(&near),
            [
                "img_2026-12-10_080000_bbb3.jpg",
                "img_2026-12-10_160000_bbb2.jpg",
                "img_2026-12-12_080000_bbb1.jpg",
                "img_2026-12-04_080000_ccc1.jpg",
                "img_2026-12-18_080000_ccc3.jpg"
            ]
        );
        // hoechstens max Zeilen zusammen, der Tag selbst geht vor und wird dafuer nicht gekuerzt
        let (on, near, _) = day_and_near(&all, day, MAX_DAY, 5);
        assert_eq!((on.len(), near.len()), (4, 1));
        let (on, near, total) = day_and_near(&all, day, MAX_DAY, 3);
        assert_eq!((on.len(), near.len(), total), (4, 0, 4));
        // ein sehr voller Tag: hoechstens max_day, die Gesamtzahl bleibt (fuer den Hinweis)
        let (on, near, total) = day_and_near(&all, day, 2, 3);
        assert_eq!((paths(&on), near.len(), total), (vec!["voice_2026-12-11_073000_aaa3.oga", "img_2026-12-11_094213_aaa2.jpg"], 1, 4));
    }

    #[test]
    fn suche_umlaute_mehrere_woerter_sortierung() {
        let all = items(&[
            fe("03_Betrieb_Notizen/2026-12-11_0930_Lötstelle nachgearbeitet.md"),
            fe("04_Assets_Screenshots/doc_2026-12-01_080000_Loetstation_Anleitung.pdf"),
            fe("04_Assets_Screenshots/img_2026-12-10_094213_a3f1.jpg"),
            fe("02_Berufsschule/LF05 Lötübung.md"),
            fe("02_Berufsschule/Netzplan.md"),
        ]);
        let day = d("2026-12-11");
        let none = HashMap::new();
        let found = |q: &str| {
            let (v, n) = search(&all, day, q, &none, MAX_HITS);
            assert_eq!(v.len(), n);
            paths(&v).into_iter().map(String::from).collect::<Vec<_>>()
        };
        // Löt / Loet / lot finden alle drei Schreibweisen; ohne Datum ans Ende, sonst nach Abstand
        let want = ["2026-12-11_0930_Lötstelle nachgearbeitet.md", "doc_2026-12-01_080000_Loetstation_Anleitung.pdf", "LF05 Lötübung.md"];
        assert_eq!(found("löt"), want);
        assert_eq!(found("LOET"), want);
        assert_eq!(found("lot"), want);
        // mehrere Woerter: alle muessen passen
        assert_eq!(found("löt schule"), ["LF05 Lötübung.md"]);
        assert_eq!(found("loet anleitung"), ["doc_2026-12-01_080000_Loetstation_Anleitung.pdf"]);
        assert!(found("löt netzplan").is_empty());
        // Ordner, Art, Datum, Wochentag, Uhrzeit
        assert_eq!(found("bilder"), ["img_2026-12-10_094213_a3f1.jpg", "doc_2026-12-01_080000_Loetstation_Anleitung.pdf"]);
        assert_eq!(found("foto"), ["img_2026-12-10_094213_a3f1.jpg"]);
        assert_eq!(found("10.12."), ["img_2026-12-10_094213_a3f1.jpg"]);
        assert_eq!(found("donnerstag 09:42"), ["img_2026-12-10_094213_a3f1.jpg"]);
        assert_eq!(found("2026-12-11"), ["2026-12-11_0930_Lötstelle nachgearbeitet.md"]);
        // zerlegtes ö (macOS) wie ein ganzes
        assert_eq!(found("lo\u{308}t").len(), 3);
        // nur Trennzeichen: keine Suche
        assert!(!has_words(" - _ "));
        assert_eq!(search(&all, day, " - ", &none, MAX_HITS), (vec![], 0));
        // geladene Zusammenfassungen zaehlen mit
        let mut extra = HashMap::new();
        extra.insert(all[4].sha.clone(), "Patchfeld im Keller".to_string());
        assert_eq!(search(&all, day, "keller", &extra, MAX_HITS).1, 1);
        // Grenze: Trefferzahl bleibt, Liste wird kuerzer
        let (v, n) = search(&all, day, "md", &none, 1);
        assert_eq!((v.len(), n), (1, 3));
    }

    #[test]
    fn suche_ohne_fehltreffer() {
        let all = items(&[
            fe("04_Assets_Screenshots/img_2026-12-10_091204_e3a1.jpg"),
            // Stoerer: 10:15 enthaelt „10“, 09.12. enthaelt „12“
            fe("03_Betrieb_Notizen/2026-12-09_1015_VLAN einrichten.md"),
            // vertauschtes Datum
            fe("04_Assets_Screenshots/img_2026-11-12_080000_aaa1.jpg"),
            fe("04_Assets_Screenshots/img_2026-12-11_080912_aaa2.jpg"),
            fe("03_Betrieb_Notizen/PoE-Switch.md"),
            fe("03_Betrieb_Notizen/Port-Security.md"),
            fe("03_Betrieb_Notizen/Polung pruefen.md"),
            fe("05_Transfer_Inbox/Export.md"),
        ]);
        let day = d("2026-12-11");
        let none = HashMap::new();
        let found = |q: &str| paths(&search(&all, day, q, &none, MAX_HITS).0).into_iter().map(String::from).collect::<Vec<_>>();
        // ISO-Datum als Ganzes, nicht als drei einzelne Zahlen
        assert_eq!(found("2026-12-10"), ["img_2026-12-10_091204_e3a1.jpg"]);
        assert_eq!(found("2026-11-12"), ["img_2026-11-12_080000_aaa1.jpg"]);
        assert_eq!(found("2026-12-09"), ["2026-12-09_1015_VLAN einrichten.md"]);
        assert!(found("2026-12-02").is_empty());
        assert_eq!(found("2026_12_10"), ["img_2026-12-10_091204_e3a1.jpg"]);
        // PoE ist kein „Po…“
        assert_eq!(found("poe"), ["PoE-Switch.md"]);
        assert_eq!(found("PoE-Switch"), ["PoE-Switch.md"]);
        // Bindestrich im Suchwort wie im Namen, Leerzeichen trennt Woerter
        assert_eq!(found("port-security"), ["Port-Security.md"]);
        assert_eq!(found("security port"), ["Port-Security.md"]);
        // Umlaut und Umschreibung finden sich weiter gegenseitig
        assert_eq!(found("prüfen"), ["Polung pruefen.md"]);
        assert_eq!(found("prufen"), ["Polung pruefen.md"]);
    }

    #[test]
    fn beschriftungen() {
        let day = d("2026-12-11");
        assert_eq!(day_title(day), "Freitag, 11.12.");
        assert_eq!(button_label(day, 8), "Material vom Freitag, 11.12. (8 Dateien)");
        assert_eq!(button_label(day, 1), "Material vom Freitag, 11.12. (1 Datei)");
        assert_eq!(when(&item("04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg"), day), "Fr 09:42");
        assert_eq!(when(&item("04_Assets_Screenshots/img_2026-12-10_140500_a3f1.jpg"), day), "Do 10.12. 14:05");
        assert_eq!(when(&item("04_Assets_Screenshots/img_2025-12-11_140500_a3f1.jpg"), day), "Do 11.12.2025 14:05");
        assert_eq!(when(&item("03_Betrieb_Notizen/2026-12-11_vlan.md"), day), "Fr");
        assert_eq!(when(&item("02_Berufsschule/x.md"), day), "");
        // Eintrag vorschlagen: Zusammenfassung, sonst Titel, ein blosses „Foto“ nicht
        let foto = item("04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg");
        assert_eq!(entry_text(&foto, None), "");
        assert_eq!(entry_text(&foto, Some("  ")), "");
        assert_eq!(entry_text(&foto, Some("Elko getauscht")), "Elko getauscht");
        assert_eq!(entry_text(&item("03_Betrieb_Notizen/2026-12-11_0930_VLAN einrichten.md"), None), "VLAN einrichten");
    }

    #[test]
    fn anlage_relativ_zur_wochendatei() {
        let week = "01_Berichtsheft/Ausbildungsjahr_1/KW50_2026.md";
        let foto = item("04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg");
        assert_eq!(
            attachment_line(&foto, week, ""),
            "- Anlage: [Foto vom 11.12.2026](../../04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg)"
        );
        // weitere Fotos vom selben Tag werden gezaehlt, damit die Namen unterscheidbar bleiben
        let foto2 = item("04_Assets_Screenshots/img_2026-12-11_103847_4d9f.jpg");
        let foto3 = item("04_Assets_Screenshots/img_2026-12-11_111500_77ab.jpg");
        let topic = append_attachment("Thema", &attachment_line(&foto, week, "Thema"));
        assert_eq!(attachment_name(&foto2, &topic), "Foto 2 vom 11.12.2026");
        let topic = append_attachment(&topic, &attachment_line(&foto2, week, &topic));
        assert_eq!(attachment_name(&foto3, &topic), "Foto 3 vom 11.12.2026");
        // andere Art oder anderer Tag: eigene Zaehlung
        assert_eq!(attachment_name(&item("05_Transfer_Inbox/voice_2026-12-11_101502_4f2a.md"), &topic), "Sprachnotiz vom 11.12.2026");
        assert_eq!(attachment_name(&item("04_Assets_Screenshots/img_2026-12-10_101502_4f2a.jpg"), &topic), "Foto vom 10.12.2026");
        // Leerzeichen, Klammern, Raute und Prozent im Namen; eckige Klammern im Titel
        let odd = item("03_Betrieb_Notizen/2026-12-11_0930_Lötstelle (rechts) #2 100% [neu].md");
        let line = attachment_line(&odd, week, "");
        assert_eq!(
            line,
            "- Anlage: [Lötstelle (rechts) #2 100% neu](../../03_Betrieb_Notizen/2026-12-11_0930_L\u{f6}tstelle%20%28rechts%29%20%232%20100%25%20[neu].md)"
        );
        // der Link fuehrt wirklich auf die Datei (so loest ihn auch die Notiz-Anzeige auf)
        let dest = line.split("](").nth(1).unwrap().trim_end_matches(')');
        assert_eq!(resolve("01_Berichtsheft/Ausbildungsjahr_1", dest).as_deref(), Some(odd.path.as_str()));
        // aeltere Wochendatei ohne Jahr, direkt im Jahrgangsordner
        assert_eq!(
            attachment_line(&foto, "01_Berichtsheft/Ausbildungsjahr_1/KW50.md", ""),
            "- Anlage: [Foto vom 11.12.2026](../../04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg)"
        );
        // Datei ohne Bot-Namen behaelt ihren Titel
        assert_eq!(attachment_name(&item("02_Berufsschule/Netzplan.svg"), ""), "Netzplan");
        assert_eq!(attachment_name(&item("04_Assets_Screenshots/2026-12-11_Foto.jpg"), ""), "Foto vom 11.12.2026");
    }

    #[test]
    fn anlage_doppelt_erkennen_und_anhaengen() {
        let week = "01_Berichtsheft/Ausbildungsjahr_1/KW50_2026.md";
        let foto = item("04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg");
        let odd = item("03_Betrieb_Notizen/2026-12-11_0930_Lötstelle (rechts).md");
        let topic = "Ausgangslage: defekte Platine.";
        assert!(!has_attachment(topic, &foto.path, week));
        let t1 = append_attachment(topic, &attachment_line(&foto, week, topic));
        assert_eq!(t1, format!("Ausgangslage: defekte Platine.\n\n{}", attachment_line(&foto, week, topic)));
        assert!(has_attachment(&t1, &foto.path, week));
        assert!(!has_attachment(&t1, &odd.path, week));
        // zweite Anlage direkt darunter, ohne Leerzeile
        let t2 = append_attachment(&format!("{}\n\n", t1), &attachment_line(&odd, week, &t1));
        assert_eq!(t2.matches("\n- Anlage:").count(), 2);
        assert!(t2.contains(".jpg)\n- Anlage: [Lötstelle (rechts)]"));
        assert!(has_attachment(&t2, &odd.path, week));
        // leeres Thema: nur die Zeile
        assert_eq!(append_attachment("  \n", "- Anlage: [x](y)"), "- Anlage: [x](y)");
        // von Hand geschrieben: spitze Klammern, Leerzeichen, andere Gross-/Kleinschreibung, mit Titel
        assert!(has_attachment(
            "Siehe [Bild](<../../03_Betrieb_Notizen/2026-12-11_0930_Lötstelle (rechts).md>)",
            &odd.path,
            week
        ));
        assert!(has_attachment("[x](../../04_ASSETS_Screenshots/IMG_2026-12-11_094213_a3f1.jpg \"Foto\")", &foto.path, week));
        // anderer Ordner zaehlt nicht
        assert!(!has_attachment("[x](../04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg)", &foto.path, week));
        // Klammern im Ziel, wie CommonMark sie erlaubt
        assert!(has_attachment("- Anlage: [x](../../04_Assets_Screenshots/Datei_(1).png)", "04_Assets_Screenshots/Datei_(1).png", week));
        assert!(has_attachment("[x](../../04_Assets_Screenshots/Datei_(1).png \"Titel\") und mehr", "04_Assets_Screenshots/Datei_(1).png", week));
        // nur Zeilen „Anlage:“ / „Anlage 2:“ / „Anlagen:“ zaehlen als Anlage-Zeilen
        assert_eq!(append_attachment("Anlagenbau war spannend.", "- Anlage: [x](y)"), "Anlagenbau war spannend.\n\n- Anlage: [x](y)");
        assert_eq!(append_attachment("Anlagen:", "- Anlage: [x](y)"), "Anlagen:\n- Anlage: [x](y)");
        assert_eq!(append_attachment("* Anlage 1: [a](b)", "- Anlage: [x](y)"), "* Anlage 1: [a](b)\n- Anlage: [x](y)");
    }

    #[test]
    fn anlagen_im_ausdruck_lesbar() {
        let t = "Text mit [Link](x.md)\n\n- Anlage: [Foto vom 11.12.2026, 09:42](../../04_Assets_Screenshots/img_2026-12-11_094201_e3a1.jpg)\n\
                 - Anlage: [Plan](<../../05_Transfer_Inbox/Mein Plan.pdf>) Seite 2\n\
                 * Anlage: [Mein%20Plan.pdf](../../a/Mein%20Plan.pdf)\n\
                 - Anlage: kaputt [ohne Ziel";
        assert_eq!(
            print_text(t),
            "Text mit [Link](x.md)\n\n- Anlage: Foto vom 11.12.2026, 09:42 (img_2026-12-11_094201_e3a1.jpg)\n\
             - Anlage: Plan (Mein Plan.pdf) Seite 2\n\
             * Anlage: Mein%20Plan.pdf (Mein Plan.pdf)\n\
             - Anlage: kaputt [ohne Ziel"
        );
        assert_eq!(print_text("- Anlage: [a.pdf](../../x/a.pdf)"), "- Anlage: a.pdf");
        assert_eq!(pct_decode("%C3%BCber%2"), "über%2");
        // Weblinks: nur der Linktext (ohne Text die Adresse), kein leeres „()“
        assert_eq!(print_text("- Anlage: [Doku](https://example.org/)"), "- Anlage: Doku");
        assert_eq!(print_text("- Anlage: [Doku](https://example.org/x.pdf) S. 3"), "- Anlage: Doku S. 3");
        assert_eq!(print_text("- Anlage: [](https://example.org/)"), "- Anlage: https://example.org/");
        // Klammern im Ziel (von Hand geschrieben), mit Nummer
        assert_eq!(
            print_text("- Anlage 2: [Bild](../../04_Assets_Screenshots/Datei_(1).png) rechts"),
            "- Anlage 2: Bild (Datei_(1).png) rechts"
        );
        // keine Anlage-Zeile: bleibt, wie sie ist
        let other = "Anlagenbau: siehe [Plan](../../x/Plan%20A.pdf) im Ordner";
        assert_eq!(print_text(other), other);
        assert_eq!(print_text("Anlage des Netzes: [Plan](../../x/p.pdf)"), "Anlage des Netzes: [Plan](../../x/p.pdf)");
    }

    #[test]
    fn zusammenfassung_und_erste_zeile() {
        let voice = "# 🎙️ Sprachnotiz (2026-12-11_101502)\n\n**Dauer:** 12 Sekunden\n\n## Transkription\n> Elko C3 getauscht, Polung vorher markiert.\n";
        assert_eq!(summary_line(voice), "Elko C3 getauscht, Polung vorher markiert.");
        assert_eq!(meaningful_line(voice, false), "Elko C3 getauscht, Polung vorher markiert.");
        let note = "# 📝 Notiz vom 2026-12-11_120001\n\nDurchgang zwischen Pin 3 und Masse gemessen: 0,2 Ohm.\nZweite Zeile\n";
        assert_eq!(summary_line(note), "Durchgang zwischen Pin 3 und Masse gemessen: 0,2 Ohm.");
        assert_eq!(meaningful_line(note, false), "Durchgang zwischen Pin 3 und Masse gemessen: 0,2 Ohm.");
        // eigene Notiz: die Zusammenfassung ueberspringt die Ueberschrift, „→ Berichtsheft“ nimmt sie
        let own = "# VLAN einrichten (Cisco)\n\n![Bild](../04_Assets_Screenshots/x.png)\n\n```\nvlan 20\n```\n\n**Merke:** Access-Port = ein `VLAN`, siehe [Doku](https://example.org).\n";
        assert_eq!(summary_line(own), "Merke: Access-Port = ein VLAN, siehe Doku.");
        assert_eq!(meaningful_line(own, false), "VLAN einrichten (Cisco)");
        // nur Ueberschrift: dann die
        assert_eq!(summary_line("# Nur ein Titel\n\n"), "Nur ein Titel");
        assert_eq!(summary_line("- [ ] Lötkolben auf 350 °C"), "Lötkolben auf 350 °C");
        assert_eq!(summary_line(""), "");
        // eigene Ueberschriften, die nur so aehnlich klingen, bleiben
        assert_eq!(meaningful_line("# Sprachnotizen im Betrieb\n", false), "Sprachnotizen im Betrieb");
        assert_eq!(meaningful_line("# Notiz vom Ausbilder\n", false), "Notiz vom Ausbilder");
        // ohne Emoji wie vom Bot
        assert_eq!(meaningful_line("# Notiz vom 2026-12-11_120001\nText hier", false), "Text hier");
        // lange Zeilen werden gekuerzt
        assert_eq!(summary_line(&"x".repeat(500)).chars().count(), 200);
    }
}
