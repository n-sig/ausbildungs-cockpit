//! Beispieldaten fuer die Demo (Showcase auf GitHub Pages oder `?demo`).
//! Alles frei erfunden.

use crate::state::Shared;
use crate::util::{iso_date, today};
use crate::week::*;
use chrono::Duration;

fn e(id: &str, text: &str, hours: f64) -> Entry {
    Entry { id: id.into(), text: text.into(), hours }
}

pub fn files() -> Vec<(String, Vec<u8>)> {
    let t = today();
    // Beginn vor drei Wochen: eine Woche fehlt (zeigt die Markierung), der Rest ist gefuellt
    let start = t - Duration::weeks(3);
    let start = start - Duration::days(chrono::Datelike::weekday(&start).num_days_from_monday() as i64);
    let targets = [8.0, 8.0, 8.0, 8.0, 6.0];
    let mut shared = Shared {
        name: "Alex Beispiel".into(),
        company: "Muster IT GmbH".into(),
        start: iso_date(start),
        targets,
        ..Default::default()
    };
    let (y, kw) = iso_week_of(t);
    let (y1, kw1) = prev_week(y, kw);
    let (y2, kw2) = prev_week(y1, kw1);
    let (y3, kw3) = prev_week(y2, kw2);

    let mut cur = Week::empty(y, kw, &targets);
    cur.days[0].entries = vec![
        e("d1", "Tickets im Helpdesk bearbeitet (Passwort-Resets, Druckerprobleme)", 2.0),
        e("d2", "Neuen Laptop für Kollegin eingerichtet: Windows 11, Software, Drucker", 3.0),
        e("d3", "VLAN-Konfiguration am Switch mit Ausbilder durchgesprochen", 2.0),
        e("d4", "Berichtsheft der Vorwoche geschrieben", 1.0),
    ];
    cur.days[1].kind = DayKind::Schule;
    cur.days[1].entries = vec![
        e("d5", "LF3: Subnetting IPv4, Übungsaufgaben /26 und /27", 3.0),
        e("d6", "LF5: Python – Schleifen und Listen", 3.0),
        e("d7", "WiSo: Ausbildungsvertrag und Rechte/Pflichten", 2.0),
    ];
    cur.days[2].entries = vec![e("d8", "Netzwerkdose im Büro 2.14 durchgemessen und dokumentiert", 1.5)];
    cur.topic_title = "Einrichtung eines Arbeitsplatzrechners".into();
    cur.topic_text = "Ausgangslage: Eine neue Kollegin brauchte einen fertig eingerichteten Laptop.\n\n1. Gerät aus dem Lager geholt und in der Inventarliste erfasst\n2. Windows 11 über das Firmen-Image installiert\n3. Standardsoftware und Drucker eingerichtet\n4. Funktionstest mit der Kollegin, Übergabeprotokoll unterschrieben\n\nGelernt: Wie ein Image-Deployment abläuft und warum eine Checkliste Fehler vermeidet.".into();
    // zwei Anlagen aus den Notizen weiter unten: ein Bild und eine Notiz
    let wp = week_path(start, y, kw);
    let vlan = format!("03_Betrieb_Notizen/{}_1015_VLAN-einrichten.md", iso_date(t - Duration::days(1)));
    cur.topic_text = crate::attach::join(
        &cur.topic_text,
        &[crate::attach::Att::new("Netzplan Büro", "04_Assets_Screenshots/Netzplan.svg", &wp), crate::attach::Att::new("VLAN einrichten", &vlan, &wp)],
    );

    let mut w1 = Week::empty(y1, kw1, &targets);
    w1.days[0].entries = vec![e("c1", "Active Directory: Benutzer angelegt und Gruppen zugewiesen", 4.0), e("c2", "Patchday vorbereitet, Testgruppe definiert", 4.0)];
    w1.days[1].kind = DayKind::Schule;
    w1.days[1].entries = vec![e("c3", "LF4: Schutzbedarfsanalyse", 4.0), e("c4", "LF5: Python – Verzweigungen", 4.0)];
    w1.days[2].entries = vec![e("c5", "Backup-Jobs kontrolliert, Fehlerprotokoll ausgewertet", 3.0), e("c6", "Serverraum-Begehung mit Ausbilder", 2.0), e("c7", "Doku im Wiki ergänzt", 3.0)];
    w1.days[3].entries = vec![e("c8", "Helpdesk-Tickets", 4.0), e("c9", "Kabelmanagement im Rack", 4.0)];
    w1.days[4].kind = DayKind::Feiertag;
    w1.topic_title = "Benutzerverwaltung im Active Directory".into();
    w1.topic_text = "Neue Mitarbeitende brauchen ein Konto, Gruppenrechte und ein Postfach. Ich habe die Schritte nach der internen Checkliste durchgeführt und dokumentiert.".into();
    w1.status = Status::Fertig;

    let mut w2 = Week::empty(y2, kw2, &targets);
    w2.days[0].entries = vec![e("b1", "Einweisung Ticketsystem", 3.0), e("b2", "Telefonanlage: Rufumleitungen eingerichtet", 5.0)];
    w2.days[1].kind = DayKind::Schule;
    w2.days[1].entries = vec![e("b3", "LF2: Arbeitsplatz einrichten – Hardwareauswahl", 8.0)];
    w2.days[2].kind = DayKind::Krank;
    w2.days[3].entries = vec![e("b4", "Monitore getauscht und Kabel verlegt", 8.0)];
    w2.days[4].entries = vec![e("b5", "Wochenrückblick mit Ausbilder", 2.0), e("b6", "Lernzeit: Python-Lernpfad Einheit 3", 4.0)];
    w2.topic_title = "Telefonanlage".into();
    w2.status = Status::Fertig;

    let meta = Meta { name: &shared.name, profession: &shared.profession, company: &shared.company, start };
    let mut out = vec![];
    for w in [&cur, &w1, &w2] {
        out.push((week_path(start, w.year, w.kw), to_markdown(w, &meta).into_bytes()));
        if w.status == Status::Fertig {
            shared.weeks.insert(w.key(), "fertig".into());
        }
    }
    let _ = (y3, kw3); // KW davor bleibt bewusst leer: zeigt die "fehlt"-Markierung

    // Lernstand: die ersten Lektionen erledigt, Serie von 3 Tagen
    for (i, id) in ["u01l1", "u01l2", "u01l3", "u02l1", "u02l2"].iter().enumerate() {
        shared.learn.done.insert(id.to_string(), iso_date(t - Duration::days(6 - i as i64)));
    }
    for d in 0..3 {
        shared.learn.days.insert(iso_date(t - Duration::days(d + 1)));
    }
    out.push(("01_Berichtsheft/.cockpit.json".into(), serde_json::to_vec_pretty(&shared).unwrap_or_default()));

    let stamp = |days: i64, hm: &str| format!("{}_{}", iso_date(t - Duration::days(days)), hm);
    out.push((
        format!("03_Betrieb_Notizen/{}_VLAN-einrichten.md", stamp(1, "1015")),
        "# VLAN einrichten (Cisco)\n\nMit dem Ausbilder am Testswitch geübt.\n\n```\nvlan 20\n name Buero\ninterface Gi0/5\n switchport mode access\n switchport access vlan 20\n```\n\n- `show vlan brief` zeigt die Zuordnung\n- Trunk zwischen Switches: `switchport mode trunk`\n\n**Merke:** Access-Port = ein VLAN, Trunk = viele VLANs mit Tag.\n".into(),
    ));
    out.push((
        format!("02_Berufsschule/{}_LF3-Subnetting.md", stamp(2, "0930")),
        "# LF3 – Subnetting Spickzettel\n\n| Präfix | Maske | Hosts |\n|---|---|---|\n| /24 | 255.255.255.0 | 254 |\n| /25 | 255.255.255.128 | 126 |\n| /26 | 255.255.255.192 | 62 |\n| /27 | 255.255.255.224 | 30 |\n\nFormel: Hosts = 2^(32 − Präfix) − 2\n\n![Netzplan](../04_Assets_Screenshots/Netzplan.svg)\n".into(),
    ));
    out.push((
        format!("05_Transfer_Inbox/voice_{}_4f2a.md", stamp(0, "073512")),
        "Sprachnotiz vom Handy: Morgen Patchkabel für Raum 2.14 mitnehmen und Ausbilder wegen Projektarbeit fragen.\n".into(),
    ));
    out.push((
        "04_Assets_Screenshots/Netzplan.svg".into(),
        NETZPLAN.as_bytes().to_vec(),
    ));

    out.extend(material());
    out
}

/// Tage fuer das Material in der Demo: (Hauptmaterial, Uebungsfoto). Der letzte Betriebstag
/// dieser Woche bis heute – dienstags ist in der Demo Berufsschule, dann der Montag; am
/// Wochenende der Freitag – und der Betriebstag davor; vom Montag aus der Donnerstag der
/// Vorwoche (deren Freitag ist ein Feiertag).
fn material_days(t: chrono::NaiveDate) -> (chrono::NaiveDate, chrono::NaiveDate) {
    let wd = chrono::Datelike::weekday(&t).num_days_from_monday() as i64;
    let a_idx = match wd.min(4) {
        1 => 0,
        n => n,
    };
    let a = t - Duration::days(wd - a_idx);
    let b = a - Duration::days(match a_idx {
        0 => 4,
        2 => 2,
        _ => 1,
    });
    (a, b)
}

/// Material vom Handy-Bot (Loeten im Betrieb), Namen wie vom Bot. Damit zeigt die Tageskarte
/// den Material-Knopf und das Fenster etwas zum Uebernehmen.
pub fn material() -> Vec<(String, Vec<u8>)> {
    let (a, b) = material_days(today());
    let mut out = vec![];
    let ts = |d: chrono::NaiveDate, hms: &str| format!("{}_{}", iso_date(d), hms);
    out.push((format!("04_Assets_Screenshots/img_{}_e3a1.svg", ts(a, "091204")), FOTO_ELKO.as_bytes().to_vec()));
    out.push((
        format!("05_Transfer_Inbox/voice_{}_b7c2.md", ts(a, "101522")),
        format!(
            "# 🎙️ Sprachnotiz ({})\n\n**Dauer:** 21 Sekunden\n\n## Transkription\n> Elko C12 auf der Netzteilplatine getauscht, 470 Mikrofarad, 25 Volt. Polung vorher markiert, alte Lötstellen mit Entlötlitze gereinigt.\n",
            ts(a, "101522")
        )
        .into_bytes(),
    ));
    out.push((format!("04_Assets_Screenshots/img_{}_4d9f.svg", ts(a, "103847")), FOTO_LOETSTELLEN.as_bytes().to_vec()));
    out.push((
        format!("03_Betrieb_Notizen/note_{}_a0c6.md", ts(a, "135210")),
        format!(
            "# 📝 Notiz vom {}\n\nDurchgang nach dem Löten gemessen: Stecker J2, jeden Pin gegen den Nachbarpin, kein Kurzschluss. Lötkolben auf 350 °C, bleifreies Lot, Flussmittel sparsam.\n",
            ts(a, "135210")
        )
        .into_bytes(),
    ));
    out.push((format!("04_Assets_Screenshots/img_{}_5be8.svg", ts(b, "143015")), FOTO_UEBUNG.as_bytes().to_vec()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_nur_an_betriebstagen() {
        let d = |s: &str| crate::util::parse_iso_date(s).unwrap();
        // KW 50/2026: Mo 07.12. … So 13.12.; Vorwoche Do 03.12.
        let want = [
            ("2026-12-07", "2026-12-07", "2026-12-03"), // Mo: Material Mo, Uebung Do der Vorwoche
            ("2026-12-08", "2026-12-07", "2026-12-03"), // Di ist Berufsschule: Mo
            ("2026-12-09", "2026-12-09", "2026-12-07"), // Mi, Uebung am Mo (nicht Di)
            ("2026-12-10", "2026-12-10", "2026-12-09"),
            ("2026-12-11", "2026-12-11", "2026-12-10"),
            ("2026-12-12", "2026-12-11", "2026-12-10"), // Wochenende: Freitag
            ("2026-12-13", "2026-12-11", "2026-12-10"),
        ];
        for (today, a, b) in want {
            assert_eq!(material_days(d(today)), (d(a), d(b)), "heute {}", today);
        }
    }
}

const NETZPLAN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 220" font-family="Segoe UI,Arial" font-size="13">
<rect width="480" height="220" fill="#f6f8fb"/>
<rect x="190" y="20" width="100" height="40" rx="8" fill="#2563eb"/><text x="240" y="45" fill="#fff" text-anchor="middle">Router</text>
<rect x="190" y="95" width="100" height="36" rx="8" fill="#0f766e"/><text x="240" y="118" fill="#fff" text-anchor="middle">Switch</text>
<line x1="240" y1="60" x2="240" y2="95" stroke="#334155" stroke-width="2"/>
<g fill="#e2e8f0" stroke="#334155"><rect x="30" y="165" width="110" height="34" rx="6"/><rect x="185" y="165" width="110" height="34" rx="6"/><rect x="340" y="165" width="110" height="34" rx="6"/></g>
<g fill="#0f172a" text-anchor="middle"><text x="85" y="187">VLAN 10 /26</text><text x="240" y="187">VLAN 20 /26</text><text x="395" y="187">VLAN 30 /27</text></g>
<g stroke="#334155" stroke-width="2"><line x1="215" y1="131" x2="85" y2="165"/><line x1="240" y1="131" x2="240" y2="165"/><line x1="265" y1="131" x2="395" y2="165"/></g>
</svg>"##;

// Skizzen statt Fotos (frei gezeichnet): Elko auf einer Platine, gute und kalte Loetstelle,
// Uebungsplatine mit Loetpunkten.
const FOTO_ELKO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 360" font-family="Arial,sans-serif">
<rect width="480" height="360" fill="#cdc6ba"/>
<rect x="28" y="26" width="424" height="308" rx="14" fill="#1d6644"/>
<g stroke="#2d8a5b" stroke-width="7" fill="none" stroke-linecap="round"><path d="M60 78H190V130"/><path d="M60 280H172V232"/><path d="M300 64V120H420"/><path d="M310 300V248H420"/></g>
<g fill="#c9a45c"><circle cx="190" cy="130" r="9"/><circle cx="172" cy="232" r="9"/><circle cx="300" cy="120" r="9"/><circle cx="310" cy="248" r="9"/></g>
<g><rect x="74" y="150" width="76" height="22" rx="9" fill="#d8bf8c"/><rect x="92" y="150" width="7" height="22" fill="#7a4a21"/><rect x="106" y="150" width="7" height="22" fill="#222"/><rect x="120" y="150" width="7" height="22" fill="#c0392b"/></g>
<circle cx="250" cy="182" r="64" fill="#2a4370" stroke="#121d33" stroke-width="3"/>
<path d="M250 118A64 64 0 0 1 306 150L250 182Z" fill="#b9c8df"/>
<path d="M230 162L270 202M270 162L230 202" stroke="#8ea2c2" stroke-width="5" stroke-linecap="round"/>
<text x="196" y="132" fill="#e9f1ea" font-size="24">+</text>
<text x="250" y="282" fill="#e9f1ea" font-size="22" text-anchor="middle">C12</text>
<text x="380" y="190" fill="#e9f1ea" font-size="16" text-anchor="middle">470µF 25V</text>
</svg>"##;

const FOTO_LOETSTELLEN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 360" font-family="Arial,sans-serif">
<rect width="480" height="360" fill="#1d6644"/>
<g fill="#c9a45c"><circle cx="150" cy="200" r="58"/><circle cx="330" cy="200" r="58"/></g>
<g fill="#1d6644"><circle cx="150" cy="200" r="16"/><circle cx="330" cy="200" r="16"/></g>
<path d="M100 214Q150 120 200 214Z" fill="#d7dde2" stroke="#9aa5ad" stroke-width="2"/>
<rect x="144" y="70" width="12" height="100" rx="5" fill="#b8c0c6"/>
<path d="M118 196Q140 170 150 150" stroke="#ffffff" stroke-width="5" fill="none" stroke-linecap="round" opacity=".7"/>
<ellipse cx="330" cy="196" rx="44" ry="34" fill="#9aa1a6" stroke="#6f7679" stroke-width="2"/>
<rect x="324" y="70" width="12" height="96" rx="5" fill="#b8c0c6"/>
<g fill="#7d8488"><circle cx="314" cy="188" r="6"/><circle cx="344" cy="206" r="5"/><circle cx="336" cy="184" r="3"/></g>
<text x="150" y="300" fill="#e9f1ea" font-size="22" text-anchor="middle">gut</text>
<text x="330" y="300" fill="#e9f1ea" font-size="22" text-anchor="middle">kalt</text>
<text x="24" y="40" fill="#e9f1ea" font-size="18">J2</text>
</svg>"##;

const FOTO_UEBUNG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 360">
<rect width="480" height="360" fill="#cdc6ba"/>
<rect x="40" y="40" width="400" height="280" rx="10" fill="#c98b4f"/>
<g fill="#7a4f2a"><circle cx="80" cy="80" r="5"/><circle cx="120" cy="80" r="5"/><circle cx="160" cy="80" r="5"/><circle cx="200" cy="80" r="5"/><circle cx="240" cy="80" r="5"/><circle cx="280" cy="80" r="5"/><circle cx="320" cy="80" r="5"/><circle cx="360" cy="80" r="5"/><circle cx="400" cy="80" r="5"/>
<circle cx="80" cy="280" r="5"/><circle cx="120" cy="280" r="5"/><circle cx="160" cy="280" r="5"/><circle cx="200" cy="280" r="5"/><circle cx="240" cy="280" r="5"/><circle cx="280" cy="280" r="5"/><circle cx="320" cy="280" r="5"/><circle cx="360" cy="280" r="5"/><circle cx="400" cy="280" r="5"/></g>
<g fill="#d3d9de" stroke="#8f999f" stroke-width="2"><circle cx="80" cy="140" r="13"/><circle cx="120" cy="140" r="13"/><circle cx="160" cy="140" r="13"/><circle cx="200" cy="140" r="13"/><circle cx="240" cy="140" r="13"/><circle cx="280" cy="140" r="13"/><circle cx="320" cy="140" r="13"/><circle cx="360" cy="140" r="13"/><circle cx="400" cy="140" r="13"/>
<circle cx="80" cy="200" r="13"/><circle cx="120" cy="200" r="13"/><circle cx="160" cy="200" r="13"/><circle cx="200" cy="200" r="13"/><circle cx="240" cy="200" r="13"/></g>
<path d="M280 200H400" stroke="#d3d9de" stroke-width="12" stroke-linecap="round"/>
<g fill="#7a4f2a"><circle cx="80" cy="240" r="5"/><circle cx="120" cy="240" r="5"/><circle cx="160" cy="240" r="5"/><circle cx="200" cy="240" r="5"/><circle cx="240" cy="240" r="5"/><circle cx="280" cy="240" r="5"/><circle cx="320" cy="240" r="5"/><circle cx="360" cy="240" r="5"/><circle cx="400" cy="240" r="5"/></g>
</svg>"##;
