# Ausbildungs-Cockpit

Berichtsheft, Notizen und Programmieren lernen für die IT-Ausbildung. Das Cockpit läuft in deinem Browser, alles Geschriebene landet als normale Dateien in deinem eigenen, privaten GitHub-Repository.

**[Demo ausprobieren](https://n-sig.github.io/ausbildungs-cockpit/)**: ohne Anmeldung, alles bleibt in deinem Browser.

> [!TIP]
> **Bonus-Aufgabe:** Bau dir einen eigenen Telegram-Bot, der Fotos, Sprachnachrichten und Notizen von deinem Handy in dein Cockpit bringt. → [Zur Aufgabe](AUFGABE.md)

## Funktionen

**Berichtsheft**
- Pro Tag Einträge mit Stunden, dazu Betrieb, Schule, Urlaub, Feiertag oder Krank. Der Balken oben zeigt, wie viele Stunden die Woche hat und welche Tage noch offen sind.
- Beim Tippen schlägt das Cockpit vor, was du schon mal eingetragen hast, samt Stunden vom letzten Mal.
- Fügst du mehrere Zeilen auf einmal ein, fragt das Cockpit, ob daraus einzelne Einträge werden oder ein Eintrag. Stunden in der Zeile („2 h | Drucker eingerichtet“) gelten, sonst die aus dem Stundenfeld. Stunden, die sich nicht lesen lassen, markiert das Cockpit, statt still 1 h einzutragen.
- Ein Klick auf einen Eintrag (oder **Enter**, **F2**) öffnet ihn zum Bearbeiten. Über **…** verschiebst du ihn auf einen anderen Tag oder löschst ihn; **Rückgängig** (auch **Strg + Z**) holt ihn zurück.
- „Thema der Woche“ für den ausführlichen Bericht. Darunter hängen **Anlagen**: Fotos, PDFs oder Notizen. Über **Anlage hinzufügen** wählst du sie aus deinen Notizen oder lädst sie vom PC hoch. Du kannst eine Datei auch auf die Themenkarte ziehen oder ein Bild mit **Strg + V** ins Thema einfügen. Bilder landen in `04_Assets_Screenshots`, alles andere in `03_Betrieb_Notizen`, bis 25 MB je Datei. Im Ausdruck stehen die Anlagen als nummerierte Liste.
- **Woche abschließen** zeigt vorher, was noch fehlt, und springt mit einem Klick dorthin. Urlaub, Feiertag und Krank zählen als erfüllt.
- **← / →** blättern außerhalb von Textfeldern durch die Wochen.
- **Material zum Tag:** Trägt eine Datei unter Notizen das Datum eines Tages im Namen, zum Beispiel ein Foto vom Handy-Bot, zeigt der Tag einen kleinen Knopf mit der Anzahl. Dahinter stehen die Dateien des Tages nach Uhrzeit, Dateien aus den 7 Tagen davor und danach und eine Suche über alle Notizen. Mit einem Klick wird eine Datei zum Eintrag an diesem Tag oder zur Anlage im Thema der Woche.
- Die Jahresleiste zeigt, welche Wochen fertig sind und welche fehlen.
- Drucken als Ausbildungsnachweis oder als PDF speichern, Woche als Text kopieren.
- **Importieren:** Copilot-Prompt kopieren und in Copilot Chat einfügen, die Antwort einfügen oder als Datei laden (`.txt`, `.md`, `.docx`), Vorschau prüfen, mit **Strg + Enter** ergänzen, übernehmen oder zur passenden KW wechseln. Unter **Copilot-Prompt kopieren** kopierst du mit **Oder nur einen Teil kopieren** stattdessen einen Prompt nur für einen einzelnen Tag (Montag bis Freitag) oder nur fürs Thema der Woche. Übernommen wird, was in der Antwort steht; Tage und Thema, die darin fehlen, bleiben, wie sie sind. Mehrfach eingefügte Antworten zählen einmal. Übernommen wird immer als Entwurf. Gleich danach nimmt **Rückgängig** in der Meldung den Import wieder zurück. Links aus der Antwort werden keine Anlagen, sie stehen als Text im Thema. Mit **Prompt anpassen** änderst du den Prompt für die ganze Woche, und zwar für alle Wochen: Er liegt dann in deinem Repository unter `01_Berichtsheft/.copilot_prompt.md`, die Platzhalter `{kw}`, `{jahr}`, `{montag}`, `{freitag}`, `{beruf}`, `{ausbildungsjahr}`, `{sollzeit}`, `{fest}` und `{format}` füllt das Cockpit beim Kopieren aus, fehlt `{format}`, setzt es das Antwortformat vor die letzte Zeile, die mit „MEINE STICHPUNKTE“ beginnt, ohne solche Zeile ans Ende. Die Prompts für einen Tag und fürs Thema ändert das nicht, sie nutzen immer die Regeln des Standards. Ob du Copilot dafür nutzen darfst, klärst du mit deiner Ausbilderin oder deinem Ausbilder.

**Notizen**
- Mitschriften aus Schule und Betrieb als Markdown, dazu Bilder, PDFs und Sprachnachrichten.
- **Strg + V** irgendwo im Cockpit lädt einen Screenshot hoch (im Thema der Woche wird er gleich zur Anlage), Dateien ziehst du unter **Notizen** in die Liste.
- Volltextsuche, Inbox für alles vom Handy.
- Dateien umbenennen und in andere Ordner verschieben. Verweise in deinen Notizen und Anlagen in deinen Wochen werden im selben Schritt angepasst. Vor dem Löschen sagt das Cockpit, an welcher Woche die Datei noch als Anlage hängt.
- Links in Notizen öffnen die verlinkte Notiz oder Woche direkt im Cockpit, `#abschnitt` springt zur Überschrift.
- Aus jeder Notiz mit einem Klick einen Eintrag fürs Berichtsheft machen oder sie als Anlage an die gewählte Woche hängen.

**Lernen**: Programmieren in kleinen Schritten, mit Python und dem Pseudocode aus der Abschlussprüfung Teil 1 (AP1)
- Lernpfad mit 33 Lektionen in 11 Einheiten, von `print()` bis zu den typischen Prüfungsalgorithmen. Pseudocode in deutscher und englischer Schreibweise.
- Übungen zum Vorhersagen, Ordnen, Lücken füllen, Fehler finden und selbst schreiben. Dein Code läuft direkt im Browser und wird automatisch geprüft.
- Fehlermeldungen werden auf Deutsch erklärt.
- Karteikarten mit Wiederholung im richtigen Abstand, Spickzettel und eine Spielwiese zum Ausprobieren.
- Lernzeit mit einem Klick als Eintrag ins Berichtsheft.

## Grundprinzip

- **Deine Kopie:** Dieses Repository ist eine Vorlage. Du machst daraus eine eigene, private Kopie. Die Vorlage bleibt unverändert.
- **Deine Daten:** Alles liegt in deiner Kopie auf GitHub: Wochen als Markdown in `01_Berichtsheft/`, Einstellungen und Lernstand in `01_Berichtsheft/.cockpit.json`. Deshalb haben deine Geräte denselben Stand.
- **Der Start:** Der Starter öffnet das Cockpit unter `localhost:8137` in einem App-Fenster deines Browsers.
- **Keine fremden Server:** Das Cockpit spricht nur mit GitHub. Einzige Ausnahme: Für die Python-Übungen lädt es einmalig Python (Pyodide) von `cdn.jsdelivr.net`. Dein Code läuft abgeschottet im Browser, dabei werden keine Daten verschickt.

## Einrichten

Der Reihe nach, dauert etwa 15 Minuten.

1. **Eigene Kopie anlegen**

   Oben rechts **Use this template → Create a new repository**. Einen Namen wählen, zum Beispiel `ausbildung`, und **Private** einstellen.

2. **Git und Python installieren**

   Git von [git-scm.com](https://git-scm.com/download/win). Python von [python.org](https://www.python.org/downloads/windows/): den **Windows installer (64-bit)** nehmen und beim Installieren den Haken **Add python.exe to PATH** setzen.

   Danach ein **neues** PowerShell-Fenster öffnen und prüfen. Beide Befehle müssen eine Versionsnummer zeigen:

   ```powershell
   git --version
   python --version
   ```

3. **Kopie auf das Gerät holen**

   In PowerShell eingeben, vorher `benutzername/ausbildung` durch deine Kopie ersetzen:

   ```powershell
   git clone https://github.com/benutzername/ausbildung.git "$HOME/ausbildung"
   ```

   Beim ersten Mal öffnet sich ein GitHub-Anmeldefenster, dort anmelden. Der Befehl legt den Ordner in deinem Benutzerordner an. Nicht nach OneDrive, auf den Desktop oder in „Dokumente“ klonen.

4. **Token erstellen**

   Ein Token ist ein Zugangscode für GitHub, der nur für deine Kopie gilt. Behandle ihn wie ein Passwort.
   - GitHub → Profilbild → **Settings → Developer settings → Personal access tokens → Fine-grained tokens → Generate new token**
   - Token name: zum Beispiel `Cockpit Laptop`. Expiration: länger als die voreingestellten 30 Tage, zum Beispiel ein Jahr.
   - Repository access: **Only select repositories** → deine Kopie
   - Permissions: **Contents → Read and write**
   - Den Token sofort im Passwortmanager speichern. GitHub zeigt ihn nur einmal.

5. **Starten**

   Im Ordner deiner Kopie `start_cockpit.cmd` doppelklicken. Beim ersten Start legt der Starter das Desktop-Icon „Ausbildungs-Cockpit“ an, ab dann startest du darüber. Liegt schon ein Icon mit diesem Namen auf dem Desktop, etwa von einer älteren Kopie, lösch es vorher. Sonst startet es weiter die alte Kopie.

6. **Verbinden**

   Repository (`benutzername/ausbildung`) und Token eintragen, dann **Verbinden**. Danach trägst du in den **Einstellungen** (Zahnrad oben rechts) Name, Beruf, Betrieb, Ausbildungsbeginn und Sollstunden ein.

7. **Testen**

   Screenshot machen (**Win + Shift + S**), ins Cockpit klicken und **Strg + V** drücken. Das Bild öffnet sich unter Notizen und liegt auf GitHub in `04_Assets_Screenshots`.

### Weitere Geräte

Auf dem neuen Gerät die Schritte 2 bis 6 wiederholen, mit einem **eigenen Token** für dieses Gerät. Mehr ist nicht nötig: Wochen, Einstellungen und Lernstand kommen aus deiner Kopie.

## Ordner

| Ordner | Inhalt |
|---|---|
| `01_Berichtsheft/` | Wochenberichte und Einstellungen, legt das Cockpit selbst an |
| `02_Berufsschule/` | Mitschriften aus der Schule |
| `03_Betrieb_Notizen/` | Anleitungen aus dem Betrieb |
| `04_Assets_Screenshots/` | Bilder und Screenshots, Ziel für Strg + V |
| `05_Transfer_Inbox/` | Ablage vom Handy oder von anderen Geräten |

Eigene Ordner im Hauptordner zeigt das Cockpit unter Notizen mit an.

## Hinweise

- Immer über das Desktop-Icon starten. Dabei holt der Starter Änderungen aus deiner Kopie (`git pull`).
- Im Ordner deiner Kopie nichts von Hand ändern, löschen oder hinzufügen. Sonst holt der Starter keine Änderungen mehr. Dateien lädst du im Cockpit unter Notizen hoch.
- Das Cockpit speichert von selbst. Oben rechts steht „Gespeichert“ mit grünem Punkt, sobald alles auf GitHub liegt. Ohne Internet merkt es sich deine Einträge und lädt sie nach.
- Schreibst du auf zwei Geräten an derselben Woche, führt das Cockpit beides zusammen.
- Gerät verloren? Nur den Token dieses Geräts auf GitHub löschen. Der Token bleibt im Browser des jeweiligen Geräts und wird nur an GitHub gesendet.
- Sicherung: Deine Kopie auf GitHub ist die Sicherung. Für eine zusätzliche Kopie dort **Code → Download ZIP**.
- **Updates:** Gibt es eine neue Version, zeigt das Cockpit oben den Knopf **Update** mit der Versionsnummer. In den Einstellungen (Zahnrad) klickst du unter **Update** auf **Nach Updates suchen** und dann auf **Auf … aktualisieren**. Ersetzt werden nur die Dateien im Hauptordner (App, Starter, Anleitung), deine Ordner und Daten bleiben unberührt. Danach das Cockpit neu starten, deine anderen Geräte holen sich das Update beim nächsten Start. Bringt ein Update ein neues Symbol, zeigen Desktop-Icon und Taskleiste es ab dem nächsten Start. Es passiert nichts ohne deinen Klick, und es kommen nur veröffentlichte [Releases der Vorlage](https://github.com/n-sig/ausbildungs-cockpit/releases).

## Umstieg von Version 1

Beim ersten Start übernimmt Version 2 deine Berichtsheft-Wochen aus dem Browser und aus dem Auto-Sync-Entwurf (`01_Berichtsheft/.draft_active.json`), dazu Beruf, Betrieb, Ausbildungsbeginn und Sollstunden. Schon abgelegte Wochen bleiben, wie sie sind.

Version 2 ist bewusst schlanker: Wochenplaner, Stempeluhr, IHK-Fortschritt und eigene Reiter gibt es nicht mehr. Gelöscht wird dabei nichts, deine alten Daten bleiben in deinem Browser und in `.draft_active.json` erhalten.

## Technik

Das Cockpit ist in **Rust** geschrieben ([Leptos](https://leptos.dev), WebAssembly). Der Quellcode liegt in [`rust/`](rust/), gebaut wird im Ordner `rust/` (was dafür nötig ist, steht oben in `build.py`). `python build.py` erzeugt im Hauptordner `dropzone.html`, `cockpit_bg.wasm`, `python-runner.html` und `sw.js`. Dazu kommen der Starter `start_cockpit.cmd` und das Icon `app.ico`.
