//! Berichtsheft-Woche: Modell, ISO-Kalenderwochen, Markdown schreiben und lesen.
//!
//! Dateiformat (kompatibel zu Version 1): `01_Berichtsheft/Ausbildungsjahr_N/KWnn_JJJJ.md`
//! mit Frontmatter, lesbarem Markdown und am Ende einem verlustfreien Zustand
//! als Base64-JSON. v2 schreibt `COCKPIT_V2_B64`, liest aber auch den
//! `COCKPIT_RAW_STATE_B64` aus v1 und - als Rueckfall - den reinen Text.

use crate::util::{b64_decode_str, b64_encode, de_date, de_short, fmt_h_dot, hash_str, iso_date, parse_iso_date};
use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const BERICHTSHEFT_ROOT: &str = "01_Berichtsheft";
pub const DAY_KEYS: [&str; 5] = ["mo", "di", "mi", "do", "fr"];
pub const DAY_NAMES: [&str; 5] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DayKind {
    #[default]
    Betrieb,
    Schule,
    Urlaub,
    Feiertag,
    Krank,
}

impl DayKind {
    pub const ALL: [DayKind; 5] = [DayKind::Betrieb, DayKind::Schule, DayKind::Urlaub, DayKind::Feiertag, DayKind::Krank];
    pub fn label(self) -> &'static str {
        match self {
            DayKind::Betrieb => "Betrieb",
            DayKind::Schule => "Schule",
            DayKind::Urlaub => "Urlaub",
            DayKind::Feiertag => "Feiertag",
            DayKind::Krank => "Krank",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            DayKind::Betrieb => "betrieb",
            DayKind::Schule => "schule",
            DayKind::Urlaub => "urlaub",
            DayKind::Feiertag => "feiertag",
            DayKind::Krank => "krank",
        }
    }
    /// Abwesenheit: Tag zaehlt als erfuellt, Eintraege sind optional.
    pub fn is_absence(self) -> bool {
        matches!(self, DayKind::Urlaub | DayKind::Feiertag | DayKind::Krank)
    }
    pub fn from_str(s: &str) -> Option<DayKind> {
        let s = s.to_lowercase();
        if s.contains("schule") {
            Some(DayKind::Schule)
        } else if s.contains("urlaub") {
            Some(DayKind::Urlaub)
        } else if s.contains("feiertag") {
            Some(DayKind::Feiertag)
        } else if s.contains("krank") {
            Some(DayKind::Krank)
        } else if s.contains("betrieb") {
            Some(DayKind::Betrieb)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Entry {
    pub id: String,
    pub text: String,
    pub hours: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Day {
    #[serde(default)]
    pub kind: DayKind,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub target: f64,
    /// Tagesnotiz aus v1 - bleibt erhalten, wird mitgeschrieben.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl Day {
    pub fn total(&self) -> f64 {
        if self.kind.is_absence() && self.entries.is_empty() {
            self.target
        } else {
            self.entries.iter().map(|e| e.hours).sum()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Entwurf,
    Fertig,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Week {
    pub year: i32,
    pub kw: u32,
    pub days: Vec<Day>,
    #[serde(default)]
    pub topic_title: String,
    #[serde(default)]
    pub topic_text: String,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub updated: String,
}

impl Week {
    pub fn empty(year: i32, kw: u32, targets: &[f64; 5]) -> Week {
        Week {
            year,
            kw,
            days: (0..5).map(|i| Day { target: targets[i], ..Default::default() }).collect(),
            topic_title: String::new(),
            topic_text: String::new(),
            status: Status::Entwurf,
            updated: String::new(),
        }
    }
    pub fn key(&self) -> String {
        week_key(self.year, self.kw)
    }
    pub fn total(&self) -> f64 {
        self.days.iter().map(|d| d.total()).sum()
    }
    pub fn target(&self) -> f64 {
        self.days.iter().map(|d| d.target).sum()
    }
    pub fn is_blank(&self) -> bool {
        self.days.iter().all(|d| d.entries.is_empty() && d.kind == DayKind::Betrieb && d.note.trim().is_empty())
            && self.topic_title.trim().is_empty()
            && self.topic_text.trim().is_empty()
    }
    pub fn entry_count(&self) -> usize {
        self.days.iter().map(|d| d.entries.len()).sum()
    }
    fn normalize(&mut self) {
        while self.days.len() < 5 {
            self.days.push(Day::default());
        }
        self.days.truncate(5);
        for d in &mut self.days {
            for e in &mut d.entries {
                if !e.hours.is_finite() || e.hours < 0.0 {
                    e.hours = 0.0;
                }
                if e.hours > 24.0 {
                    e.hours = 24.0;
                }
            }
            if !d.target.is_finite() || d.target < 0.0 || d.target > 24.0 {
                d.target = 8.0;
            }
        }
    }
}

pub fn week_key(year: i32, kw: u32) -> String {
    format!("{}_{:02}", year, kw)
}

// ---------------------------------------------------------------------------
// Kalenderwochen
// ---------------------------------------------------------------------------

pub fn monday_of(year: i32, kw: u32) -> NaiveDate {
    NaiveDate::from_isoywd_opt(year, kw, Weekday::Mon)
        .or_else(|| NaiveDate::from_isoywd_opt(year, 1, Weekday::Mon))
        .unwrap_or_default()
}

pub fn iso_week_of(d: NaiveDate) -> (i32, u32) {
    let w = d.iso_week();
    (w.year(), w.week())
}

pub fn weeks_in_year(year: i32) -> u32 {
    NaiveDate::from_ymd_opt(year, 12, 28).map(|d| d.iso_week().week()).unwrap_or(52)
}

pub fn next_week(year: i32, kw: u32) -> (i32, u32) {
    iso_week_of(monday_of(year, kw) + Duration::days(7))
}

pub fn prev_week(year: i32, kw: u32) -> (i32, u32) {
    iso_week_of(monday_of(year, kw) - Duration::days(7))
}

pub fn day_date(year: i32, kw: u32, idx: usize) -> NaiveDate {
    monday_of(year, kw) + Duration::days(idx as i64)
}

pub fn range_label(year: i32, kw: u32) -> String {
    let mon = monday_of(year, kw);
    let fri = mon + Duration::days(4);
    format!("{} – {}", de_short(mon), de_date(fri))
}

pub const MONTHS: [&str; 12] =
    ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
pub const MONTHS_SHORT: [&str; 12] = ["Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez"];

/// Zeitraum zum Lesen: „7.–11. Dezember 2026“, „30. November – 4. Dezember 2026“,
/// „29. Dezember 2025 – 2. Januar 2026“
pub fn range_long(year: i32, kw: u32) -> String {
    let mon = monday_of(year, kw);
    let fri = mon + Duration::days(4);
    let m = |d: NaiveDate| MONTHS[d.month0() as usize];
    if mon.year() != fri.year() {
        format!("{}. {} {} – {}. {} {}", mon.day(), m(mon), mon.year(), fri.day(), m(fri), fri.year())
    } else if mon.month() != fri.month() {
        format!("{}. {} – {}. {} {}", mon.day(), m(mon), fri.day(), m(fri), fri.year())
    } else {
        format!("{}.–{}. {} {}", mon.day(), fri.day(), m(fri), fri.year())
    }
}

/// Zeitraum kurz (Handy): „7.–11.12.2026“, „30.11.–4.12.2026“, „29.12.2025–2.1.2026“
pub fn range_compact(year: i32, kw: u32) -> String {
    let mon = monday_of(year, kw);
    let fri = mon + Duration::days(4);
    if mon.year() != fri.year() {
        format!("{}.{}.{}–{}.{}.{}", mon.day(), mon.month(), mon.year(), fri.day(), fri.month(), fri.year())
    } else if mon.month() != fri.month() {
        format!("{}.{}.–{}.{}.{}", mon.day(), mon.month(), fri.day(), fri.month(), fri.year())
    } else {
        format!("{}.–{}.{}.{}", mon.day(), fri.day(), fri.month(), fri.year())
    }
}

// ---------------------------------------------------------------------------
// Woche abschliessen: was noch offen ist
// ---------------------------------------------------------------------------

pub const DAY_SHORT: [&str; 5] = ["Mo", "Di", "Mi", "Do", "Fr"];

/// Ein Tag hat sein Soll: Abwesenheit (Urlaub, Feiertag, Krank) zaehlt immer als erfuellt.
pub fn day_met(d: &Day) -> bool {
    d.kind.is_absence() || d.total() + 0.001 >= d.target
}

/// Etwas, das vor dem Abschliessen noch fehlt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Open {
    /// Am Tag fehlen noch Stunden bis zum Soll
    Day { idx: usize, missing: f64 },
    /// Thema der Woche: Titel und/oder Text leer
    Topic { title: bool, text: bool },
}

impl Open {
    /// „Donnerstag – 1 h fehlt“, „Freitag – 6 h fehlen“, „Thema der Woche – Text fehlt“
    pub fn label(&self) -> String {
        match self {
            Open::Day { idx, missing } => {
                let h = crate::util::fmt_h(*missing);
                format!("{} – {} h {}", DAY_NAMES[*idx], h, if h == "1" { "fehlt" } else { "fehlen" })
            }
            Open::Topic { title: true, text: true } => "Thema der Woche fehlt".into(),
            Open::Topic { title: true, .. } => "Thema der Woche – Titel fehlt".into(),
            Open::Topic { .. } => "Thema der Woche – Text fehlt".into(),
        }
    }
}

/// Pruefliste vor „Woche abschliessen“.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Review {
    pub open: Vec<Open>,
    /// Nichts eingetragen (0 h, keine Abwesenheit): nur nach ausdruecklicher Bestaetigung abschliessen
    pub empty: bool,
}

impl Review {
    /// Nichts offen: die Woche kann ohne Rueckfrage abgeschlossen werden
    pub fn clear(&self) -> bool {
        self.open.is_empty() && !self.empty
    }
}

pub fn review(w: &Week) -> Review {
    let mut open = vec![];
    for (i, d) in w.days.iter().enumerate().take(5) {
        if !day_met(d) {
            open.push(Open::Day { idx: i, missing: ((d.target - d.total()) * 100.0).round() / 100.0 });
        }
    }
    // nur Anlagen sind noch kein Bericht (auch keine frei geschriebenen Anlage-Zeilen)
    let body_empty = crate::attach::body(&w.topic_text).lines().all(|l| l.trim().is_empty() || crate::attach::is_attachment_line(l));
    let (title, text) = (w.topic_title.trim().is_empty(), body_empty);
    // eine ganze Woche Urlaub, Feiertag oder Krank braucht kein Thema
    let all_absent = w.days.iter().take(5).all(|d| d.kind.is_absence());
    if (title || text) && !all_absent {
        open.push(Open::Topic { title, text });
    }
    let empty = w.total() < 0.005 && !w.days.iter().any(|d| d.kind.is_absence());
    Review { open, empty }
}

// ---------------------------------------------------------------------------
// Eintraege verschieben, loeschen, zuruecklegen (fuer „Rueckgaengig“)
// ---------------------------------------------------------------------------

/// Eintrag entfernen (jeden mit dieser id). Gibt Tag, Stelle und Eintrag fuer „Rueckgaengig“ zurueck.
pub fn remove_entry(w: &mut Week, id: &str) -> Option<(usize, usize, Entry)> {
    let mut found = None;
    for (d, day) in w.days.iter_mut().enumerate() {
        while let Some(p) = day.entries.iter().position(|e| e.id == id) {
            let e = day.entries.remove(p);
            if found.is_none() {
                found = Some((d, p, e));
            }
        }
    }
    found
}

/// Eintrag an seine alte Stelle zuruecklegen (gleiche id). Steht die id schon in der Woche: nichts.
pub fn restore_entry(w: &mut Week, day: usize, pos: usize, e: Entry) -> bool {
    if day >= w.days.len() || w.days.iter().any(|d| d.entries.iter().any(|x| x.id == e.id)) {
        return false;
    }
    let list = &mut w.days[day].entries;
    list.insert(pos.min(list.len()), e);
    true
}

/// Eintrag ans Ende eines anderen Tages verschieben. Danach gibt es genau einen Eintrag mit
/// dieser id. Gleicher Tag: bleibt, wo er ist (false).
pub fn move_entry(w: &mut Week, id: &str, to: usize) -> bool {
    if to >= w.days.len() {
        return false;
    }
    match remove_entry(w, id) {
        Some((d, p, e)) if d == to => {
            restore_entry(w, d, p, e);
            false
        }
        Some((_, _, e)) => {
            w.days[to].entries.push(e);
            true
        }
        None => false,
    }
}

/// Bearbeitung eines Eintrags uebernehmen: nur die Felder, die sich gegenueber dem Stand beim
/// Oeffnen der Karte (`orig_text`, `orig_hours`) geaendert haben. Hat ein anderes Geraet
/// inzwischen das andere Feld geaendert (Woche neu geladen, Karte noch offen), bleibt dessen
/// Wert. `hours`: None = nicht lesbar, die Stunden bleiben.
pub fn edit_entry(e: &mut Entry, orig_text: &str, orig_hours: f64, text: String, hours: Option<f64>) {
    if text != orig_text {
        e.text = text;
    }
    if let Some(h) = hours.filter(|h| hours_changed(*h, orig_hours)) {
        e.hours = h;
    }
}

/// Stunden im Feld gelten erst als geaendert, wenn sie anders angezeigt werden: „1:20“ steht
/// als 1,3333 h im Eintrag, das Feld zeigt „1,33“ und liest 1,33 zurueck.
pub fn hours_changed(h: f64, orig: f64) -> bool {
    crate::util::fmt_h(h) != crate::util::fmt_h(orig)
}

/// Eintrag am Tag um eine Stelle nach oben (-1) oder unten (+1)
pub fn shift_entry(w: &mut Week, day: usize, id: &str, delta: i32) -> bool {
    let Some(list) = w.days.get_mut(day).map(|d| &mut d.entries) else { return false };
    let Some(p) = list.iter().position(|e| e.id == id) else { return false };
    let q = p as i64 + delta as i64;
    if q < 0 || q >= list.len() as i64 {
        return false;
    }
    list.swap(p, q as usize);
    true
}

/// Tage, an denen noch Stunden fehlen: „Do, Fr“ (leer: alle erfuellt)
pub fn open_days(w: &Week) -> String {
    w.days.iter().enumerate().take(5).filter(|(_, d)| !day_met(d)).map(|(i, _)| DAY_SHORT[i]).collect::<Vec<_>>().join(", ")
}

/// Ausbildungsjahr (1, 2, 3 ...) einer Woche. Die Woche, in die der
/// Jahrestag des Beginns faellt, gehoert schon zum neuen Jahr (wie v1).
/// 0 = vor Ausbildungsbeginn.
pub fn training_year(start: NaiveDate, year: i32, kw: u32) -> u32 {
    let mon = monday_of(year, kw);
    let monday_of_date = |d: NaiveDate| d - Duration::days(d.weekday().num_days_from_monday() as i64);
    if mon < monday_of_date(start) {
        return 0;
    }
    let mut n = 1;
    loop {
        let ann = NaiveDate::from_ymd_opt(start.year() + n as i32, start.month(), start.day().min(28))
            .unwrap_or(start);
        if mon >= monday_of_date(ann) {
            n += 1;
            if n > 10 {
                return n;
            }
        } else {
            return n;
        }
    }
}

/// Laufende Nummer der Woche seit Ausbildungsbeginn (1 = erste Woche).
pub fn training_week_number(start: NaiveDate, year: i32, kw: u32) -> i64 {
    let s = start - Duration::days(start.weekday().num_days_from_monday() as i64);
    (monday_of(year, kw) - s).num_days() / 7 + 1
}

pub fn week_path(start: NaiveDate, year: i32, kw: u32) -> String {
    let n = training_year(start, year, kw).max(1);
    format!("{}/Ausbildungsjahr_{}/KW{:02}_{}.md", BERICHTSHEFT_ROOT, n, kw, year)
}

/// Erkennt Wochendateien: `.../KW43_2026.md` oder `Ausbildungsjahr_1/KW43.md`.
pub fn parse_week_path(path: &str, start: NaiveDate) -> Option<(i32, u32)> {
    if !path.starts_with(&format!("{}/", BERICHTSHEFT_ROOT)) || !path.ends_with(".md") {
        return None;
    }
    let name = path.rsplit('/').next()?;
    let stem = name.strip_suffix(".md")?;
    let rest = stem.strip_prefix("KW").or_else(|| stem.strip_prefix("kw"))?;
    let (kw_s, year_s) = match rest.split_once('_') {
        Some((a, b)) => (a, Some(b)),
        None => (rest, None),
    };
    let kw: u32 = kw_s.parse().ok()?;
    if !(1..=53).contains(&kw) {
        return None;
    }
    let year: i32 = match year_s {
        Some(y) => y.parse().ok()?,
        None => {
            // Ordner Ausbildungsjahr_N + KW -> Kalenderjahr
            let folder = path.split('/').rev().nth(1)?;
            let n: i32 = folder.strip_prefix("Ausbildungsjahr_")?.parse().ok()?;
            let (sy, skw) = iso_week_of(start);
            let y = sy + n - 1;
            if kw < skw {
                y + 1
            } else {
                y
            }
        }
    };
    if !(2000..=2100).contains(&year) || kw > weeks_in_year(year) {
        return None;
    }
    Some((year, kw))
}

// ---------------------------------------------------------------------------
// Markdown schreiben
// ---------------------------------------------------------------------------

pub struct Meta<'a> {
    pub name: &'a str,
    pub profession: &'a str,
    pub company: &'a str,
    pub start: NaiveDate,
}

fn yaml_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// Eintragstext beim Speichern: Eintraege sind einzeilig (Markdown, Druck, Kopie
/// fuer e-bizA), eingefuegte Zeilenumbrueche werden zu Leerzeichen.
pub fn single_line(s: &str) -> String {
    s.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Eine Zeile Markdown-sicher machen (kein Zeilenumbruch, keine Ueberschrift).
fn md_inline(s: &str) -> String {
    s.replace(['\r', '\n'], " ").trim().to_string()
}

pub fn fingerprint(body: &str) -> String {
    // exakt wie mdBodyFingerprint() aus v1
    let norm = body.replace("\r\n", "\n");
    let mut out = String::new();
    let mut replaced = false;
    for (i, line) in norm.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if !replaced && line.starts_with("updated: ") {
            replaced = true;
            continue;
        }
        out.push_str(line);
    }
    hash_str(out.trim_end())
}

pub fn to_markdown(w: &Week, meta: &Meta) -> String {
    let ty = training_year(meta.start, w.year, w.kw).max(1);
    let mon = monday_of(w.year, w.kw);
    let fri = mon + Duration::days(4);
    let status_txt = match w.status {
        Status::Fertig => "fertig",
        Status::Entwurf => "entwurf",
    };
    let mut md = String::new();
    md.push_str("---\n");
    md.push_str(&format!("title: {}\n", yaml_str(&format!("Ausbildungsnachweis KW {} ({})", w.kw, w.year))));
    md.push_str(&format!("kw: {}\nyear: {}\n", w.kw, w.year));
    md.push_str(&format!("startDate: {}\nendDate: {}\n", yaml_str(&de_short(mon)), yaml_str(&de_date(fri))));
    md.push_str(&format!("totalHours: {}\ntargetHours: {}\n", fmt_h_dot(w.total()), fmt_h_dot(w.target())));
    if !meta.name.trim().is_empty() {
        md.push_str(&format!("name: {}\n", yaml_str(meta.name)));
    }
    md.push_str(&format!("profession: {}\ncompany: {}\n", yaml_str(meta.profession), yaml_str(meta.company)));
    md.push_str(&format!("trainingYear: {}\nstatus: {}\n", ty, status_txt));
    md.push_str(&format!("updated: {}\n", if w.updated.is_empty() { "-" } else { &w.updated }));
    md.push_str("tags:\n  - berichtsheft\n");
    md.push_str(&format!("  - ausbildung/jahr-{}\n  - kw{}\n", ty, w.kw));
    md.push_str("---\n\n");
    md.push_str(&format!("# Ausbildungsnachweis KW {} ({})\n\n", w.kw, w.year));
    md.push_str(&format!(
        "**Zeitraum:** {} • **Ausbildungsjahr:** {} • **Stunden:** {} h von {} h • **Status:** {}\n\n---\n\n",
        range_label(w.year, w.kw),
        ty,
        fmt_h_dot(w.total()),
        fmt_h_dot(w.target()),
        if w.status == Status::Fertig { "Fertig ✓" } else { "Entwurf" }
    ));
    for (i, d) in w.days.iter().enumerate() {
        let extra = if d.kind != DayKind::Betrieb { format!(" [{}]", d.kind.label()) } else { String::new() };
        md.push_str(&format!(
            "## {} – {} ({} h / Soll: {} h){}\n",
            DAY_NAMES[i],
            de_short(day_date(w.year, w.kw, i)),
            fmt_h_dot(d.total()),
            fmt_h_dot(d.target),
            extra
        ));
        if d.entries.is_empty() {
            if d.kind.is_absence() {
                md.push_str(&format!("* {}\n", d.kind.label()));
            } else {
                md.push_str("* –\n");
            }
        }
        for e in &d.entries {
            let label = if d.kind == DayKind::Schule { "Schule" } else { d.kind.label() };
            md.push_str(&format!("* **{}h** [{}]: {}\n", fmt_h_dot(e.hours), label, md_inline(&e.text)));
        }
        if !d.note.trim().is_empty() {
            md.push_str(&format!("\n> [!note] Notiz ({})\n", DAY_NAMES[i]));
            for l in d.note.lines().filter(|l| !l.trim().is_empty()) {
                md.push_str(&format!("> * {}\n", l.trim()));
            }
        }
        md.push('\n');
    }
    md.push_str("---\n\n## Wöchentlicher Arbeitsvorgang\n");
    md.push_str(&format!(
        "**Thema:** {}\n\n",
        if w.topic_title.trim().is_empty() { "Keine Angabe".to_string() } else { md_inline(&w.topic_title) }
    ));
    if w.topic_text.trim().is_empty() {
        md.push_str("*Keine Notizen erfasst.*\n\n");
    } else {
        for l in w.topic_text.trim().lines() {
            // Zeilen, die Markdown-Struktur ausloesen wuerden, entschaerfen
            let t = l.trim_end();
            if t.starts_with('#') || t.starts_with("---") || t.starts_with("<!--") {
                md.push('\\');
            }
            md.push_str(t);
            md.push('\n');
        }
        md.push('\n');
    }
    let body_hash = fingerprint(&md);
    let mut state = serde_json::to_value(w).unwrap_or(Value::Null);
    if let Value::Object(ref mut m) = state {
        m.insert("bodyHash".into(), Value::String(body_hash));
        m.insert("format".into(), Value::String("cockpit-v2".into()));
    }
    md.push_str(&format!("<!-- COCKPIT_V2_B64: {} -->\n", b64_encode(state.to_string().as_bytes())));
    md
}

/// Kopiervorlage fuer Online-Berichtshefte (z. B. e-bizA): ein Tag.
pub fn day_plain(w: &Week, i: usize) -> String {
    let d = &w.days[i];
    if d.entries.is_empty() && d.kind.is_absence() {
        return d.kind.label().to_string();
    }
    d.entries
        .iter()
        .map(|e| format!("- {} ({} h)", e.text.trim(), crate::util::fmt_h(e.hours)))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn week_plain(w: &Week) -> String {
    let mut s = format!("Ausbildungsnachweis KW {} ({}) – {}\n\n", w.kw, w.year, range_label(w.year, w.kw));
    for i in 0..5 {
        let d = &w.days[i];
        s.push_str(&format!(
            "{} {} ({}){}:\n{}\n\n",
            DAY_NAMES[i],
            de_short(day_date(w.year, w.kw, i)),
            crate::util::fmt_h(d.total()) + " h",
            if d.kind != DayKind::Betrieb { format!(" – {}", d.kind.label()) } else { String::new() },
            day_plain(w, i)
        ));
    }
    if !w.topic_title.trim().is_empty() || !w.topic_text.trim().is_empty() {
        // Anlagen lesbar wie im Ausdruck, ohne Markdown-Link und relativen Pfad
        let (body, atts) = crate::attach::split(&w.topic_text);
        s.push_str(&format!("Thema der Woche: {}\n", w.topic_title.trim()));
        let body = crate::attach::print_text(body.trim());
        if !body.is_empty() {
            s.push_str(&format!("{}\n", body));
        }
        if !atts.is_empty() {
            s.push_str(&format!("{}\n", crate::attach::plain_list(&atts)));
        }
    }
    s
}

// ---------------------------------------------------------------------------
// Markdown lesen
// ---------------------------------------------------------------------------

fn find_marker<'a>(md: &'a str, marker: &str) -> Option<(usize, &'a str)> {
    // <!-- MARKER: base64 -->
    let idx = md.find(&format!("<!-- {}:", marker)).or_else(|| md.find(&format!("<!--{}:", marker)))?;
    let after = &md[idx..];
    let colon = after.find(':')?;
    let end = after.find("-->")?;
    if end <= colon {
        return None;
    }
    Some((idx, after[colon + 1..end].trim()))
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.replace(',', ".").trim().parse().ok(),
        _ => None,
    }
}

fn id_of(v: &Value, fallback: &mut u64) -> String {
    match v {
        Value::Number(n) => n.to_string(),
        Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => {
            *fallback += 1;
            format!("imp{}", fallback)
        }
    }
}

/// Zustand im Format von Version 1 (Planer-Woche) in eine v2-Woche wandeln.
/// Wird fuer RAW_STATE in Dateien, fuer .draft_active.json und fuer den
/// alten Browser-Speicher benutzt.
pub fn from_v1_value(v: &Value, year: i32, kw: u32, targets: &[f64; 5]) -> Week {
    let mut w = Week::empty(year, kw, targets);
    let mut counter = 0u64;
    for (i, dk) in DAY_KEYS.iter().enumerate() {
        let day = &mut w.days[i];
        if let Some(t) = v.get("dayTargets").and_then(|o| o.get(dk)).and_then(num) {
            if t > 0.0 && t <= 24.0 {
                day.target = t;
            }
        }
        if let Some(p) = v.get("dayPresets").and_then(|o| o.get(dk)).and_then(|x| x.as_str()) {
            if let Some(k) = DayKind::from_str(p) {
                day.kind = k;
            }
        }
        if let Some(n) = v.get("notes").and_then(|o| o.get(dk)).and_then(|x| x.as_str()) {
            day.note = n.to_string();
        }
        let mut school = 0;
        if let Some(arr) = v.get("days").and_then(|o| o.get(dk)).and_then(|x| x.as_array()) {
            for t in arr {
                let text = t.get("text").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
                let is_preset = t.get("isPreset").and_then(|x| x.as_bool()).unwrap_or(false);
                let ty = t.get("type").and_then(|x| x.as_str()).unwrap_or("betrieb");
                if ty == "schule" {
                    school += 1;
                }
                if text.is_empty() {
                    continue;
                }
                // Platzhalter-Eintraege von Abwesenheits-Presets nicht als Taetigkeit uebernehmen
                if is_preset && day.kind.is_absence() {
                    continue;
                }
                let hours = t.get("hours").and_then(num).unwrap_or(1.0);
                day.entries.push(Entry { id: id_of(t.get("id").unwrap_or(&Value::Null), &mut counter), text, hours });
            }
        }
        if day.kind == DayKind::Betrieb && school > 0 && school == day.entries.len() {
            day.kind = DayKind::Schule;
        }
    }
    if let Some(av) = v.get("av") {
        w.topic_title = av.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string();
        w.topic_text = av.get("notes").and_then(|x| x.as_str()).unwrap_or("").to_string();
    }
    if v.get("archived").and_then(|x| x.as_bool()).unwrap_or(false) {
        // v1 "archiviert" heisst: Woche abgelegt, aber nicht unbedingt fertig.
        w.status = Status::Entwurf;
    }
    w.normalize();
    w
}

/// Liest eine Wochendatei (v2, v1 oder fremdes Markdown).
pub fn parse_markdown(md: &str, year: i32, kw: u32, targets: &[f64; 5]) -> Week {
    // 1. v2-Zustand
    if let Some((idx, b64)) = find_marker(md, "COCKPIT_V2_B64") {
        if let Some(json) = b64_decode_str(b64) {
            if let Ok(v) = serde_json::from_str::<Value>(&json) {
                let untouched = v.get("bodyHash").and_then(|h| h.as_str()) == Some(fingerprint(&md[..idx]).as_str());
                if untouched {
                    if let Ok(mut w) = serde_json::from_value::<Week>(v) {
                        w.year = year;
                        w.kw = kw;
                        w.normalize();
                        return w;
                    }
                }
            }
        }
        return parse_text(&md[..idx], year, kw, targets);
    }
    // 2. v1-Zustand
    if let Some((idx, b64)) = find_marker(md, "COCKPIT_RAW_STATE_B64") {
        if let Some(json) = b64_decode_str(b64) {
            if let Ok(v) = serde_json::from_str::<Value>(&json) {
                let untouched = v.get("bodyHash").and_then(|h| h.as_str()) == Some(fingerprint(&md[..idx]).as_str());
                if untouched && v.get("days").map(|d| d.is_object()).unwrap_or(false) {
                    let mut w = from_v1_value(&v, year, kw, targets);
                    w.status = status_from_frontmatter(md).unwrap_or(Status::Entwurf);
                    return w;
                }
            }
        }
        return parse_text(&md[..idx], year, kw, targets);
    }
    // 3. Klartext-JSON aus ganz alten v1-Dateien
    if let Some(idx) = md.find("<!-- COCKPIT_RAW_STATE:") {
        let body = &md[idx + "<!-- COCKPIT_RAW_STATE:".len()..];
        if let Some(end) = body.rfind("-->") {
            if let Ok(v) = serde_json::from_str::<Value>(body[..end].trim()) {
                if v.get("days").map(|d| d.is_object()).unwrap_or(false) {
                    return from_v1_value(&v, year, kw, targets);
                }
            }
        }
        return parse_text(&md[..idx], year, kw, targets);
    }
    parse_text(md, year, kw, targets)
}

fn status_from_frontmatter(md: &str) -> Option<Status> {
    let fm = md.strip_prefix("---")?;
    let end = fm.find("\n---")?;
    for line in fm[..end].lines() {
        if let Some(v) = line.strip_prefix("status:") {
            return Some(if v.trim().trim_matches('"') == "fertig" { Status::Fertig } else { Status::Entwurf });
        }
    }
    None
}

/// Rueckfall: liest das sichtbare Markdown (verlustbehaftet).
pub fn parse_text(md: &str, year: i32, kw: u32, targets: &[f64; 5]) -> Week {
    let mut w = Week::empty(year, kw, targets);
    w.status = status_from_frontmatter(md).unwrap_or(Status::Entwurf);
    let mut cur: Option<usize> = None;
    let mut in_note = false;
    let mut in_topic = false;
    let mut counter = 0u64;
    let mut topic_lines: Vec<String> = Vec::new();
    for raw in md.lines() {
        let line = raw.trim_end();
        if let Some(h) = line.strip_prefix("## ") {
            in_note = false;
            in_topic = false;
            cur = None;
            if let Some(i) = DAY_NAMES.iter().position(|n| h.contains(n)) {
                cur = Some(i);
                if let (Some(a), Some(b)) = (h.rfind('['), h.rfind(']')) {
                    if a < b {
                        if let Some(k) = DayKind::from_str(&h[a + 1..b]) {
                            w.days[i].kind = k;
                        }
                    }
                }
                if let Some(p) = h.find("Soll:") {
                    let rest: String = h[p + 5..].chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',' || *c == ' ').collect();
                    if let Some(t) = crate::util::parse_hours(&rest) {
                        if t > 0.0 {
                            w.days[i].target = t;
                        }
                    }
                }
            } else if h.contains("Arbeitsvorgang") || h.contains("Thema der Woche") {
                in_topic = true;
            }
            continue;
        }
        if in_topic {
            if let Some(t) = line.strip_prefix("**Thema:**") {
                let t = t.trim();
                if t != "Keine Angabe" {
                    w.topic_title = t.to_string();
                }
                continue;
            }
            if line.starts_with("---") {
                in_topic = false;
                continue;
            }
            // genau den einen Backslash entfernen, den to_markdown davorsetzt
            let mut t = line.trim();
            if let Some(r) = t.strip_prefix('\\') {
                if r.starts_with('#') || r.starts_with("---") || r.starts_with("<!--") {
                    t = r;
                }
            }
            if !t.is_empty() && t != "*Keine Notizen erfasst.*" {
                topic_lines.push(t.to_string());
            }
            continue;
        }
        let Some(i) = cur else { continue };
        if line.starts_with("> [!note]") {
            in_note = true;
            continue;
        }
        if in_note {
            if let Some(n) = line.strip_prefix('>') {
                let n = n.trim().trim_start_matches("* ").trim();
                if !n.is_empty() {
                    let d = &mut w.days[i];
                    if !d.note.is_empty() {
                        d.note.push('\n');
                    }
                    d.note.push_str(n);
                }
                continue;
            }
            in_note = false;
        }
        // * **1.25h** [Betrieb]: Text   oder   * **1.25h**: Text
        if let Some(rest) = line.trim_start().strip_prefix("* **") {
            if let Some(hend) = rest.find("h**") {
                let hours = crate::util::parse_hours(&rest[..hend]).unwrap_or(1.0);
                let mut after = rest[hend + 3..].trim_start();
                if after.starts_with('[') {
                    if let Some(close) = after.find(']') {
                        after = &after[close + 1..];
                    }
                }
                let text = after.trim_start_matches(':').trim();
                if !text.is_empty() {
                    // ID aus dem Inhalt: bleibt gleich, egal wo andere Zeilen eingefuegt werden
                    let base = format!("txt{}", crate::util::hash_str(&format!("{}_{}|{}|{}", year, kw, i, norm_text(text))));
                    let mut id = base.clone();
                    while w.days.iter().any(|d| d.entries.iter().any(|e| e.id == id)) {
                        counter += 1;
                        id = format!("{}_{}", base, counter);
                    }
                    w.days[i].entries.push(Entry { id, text: text.to_string(), hours });
                }
            }
        }
    }
    w.topic_text = topic_lines.join("\n");
    w.normalize();
    w
}

/// Zwei Fassungen derselben Woche zusammenfuehren (Geraetekonflikt).
/// Eintraege werden ueber die ID vereinigt, bei gleicher ID gewinnt `mine`.
/// Nichts geht verloren; geloeschte Eintraege koennen dabei zurueckkommen.
/// Vergleichsform fuer Texte: ohne Gross/Klein und Leerraum-Unterschiede.
fn norm_text(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

pub fn merge(mine: &Week, theirs: &Week) -> Week {
    let mut out = mine.clone();
    for (i, d) in theirs.days.iter().enumerate() {
        if i >= out.days.len() {
            break;
        }
        // Tagesart (Schule, Urlaub, ...) vom anderen Stand uebernehmen, wenn hier
        // nichts am Tag gemacht wurde oder der andere Stand neuer ist
        let untouched = out.days[i].kind == DayKind::Betrieb && out.days[i].entries.is_empty() && out.days[i].note.trim().is_empty();
        if d.kind != DayKind::Betrieb && d.kind != out.days[i].kind && (untouched || theirs.updated > mine.updated) {
            out.days[i].kind = d.kind;
            out.days[i].target = d.target;
        }
        for e in &d.entries {
            // gleiche ID irgendwo ODER gleicher Text am selben Tag = schon vorhanden
            // (aus dem Klartext gelesene Eintraege haben keine stabilen IDs)
            let t = norm_text(&e.text);
            let exists = out.days.iter().any(|od| od.entries.iter().any(|oe| oe.id == e.id))
                || out.days[i].entries.iter().any(|oe| norm_text(&oe.text) == t);
            if !exists {
                out.days[i].entries.push(e.clone());
            }
        }
        if out.days[i].note.trim().is_empty() {
            out.days[i].note = d.note.clone();
        }
    }
    if out.topic_title.trim().is_empty() {
        out.topic_title = theirs.topic_title.clone();
    }
    // Fliesstext und Anlagen getrennt: Anlagen werden vereinigt, auch wenn ein aelteres Geraet
    // unter ihnen weitergeschrieben hat
    out.topic_text = crate::attach::merge_text(&out.topic_text, &theirs.topic_text);
    if theirs.status == Status::Fertig {
        out.status = Status::Fertig;
    }
    out
}

/// „Rückgängig“ nach einem Import: der Stand davor, wenn die Woche seitdem nicht weiter geaendert
/// wurde (der Zeitstempel zaehlt nicht). None: inzwischen bearbeitet oder von einem anderen Geraet
/// zusammengefuehrt, dann ginge beim Zuruecksetzen etwas verloren.
pub fn undo_import(current: &Week, applied: &Week, before: &Week) -> Option<Week> {
    let mut c = current.clone();
    c.updated = applied.updated.clone();
    (c == *applied).then(|| before.clone())
}

/// Waehrend des Speicherns weiter bearbeitet: nur Eintraege aus `written`, die im
/// gespeicherten Ausgangsstand `base` noch nicht waren (vom anderen Geraet), zu `mine`
/// hinzufuegen. Was in `mine` inzwischen geloescht wurde, bleibt geloescht.
pub fn add_new_entries(mine: &Week, base: &Week, written: &Week) -> Week {
    let mut out = mine.clone();
    for (i, d) in written.days.iter().enumerate() {
        if i >= out.days.len() || i >= base.days.len() {
            break;
        }
        for e in &d.entries {
            let t = norm_text(&e.text);
            let in_base = base.days.iter().any(|bd| bd.entries.iter().any(|be| be.id == e.id))
                || base.days[i].entries.iter().any(|be| norm_text(&be.text) == t);
            let in_mine = out.days.iter().any(|od| od.entries.iter().any(|oe| oe.id == e.id))
                || out.days[i].entries.iter().any(|oe| norm_text(&oe.text) == t);
            if !in_base && !in_mine {
                out.days[i].entries.push(e.clone());
            }
        }
    }
    // Anlagen, die das andere Geraet angehaengt hat (eigene Entfernungen bleiben)
    let new = crate::attach::added(&base.topic_text, &written.topic_text);
    if !new.is_empty() {
        out.topic_text = crate::attach::add(&out.topic_text, new);
    }
    // Anlagen, die beim Zusammenfuehren als tot weggefallen sind (Datei auf dem anderen Geraet
    // umbenannt oder geloescht): auch hier weg, sonst schriebe das naechste Speichern sie zurueck
    let gone = crate::attach::added(&written.topic_text, &base.topic_text);
    if !gone.is_empty() {
        out.topic_text = crate::attach::without(&out.topic_text, &gone);
    }
    out
}

pub fn iso_today_key() -> (i32, u32) {
    iso_week_of(crate::util::today())
}

pub fn parse_start(s: &str) -> NaiveDate {
    parse_iso_date(s).unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 9, 1).unwrap())
}

pub fn start_to_string(d: NaiveDate) -> String {
    iso_date(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: [f64; 5] = [7.75, 7.75, 7.75, 7.75, 6.0];

    fn start() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()
    }

    #[test]
    fn weeks() {
        assert_eq!(monday_of(2026, 43), NaiveDate::from_ymd_opt(2026, 10, 19).unwrap());
        assert_eq!(weeks_in_year(2026), 53);
        assert_eq!(next_week(2026, 53), (2027, 1));
        assert_eq!(prev_week(2027, 1), (2026, 53));
        assert_eq!(training_year(start(), 2026, 43), 1);
        assert_eq!(training_year(start(), 2026, 35), 0);
        assert_eq!(training_year(start(), 2027, 36), 2);
        assert_eq!(training_year(start(), 2027, 35), 2); // Woche mit dem Jahrestag (01.09.2027)
        assert_eq!(training_year(start(), 2027, 34), 1);
        assert_eq!(week_path(start(), 2026, 43), "01_Berichtsheft/Ausbildungsjahr_1/KW43_2026.md");
        assert_eq!(parse_week_path("01_Berichtsheft/Ausbildungsjahr_1/KW43_2026.md", start()), Some((2026, 43)));
        assert_eq!(parse_week_path("01_Berichtsheft/Ausbildungsjahr_1/KW02.md", start()), Some((2027, 2)));
        assert_eq!(parse_week_path("02_Berufsschule/KW43_2026.md", start()), None);
        assert_eq!(training_week_number(start(), 2026, 43), 8);
    }

    #[test]
    fn single_line_entries() {
        assert_eq!(single_line("  Server gepatcht  "), "Server gepatcht");
        assert_eq!(single_line("Server\r\ngepatcht\n\n  und neu gestartet\n"), "Server gepatcht und neu gestartet");
        assert_eq!(single_line("\n \n"), "");
        assert_eq!(single_line("alt\rneu"), "alt neu");
    }

    #[test]
    fn plain_text_shows_attachments_readable() {
        let mut w = Week::empty(2026, 50, &T);
        w.topic_title = "Löten".into();
        w.topic_text = "Elko getauscht.\n\n- Anlage: [Foto vom 11.12.2026](../../04_Assets_Screenshots/img_2026-12-11_094213_a3f1.jpg)\n".into();
        let s = week_plain(&w);
        assert!(s.ends_with("Thema der Woche: Löten\nElko getauscht.\nAnlagen: Foto vom 11.12.2026 (Bild)\n"), "{}", s);
        assert!(!s.contains("../../"));
        // nur Anlagen
        w.topic_text = "- Anlage: [Plan](../../03_Betrieb_Notizen/plan.pdf)".into();
        assert!(week_plain(&w).ends_with("Thema der Woche: Löten\nAnlagen: Plan (PDF)\n"), "{}", week_plain(&w));
    }

    #[test]
    fn attachments_survive_merge_and_text_fallback() {
        let a = "- Anlage: [Netzplan](../../04_Assets_Screenshots/netz.png)";
        let b = "- Anlage: [Protokoll](../../03_Betrieb_Notizen/protokoll.pdf)";
        let mut w = Week::empty(2026, 50, &T);
        w.topic_title = "Arbeitsplatz".into();
        w.topic_text = format!("Ausgangslage: neuer PC.\n\nGelernt: Image.\n\n{}\n{}", a, b);
        let meta = Meta { name: "", profession: "", company: "", start: parse_start("2026-09-01") };
        let md = to_markdown(&w, &meta);
        // im sichtbaren Markdown stehen die Zeilen, wie sie sind (aeltere Geraete, GitHub)
        assert!(md.contains(&format!("\n{}\n{}\n", a, b)), "{}", md);
        assert_eq!(parse_markdown(&md, 2026, 50, &T), w);
        // von Hand geaendert: Rueckfall ueber den Klartext, die Anlagen bleiben
        let t = parse_markdown(&md.replace("Gelernt: Image.", "Gelernt: Image-Deployment."), 2026, 50, &T);
        let (body, atts) = crate::attach::split(&t.topic_text);
        assert_eq!(body, "Ausgangslage: neuer PC.\nGelernt: Image-Deployment.");
        assert_eq!(atts.iter().map(|x| x.line()).collect::<Vec<_>>(), vec![a, b]);
        // Konflikt: ein Geraet mit 2.0.3 hat unter den Anlagen weitergeschrieben und eine angehaengt
        let mut other = w.clone();
        other.topic_text = format!("{}\nNachtrag vom Handy.\n- Anlage: [Foto](../../04_Assets_Screenshots/foto.jpg)", w.topic_text);
        let c = "- Anlage: [Foto](../../04_Assets_Screenshots/foto.jpg)";
        let want = format!("Ausgangslage: neuer PC.\n\nGelernt: Image.\n\nNachtrag vom Handy.\n\n{}\n{}\n{}", a, b, c);
        assert_eq!(merge(&w, &other).topic_text, want);
        assert_eq!(merge(&other, &w).topic_text, want);
        // zusammengefuehrt, gespeichert, gelesen: verlustfrei
        let m = merge(&w, &other);
        assert_eq!(parse_markdown(&to_markdown(&m, &meta), 2026, 50, &T).topic_text, want);
    }

    #[test]
    fn attachments_from_other_device_while_typing() {
        let a = "- Anlage: [Netzplan](../../04_Assets_Screenshots/netz.png)";
        let b = "- Anlage: [Foto](../../04_Assets_Screenshots/foto.jpg)";
        let mut base = Week::empty(2026, 50, &T);
        base.topic_text = format!("Text\n\n{}", a);
        // geschrieben wurde der Stand mit der Anlage vom anderen Geraet
        let written = Week { topic_text: format!("Text\n\n{}\n{}", a, b), ..base.clone() };
        // waehrenddessen hier weitergetippt und die eigene Anlage entfernt
        let mine = Week { topic_text: "Text weiter".into(), ..base.clone() };
        assert_eq!(add_new_entries(&mine, &base, &written).topic_text, format!("Text weiter\n\n{}", b));
    }

    #[test]
    fn roundtrip() {
        let mut w = Week::empty(2026, 43, &T);
        w.days[0].entries.push(Entry { id: "1".into(), text: "Server aufgesetzt <b>".into(), hours: 1.25 });
        w.days[1].kind = DayKind::Schule;
        w.days[1].entries.push(Entry { id: "2".into(), text: "LF3 Subnetting".into(), hours: 6.0 });
        w.days[2].kind = DayKind::Krank;
        w.topic_title = "VLANs".into();
        w.topic_text = "# keine Ueberschrift\nZeile 2 --> ende".into();
        w.status = Status::Fertig;
        w.updated = "2026-12-09T00:00:00Z".into();
        let meta = Meta { name: "Max", profession: "FISI", company: "ACME", start: start() };
        let md = to_markdown(&w, &meta);
        let back = parse_markdown(&md, 2026, 43, &T);
        assert_eq!(back, w);
        // Text-Rueckfall liefert die sichtbaren Inhalte
        let idx = md.find("<!-- COCKPIT_V2_B64").unwrap();
        let t = parse_text(&md[..idx], 2026, 43, &T);
        assert_eq!(t.days[0].entries[0].text, "Server aufgesetzt <b>");
        assert_eq!(t.days[1].kind, DayKind::Schule);
        assert_eq!(t.days[2].kind, DayKind::Krank);
        assert_eq!(t.topic_title, "VLANs");
        assert_eq!(t.status, Status::Fertig);
        // extern bearbeitet -> Text gewinnt
        let edited = md.replace("LF3 Subnetting", "LF4 Routing");
        let e = parse_markdown(&edited, 2026, 43, &T);
        assert_eq!(e.days[1].entries[0].text, "LF4 Routing");
    }

    #[test]
    fn v1_text() {
        let md = "---\nstatus: entwurf\n---\n## 🏢 Montag – 19.10. (7.25 h / Soll: 7.75 h)\n* **1.25h** [Betrieb]: Wiki planen\n* **1h** [Betrieb]: Ticket\n\n## 🏫 Dienstag – 20.10. (6 h / Soll: 7.75 h) [Schule]\n* **6h** [Schule]: LF2\n\n## 🏢 Freitag – 23.10. (4 h / Soll: 6 h)\n* **4h**: Doku\n---\n\n## 📝 Wöchentlicher Arbeitsvorgang\n**Thema:** KI-Agent\n\nZeile A\nZeile B\n\n---\n";
        let w = parse_markdown(md, 2026, 43, &T);
        assert_eq!(w.days[0].entries.len(), 2);
        assert_eq!(w.days[0].entries[0].hours, 1.25);
        assert_eq!(w.days[1].kind, DayKind::Schule);
        assert_eq!(w.days[4].entries[0].text, "Doku");
        assert_eq!(w.days[4].target, 6.0);
        assert_eq!(w.topic_title, "KI-Agent");
        assert_eq!(w.topic_text, "Zeile A\nZeile B");
    }

    #[test]
    fn heading_with_and_without_emoji() {
        // v2.0.0 schrieb ein Emoji vor den Wochentag, neuere Dateien nicht
        let old = "---\nstatus: entwurf\n---\n## 🏫 Montag – 19.10. (6 h / Soll: 7.75 h) [Schule]\n* **6h** [Schule]: LF2\n\n## 🤒 Dienstag – 20.10. (0 h / Soll: 7.75 h) [Krank]\n* Krank\n\n## 🏢 Mittwoch – 21.10. (2 h / Soll: 7.75 h)\n* **2h**: Doku\n";
        let new = old.replace("🏫 ", "").replace("🤒 ", "").replace("🏢 ", "");
        assert!(!new.contains('🏫'));
        for md in [old, new.as_str()] {
            let w = parse_markdown(md, 2026, 43, &T);
            assert_eq!(w.days[0].kind, DayKind::Schule);
            assert_eq!(w.days[0].entries[0].text, "LF2");
            assert_eq!(w.days[1].kind, DayKind::Krank);
            assert_eq!(w.days[2].kind, DayKind::Betrieb);
            assert_eq!(w.days[2].entries[0].text, "Doku");
            assert_eq!(w.days[0].target, 7.75);
        }
        // eigene Ausgabe enthaelt kein Emoji in den Tagesueberschriften
        let mut w = Week::empty(2026, 43, &T);
        w.days[1].kind = DayKind::Schule;
        let meta = Meta { name: "", profession: "FISI", company: "ACME", start: start() };
        let md = to_markdown(&w, &meta);
        assert!(md.contains("\n## Montag – "), "{}", md);
        assert!(md.contains("\n## Dienstag – "), "{}", md);
    }

    #[test]
    fn v1_raw_state() {
        let raw = serde_json::json!({
            "kw": 43, "year": 2026,
            "days": {"mo": [{"id": 1792734828722u64, "type": "betrieb", "text": "Wiki", "hours": 1.25, "timeStr": "07:53"}],
                     "di": [], "mi": [], "do": [], "fr": [{"id": 5, "type": "urlaub", "text": "Tariflicher Erholungsurlaub", "hours": 6, "isPreset": true}]},
            "dayTargets": {"mo": 7.75, "di": 7.75, "mi": 7.75, "do": 7.75, "fr": 6},
            "dayPresets": {"mo": null, "di": null, "mi": null, "do": null, "fr": "urlaub"},
            "notes": {"mo": "", "di": "Vortrag", "mi": "", "do": "", "fr": ""},
            "av": {"title": "T", "notes": "N"}, "archived": true
        });
        let body = "---\nupdated: x\n---\n# KW\n";
        let mut v = raw.clone();
        v["bodyHash"] = serde_json::Value::String(fingerprint(body));
        let md = format!("{}<!-- COCKPIT_RAW_STATE_B64: {} -->\n", body, b64_encode(v.to_string().as_bytes()));
        let w = parse_markdown(&md, 2026, 43, &T);
        assert_eq!(w.days[0].entries[0].id, "1792734828722");
        assert_eq!(w.days[4].kind, DayKind::Urlaub);
        assert!(w.days[4].entries.is_empty());
        assert_eq!(w.days[4].total(), 6.0);
        assert_eq!(w.days[1].note, "Vortrag");
        assert_eq!(w.topic_title, "T");
    }

    #[test]
    fn merging() {
        let mut a = Week::empty(2026, 43, &T);
        a.days[0].entries.push(Entry { id: "1".into(), text: "A".into(), hours: 1.0 });
        let mut b = a.clone();
        b.days[0].entries[0].text = "A anders".into();
        b.days[1].entries.push(Entry { id: "2".into(), text: "B".into(), hours: 2.0 });
        let m = merge(&a, &b);
        assert_eq!(m.days[0].entries[0].text, "A");
        assert_eq!(m.days[1].entries[0].text, "B");
        assert_eq!(m.entry_count(), 2);
    }

    #[test]
    fn merge_with_text_fallback_does_not_duplicate() {
        let mut w = Week::empty(2026, 43, &T);
        w.days[0].entries.push(Entry { id: "a1".into(), text: "Ticket  bearbeitet".into(), hours: 1.0 });
        w.days[1].entries.push(Entry { id: "a2".into(), text: "Switch konfiguriert".into(), hours: 2.0 });
        w.topic_title = "Thema".into();
        w.topic_text = "Zeile eins

Zeile zwei".into();
        let meta = Meta { name: "", profession: "", company: "", start: parse_start("2026-09-01") };
        let md = to_markdown(&w, &meta);
        // anderes Geraet aendert den Text von Hand -> Marker passt nicht mehr -> Klartext
        let md2 = md.replace("Switch konfiguriert", "Switch konfiguriert
* **2h** [Betrieb]: Neu von Hand");
        let remote = parse_markdown(&md2, 2026, 43, &T);
        assert!(remote.days[0].entries[0].id.starts_with("txt"), "Klartext-Pfad erwartet");
        let m = merge(&w, &remote);
        assert_eq!(m.entry_count(), 3, "{:?}", m.days);
        assert_eq!(m.topic_text, w.topic_text);
    }

    #[test]
    fn text_ids_are_stable_when_lines_are_inserted() {
        let mut w = Week::empty(2026, 43, &T);
        for (i, t) in ["Eins", "Zwei", "Drei"].iter().enumerate() {
            w.days[3].entries.push(Entry { id: format!("x{}", i), text: t.to_string(), hours: 1.0 });
        }
        let meta = Meta { name: "", profession: "", company: "", start: parse_start("2026-09-01") };
        let md = to_markdown(&w, &meta);
        let a = parse_markdown(&md.replace("Eins", "Eins "), 2026, 43, &T); // erzwingt Klartext
        let b = parse_markdown(&md.replace("[Betrieb]: Zwei", "[Betrieb]: Neu
* **1h** [Betrieb]: Zwei"), 2026, 43, &T);
        assert_eq!(a.days[3].entries.len(), 3);
        assert_eq!(b.days[3].entries.len(), 4);
        // gemeinsame Zeilen haben dieselbe ID, die neue Zeile eine eigene
        let m = merge(&a, &b);
        assert_eq!(m.days[3].entries.len(), 4, "{:?}", m.days[3].entries);
        assert!(m.days[3].entries.iter().any(|e| e.text == "Neu"));
    }

    #[test]
    fn deleted_while_saving_stays_deleted() {
        let mut base = Week::empty(2026, 43, &T);
        base.days[0].entries = vec![Entry { id: "a".into(), text: "Alt".into(), hours: 1.0 }, Entry { id: "e".into(), text: "Weg".into(), hours: 1.0 }];
        // geschrieben wurde: Ausgangsstand + Eintrag vom anderen Geraet
        let mut written = base.clone();
        written.days[1].entries.push(Entry { id: "r".into(), text: "Fremd".into(), hours: 2.0 });
        // inzwischen lokal "Weg" geloescht
        let mut mine = base.clone();
        mine.days[0].entries.retain(|e| e.id != "e");
        let out = add_new_entries(&mine, &base, &written);
        assert!(!out.days[0].entries.iter().any(|e| e.id == "e"), "geloeschter Eintrag ist zurueck");
        assert!(out.days[1].entries.iter().any(|e| e.id == "r"));
    }

    #[test]
    fn range_texts() {
        assert_eq!(range_long(2026, 50), "7.–11. Dezember 2026");
        assert_eq!(range_compact(2026, 50), "7.–11.12.2026");
        // KW 49/2026: 30.11. bis 4.12.
        assert_eq!(range_long(2026, 49), "30. November – 4. Dezember 2026");
        assert_eq!(range_compact(2026, 49), "30.11.–4.12.2026");
        // KW 1/2026: 29.12.2025 bis 2.1.2026
        assert_eq!(range_long(2026, 1), "29. Dezember 2025 – 2. Januar 2026");
        assert_eq!(range_compact(2026, 1), "29.12.2025–2.1.2026");
    }

    fn full_day(w: &mut Week, i: usize) {
        let t = w.days[i].target;
        w.days[i].entries.push(Entry { id: format!("f{}", i), text: "Arbeit".into(), hours: t });
    }

    #[test]
    fn review_before_closing() {
        // leere Woche: 0 h, nur mit ausdruecklicher Bestaetigung
        let w = Week::empty(2026, 50, &[8.0, 8.0, 8.0, 8.0, 6.0]);
        let r = review(&w);
        assert!(r.empty);
        assert!(!r.clear());
        assert_eq!(r.open.len(), 6);
        assert_eq!(open_days(&w), "Mo, Di, Mi, Do, Fr");

        // Eintraege ohne Stunden zaehlen wie leer
        let mut z = w.clone();
        z.days[0].entries.push(Entry { id: "z".into(), text: "Nur Text".into(), hours: 0.0 });
        assert!(review(&z).empty);

        // volle Woche mit Thema: nichts offen
        let mut f = w.clone();
        for i in 0..5 {
            full_day(&mut f, i);
        }
        f.topic_title = "Arbeitsplatz".into();
        f.topic_text = "Ausgangslage …".into();
        let r = review(&f);
        assert!(r.clear(), "{:?}", r);
        assert_eq!(open_days(&f), "");

        // Do 7 von 8 h, Fr leer, Thema ohne Text
        let mut p = f.clone();
        p.days[3].entries[0].hours = 7.0;
        p.days[4].entries.clear();
        p.topic_text = "  ".into();
        let r = review(&p);
        assert!(!r.empty);
        let labels: Vec<String> = r.open.iter().map(|o| o.label()).collect();
        assert_eq!(labels, vec!["Donnerstag – 1 h fehlt", "Freitag – 6 h fehlen", "Thema der Woche – Text fehlt"]);
        assert_eq!(open_days(&p), "Do, Fr");

        // Urlaub, Feiertag und Krank zaehlen als erfuellt, auch ohne Eintraege
        let mut u = f.clone();
        u.days[0] = Day { kind: DayKind::Urlaub, target: 8.0, ..Default::default() };
        u.days[2] = Day { kind: DayKind::Krank, target: 8.0, ..Default::default() };
        // auch mit Eintraegen unter dem Soll (halber Tag krank)
        u.days[4] = Day { kind: DayKind::Feiertag, target: 6.0, entries: vec![Entry { id: "h".into(), text: "vormittags Doku".into(), hours: 2.0 }], ..Default::default() };
        assert!(review(&u).clear(), "{:?}", review(&u));
        // ganze Woche Urlaub ist nicht „leer“
        let mut all = w.clone();
        for d in &mut all.days {
            d.kind = DayKind::Urlaub;
        }
        all.topic_title = "Urlaub".into();
        all.topic_text = "Urlaub".into();
        assert!(review(&all).clear());
        // und braucht kein Thema
        all.topic_title.clear();
        all.topic_text.clear();
        assert!(review(&all).clear());
        // nur Anlagen im Thema: der Text fehlt noch
        let mut a = f.clone();
        a.topic_text = "- Anlage: [Foto vom 11.12.2026](../../04_Assets_Screenshots/img.jpg)\n".into();
        assert_eq!(review(&a).open, vec![Open::Topic { title: false, text: true }]);

        // Bruchteile
        let mut h = f.clone();
        h.days[1].entries[0].hours = 6.5;
        assert_eq!(review(&h).open, vec![Open::Day { idx: 1, missing: 1.5 }]);
        assert_eq!(review(&h).open[0].label(), "Dienstag – 1,5 h fehlen");
        // Thema ganz leer / nur Titel leer
        let mut t = f.clone();
        t.topic_title.clear();
        t.topic_text.clear();
        assert_eq!(review(&t).open[0].label(), "Thema der Woche fehlt");
        t.topic_text = "Text".into();
        assert_eq!(review(&t).open[0].label(), "Thema der Woche – Titel fehlt");
    }

    #[test]
    fn move_remove_restore_entries() {
        let mut w = Week::empty(2026, 50, &T);
        let e = |id: &str, t: &str| Entry { id: id.into(), text: t.into(), hours: 1.0 };
        w.days[0].entries = vec![e("a", "Eins"), e("b", "Zwei"), e("c", "Drei")];
        w.days[1].entries = vec![e("d", "Vier")];
        let orig = w.clone();

        // loeschen und an derselben Stelle mit derselben id zuruecklegen
        let (d, p, x) = remove_entry(&mut w, "b").unwrap();
        assert_eq!((d, p, x.id.as_str()), (0, 1, "b"));
        assert_eq!(w.days[0].entries.len(), 2);
        assert!(restore_entry(&mut w, d, p, x.clone()));
        assert_eq!(w, orig);
        // doppelt zuruecklegen geht nicht
        assert!(!restore_entry(&mut w, d, p, x));
        assert_eq!(w, orig);
        // Stelle hinter dem Ende (inzwischen geloescht): ans Ende
        let (d, p, x) = remove_entry(&mut w, "c").unwrap();
        w.days[0].entries.clear();
        assert!(restore_entry(&mut w, d, p, x));
        assert_eq!(w.days[0].entries[0].id, "c");

        // verschieben ergibt genau einen Eintrag am Zieltag
        let mut w = orig.clone();
        assert!(move_entry(&mut w, "a", 3));
        let count = |w: &Week, id: &str| w.days.iter().flat_map(|d| &d.entries).filter(|e| e.id == id).count();
        assert_eq!(count(&w, "a"), 1);
        assert_eq!(w.days[3].entries[0].text, "Eins");
        assert_eq!(w.days[0].entries.len(), 2);
        // gleicher Tag: bleibt an seiner Stelle
        let mut s = orig.clone();
        assert!(!move_entry(&mut s, "b", 0));
        assert_eq!(s, orig);
        // ungueltiger Tag oder unbekannte id: nichts
        assert!(!move_entry(&mut s, "b", 5));
        assert!(!move_entry(&mut s, "zz", 1));
        assert_eq!(s, orig);
        // doppelte id (z. B. nach einem Zusammenfuehren): danach genau einer
        let mut dup = orig.clone();
        dup.days[2].entries.push(e("a", "Eins"));
        assert!(move_entry(&mut dup, "a", 4));
        assert_eq!(count(&dup, "a"), 1);
        assert_eq!(dup.days[4].entries.len(), 1);

        // nach oben / unten
        let mut u = orig.clone();
        assert!(shift_entry(&mut u, 0, "b", -1));
        assert_eq!(u.days[0].entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["b", "a", "c"]);
        assert!(!shift_entry(&mut u, 0, "b", -1));
        assert!(shift_entry(&mut u, 0, "b", 1));
        assert!(shift_entry(&mut u, 0, "b", 1));
        assert!(!shift_entry(&mut u, 0, "b", 1));
        assert_eq!(u.days[0].entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["a", "c", "b"]);
    }

    #[test]
    fn card_saves_only_changed_fields() {
        let e = |t: &str, h: f64| Entry { id: "a".into(), text: t.into(), hours: h };
        // Karte mit „Drucker“ (1 h) geoeffnet, am Handy den Text geaendert. Inzwischen hat der PC
        // die Stunden auf 2 gesetzt, die Woche wurde neu geladen: Die 2 h bleiben.
        let mut x = e("Drucker", 2.0);
        edit_entry(&mut x, "Drucker", 1.0, "Drucker eingerichtet".into(), Some(1.0));
        assert_eq!(x, e("Drucker eingerichtet", 2.0));
        // umgekehrt: nur die Stunden geaendert, der Text vom PC bleibt
        let mut x = e("Drucker im 2. OG", 1.0);
        edit_entry(&mut x, "Drucker", 1.0, "Drucker".into(), Some(1.5));
        assert_eq!(x, e("Drucker im 2. OG", 1.5));
        // beide geaendert: die Eingabe gilt
        let mut x = e("Drucker im 2. OG", 2.0);
        edit_entry(&mut x, "Drucker", 1.0, "Drucker eingerichtet".into(), Some(0.5));
        assert_eq!(x, e("Drucker eingerichtet", 0.5));
        // Stunden nicht lesbar: bleiben
        let mut x = e("Drucker", 1.0);
        edit_entry(&mut x, "Drucker", 1.0, "Drucker neu".into(), None);
        assert_eq!(x, e("Drucker neu", 1.0));
        // „1:20“ eingetragen: Das Feld zeigt „1,33“ und liest 1,33 zurueck. Unberuehrt gilt das
        // nicht als geaendert, die 2 h vom PC bleiben
        use crate::util::{fmt_h, parse_hours};
        let field = |h: f64| parse_hours(&fmt_h(h));
        let h120 = parse_hours("1:20").unwrap();
        let mut x = e("Drucker", 2.0);
        edit_entry(&mut x, "Drucker", h120, "Drucker eingerichtet".into(), field(h120));
        assert_eq!(x, e("Drucker eingerichtet", 2.0));
        // gar nichts geaendert: Der Eintrag behaelt die genauen 1:20, kein Runden auf 1,33
        let mut x = e("Drucker", h120);
        edit_entry(&mut x, "Drucker", h120, "Drucker".into(), field(h120));
        assert_eq!(x, e("Drucker", h120));
        for s in ["1:20", "1:10", "0:20", "20m", "40m", "1:05", "1,5", "7,75"] {
            let h = parse_hours(s).unwrap();
            assert!(!hours_changed(field(h).unwrap(), h), "{s}");
        }
        // eine echte Aenderung zaehlt weiter
        assert!(hours_changed(1.5, h120));
        assert!(hours_changed(1.34, h120));
    }

    #[test]
    fn import_undo_restores_same_ids_and_order() {
        let t = [8.0; 5];
        let mut before = Week::empty(2026, 50, &t);
        before.status = Status::Fertig;
        before.topic_text = "Alt\n\n- Anlage: [Plan](../../03_Betrieb_Notizen/plan.pdf)".into();
        for (d, txt) in [(0, "A"), (0, "B"), (3, "C")] {
            before.days[d].entries.push(Entry { id: format!("id-{}", txt), text: txt.into(), hours: 2.0 });
        }
        let p = crate::import::parse("KW 50/2026\nMontag | Betrieb\n- 3 h | Neu\nTHEMA: X\nNeuer Text").unwrap();
        let mut n = 0;
        let mut applied = crate::import::apply(&before, &p, crate::import::Mode::Ersetzen, || {
            n += 1;
            format!("neu{}", n)
        });
        applied.updated = "2026-12-11T10:00:00".into();
        assert_eq!(applied.days[0].entries.len(), 1);
        // gleich danach (nur gespeichert, Zeitstempel neu): zurueck auf genau den alten Stand
        let mut current = applied.clone();
        current.updated = "2026-12-11T10:00:02".into();
        let back = undo_import(&current, &applied, &before).unwrap();
        assert_eq!(back, before);
        let ids: Vec<&str> = back.days.iter().flat_map(|d| d.entries.iter().map(|e| e.id.as_str())).collect();
        assert_eq!(ids, ["id-A", "id-B", "id-C"]);
        // inzwischen weiter bearbeitet: nichts zuruecksetzen
        current.days[4].entries.push(Entry { id: "x".into(), text: "Spaeter".into(), hours: 1.0 });
        assert_eq!(undo_import(&current, &applied, &before), None);
    }

    #[test]
    fn merge_keeps_day_kind_from_other_device() {
        let mut mine = Week::empty(2026, 43, &T);
        mine.days[0].entries.push(Entry { id: "m".into(), text: "Montag".into(), hours: 8.0 });
        let mut theirs = Week::empty(2026, 43, &T);
        theirs.days[2].kind = DayKind::Schule;
        theirs.days[2].target = 6.0;
        theirs.days[4].kind = DayKind::Krank;
        let out = merge(&mine, &theirs);
        assert_eq!(out.days[2].kind, DayKind::Schule);
        assert_eq!(out.days[2].target, 6.0);
        assert_eq!(out.days[4].kind, DayKind::Krank);
        assert_eq!(out.days[0].entries.len(), 1);
    }

    #[test]
    fn unc_path_in_topic_survives_text_fallback() {
        let mut w = Week::empty(2026, 43, &T);
        w.topic_title = "Freigaben".into();
        w.topic_text = "\\\\server\\share eingebunden\n# keine Ueberschrift".into();
        let meta = Meta { name: "", profession: "", company: "", start: parse_start("2026-09-01") };
        let md = to_markdown(&w, &meta).replace("eingebunden", "eingebunden ");
        let back = parse_markdown(&md, 2026, 43, &T);
        assert!(back.topic_text.contains("\\\\server\\share"), "{}", back.topic_text);
        assert!(back.topic_text.contains("# keine Ueberschrift"), "{}", back.topic_text);
    }

    #[test]
    #[ignore]
    fn parse_one() {
        let Ok(f) = std::env::var("COCKPIT_PARSE_FILE") else { return };
        let md = std::fs::read_to_string(f).unwrap();
        let w = parse_markdown(&md, 2026, 43, &T);
        for (i, d) in w.days.iter().enumerate() {
            println!("Tag {} {:?}: {:?}", i, d.kind, d.entries.iter().map(|e| (&e.id, &e.text)).collect::<Vec<_>>());
        }
    }

    /// Echte Dateien pruefen (nur lokal): COCKPIT_TEST_DATA=<Ordner mit 01_Berichtsheft>
    #[test]
    #[ignore]
    fn real_files() {
        let Ok(dir) = std::env::var("COCKPIT_TEST_DATA") else { return };
        let base = std::path::Path::new(&dir).join("01_Berichtsheft");
        let start = parse_start("2026-09-01");
        let draft: Value = std::fs::read_to_string(base.join(".draft_active.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null);
        let mut stack = vec![base.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let rel = p.strip_prefix(std::path::Path::new(&dir)).unwrap().to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/");
                let Some((y, kw)) = parse_week_path(&rel, start) else { continue };
                let md = std::fs::read_to_string(&p).unwrap();
                let w = parse_markdown(&md, y, kw, &T);
                let v1 = draft["planner"]["weeks"][week_key(y, kw).as_str()].clone();
                let from_draft = (!v1.is_null()).then(|| from_v1_value(&v1, y, kw, &T));
                println!(
                    "{} -> KW{} {}: {} Eintraege, {} h, Thema {:?} ({} Zeichen), Status {:?} | Draft: {:?}",
                    rel, kw, y, w.entry_count(), w.total(), w.topic_title, w.topic_text.chars().count(), w.status,
                    from_draft.as_ref().map(|d| (d.entry_count(), d.total()))
                );
                assert!(w.entry_count() > 0 || w.topic_text.is_empty(), "leere Woche aus {}", rel);
                // Rundreise: unsere Ausgabe muss sich verlustfrei wieder einlesen lassen
                let meta = Meta { name: "", profession: "FISI", company: "", start };
                let again = parse_markdown(&to_markdown(&w, &meta), y, kw, &T);
                assert_eq!(again.entry_count(), w.entry_count());
                assert_eq!(again.topic_text, w.topic_text);
            }
        }
    }
}
