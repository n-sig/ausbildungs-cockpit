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
    out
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
