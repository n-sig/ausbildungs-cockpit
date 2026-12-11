//! Anlagen zum Thema der Woche. Jede Anlage ist eine eigene Zeile im Text des Themas:
//!
//! `- Anlage: [Netzplan Raum 2.14](../../04_Assets_Screenshots/2026-12-09_netzplan.png)`
//!
//! Es gibt dafuer kein eigenes Feld in der Wochendatei: Geraete mit 2.0.3 oder 2.0.4 verwerfen
//! unbekannte Felder beim Speichern. So zeigen sie die Zeilen als Text, behalten sie und drucken
//! sie; auf GitHub sind die Links klickbar.
//!
//! `split` holt die Zeilen ueberall aus dem Text, auch wenn ein aelteres Geraet darunter
//! weitergeschrieben oder `merge` zwei Fassungen aneinandergehaengt hat, und fasst gleiche Zeilen
//! (gleicher Titel, dasselbe Ziel) zusammen. `join` schreibt sie als Gruppe ans Ende, nach einer Leerzeile. Fuer
//! jeden Fliesstext gilt `split(join(b, a)) == (b, a)`: Das Textfeld zeigt nur den Fliesstext,
//! und beim Tippen springt der Cursor nicht.
//!
//! Hier steht nur Logik ohne Oberflaeche (die Tests laufen ohne Browser); die Kacheln stehen in
//! `ui/attach.rs`.

use crate::md::{md_dest, relative_path, resolve};
use crate::ui::notes::{kind_of, Kind, NoteItem, ASSETS};
use crate::util::{de_date, iso_date, slug};
use chrono::NaiveDate;

/// Ablage fuer Anlagen vom PC, die keine Bilder sind
pub const DOCS: &str = "03_Betrieb_Notizen";
/// Groesste Datei, die vom PC angehaengt wird (wie beim Hochladen in den Notizen) …
pub const MAX_BYTES: f64 = 25.0 * 1024.0 * 1024.0;
/// … und in der Demo: Dort liegt alles im Speicher des Browsers (localStorage, Base64).
pub const MAX_BYTES_DEMO: f64 = 2.0 * 1024.0 * 1024.0;

/// Titel, die das Cockpit aus Bot-Namen ohne eigenen Text macht
const AUTO_TITLES: [&str; 6] = ["Foto", "Sprachnotiz", "Notiz", "Dokument", "Screenshot", "Bild"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Att {
    /// Linktext, wie er im Markdown steht (`[` und `]` mit Backslash maskiert)
    pub label: String,
    /// Inhalt der runden Klammern: das Ziel (auch als `<…>`), dahinter ggf. ein Titel in
    /// Anfuehrungszeichen. Bleibt beim Lesen und Schreiben, wie es war.
    pub target: String,
}

impl Att {
    /// Neue Anlage auf `path` (Pfad im Repository). Das Ziel ist relativ zur Wochendatei
    /// `week_path`, damit der Link auch auf GitHub stimmt (`../../` bzw. `../` bei alten Pfaden).
    pub fn new(title: &str, path: &str, week_path: &str) -> Att {
        let t = clean_title(title);
        let t = if t.is_empty() { clean_title(path.rsplit('/').next().unwrap_or(path)) } else { t };
        Att { label: escape(&t), target: md_dest(&relative_path(dir_of(week_path), path)) }
    }

    /// Die Zeile im Thema
    pub fn line(&self) -> String {
        format!("- Anlage: [{}]({})", self.label, self.target)
    }

    /// Titel zum Anzeigen (ohne Maskierung; ohne Linktext der Dateiname)
    pub fn title(&self) -> String {
        let t = unescape(&self.label);
        let t = t.trim();
        if !t.is_empty() {
            return t.to_string();
        }
        if self.is_link() {
            self.dest().to_string()
        } else {
            self.file_name()
        }
    }

    /// Linkziel ohne spitze Klammern und ohne Titel in Anfuehrungszeichen
    pub fn dest(&self) -> &str {
        link_dest(&self.target).map(|(d, _)| d).unwrap_or("")
    }

    /// Link statt einer Datei im Repository: Webadresse, mailto: oder ein anderes Schema
    pub fn is_link(&self) -> bool {
        external(self.dest())
    }

    /// Webadresse oder mailto: – nur solche Links oeffnet das Cockpit (wie in den Notizen).
    /// Andere Schemata (javascript:, search-ms:, file:, //host …) bleiben gesperrt.
    pub fn is_web(&self) -> bool {
        let l = self.dest().trim().to_lowercase();
        l.starts_with("http://") || l.starts_with("https://") || l.starts_with("mailto:")
    }

    /// Pfad im Repository, aufgeloest gegen den Ordner der Wochendatei
    pub fn path(&self, week_path: &str) -> Option<String> {
        if self.is_link() {
            None
        } else {
            resolve(dir_of(week_path), self.dest())
        }
    }

    /// Dateiname (ohne %-Kodierung, ohne ?… und #…)
    pub fn file_name(&self) -> String {
        let d = self.dest().split(['?', '#']).next().unwrap_or("");
        pct_decode(d.trim_end_matches('/').rsplit('/').next().unwrap_or(d))
    }

    /// Endung klein geschrieben ("" ohne)
    pub fn ext(&self) -> String {
        let n = self.file_name();
        match n.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() && crate::ui::notes::is_ext(e) => e.to_lowercase(),
            _ => String::new(),
        }
    }

    pub fn kind(&self) -> Kind {
        if self.is_link() {
            Kind::Other
        } else {
            kind_of(&self.file_name())
        }
    }

    /// Art fuer Ausdruck, Kopie und Kachel: „Bild“, „PDF“, „Notiz“, „Audio“, „Link“, sonst die Endung
    pub fn kind_label(&self) -> String {
        if self.is_link() {
            return "Link".into();
        }
        let ext = self.ext();
        match self.kind() {
            Kind::Image => "Bild".into(),
            Kind::Pdf => "PDF".into(),
            Kind::Audio => "Audio".into(),
            _ if ext == "md" || ext == "txt" => "Notiz".into(),
            _ if ext.is_empty() => "Datei".into(),
            _ => ext.to_uppercase(),
        }
    }

    /// Vergleichsschluessel: gleicher Titel und dasselbe Ziel, egal wie der Weg geschrieben ist
    /// (%20, <…>, ./). Gross-/Kleinschreibung, ?… und #… zaehlen mit: Foto.JPG und foto.jpg
    /// sind auf GitHub zwei Dateien, plan.pdf#page=2 ist eine andere Stelle als #page=1. Nur
    /// Zeilen mit gleichem Schluessel werden zusammengefasst, sonst ginge beim Speichern eine
    /// verloren. Alle Anlagen eines Themas haben denselben Ausgangsordner.
    fn key(&self) -> (String, String) {
        let title = unescape(&self.label).trim().to_string();
        let d = self.dest().trim();
        if self.is_link() {
            return (title, d.to_string());
        }
        let cut = d.find(['?', '#']).unwrap_or(d.len());
        let (core, tail) = d.split_at(cut);
        (title, format!("{}{}", resolve(DEEP, core).unwrap_or_else(|| core.to_string()), tail))
    }
}

/// Tief genug fuer jedes `../` einer Anlage: nur zum Vergleichen von Wegen
const DEEP: &str = "_/_/_/_/_/_/_/_/_/_/_/_";

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

/// Webadresse, mailto: oder ein anderes Schema (kein Pfad im Repository)
fn external(d: &str) -> bool {
    let l = d.trim().to_lowercase();
    l.starts_with("//") || l.split(['/', '?', '#']).next().unwrap_or("").contains(':')
}

/// Laengster Titel einer Anlage (Zeichen, mit „…“)
const MAX_TITLE: usize = 120;

/// Titel einzeilig und ohne Steuerzeichen, hoechstens 120 Zeichen. Laengere enden an der
/// letzten Wortgrenze davor mit „…“ (nicht mitten im Wort, so steht er auch im Ausdruck).
fn clean_title(t: &str) -> String {
    let s: String = t.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    shorten(&s.split_whitespace().collect::<Vec<_>>().join(" "), MAX_TITLE)
}

/// Hoechstens `max` Zeichen; laengere enden an der letzten Wortgrenze davor mit „…“
fn shorten(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        return s.to_string();
    }
    // Platz fuer „…“: hoechstens max − 1 Zeichen Text. Wortgrenze = Leerzeichen dahinter; liegt
    // die letzte zu weit vorn (ein einziges sehr langes Wort), wird hart gekuerzt. Ein „…“ vom
    // ersten Kuerzen faellt weg, sonst stuende „……“ da.
    let room = max - 1;
    let cut = (max / 2..=room).rev().find(|&i| chars[i] == ' ').unwrap_or(room);
    let head: String = chars[..cut].iter().collect();
    format!("{}…", head.trim_end_matches([' ', ',', ';', ':', '-', '–', '—', '…']))
}

fn escape(t: &str) -> String {
    let mut o = String::with_capacity(t.len());
    for c in t.chars() {
        if matches!(c, '\\' | '[' | ']') {
            o.push('\\');
        }
        o.push(c);
    }
    o
}

fn unescape(t: &str) -> String {
    let mut o = String::with_capacity(t.len());
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\\' {
            if let Some(&n) = it.peek() {
                if matches!(n, '\\' | '[' | ']') {
                    o.push(n);
                    it.next();
                    continue;
                }
            }
        }
        o.push(c);
    }
    o
}

/// Ende des Linktexts: die schliessende `]` (maskierte Zeichen und Klammerpaare darin zaehlen nicht)
fn label_end(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '[' => depth += 1,
            ']' if depth == 0 => return Some(i),
            ']' => depth -= 1,
            _ => {}
        }
    }
    None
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
            // wie CommonMark und GitHub: nur Leerzeichen und Steuerzeichen beenden das Ziel,
            // ein geschuetztes Leerzeichen (U+00A0) im Dateinamen nicht
            c if c == ' ' || c.is_ascii_control() => return Some((&after[..i], i)),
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

/// Eine Zeile `- Anlage: [Titel](Ziel)` (auch mit `*` oder `+`, Gross-/Kleinschreibung egal,
/// Leerraum drumherum). Zeilen mit Text hinter dem Link, „Anlage 2:“ oder ohne Link bleiben
/// Fliesstext – sonst ginge beim Zurueckschreiben etwas verloren.
pub fn parse_line(line: &str) -> Option<Att> {
    let t = line.trim();
    let r = t.strip_prefix(['-', '*', '+'])?;
    if !r.starts_with([' ', '\t']) {
        return None;
    }
    let r = r.trim_start();
    if !r.get(..6)?.eq_ignore_ascii_case("anlage") {
        return None;
    }
    let r = r[6..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('[')?;
    let close = label_end(r)?;
    let label = &r[..close];
    let r = r[close + 1..].strip_prefix('(')?;
    let (dest, end) = link_dest(r)?;
    if dest.trim().is_empty() {
        return None;
    }
    let cp = end + close_paren(&r[end..])?;
    if !r[cp + 1..].trim().is_empty() {
        return None;
    }
    Some(Att { label: label.to_string(), target: r[..cp].trim().to_string() })
}

/// Text des Themas in (Fliesstext, Anlagen) teilen. Gleiche Anlagen (gleicher Titel, dasselbe
/// Ziel) zaehlen einmal (die erste gewinnt). Eine Leerzeile, die eine herausgenommene Anlage vom Text getrennt hat,
/// faellt mit weg.
pub fn split(text: &str) -> (String, Vec<Att>) {
    let lines: Vec<&str> = text.split('\n').collect();
    let parsed: Vec<Option<Att>> = lines.iter().map(|l| parse_line(l)).collect();
    if parsed.iter().all(Option::is_none) {
        return (text.to_string(), vec![]);
    }
    let blank = |i: usize| lines[i].trim().is_empty();
    // Gruppe am Ende: Anlage-Zeilen, dahinter hoechstens Leerzeilen
    let mut end = lines.len();
    while end > 0 && blank(end - 1) {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && parsed[start - 1].is_some() {
        start -= 1;
    }
    let mut atts: Vec<Att> = vec![];
    let mut push = |a: &Att| {
        if !atts.iter().any(|x| x.key() == a.key()) {
            atts.push(a.clone());
        }
    };
    let mut body: Vec<&str> = vec![];
    let mut i = 0;
    while i < start {
        if parsed[i].is_none() {
            body.push(lines[i]);
            i += 1;
            continue;
        }
        // Anlagen mitten im Text (darunter weitergeschrieben): herausnehmen; standen sie zwischen
        // zwei Leerzeilen oder ganz oben, faellt die Leerzeile dahinter mit weg
        let first = i;
        while i < start && parsed[i].is_some() {
            push(parsed[i].as_ref().unwrap());
            i += 1;
        }
        let before_blank = first == 0 || body.last().is_some_and(|l| l.trim().is_empty());
        if before_blank && i < start && blank(i) {
            i += 1;
        }
    }
    for a in parsed[start..end].iter().flatten() {
        push(a);
    }
    // die Leerzeile vor der Gruppe gehoert zur Gruppe (`join` setzt sie)
    if start < end && body.last().is_some_and(|l| l.trim().is_empty()) {
        body.pop();
    }
    (body.join("\n"), atts)
}

/// Fliesstext und Anlagen wieder zu einem Text: die Anlagen als Gruppe am Ende, nach einer Leerzeile.
pub fn join(body: &str, atts: &[Att]) -> String {
    if atts.is_empty() {
        return body.to_string();
    }
    let group = atts.iter().map(Att::line).collect::<Vec<_>>().join("\n");
    if body.is_empty() {
        group
    } else {
        format!("{}\n\n{}", body, group)
    }
}

/// Anlagen als Gruppe ans Ende, gleiche Zeilen einmal. Ohne Verlust: `split` liest danach
/// denselben Fliesstext und dieselben Anlagen. Ohne Anlagen bleibt der Text, wie er ist.
pub fn tidy(text: &str) -> String {
    let (b, a) = split(text);
    if a.is_empty() {
        text.to_string()
    } else {
        join(&b, &a)
    }
}

/// Nur der Fliesstext (fuer Textfeld, Zeichenzaehler, Import)
pub fn body(text: &str) -> String {
    split(text).0
}

/// Nur die Anlagen
pub fn atts(text: &str) -> Vec<Att> {
    split(text).1
}

/// Neuer Fliesstext aus dem Textfeld, die Anlagen bleiben. Tippt jemand eine Zeile
/// „- Anlage: [Titel](Ziel)“ ins Feld, kommt sie wie bei `add` hinten an die Gruppe.
pub fn set_body(text: &str, body: &str) -> String {
    let (b, typed) = split(body);
    join(&b, &union(atts(text), typed))
}

/// Anlagen beider Seiten vereinigen (erst `a`, dann was aus `b` fehlt)
pub fn union(a: Vec<Att>, b: Vec<Att>) -> Vec<Att> {
    let mut out = a;
    for x in b {
        if !out.iter().any(|o| o.key() == x.key()) {
            out.push(x);
        }
    }
    out
}

/// Anlagen in `newer`, die in `older` noch nicht waren
pub fn added(older: &str, newer: &str) -> Vec<Att> {
    let old = atts(older);
    atts(newer).into_iter().filter(|a| !old.iter().any(|o| o.key() == a.key())).collect()
}

/// Anlagen anhaengen (schon vorhandene zaehlen nicht doppelt)
pub fn add(text: &str, new: Vec<Att>) -> String {
    let (b, a) = split(text);
    join(&b, &union(a, new))
}

/// Anlage an Stelle `idx` loesen. Zurueck: neuer Text und die Anlage (fuer „Rückgängig“).
pub fn remove_at(text: &str, idx: usize) -> Option<(String, Att)> {
    let (b, mut a) = split(text);
    (idx < a.len()).then(|| {
        let gone = a.remove(idx);
        (join(&b, &a), gone)
    })
}

/// Anlage wieder an Stelle `idx` setzen (Rueckgaengig), wenn sie nicht schon da ist
pub fn insert_at(text: &str, idx: usize, att: Att) -> String {
    let (b, mut a) = split(text);
    if !a.iter().any(|x| x.key() == att.key()) {
        a.insert(idx.min(a.len()), att);
    }
    join(&b, &a)
}

/// Anlage an Stelle `idx` durch eine andere ersetzen („Neu wählen“ bei fehlender Datei)
pub fn replace_at(text: &str, idx: usize, att: Att) -> String {
    let (b, mut a) = split(text);
    if idx < a.len() {
        a.remove(idx);
    }
    if !a.iter().any(|x| x.key() == att.key()) {
        a.insert(idx.min(a.len()), att);
    }
    join(&b, &a)
}

/// Vergleichsform fuer Fliesstexte: klein, ohne Leerraum
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<String>().to_lowercase()
}

/// Thema zweier Fassungen derselben Woche zusammenfuehren (Geraetekonflikt): Fliesstext wie
/// bisher – steckt der eine im anderen, gilt der laengere, sonst beide untereinander –, die
/// Anlagen werden vereinigt.
pub fn merge_text(mine: &str, theirs: &str) -> String {
    let (mb, ma) = split(mine);
    let (tb, ta) = split(theirs);
    let body = if mb.trim().is_empty() {
        tb
    } else if tb.trim().is_empty() {
        mb
    } else {
        let (x, y) = (squash(&mb), squash(&tb));
        if x.contains(&y) {
            mb
        } else if y.contains(&x) {
            tb
        } else {
            format!("{}\n\n{}", mb.trim_end(), tb.trim())
        }
    };
    join(&body, &union(ma, ta))
}

/// Verweise auf `old` (Pfad im Repository) in einem Thema auf `new` umstellen (Umbenennen oder
/// Verschieben einer Notiz). Nur echte Markdown-Links; None, wenn sich nichts aendert.
/// Hat die Anlage noch den Titel, den das Cockpit vergeben hat („Notiz vom 10.12.2026“), und
/// bekommt die Datei einen eigenen Namen, uebernimmt die Anlage diesen Namen. Von Hand
/// vergebene Titel bleiben.
pub fn rewrite(text: &str, week_path: &str, old: &str, new: &str) -> Option<String> {
    let t = crate::md::rewrite_links(text, dir_of(week_path), old, new)?;
    let fresh = clean_title(&NoteItem::from(&crate::fs::FileEntry { path: new.to_string(), sha: String::new(), size: 0 }).title);
    if fresh.is_empty() || is_auto_title(&fresh) {
        return Some(t);
    }
    let (body, mut atts) = split(&t);
    let mut renamed = false;
    for a in atts.iter_mut() {
        if a.path(week_path).as_deref() == Some(new) && is_given_title(&unescape(&a.label)) {
            a.label = escape(&fresh);
            renamed = true;
        }
    }
    Some(if renamed { join(&body, &atts) } else { t })
}

/// Alle Umbenennungen (alt, neu) nacheinander auf ein Thema anwenden
pub fn rewrite_all(text: &str, week_path: &str, renames: &[(String, String)]) -> String {
    renames.iter().fold(text.to_string(), |t, (o, n)| rewrite(&t, week_path, o, n).unwrap_or(t))
}

/// Umbenennungen dieser Sitzung auf den Stand eines anderen Geraets anwenden (Zusammenfuehren).
/// Ein Paar (alt, neu) gilt nur, wenn es `alt` sicher nicht mehr gibt (`exists` = Some(false)):
/// Hat ein Geraet unter dem frei gewordenen Namen eine neue Datei angelegt – Fotos vom selben
/// Tag heissen immer „JJJJ-MM-TT_foto.jpg“ –, meint ein Link darauf die neue Datei und bleibt.
/// None (Dateiliste nicht abrufbar): im Zweifel nichts umstellen.
pub fn rewrite_renamed(text: &str, week_path: &str, renames: &[(String, String)], exists: impl Fn(&str) -> Option<bool>) -> String {
    let live: Vec<(String, String)> = renames.iter().filter(|(o, _)| exists(o) == Some(false)).cloned().collect();
    rewrite_all(text, week_path, &live)
}

/// Pfade der Anlagen in `text`, die `theirs` nicht hat (beim Zusammenfuehren: nur der eigene Stand)
pub fn only_mine(text: &str, theirs: &str, week_path: &str) -> Vec<String> {
    let t = atts(theirs);
    atts(text).into_iter().filter(|a| !t.iter().any(|o| o.key() == a.key())).filter_map(|a| a.path(week_path)).collect()
}

/// Pfade der Anlagen, die nur der eigene Stand hat und deren Datei es laut Dateiliste nicht mehr
/// gibt (fuer drop_dead). Genau so geschrieben (`exact`): Nach „foto.jpg“ → „Foto.jpg“ auf einem
/// anderen Geraet gibt es „foto.jpg“ nicht mehr (auf GitHub ein toter Link), klein verglichen
/// faende sich die umbenannte Datei selbst, und zwei Kacheln derselben Datei blieben stehen.
/// Gibt es die Datei nur in anderer Schreibweise (`any_case`), faellt der Link nur weg, wenn
/// `theirs` diese Datei in anderer Schreibweise verlinkt (die umbenannte). Ein von Hand so
/// getippter Link bleibt: Das Cockpit findet die Datei.
pub fn dead(text: &str, theirs: &str, week_path: &str, exact: impl Fn(&str) -> bool, any_case: impl Fn(&str) -> bool) -> Vec<String> {
    let dir = dir_of(week_path);
    let their_links: Vec<String> = link_dests(theirs).into_iter().filter(|d| !external(d)).filter_map(|d| resolve(dir, d)).collect();
    let other_case = |p: &str| their_links.iter().any(|q| q != p && q.to_lowercase() == p.to_lowercase());
    only_mine(text, theirs, week_path).into_iter().filter(|p| !exact(p) && (!any_case(p) || other_case(p))).collect()
}

/// Zusammengefuehrtes Thema ohne die Anlagen, die nur der eigene Stand hat und deren Datei es
/// nicht mehr gibt (`exists`, siehe dead): Ein anderes Geraet hat die Datei umbenannt, verschoben
/// oder geloescht, der eigene Stand ist aelter. Sonst kaeme der tote Link neben dem neuen zurueck,
/// und alle Geraete zeigten „Fehlt“. Anlagen, die auch `theirs` hat, und Weblinks bleiben.
pub fn drop_dead(text: &str, theirs: &str, week_path: &str, exists: impl Fn(&str) -> bool) -> String {
    let t = atts(theirs);
    let (b, a) = split(text);
    let n = a.len();
    let keep: Vec<Att> = a.into_iter().filter(|x| t.iter().any(|o| o.key() == x.key()) || x.path(week_path).is_none_or(|p| exists(&p))).collect();
    if keep.len() == n {
        text.to_string()
    } else {
        join(&b, &keep)
    }
}

/// Anlagen weglassen, die in `gone` stehen
pub fn without(text: &str, gone: &[Att]) -> String {
    let (b, a) = split(text);
    let n = a.len();
    let keep: Vec<Att> = a.into_iter().filter(|x| !gone.iter().any(|g| g.key() == x.key())).collect();
    if keep.len() == n {
        text.to_string()
    } else {
        join(&b, &keep)
    }
}

/// Titel, wie ihn das Cockpit vergibt: „Foto vom 11.12.2026“, „Screenshot 2 vom 10.12.2026“
fn is_given_title(t: &str) -> bool {
    let Some((head, date)) = t.trim().rsplit_once(" vom ") else { return false };
    let date_ok = date.len() == 10
        && date.char_indices().all(|(i, c)| if i == 2 || i == 5 { c == '.' } else { c.is_ascii_digit() });
    let word = match head.rsplit_once(' ') {
        Some((w, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => w,
        _ => head,
    };
    date_ok && (is_auto_title(word) || word == "Anlage")
}

/// Pfade aller Dateien, auf die das Thema verweist (Anlagen und Links im Text), klein geschrieben
pub fn linked(text: &str, week_path: &str) -> Vec<String> {
    let dir = dir_of(week_path);
    link_dests(text).into_iter().filter(|d| !external(d)).filter_map(|d| resolve(dir, d)).map(|p| p.to_lowercase()).collect()
}

/// Haengt die Datei schon am Thema? Auch von Hand geschriebene Links zaehlen (mit %20, <…>,
/// anderer Gross-/Kleinschreibung).
pub fn has(text: &str, path: &str, week_path: &str) -> bool {
    let lower = path.to_lowercase();
    linked(text, week_path).iter().any(|p| *p == lower)
}

/// Titel, die das Cockpit nur aus dem Kennwort gemacht hat („Foto“, „Sprachnotiz“ …)?
pub fn is_auto_title(t: &str) -> bool {
    AUTO_TITLES.contains(&t.trim())
}

/// „Foto vom 11.12.2026“; steht der Name schon am Thema, wird gezaehlt („Foto 2 vom 11.12.2026“),
/// sonst hiessen drei Fotos gleich. Ohne Uhrzeit: Bot-Namen tragen bisher die Serveruhr (UTC).
fn numbered(word: &str, d: NaiveDate, text: &str) -> String {
    let taken: Vec<String> = atts(text).iter().map(Att::title).collect();
    let used = |n: &str| taken.iter().any(|t| t == n) || text.contains(&format!("[{}]", n));
    let mut name = format!("{} vom {}", word, de_date(d));
    let mut n = 2;
    while used(&name) {
        name = format!("{} {} vom {}", word, n, de_date(d));
        n += 1;
    }
    name
}

/// Titel, der schon am Thema steht, bekommt eine Zahl dazu („Patchfeld (2)“), damit zwei
/// gleichnamige Dateien in Kacheln und Ausdruck unterscheidbar bleiben. Ein langer Titel wird
/// vorher so gekuerzt, dass die Zahl noch in die 120 Zeichen passt (Att::new kuerzt sonst nach).
fn unique(title: String, text: &str) -> String {
    let taken: Vec<String> = atts(text).iter().map(Att::title).collect();
    if !taken.contains(&title) {
        return title;
    }
    (2..)
        .map(|n| {
            let tail = format!(" ({})", n);
            format!("{}{}", shorten(&title, MAX_TITLE - tail.chars().count()), tail)
        })
        .find(|t| !taken.contains(t))
        .unwrap_or(title)
}

/// Name der Anlage fuer eine Datei aus den Notizen. Bot-Dateien ohne eigenen Titel bekommen das
/// Datum dazu („Foto vom 11.12.2026“, gleiche Namen gezaehlt); sonst der Titel aus den Notizen.
pub fn name_for(i: &NoteItem, text: &str) -> String {
    let t = clean_title(&i.title);
    match i.date {
        Some(d) if is_auto_title(&t) => numbered(&t, d, text),
        _ if t.is_empty() => clean_title(i.path.rsplit('/').next().unwrap_or("Anlage")),
        _ => t,
    }
}

/// Anlage fuer eine Datei aus den Notizen
pub fn att_for(i: &NoteItem, week_path: &str, text: &str) -> Att {
    Att::new(&name_for(i, text), &i.path, week_path)
}

// ---------------------------------------------------------------------------
// Anlagen vom PC
// ---------------------------------------------------------------------------

/// Wohin eine Datei vom PC kommt: (Ordner, Dateiname, Titel der Anlage). Bilder nach
/// 04_Assets_Screenshots, alles andere nach 03_Betrieb_Notizen, Name `JJJJ-MM-TT_<slug>.<ext>`.
/// Bilder ohne eigenen Namen („image.png“): mit Strg+V eingefuegt (`pasted`) ist es meist ein
/// Bildschirmfoto („Screenshot vom …“); aus dem Datei-Dialog (am iPhone heisst ein Kamerafoto
/// „image.jpg“) oder gezogen „Foto vom …“ bei JPEG/HEIC, sonst „Bild vom …“.
pub fn upload_target(file_name: &str, mime: &str, day: NaiveDate, text: &str, pasted: bool) -> (&'static str, String, String) {
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((s, e)) if !s.trim().is_empty() && crate::ui::notes::is_ext(e) => (s.trim(), e.to_lowercase()),
        _ => (file_name.trim(), crate::ui::notes::ext_from_mime(mime)),
    };
    let image = mime.starts_with("image/") || kind_of(&format!("x.{}", ext)) == Kind::Image;
    let generic = stem.is_empty() || stem.eq_ignore_ascii_case("image") || stem.eq_ignore_ascii_case("bild");
    let photo = matches!(ext.as_str(), "jpg" | "jpeg" | "heic" | "heif") || mime == "image/jpeg";
    let (slug_src, title) = match (generic, image) {
        (true, true) if pasted => ("screenshot".to_string(), numbered("Screenshot", day, text)),
        (true, true) if photo => ("foto".to_string(), numbered("Foto", day, text)),
        (true, true) => ("bild".to_string(), numbered("Bild", day, text)),
        (true, false) => ("anlage".to_string(), numbered("Anlage", day, text)),
        _ => (stem.to_string(), unique(clean_title(&stem.replace('_', " ")), text)),
    };
    let name = format!("{}_{}.{}", iso_date(day), slug(&slug_src), ext);
    (if image { ASSETS } else { DOCS }, name, title)
}

// ---------------------------------------------------------------------------
// Ausdruck und Kopie
// ---------------------------------------------------------------------------

/// „Anlage: …“, „- Anlage 2: …“, „Anlagen:“ (auch fett) – nicht „Anlagenbau …“ oder „Anlage des Netzes“.
pub fn is_attachment_line(l: &str) -> bool {
    let t = l.trim_start_matches(['-', '*', '+', ' ', '\t']).to_lowercase();
    let Some(r) = t.strip_prefix("anlage") else { return false };
    let r = r.strip_prefix('n').unwrap_or(r);
    r.trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ' || c == '.').starts_with(':')
}

/// %XX im Dateinamen zurueck in Zeichen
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
    let name = unescape(l[open + 1..mid].trim());
    let shown = match (name.is_empty(), file.is_empty()) {
        (true, true) => dest.to_string(),
        (true, false) => file,
        (false, true) => name,
        (false, false) if name == file => file,
        (false, false) => format!("{} ({})", name, file),
    };
    format!("{}{}{}", &l[..open], shown, rest)
}

/// Fliesstext fuer den Ausdruck: Von Hand geschriebene Anlage-Zeilen, die keine reinen
/// Anlagen sind („- Anlage: [Plan](…) Seite 2“), werden lesbar: „- Anlage: Plan (plan.pdf) Seite 2“.
pub fn print_text(topic: &str) -> String {
    topic.split('\n').map(print_line).collect::<Vec<_>>().join("\n")
}

/// Unter dem Thema im Ausdruck: „Anlagen: 1 Netzplan (Bild) · 2 Protokoll (PDF, liegt digital vor)“.
/// Bilder kommen spaeter als eigene Seiten dazu, alles andere liegt nur digital vor.
pub fn print_list(atts: &[Att]) -> String {
    if atts.is_empty() {
        return String::new();
    }
    let items: Vec<String> = atts
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let what = match a.kind() {
                _ if a.is_link() => "Link".to_string(),
                Kind::Image => "Bild".to_string(),
                _ => format!("{}, liegt digital vor", a.kind_label()),
            };
            format!("{} {} ({})", i + 1, a.title(), what)
        })
        .collect();
    format!("Anlagen: {}", items.join(" · "))
}

/// Fuer „Woche als Text kopieren“: „Anlagen: Netzplan (Bild), Protokoll (PDF)“
pub fn plain_list(atts: &[Att]) -> String {
    if atts.is_empty() {
        return String::new();
    }
    let items: Vec<String> = atts.iter().map(|a| format!("{} ({})", a.title(), a.kind_label())).collect();
    format!("Anlagen: {}", items.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WEEK: &str = "01_Berichtsheft/Ausbildungsjahr_1/KW50_2026.md";

    fn item(path: &str) -> NoteItem {
        NoteItem::from(&crate::fs::FileEntry { path: path.into(), sha: format!("sha-{}", path), size: 10 })
    }
    fn d(s: &str) -> NaiveDate {
        crate::util::parse_iso_date(s).unwrap()
    }
    fn att(title: &str, path: &str) -> Att {
        Att::new(title, path, WEEK)
    }

    #[test]
    fn zeile_lesen() {
        let a = parse_line("- Anlage: [Netzplan Raum 2.14](../../04_Assets_Screenshots/2026-12-09_netzplan.png)").unwrap();
        assert_eq!(a.title(), "Netzplan Raum 2.14");
        assert_eq!(a.path(WEEK).as_deref(), Some("04_Assets_Screenshots/2026-12-09_netzplan.png"));
        assert_eq!((a.kind(), a.kind_label().as_str()), (Kind::Image, "Bild"));
        // Stern, Plus, Gross-/Kleinschreibung, Leerraum drumherum
        for l in ["* Anlage: [a](x.pdf)", "+ ANLAGE: [a](x.pdf)", "  -   anlage :  [a](x.pdf)  ", "-\tAnlage:[a](x.pdf)"] {
            assert_eq!(parse_line(l).map(|a| a.dest().to_string()).as_deref(), Some("x.pdf"), "{}", l);
        }
        // spitze Klammern, Klammern im Ziel, Titel in Anfuehrungszeichen bleiben erhalten
        let a = parse_line("- Anlage: [Plan](<../../05_Transfer_Inbox/Mein Plan.pdf>)").unwrap();
        assert_eq!((a.dest(), a.target.as_str()), ("../../05_Transfer_Inbox/Mein Plan.pdf", "<../../05_Transfer_Inbox/Mein Plan.pdf>"));
        assert_eq!(a.path(WEEK).as_deref(), Some("05_Transfer_Inbox/Mein Plan.pdf"));
        let a = parse_line("- Anlage: [Bild](../../04_Assets_Screenshots/Datei_(1).png \"Foto\")").unwrap();
        assert_eq!((a.dest(), a.file_name().as_str()), ("../../04_Assets_Screenshots/Datei_(1).png", "Datei_(1).png"));
        // maskierte und paarige Klammern im Titel
        let a = parse_line(r"- Anlage: [Plan \[neu\] (v2)](../../x/p.pdf)").unwrap();
        assert_eq!(a.title(), "Plan [neu] (v2)");
        assert_eq!(parse_line("- Anlage: [Plan [neu]](p.pdf)").unwrap().title(), "Plan [neu]");
        // ohne Linktext: Dateiname
        assert_eq!(parse_line("- Anlage: [](../../x/Mein%20Plan.pdf)").unwrap().title(), "Mein Plan.pdf");
        // Webadresse
        let w = parse_line("- Anlage: [Doku](https://example.org/x.pdf)").unwrap();
        assert!(w.is_web());
        assert_eq!((w.path(WEEK), w.kind_label().as_str()), (None, "Link"));
        // keine Anlage: Text dahinter, Nummer, kein Link, Bild-Syntax, leeres Ziel, ohne Aufzaehlung
        for l in [
            "- Anlage: [Plan](p.pdf) Seite 2",
            "- Anlage 2: [Plan](p.pdf)",
            "- Anlage: Plan",
            "- Anlage: ![Plan](p.png)",
            "- Anlage: [Plan]()",
            "Anlage: [Plan](p.pdf)",
            "-Anlage: [Plan](p.pdf)",
            "- Anlagen: [Plan](p.pdf)",
            "- Anlage: [Plan] (p.pdf)",
            "- Anlage: [Plan](p.pdf",
            "- Ä: [x](y)",
        ] {
            assert_eq!(parse_line(l), None, "{}", l);
        }
    }

    #[test]
    fn neue_anlage_relativ_zur_wochendatei() {
        let a = att("Foto vom 11.12.2026", "04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg");
        assert_eq!(a.line(), "- Anlage: [Foto vom 11.12.2026](../../04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg)");
        // aeltere Wochendatei direkt in 01_Berichtsheft: ../
        let old = Att::new("Plan", "03_Betrieb_Notizen/plan.pdf", "01_Berichtsheft/KW50_2026.md");
        assert_eq!(old.target, "../03_Betrieb_Notizen/plan.pdf");
        assert_eq!(old.path("01_Berichtsheft/KW50_2026.md").as_deref(), Some("03_Betrieb_Notizen/plan.pdf"));
        // Leerzeichen, Klammern, Raute, Prozent im Namen; eckige Klammern im Titel werden maskiert
        let odd = "03_Betrieb_Notizen/2026-12-11_0930_Lötstelle (rechts) #2 100% [neu].md";
        let a = att("Lötstelle (rechts) #2 100% [neu]", odd);
        assert_eq!(
            a.line(),
            r"- Anlage: [Lötstelle (rechts) #2 100% \[neu\]](../../03_Betrieb_Notizen/2026-12-11_0930_Lötstelle%20%28rechts%29%20%232%20100%25%20[neu].md)"
        );
        let back = parse_line(&a.line()).unwrap();
        assert_eq!(back, a);
        assert_eq!(back.title(), "Lötstelle (rechts) #2 100% [neu]");
        assert_eq!(back.path(WEEK).as_deref(), Some(odd));
        // Zeilenumbrueche und Steuerzeichen im Titel; leerer Titel: Dateiname
        assert_eq!(att("Zwei\nZeilen\t Titel", "x/a.png").title(), "Zwei Zeilen Titel");
        assert_eq!(att("  ", "04_Assets_Screenshots/netz plan.png").title(), "netz plan.png");
        // Backslash im Titel bleibt
        assert_eq!(parse_line(&att(r"C:\Temp", "x/a.png").line()).unwrap().title(), r"C:\Temp");
    }

    #[test]
    fn teilen_und_zusammensetzen() {
        let a = att("Netzplan", "04_Assets_Screenshots/netz.png");
        let b = att("Protokoll", "03_Betrieb_Notizen/protokoll.pdf");
        let t = join("Ausgangslage: neuer PC.", &[a.clone(), b.clone()]);
        assert_eq!(
            t,
            "Ausgangslage: neuer PC.\n\n- Anlage: [Netzplan](../../04_Assets_Screenshots/netz.png)\n- Anlage: [Protokoll](../../03_Betrieb_Notizen/protokoll.pdf)"
        );
        assert_eq!(split(&t), ("Ausgangslage: neuer PC.".to_string(), vec![a.clone(), b.clone()]));
        // ohne Anlagen bleibt der Text, wie er ist
        assert_eq!(split("Text\n\n- Anlage: kaputt\n"), ("Text\n\n- Anlage: kaputt\n".to_string(), vec![]));
        assert_eq!(join("Text\n", &[]), "Text\n");
        // nur Anlagen
        assert_eq!(join("", &[a.clone()]), a.line());
        assert_eq!(split(&a.line()), (String::new(), vec![a.clone()]));
        // Rundlauf fuer jeden Fliesstext: auch mit Zeilenumbruch, Leerzeilen, Leerraum am Ende
        let bodies = [
            "", "x", "x\n", "x\n\n", "\n", "\n\n\n", " ", "  \n ", "Text\n- Liste\n", "1. Eins\n2. Zwei", "Anlagen:", "Anlagen:\n",
            "- Anlage: [Plan](p.pdf) Seite 2", "Text\n\n\n", "\tEinzug", "Ende mit Leerzeichen  ",
        ];
        let sets: [Vec<Att>; 4] = [vec![], vec![a.clone()], vec![a.clone(), b.clone()], vec![b.clone(), a.clone()]];
        for body in bodies {
            for s in &sets {
                assert_eq!(split(&join(body, s)), (body.to_string(), s.clone()), "body {:?} atts {}", body, s.len());
            }
        }
    }

    #[test]
    fn anlagen_ueberall_im_text_erkennen() {
        let a = att("Netzplan", "04_Assets_Screenshots/netz.png");
        let b = att("Protokoll", "03_Betrieb_Notizen/protokoll.pdf");
        // ein Geraet mit 2.0.3 hat unter den Anlagen weitergeschrieben
        let t = format!("Text\n\n{}\n{}\nNeuer Satz.", a.line(), b.line());
        assert_eq!(split(&t), ("Text\n\nNeuer Satz.".to_string(), vec![a.clone(), b.clone()]));
        // zwischen zwei Leerzeilen: eine faellt mit weg
        let t = format!("Text\n\n{}\n\nMehr", a.line());
        assert_eq!(split(&t).0, "Text\n\nMehr");
        // ganz oben
        let t = format!("{}\n\nText", a.line());
        assert_eq!(split(&t), ("Text".to_string(), vec![a.clone()]));
        // Rueckfall ueber den Klartext (parse_text) liest keine Leerzeilen
        let t = format!("Text\nZweite Zeile\n{}\n{}", a.line(), b.line());
        assert_eq!(split(&t), ("Text\nZweite Zeile".to_string(), vec![a.clone(), b.clone()]));
        // zwei Gruppen (zwei Fassungen aneinandergehaengt): dieselbe Anlage, anders geschrieben, zaehlt einmal
        let t = format!(
            "A\n\n{}\n\nB\n\n- anlage: [Netzplan](<../../04_Assets_Screenshots/./netz.png>)\n* Anlage: [P](../../03_Betrieb_Notizen/./protokoll.pdf)\n",
            a.line()
        );
        let (body, atts) = split(&t);
        assert_eq!(body, "A\n\nB");
        assert_eq!(atts, vec![a.clone(), parse_line("* Anlage: [P](../../03_Betrieb_Notizen/./protokoll.pdf)").unwrap()]);
        // dieselbe Datei als Weblink ist etwas anderes
        let w = parse_line("- Anlage: [Netz](https://example.org/04_Assets_Screenshots/netz.png)").unwrap();
        assert_eq!(union(vec![a.clone()], vec![w.clone(), a.clone()]), vec![a.clone(), w]);
    }

    #[test]
    fn verschiedene_ziele_bleiben_getrennt() {
        // andere Stelle derselben PDF: zwei Anlagen, beide ueberleben das Tippen im Text
        let t = "Text\n\n- Anlage: [Seite 1](../../03_Betrieb_Notizen/plan.pdf#page=1)\n- Anlage: [Seite 2](../../03_Betrieb_Notizen/plan.pdf#page=2)";
        assert_eq!(atts(t).len(), 2);
        let n = set_body(t, "Text neu");
        assert_eq!(n, t.replacen("Text", "Text neu", 1));
        // Gross-/Kleinschreibung: auf GitHub zwei Dateien
        let up = att("Foto", "04_Assets_Screenshots/Foto.JPG");
        let low = att("Foto", "04_Assets_Screenshots/foto.jpg");
        let t = add(&add("Text", vec![up.clone()]), vec![low.clone()]);
        assert_eq!(atts(&t), vec![up.clone(), low.clone()]);
        assert_eq!(atts(&set_body(&t, "Neu")), vec![up, low]);
        // dieselbe Datei mit anderem Titel geht nicht verloren
        let a = att("Netzplan", "04_Assets_Screenshots/netz.png");
        let b = att("Netzplan alt", "04_Assets_Screenshots/netz.png");
        assert_eq!(atts(&join("x", &[a.clone(), b.clone()])), vec![a.clone(), b.clone()]);
        assert_eq!(atts(&merge_text(&join("x", &[a.clone()]), &join("x", &[b.clone()]))), vec![a.clone(), b]);
        // fuer „angehängt“ und Warnungen zaehlt die Datei, egal wie geschrieben
        assert!(has(t.as_str(), "04_Assets_Screenshots/foto.jpg", WEEK));
        assert!(has("- Anlage: [S](../../03_Betrieb_Notizen/plan.pdf#page=2)", "03_Betrieb_Notizen/plan.pdf", WEEK));
    }

    #[test]
    fn geschuetztes_leerzeichen_im_namen() {
        let p = "03_Betrieb_Notizen/Mein\u{a0}Plan.pdf";
        let a = att("Plan", p);
        assert_eq!(a.line(), "- Anlage: [Plan](../../03_Betrieb_Notizen/Mein%C2%A0Plan.pdf)");
        let back = parse_line(&a.line()).unwrap();
        assert_eq!(back.path(WEEK).as_deref(), Some(p));
        assert!(has(&a.line(), p, WEEK));
        // von Hand (oder auf GitHub) ohne Kodierung geschrieben
        let raw = parse_line("- Anlage: [Plan](../../03_Betrieb_Notizen/Mein\u{a0}Plan.pdf)").unwrap();
        assert_eq!(raw.path(WEEK).as_deref(), Some(p));
        assert!(has("- Anlage: [Plan](../../03_Betrieb_Notizen/Mein\u{a0}Plan.pdf)", p, WEEK));
        // ein normales Leerzeichen beendet das Ziel weiter (dahinter darf ein Titel stehen)
        assert_eq!(parse_line("- Anlage: [P](../../x/a.pdf \"Titel\")").unwrap().dest(), "../../x/a.pdf");
    }

    #[test]
    fn nur_webadressen_sind_links_zum_oeffnen() {
        for l in [
            "- Anlage: [P](search-ms:query=x)",
            "- Anlage: [P](javascript:alert(1))",
            "- Anlage: [P](file:///C:/Windows/x.exe)",
            "- Anlage: [P](data:text/html,x)",
            "- Anlage: [P](//evil.example/x)",
            "- Anlage: [P](ms-word:ofe|u|https://x/y.docx)",
            "- Anlage: [P](C:/Temp/x.pdf)",
        ] {
            let a = parse_line(l).unwrap();
            assert!(a.is_link() && !a.is_web(), "{}", l);
            assert_eq!((a.path(WEEK), a.kind_label().as_str()), (None, "Link"), "{}", l);
        }
        for l in ["- Anlage: [P](https://example.org/x)", "- Anlage: [P](HTTP://example.org)", "- Anlage: [P](mailto:a@example.org)"] {
            let a = parse_line(l).unwrap();
            assert!(a.is_link() && a.is_web(), "{}", l);
        }
        assert!(!att("P", "03_Betrieb_Notizen/a:b.pdf").is_link(), "Doppelpunkt im Dateinamen hinter einem Ordner");
    }

    #[test]
    fn hinzufuegen_entfernen_ersetzen() {
        let a = att("Netzplan", "04_Assets_Screenshots/netz.png");
        let b = att("Protokoll", "03_Betrieb_Notizen/protokoll.pdf");
        let c = att("Foto", "04_Assets_Screenshots/foto.jpg");
        let t = add("Ausgangslage", vec![a.clone()]);
        assert_eq!(t, format!("Ausgangslage\n\n{}", a.line()));
        // doppelt: nichts passiert
        assert_eq!(add(&t, vec![a.clone()]), t);
        let t = add(&t, vec![b.clone(), c.clone()]);
        assert_eq!(atts(&t), vec![a.clone(), b.clone(), c.clone()]);
        // entfernen und an derselben Stelle zuruecklegen
        let (t2, gone) = remove_at(&t, 1).unwrap();
        assert_eq!((atts(&t2), &gone), (vec![a.clone(), c.clone()], &b));
        assert_eq!(insert_at(&t2, 1, gone.clone()), t);
        assert_eq!(insert_at(&t, 1, gone), t, "schon wieder da: nicht doppelt");
        assert_eq!(remove_at(&t, 3), None);
        // letzte Anlage weg: nur der Text bleibt
        assert_eq!(remove_at(&add("Text", vec![a.clone()]), 0).unwrap().0, "Text");
        // ersetzen behaelt die Stelle
        let d = att("Neu", "04_Assets_Screenshots/neu.png");
        assert_eq!(atts(&replace_at(&t, 0, d.clone())), vec![d, b.clone(), c.clone()]);
        // Text aendern, Anlagen bleiben
        assert_eq!(set_body(&t, "Neu geschrieben\n"), join("Neu geschrieben\n", &[a, b, c]));
    }

    #[test]
    fn langer_titel_endet_an_einer_wortgrenze() {
        let long = "Übergabeprotokoll Störung Gerät Nr 7 – Prüfung für Frau Müller nach der Mittagspause mit Ergänzungen aus dem Ticketsystem äöüß";
        assert!(long.chars().count() > 120);
        let t = clean_title(long);
        assert_eq!(t, "Übergabeprotokoll Störung Gerät Nr 7 – Prüfung für Frau Müller nach der Mittagspause mit Ergänzungen aus dem…");
        assert!(t.chars().count() <= 120);
        // der Text vor „…“ ist ein Anfang des Titels, dahinter kam ein Leerzeichen
        let head = t.trim_end_matches('…');
        assert!(long.starts_with(head) && long[head.len()..].starts_with(' '));
        // auch beim Hochladen vom PC (Titel aus dem Dateinamen)
        let (_, _, title) = upload_target(&format!("{}.pdf", long), "application/pdf", d("2026-12-11"), "", false);
        assert_eq!(title, t);
        // kein Satzzeichen oder Strich vor „…“
        let dash = format!("{} – {}", "a".repeat(112), "Zusatz am Ende des Titels");
        assert_eq!(clean_title(&dash), format!("{}…", "a".repeat(112)));
        // ein einziges langes Wort: hart gekuerzt, 119 Zeichen und „…“
        let word = "x".repeat(200);
        assert_eq!(clean_title(&word), format!("{}…", "x".repeat(119)));
        // genau 120 Zeichen und kuerzer: unveraendert
        let exact = format!("{} {}", "a".repeat(60), "b".repeat(59));
        assert_eq!(clean_title(&exact), exact);
        assert_eq!(clean_title("  Netzplan \n Raum 2.14 "), "Netzplan Raum 2.14");
    }

    #[test]
    fn langer_titel_mehrfach_angehaengt_behaelt_die_zahl() {
        // dieselbe Datei dreimal vom PC angehaengt: 2. und 3. Kopie bleiben unterscheidbar
        let day = d("2026-12-11");
        let cut = format!("{}xxxxxxx Ende Zusatzwort", "Netzwerkdoku ".repeat(8));
        let fits = format!("{} {}", "Netzwerkdoku ".repeat(8).trim_end(), "a".repeat(13));
        assert!(cut.chars().count() > 120 && fits.chars().count() == 117);
        for stem in [cut, fits] {
            let mut text = "Text".to_string();
            let mut titles = vec![];
            for i in 1..=3 {
                let (folder, name, title) = upload_target(&format!("{}.pdf", stem), "application/pdf", day, &text, false);
                let path = format!("{}/{}", folder, name.replace(".pdf", &format!("-{}.pdf", i)));
                text = add(&text, vec![Att::new(&title, &path, WEEK)]);
                // Att::new kuerzt nicht noch einmal
                assert_eq!(atts(&text)[i - 1].title(), title);
                titles.push(title);
            }
            assert!(titles[0].chars().count() >= 117, "{}", titles[0]);
            for (i, t) in titles.iter().enumerate() {
                assert!(t.chars().count() <= 120, "{} ({} Zeichen)", t, t.chars().count());
                assert!(!t.contains("……"), "{}", t);
                if i > 0 {
                    assert!(t.ends_with(&format!(" ({})", i + 1)), "{}", t);
                    assert!(t.starts_with("Netzwerkdoku Netzwerkdoku"), "{}", t);
                }
            }
            assert!(titles[1] != titles[2] && titles[0] != titles[1]);
        }
    }

    #[test]
    fn getippte_anlage_kommt_hinten_an() {
        let a = att("Netzplan", "04_Assets_Screenshots/netz.png");
        let b = att("Protokoll", "03_Betrieb_Notizen/protokoll.pdf");
        let neu = parse_line("- Anlage: [Datenblatt](https://example.org/d.pdf)").unwrap();
        let t = add("Ausgangslage", vec![a.clone(), b.clone()]);
        // im Textfeld steht nur der Fliesstext; darunter wird die neue Zeile getippt
        let field = format!("{}\n{}", body(&t), neu.line());
        let n = set_body(&t, &field);
        assert_eq!(atts(&n), vec![a.clone(), b.clone(), neu.clone()]);
        assert_eq!(body(&n), "Ausgangslage", "die Zeile verschwindet aus dem Feld");
        assert_eq!(n, add(&t, vec![neu.clone()]), "wie „Aus Notizen“ oder „Vom PC“");
        // mitten im Text getippt, auch hinten; eine schon vorhandene zaehlt nicht doppelt
        let field = format!("Ausgangslage\n{}\n{}\nWeiter im Text.", a.line(), neu.line());
        let n = set_body(&t, &field);
        assert_eq!(split(&n), ("Ausgangslage\nWeiter im Text.".to_string(), vec![a.clone(), b.clone(), neu.clone()]));
        // ohne getippte Anlage wie bisher
        assert_eq!(set_body(&t, "Neu"), join("Neu", &[a.clone(), b.clone()]));
        // Rundlauf: das Feld zeigt danach genau den Fliesstext, den split liest
        for f in ["", "x\n", "Text\n\n", "\n- Anlage: [D](https://example.org/d.pdf)\n"] {
            let n = set_body(&t, f);
            assert_eq!(split(&join(&body(&n), &atts(&n))), (body(&n), atts(&n)), "{:?}", f);
            assert_eq!(body(&n), split(f).0, "{:?}", f);
        }
    }

    #[test]
    fn zusammenfuehren_zweier_fassungen() {
        let a = att("Netzplan", "04_Assets_Screenshots/netz.png");
        let b = att("Protokoll", "03_Betrieb_Notizen/protokoll.pdf");
        let c = att("Foto", "04_Assets_Screenshots/foto.jpg");
        // jedes Geraet hat eine andere Anlage angehaengt
        let mine = join("Ausgangslage", &[a.clone(), b.clone()]);
        let theirs = join("Ausgangslage", &[a.clone(), c.clone()]);
        assert_eq!(merge_text(&mine, &theirs), join("Ausgangslage", &[a.clone(), b.clone(), c.clone()]));
        // das andere Geraet (2.0.3) hat unter den Anlagen weitergeschrieben: Satz und Anlage bleiben
        let theirs = format!("{}\nNeuer Satz.", join("Ausgangslage", &[a.clone()]));
        assert_eq!(merge_text(&mine, &theirs), join("Ausgangslage\n\nNeuer Satz.", &[a.clone(), b.clone()]));
        // verschiedene Texte: beide, Anlagen einmal
        let m = merge_text(&join("Eins", &[a.clone()]), &join("Zwei", &[a.clone()]));
        assert_eq!(m, join("Eins\n\nZwei", &[a.clone()]));
        // eine Seite leer
        assert_eq!(merge_text("", &mine), mine);
        assert_eq!(merge_text(&mine, "  "), mine);
        assert_eq!(merge_text(&a.line(), "Nur Text"), join("Nur Text", &[a.clone()]));
        // ohne Anlagen wie bisher
        assert_eq!(merge_text("Zeile eins\n\nZeile zwei", "Zeile eins\nZeile zwei"), "Zeile eins\n\nZeile zwei");
    }

    #[test]
    fn schon_angehaengt() {
        let foto = item("04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg");
        let odd = item("03_Betrieb_Notizen/2026-12-11_0930_Lötstelle (rechts).md");
        let t = add("Ausgangslage", vec![att_for(&foto, WEEK, "")]);
        assert!(has(&t, &foto.path, WEEK));
        assert!(!has(&t, &odd.path, WEEK));
        // von Hand geschrieben: spitze Klammern, andere Gross-/Kleinschreibung, mit Titel
        assert!(has("Siehe [Bild](<../../03_Betrieb_Notizen/2026-12-11_0930_Lötstelle (rechts).md>)", &odd.path, WEEK));
        assert!(has("[x](../../04_ASSETS_Screenshots/IMG_2026-12-11_094213_a3f1.jpg \"Foto\")", &foto.path, WEEK));
        // anderer Ordner zaehlt nicht
        assert!(!has("[x](../04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg)", &foto.path, WEEK));
        assert!(has("- Anlage: [x](../../04_Assets_Screenshots/Datei_(1).png)", "04_Assets_Screenshots/Datei_(1).png", WEEK));
    }

    #[test]
    fn namen_fuer_dateien_aus_den_notizen() {
        let foto = item("04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg");
        let foto2 = item("04_Assets_Screenshots/img_2026-12-11_103847_4d9f.jpg");
        let foto3 = item("04_Assets_Screenshots/img_2026-12-11_111500_77ab.jpg");
        assert_eq!(name_for(&foto, ""), "Foto vom 11.12.2026");
        let t = add("Thema", vec![att_for(&foto, WEEK, "Thema")]);
        assert_eq!(name_for(&foto2, &t), "Foto 2 vom 11.12.2026");
        let t = add(&t, vec![att_for(&foto2, WEEK, &t)]);
        assert_eq!(name_for(&foto3, &t), "Foto 3 vom 11.12.2026");
        // andere Art oder anderer Tag: eigene Zaehlung
        assert_eq!(name_for(&item("05_Transfer_Inbox/voice_2026-12-11_101502_4f2a.md"), &t), "Sprachnotiz vom 11.12.2026");
        assert_eq!(name_for(&item("04_Assets_Screenshots/img_2026-12-10_101502_4f2a.jpg"), &t), "Foto vom 10.12.2026");
        // eigene Titel bleiben, auch mit Klammern
        assert_eq!(name_for(&item("02_Berufsschule/Netzplan.svg"), ""), "Netzplan");
        assert_eq!(name_for(&item("03_Betrieb_Notizen/2026-12-11_0930_Lötstelle [neu].md"), ""), "Lötstelle [neu]");
        assert_eq!(name_for(&item("04_Assets_Screenshots/2026-12-11_Foto.jpg"), ""), "Foto vom 11.12.2026");
    }

    #[test]
    fn ablage_vom_pc() {
        let day = d("2026-12-10");
        assert_eq!(
            upload_target("Netzplan Raum 2.14.PNG", "image/png", day, "", false),
            (ASSETS, "2026-12-10_netzplan-raum-2-14.png".to_string(), "Netzplan Raum 2.14".to_string())
        );
        assert_eq!(
            upload_target("Übergabe_Protokoll.pdf", "application/pdf", day, "", false),
            (DOCS, "2026-12-10_uebergabe-protokoll.pdf".to_string(), "Übergabe Protokoll".to_string())
        );
        // Endung nach dem Typ, wenn der Name keine hat; Bild am Typ erkannt
        assert_eq!(upload_target("foto", "image/jpeg", day, "", false).1, "2026-12-10_foto.jpg");
        assert_eq!(upload_target("kapitel 2.1", "application/pdf", day, "", false).1, "2026-12-10_kapitel-2-1.pdf");
        // eingefuegtes Bildschirmfoto: gezaehlter Titel
        let (f, n, t) = upload_target("image.png", "image/png", day, "", true);
        assert_eq!((f, n.as_str(), t.as_str()), (ASSETS, "2026-12-10_screenshot.png", "Screenshot vom 10.12.2026"));
        let text = add("", vec![att(&t, "04_Assets_Screenshots/2026-12-10_screenshot.png")]);
        assert_eq!(upload_target("image.png", "image/png", day, &text, true).2, "Screenshot 2 vom 10.12.2026");
        // aus dem Datei-Dialog ohne eigenen Namen (Kamerafoto am iPhone): Foto bzw. Bild
        let (f, n, t) = upload_target("image.jpg", "image/jpeg", day, "", false);
        assert_eq!((f, n.as_str(), t.as_str()), (ASSETS, "2026-12-10_foto.jpg", "Foto vom 10.12.2026"));
        assert_eq!(upload_target("image.png", "image/png", day, "", false).2, "Bild vom 10.12.2026");
        assert_eq!(upload_target("Bild", "image/jpeg", day, "", false).2, "Foto vom 10.12.2026");
        // gleicher Dateiname noch einmal: Titel gezaehlt
        let text = add("", vec![att("Netzplan Raum 2.14", "04_Assets_Screenshots/2026-12-10_netzplan-raum-2-14.png")]);
        assert_eq!(upload_target("Netzplan Raum 2.14.png", "image/png", day, &text, false).2, "Netzplan Raum 2.14 (2)");
        let text = add(&text, vec![att("Netzplan Raum 2.14 (2)", "04_Assets_Screenshots/2026-12-10_netzplan-raum-2-14-2.png")]);
        assert_eq!(upload_target("Netzplan Raum 2.14.png", "image/png", day, &text, true).2, "Netzplan Raum 2.14 (3)");
        // andere Dateien ohne Bild-Endung nach 03_Betrieb_Notizen
        assert_eq!(upload_target("Messwerte.xlsx", "", day, "", false).0, DOCS);
        assert_eq!(upload_target("plan.svg", "", day, "", false).0, ASSETS);
    }

    #[test]
    fn ausdruck_und_kopie() {
        let a = att("Netzplan Raum 2.14", "04_Assets_Screenshots/netz.png");
        let b = att("Übergabeprotokoll", "03_Betrieb_Notizen/protokoll.pdf");
        let c = att("Mitschrift", "03_Betrieb_Notizen/mitschrift.md");
        let w = parse_line("- Anlage: [Doku](https://example.org/)").unwrap();
        assert_eq!(
            print_list(&[a.clone(), b.clone(), c.clone(), w.clone()]),
            "Anlagen: 1 Netzplan Raum 2.14 (Bild) · 2 Übergabeprotokoll (PDF, liegt digital vor) · 3 Mitschrift (Notiz, liegt digital vor) · 4 Doku (Link)"
        );
        assert_eq!(plain_list(&[a, b]), "Anlagen: Netzplan Raum 2.14 (Bild), Übergabeprotokoll (PDF)");
        assert_eq!(print_list(&[]), "");
        assert_eq!(att("Werte", "x/werte.xlsx").kind_label(), "XLSX");
        assert_eq!(att("Ohne", "x/ohne").kind_label(), "Datei");
    }

    #[test]
    fn freie_anlage_zeilen_im_ausdruck_lesbar() {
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
        assert_eq!(print_text(r"- Anlage 2: [Plan \[neu\]](../../x/p.pdf) S. 3"), "- Anlage 2: Plan [neu] (p.pdf) S. 3");
        assert_eq!(pct_decode("%C3%BCber%2"), "über%2");
        assert_eq!(print_text("- Anlage: [Doku](https://example.org/x.pdf) S. 3"), "- Anlage: Doku S. 3");
        assert_eq!(print_text("- Anlage: [](https://example.org/)"), "- Anlage: https://example.org/");
        let other = "Anlagenbau: siehe [Plan](../../x/Plan%20A.pdf) im Ordner";
        assert_eq!(print_text(other), other);
        assert_eq!(print_text("Anlage des Netzes: [Plan](../../x/p.pdf)"), "Anlage des Netzes: [Plan](../../x/p.pdf)");
        assert!(is_attachment_line("**Anlagen:**"));
        assert!(is_attachment_line("* Anlage 1: [a](b)"));
        assert!(!is_attachment_line("Anlagenbau war spannend."));
    }

    #[test]
    fn umbenennen_passt_das_thema_an() {
        let a = att("Netzplan", "04_Assets_Screenshots/netz plan.png");
        let t = join("Siehe auch [den Plan](../../04_Assets_Screenshots/netz%20plan.png).", &[a.clone()]);
        let n = rewrite(&t, WEEK, "04_Assets_Screenshots/netz plan.png", "03_Betrieb_Notizen/Netzplan neu.png").unwrap();
        assert_eq!(
            n,
            "Siehe auch [den Plan](../../03_Betrieb_Notizen/Netzplan%20neu.png).\n\n- Anlage: [Netzplan](../../03_Betrieb_Notizen/Netzplan%20neu.png)"
        );
        assert_eq!(atts(&n)[0].path(WEEK).as_deref(), Some("03_Betrieb_Notizen/Netzplan neu.png"));
        assert_eq!(atts(&n)[0].title(), "Netzplan");
        // nichts verweist darauf
        assert_eq!(rewrite(&t, WEEK, "04_Assets_Screenshots/anders.png", "x/y.png"), None);
        // maskierte Klammern im Titel und spitze Klammern im Ziel bleiben lesbar
        let t = "Text\n\n- Anlage: [Plan \\[neu\\]](<../../03_Betrieb_Notizen/Mein Plan.pdf>)";
        let n = rewrite(t, WEEK, "03_Betrieb_Notizen/Mein Plan.pdf", "03_Betrieb_Notizen/2026-12-11_plan.pdf").unwrap();
        let a = &atts(&n)[0];
        assert_eq!((a.title().as_str(), a.path(WEEK).as_deref()), ("Plan [neu]", Some("03_Betrieb_Notizen/2026-12-11_plan.pdf")));
        assert_eq!(body(&n), "Text");
    }

    #[test]
    fn umbenennen_gibt_automatischen_titeln_den_neuen_namen() {
        let old = "03_Betrieb_Notizen/note_2026-12-10_135210_a3f1.md";
        let new = "03_Betrieb_Notizen/2026-12-10_135210_Durchgang J2 gemessen.md";
        let auto = att_for(&item(old), WEEK, "");
        assert_eq!(auto.title(), "Notiz vom 10.12.2026");
        let own = att("Messprotokoll", old);
        let t = join("Text", &[auto.clone()]);
        let n = rewrite(&t, WEEK, old, new).unwrap();
        let a = &atts(&n)[0];
        assert_eq!((a.title().as_str(), a.path(WEEK).as_deref()), ("Durchgang J2 gemessen", Some(new)));
        // eigener Titel bleibt; gezaehlte automatische Titel folgen auch
        let n = rewrite(&join("Text", &[own.clone()]), WEEK, old, new).unwrap();
        assert_eq!(atts(&n)[0].title(), "Messprotokoll");
        let t = join("Text", &[att("Screenshot 2 vom 10.12.2026", old)]);
        assert_eq!(atts(&rewrite(&t, WEEK, old, new).unwrap())[0].title(), "Durchgang J2 gemessen");
        // neuer Name ohne eigenen Text (nur verschoben): Titel bleibt
        let moved = "05_Transfer_Inbox/note_2026-12-10_135210_a3f1.md";
        assert_eq!(atts(&rewrite(&t, WEEK, old, moved).unwrap())[0].title(), "Screenshot 2 vom 10.12.2026");
        assert!(!is_given_title("Foto vom Serverraum") && !is_given_title("Netzplan vom 10.12.2026") && is_given_title("Anlage vom 01.02.2027"));
    }

    #[test]
    fn aufraeumen_ohne_verlust() {
        let a = att("Netzplan", "04_Assets_Screenshots/netz.png");
        let b = att("Protokoll", "03_Betrieb_Notizen/protokoll.pdf");
        // 2.0.4 hat unter die Anlagen geschrieben, eine Zeile steht doppelt
        let t = format!("Text\n\n{}\n{}\n{}\nNachtrag vom Laptop", a.line(), b.line(), a.line());
        let n = tidy(&t);
        assert_eq!(n, join("Text\n\nNachtrag vom Laptop", &[a.clone(), b.clone()]));
        assert_eq!(split(&n), split(&t));
        assert_eq!(tidy(&n), n);
        for t in ["", "Nur Text\n", "Text\n\n- Anlage: kaputt"] {
            assert_eq!(tidy(t), t);
        }
    }

    #[test]
    fn umbenennung_gilt_auch_fuer_den_stand_vom_anderen_geraet() {
        // offline gespeicherte Woche hat den neuen Link, auf GitHub steht noch der alte
        let old = "04_Assets_Screenshots/2026-12-10_plan.png";
        let new = "04_Assets_Screenshots/2026-12-10_Netzplan Raum 2.png";
        let mine = join("Text", &[att("Netzplan", new)]);
        let theirs = format!("{}\nNachtrag", join("Text", &[att("Netzplan", old)]));
        assert_eq!(atts(&merge_text(&mine, &theirs)).len(), 2, "ohne Umbenennung: alter Link kaeme zurueck");
        let renames = vec![(old.to_string(), new.to_string())];
        let merged = merge_text(&mine, &rewrite_all(&theirs, WEEK, &renames));
        assert_eq!(atts(&merged), vec![att("Netzplan", new)]);
        assert!(body(&merged).contains("Nachtrag"));
    }

    #[test]
    fn umbenennung_trifft_keine_neue_datei_unter_dem_alten_namen() {
        // PC benennt das Foto um, das iPhone laedt am selben Tag noch eins hoch und bekommt den
        // frei gewordenen Namen wieder. Danach schreibt der PC mit veralteter sha (Konflikt).
        let day = d("2026-12-11");
        for (file, mime, pasted, newname, title_new) in [
            ("image.jpg", "image/jpeg", false, "2026-12-11_Patchfeld.jpg", "Patchfeld"),
            ("image.png", "image/png", true, "2026-12-11_Netzplan.png", "Netzplan"),
        ] {
            let (folder, name, title) = upload_target(file, mime, day, "Text", pasted);
            let old = format!("{}/{}", folder, name);
            let new = format!("{}/{}", folder, newname);
            let renamed = rewrite(&join("Text", &[att(&title, &old)]), WEEK, &old, &new).unwrap();
            assert_eq!(atts(&renamed), vec![att(title_new, &new)]);
            let (f2, n2, t2) = upload_target(file, mime, day, &renamed, pasted);
            assert_eq!(format!("{}/{}", f2, n2), old, "der Standardname wird wieder vergeben");
            let theirs = add(&renamed, vec![att(&t2, &old)]);
            let mine = set_body(&renamed, "Text\nNoch ein Satz vom PC");
            let renames = vec![(old.clone(), new.clone())];
            // die Datei unter dem alten Namen gibt es wieder: beide Anlagen kommen an
            let again = |p: &str| Some(p == old);
            let merged = merge_text(&mine, &rewrite_renamed(&theirs, WEEK, &renames, again));
            assert_eq!(atts(&merged), vec![att(title_new, &new), att(&t2, &old)]);
            assert!(body(&merged).contains("Noch ein Satz vom PC"));
            // ganze Woche wie in flush: lesen, zusammenfuehren, schreiben, wieder lesen
            let targets = [8.0; 5];
            let start = d("2026-09-01");
            let meta = crate::week::Meta { name: "Test", profession: "FISI", company: "Firma", start };
            let week = |t: &str| {
                let mut w = crate::week::Week::empty(2026, 50, &targets);
                w.topic_title = "Netzwerk".into();
                w.topic_text = t.to_string();
                w
            };
            let mut remote = crate::week::parse_markdown(&crate::week::to_markdown(&week(&theirs), &meta), 2026, 50, &targets);
            remote.topic_text = rewrite_renamed(&remote.topic_text, WEEK, &renames, again);
            let written = crate::week::to_markdown(&crate::week::merge(&week(&mine), &remote), &meta);
            assert!(written.contains(&name) && written.contains(newname), "{}", written);
            // eigener Titel zeigt weiter auf die neue Datei, nicht auf die umbenannte
            let theirs = add(&renamed, vec![att("Serverschrank Raum 2", &old)]);
            let merged = merge_text(&renamed, &rewrite_renamed(&theirs, WEEK, &renames, again));
            assert_eq!(atts(&merged), vec![att(title_new, &new), att("Serverschrank Raum 2", &old)]);
            // alter Name frei (Stand von vor dem Umbenennen): der alte Link wird wie bisher umgestellt
            let stale = format!("{}\nNachtrag", join("Text", &[att(&title, &old)]));
            let merged = merge_text(&renamed, &rewrite_renamed(&stale, WEEK, &renames, |_| Some(false)));
            assert_eq!(atts(&merged), vec![att(title_new, &new)]);
            // Dateiliste nicht abrufbar: nichts umstellen, die neue Datei unter dem alten Namen
            // behaelt ihren Link (ein alter Link zeigte als „Fehlt“ statt still zu verschwinden)
            let theirs = add(&renamed, vec![att(&t2, &old)]);
            let merged = merge_text(&mine, &rewrite_renamed(&theirs, WEEK, &renames, |_| None));
            assert_eq!(atts(&merged), vec![att(title_new, &new), att(&t2, &old)]);
            let merged = merge_text(&renamed, &rewrite_renamed(&stale, WEEK, &renames, |_| None));
            assert_eq!(atts(&merged), vec![att(title_new, &new), att(&title, &old)]);
        }
        // nur die Schreibweise geaendert (foto.jpg → Foto.jpg): Laut Liste gibt es nur die neue
        // Datei, „foto.jpg“ genau so geschrieben nicht mehr. Der alte Link wird umgestellt, sonst
        // stuenden zwei Kacheln derselben Datei da und auf GitHub ein toter Link.
        for (old, new) in [
            ("04_Assets_Screenshots/2026-12-11_foto.jpg", "04_Assets_Screenshots/2026-12-11_Foto.jpg"),
            ("03_Betrieb_Notizen/2026-12-11_netzplan.md", "03_Betrieb_Notizen/2026-12-11_Netzplan.md"),
        ] {
            let stale = format!("{}\nNachtrag", join("Text", &[att("Foto vom 11.12.2026", old)]));
            let renamed = rewrite(&join("Text", &[att("Foto vom 11.12.2026", old)]), WEEK, old, new).unwrap();
            let renames = vec![(old.to_string(), new.to_string())];
            let files = [new];
            let exact = |p: &str| Some(files.contains(&p));
            let merged = merge_text(&renamed, &rewrite_renamed(&stale, WEEK, &renames, exact));
            assert_eq!(atts(&merged), atts(&renamed), "{}", merged);
            assert!(body(&merged).contains("Nachtrag"));
            // klein verglichen fand sich die umbenannte Datei selbst, der alte Link blieb stehen
            let lower = |p: &str| Some(files.iter().any(|f| f.to_lowercase() == p.to_lowercase()));
            assert_eq!(atts(&merge_text(&renamed, &rewrite_renamed(&stale, WEEK, &renames, lower))).len(), 2);
        }
    }

    #[test]
    fn anderes_geraet_mit_altem_stand_speichert_nach_umbenennen() {
        // A benennt die Notiz um. B (offline oder nur nicht neu geladen) kennt den alten Namen,
        // hat keine Umbenennung in seiner Sitzung und speichert danach mit Konflikt.
        let old = "03_Betrieb_Notizen/note_2026-12-10_135210_a0c6.md";
        let new = "03_Betrieb_Notizen/2026-12-10_135210_Messprotokoll J2.md";
        let foto = "04_Assets_Screenshots/2026-12-11_foto.jpg";
        let base = join("Text", &[att_for(&item(old), WEEK, "")]);
        let theirs = rewrite(&base, WEEK, old, new).unwrap();
        let renamed = atts(&theirs)[0].clone();
        assert_eq!(renamed.title(), "Messprotokoll J2");
        let web = Att { label: "Doku".into(), target: "https://example.org/doku".into() };
        let mine = add(&set_body(&base, "Text\nOffline-Nachtrag von B"), vec![att("Foto", foto), web.clone()]);
        let merged = merge_text(&mine, &theirs);
        assert_eq!(atts(&merged).len(), 4, "ohne Aufraeumen kaeme der alte Link zurueck");
        assert_eq!(only_mine(&merged, &theirs, WEEK), vec![old.to_string(), foto.to_string()]);
        // frische Liste: die umbenannte Datei und B's Foto gibt es, den alten Namen nicht
        let exists = |p: &str| p == new || p == foto;
        let out = drop_dead(&merged, &theirs, WEEK, exists);
        assert_eq!(atts(&out), vec![att("Foto", foto), web, renamed.clone()]);
        assert!(body(&out).contains("Offline-Nachtrag von B"));
        assert_eq!(drop_dead(&out, &theirs, WEEK, exists), out, "nichts mehr zu tun");
        // ein toter Link, den auch das andere Geraet hat, bleibt (sichtbar als „Fehlt“)
        let both = add(&theirs, vec![att("Plan", "04_Assets_Screenshots/weg.png")]);
        let m = merge_text(&add(&mine, vec![att("Plan", "04_Assets_Screenshots/weg.png")]), &both);
        assert!(atts(&drop_dead(&m, &both, WEEK, exists)).iter().any(|a| a.title() == "Plan"));
        // ganze Woche wie in flush: zusammenfuehren, aufraeumen, schreiben, wieder lesen
        let targets = [8.0; 5];
        let meta = crate::week::Meta { name: "Test", profession: "FISI", company: "Firma", start: d("2026-09-01") };
        let week = |t: &str| {
            let mut w = crate::week::Week::empty(2026, 50, &targets);
            w.topic_title = "Messung".into();
            w.topic_text = t.to_string();
            w
        };
        let remote = crate::week::parse_markdown(&crate::week::to_markdown(&week(&theirs), &meta), 2026, 50, &targets);
        let mut w = crate::week::merge(&week(&mine), &remote);
        w.topic_text = drop_dead(&w.topic_text, &remote.topic_text, WEEK, exists);
        let written = crate::week::to_markdown(&w, &meta);
        assert!(!written.contains("a0c6") && written.contains("Messprotokoll%20J2") && written.contains("Offline-Nachtrag"), "{}", written);
        // waehrend des Speicherns weitergetippt: der tote Link kommt auch so nicht zurueck
        let typing = week(&set_body(&mine, "Text\nOffline-Nachtrag von B, ergaenzt"));
        let local = crate::week::add_new_entries(&typing, &week(&mine), &w);
        assert_eq!(atts(&local.topic_text), atts(&w.topic_text));
        assert!(body(&local.topic_text).contains("ergaenzt"));
        // wie in Ctx::drop_dead: dead bestimmt den alten Namen, die eigenen neuen Anlagen bleiben
        assert_eq!(dead(&merged, &theirs, WEEK, exists, exists), vec![old.to_string()]);
    }

    #[test]
    fn anderes_geraet_mit_altem_stand_nach_umbenennen_nur_in_der_schreibweise() {
        // A benennt nur in der Schreibweise um (foto.jpg → Foto.jpg). B kennt die Umbenennung
        // nicht, ergaenzt den Text und speichert danach mit Konflikt. Laut frischer Liste gibt es
        // nur noch „Foto.jpg“.
        for (old, new) in [
            ("04_Assets_Screenshots/2026-12-11_foto.jpg", "04_Assets_Screenshots/2026-12-11_Foto.jpg"),
            ("03_Betrieb_Notizen/2026-12-11_netzplan.md", "03_Betrieb_Notizen/2026-12-11_Netzplan.md"),
        ] {
            let base = join("Text", &[att("Foto vom 11.12.2026", old)]);
            let theirs = rewrite(&base, WEEK, old, new).unwrap();
            let mine = set_body(&base, "Text\nNachtrag von B");
            let merged = merge_text(&mine, &theirs);
            assert_eq!(atts(&merged).len(), 2, "Gross-/Kleinschreibung zaehlt: zwei Anlagen");
            let files = [new];
            let exact = |p: &str| files.contains(&p);
            let any_case = |p: &str| files.iter().any(|f| f.to_lowercase() == p.to_lowercase());
            let gone = dead(&merged, &theirs, WEEK, exact, any_case);
            assert_eq!(gone, vec![old.to_string()]);
            let out = drop_dead(&merged, &theirs, WEEK, |p| !gone.iter().any(|g| g == p));
            assert_eq!(atts(&out), atts(&theirs), "{}", out);
            assert!(body(&out).contains("Nachtrag von B"));
            // klein verglichen fand sich die umbenannte Datei selbst: zwei Kacheln, ein toter Link
            assert_eq!(atts(&drop_dead(&merged, &theirs, WEEK, any_case)).len(), 2);
            // gibt es beide Schreibweisen als eigene Dateien, bleiben beide Links
            let both = [old, new];
            assert!(dead(&merged, &theirs, WEEK, |p| both.contains(&p), |_| true).is_empty());
        }
        // von Hand in anderer Schreibweise verlinkt, das andere Geraet verlinkt die Datei nicht:
        // Der Link bleibt, das Cockpit findet die Datei
        let file = "04_Assets_Screenshots/2026-12-11_foto.jpg";
        let theirs = join("Text", &[att("Plan", "04_Assets_Screenshots/plan.png")]);
        let mine = add(&set_body(&theirs, "Text\nNachtrag"), vec![att("Foto", "04_Assets_Screenshots/2026-12-11_FOTO.jpg")]);
        let merged = merge_text(&mine, &theirs);
        let files = [file, "04_Assets_Screenshots/plan.png"];
        let exact = |p: &str| files.contains(&p);
        let any_case = |p: &str| files.iter().any(|f| f.to_lowercase() == p.to_lowercase());
        assert!(dead(&merged, &theirs, WEEK, exact, any_case).is_empty());
        // ganz weg (auch in keiner anderen Schreibweise): faellt wie bisher weg
        assert_eq!(dead(&merged, &theirs, WEEK, exact, |_| false), vec!["04_Assets_Screenshots/2026-12-11_FOTO.jpg".to_string()]);
    }
}
