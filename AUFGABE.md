# Bonus-Aufgabe: Dein eigener Telegram-Bot

**Bau dir einen Telegram-Bot, der Fotos, Sprachnachrichten, Dateien und Notizen von deinem Handy in dein Cockpit bringt.**

Es gibt keine Schritt-für-Schritt-Anleitung. Du entscheidest, wie dein Bot aussieht und was er kann. Eine KI darf dir beim Bauen helfen, aber was davon in deinen Bot kommt, bestimmst du.

← [Zurück zur Anleitung](README.md)

## Aufbau

```text
Telegram  →  dein Bot  →  deine Kopie auf GitHub  →  Cockpit
```

Bot und Cockpit sprechen nie direkt miteinander. Beide arbeiten mit deiner Kopie auf GitHub: Was dein Bot in einen Ordner legt, zeigt das Cockpit unter **Notizen**. Neue Dateien erscheinen, wenn du ins Cockpit-Fenster zurückwechselst, spätestens nach F5.

Das Cockpit zeigt Fotos und PDFs an und spielt Sprachnachrichten ab. Textnotizen (`.md`) machst du dort mit einem Klick zum Eintrag im Berichtsheft. Steht im Dateinamen ein Datum wie `2026-09-26`, findest du die Datei auch im Berichtsheft am Material-Knopf des Tages. Folgt die Uhrzeit direkt dahinter (`2026-09-26_143005.jpg`), sortiert das Cockpit nach ihr.

## 5 feste Regeln

1. **Nutze die Ordner des Cockpits** oder neue Ordner (siehe unten).

   | Ordner in deiner Kopie | Filter unter Notizen |
   |---|---|
   | `05_Transfer_Inbox` | Inbox |
   | `04_Assets_Screenshots` | Bilder |
   | `02_Berufsschule` | Schule |
   | `03_Betrieb_Notizen` | Betrieb |

2. **Nie in `01_Berichtsheft/` oder in Dateien im Hauptordner schreiben.** Dort arbeitet das Cockpit selbst.
3. **Jeder Dateiname nur einmal**, zum Beispiel `2026-09-26_143005.jpg`. Keine Doppelpunkte, keine Zeichen `\ / * ? " < > | #` und kein Punkt am Anfang. Sonst kann Windows die Datei nicht anlegen oder das Cockpit blendet sie aus. Gibt es den Namen im Ordner schon, lehnt GitHub die Datei ab.
4. **Nur du darfst deinen Bot benutzen.** Sonst kann jeder, der ihn findet, in deine Kopie schreiben.
5. **Tokens gehören nie ins Repository.** Ist doch einer hineingeraten: Token sofort löschen und einen neuen erstellen.

## Neue Ordner

- GitHub kennt keine leeren Ordner. Ein Ordner entsteht erst mit seiner ersten Datei. Soll er leer bleiben, legst du eine leere `.gitkeep` hinein. Das Cockpit blendet sie aus.
- Neue Ordner zeigt das Cockpit von selbst: Ein neuer Ordner im Hauptordner bekommt unter Notizen einen eigenen Filter. Unterordner, zum Beispiel `02_Berufsschule/LF_03`, erscheinen bei ihrem Hauptordner.
- Ordnernamen am besten nur aus A–Z, a–z, 0–9, `_` und `-` (keine Umlaute, kein ß, kein Punkt am Anfang).

## Was du brauchst

- einen Bot-Token von **@BotFather** in Telegram
- deine Telegram-User-ID
- einen eigenen GitHub-Token für den Bot: Fine-grained, nur für deine Kopie, **Contents: Read and write**. So kannst du ihn einzeln löschen.
- einen Suchbegriff für dich und deine KI: *GitHub REST API – Create or update file contents*

## Ausbaustufen

| Stufe | Dein Bot kann … |
|---|---|
| Bronze | … ein Foto vom Handy in `05_Transfer_Inbox` ablegen, und du siehst es im Cockpit. |
| Silber | … dich per Knopf den Zielordner wählen lassen und auch Dokumente und Textnotizen annehmen. |
| Gold | … etwas mit KI: Sprachnachricht oder Foto in Text umwandeln, den passenden Ordner vorschlagen oder eine eigene Idee umsetzen. |
| Platin | … rund um die Uhr auf einem Server laufen. |

## Wo der Bot läuft

- **Auf deinem PC:** Hier baust und testest du am schnellsten. Der Bot läuft aber nur, solange dein PC an ist. Leg ihn in einen eigenen Ordner, nicht in den Ordner deiner Kopie. Sonst holt der Starter des Cockpits keine Änderungen mehr.
- **Auf einem Server** (VPS, Raspberry Pi oder Homelab): Der Bot läuft rund um die Uhr. Das Foto aus der Bahn landet in deiner Kopie, auch wenn dein PC aus ist.

> [!TIP]
> Dein Bot kann neue Nachrichten selbst bei Telegram abholen („Long Polling“). Dann braucht dein Server keinen offenen Port.

## Mit KI bauen

1. **Erst das Ziel, dann der Code.** Gib der KI diese Aufgabe und lass sie zuerst einen Plan machen.
2. **Kleine Schritte.** Nach jedem Schritt testen.
3. **Nichts übernehmen, was du nicht verstehst.** Frag so lange nach, bis du es erklären kannst.

Dein Start-Prompt, zum Kopieren in die KI deiner Wahl:

```text
Ich baue meinen ersten Telegram-Bot und möchte dabei alles verstehen.

Ziel: Der Bot nimmt Fotos, Dateien und Notizen von meinem Handy an und legt sie in mein GitHub-Repository benutzername/ausbildung. Mein Ausbildungs-Cockpit zeigt sie von dort aus an.

Regeln:
- Ordner: 02_Berufsschule, 03_Betrieb_Notizen, 04_Assets_Screenshots, 05_Transfer_Inbox oder neue Ordner (nur A–Z, a–z, 0–9, _ und -)
- Nie in 01_Berichtsheft/ oder in Dateien im Hauptordner schreiben
- Jeder Dateiname nur einmal, zum Beispiel 2026-09-26_143005.jpg (keine Doppelpunkte, keine Zeichen \ / * ? " < > | #, kein Punkt am Anfang)
- Nur meine Telegram-User-ID darf den Bot benutzen
- Keine Tokens im Code oder im Repository

Mach zuerst einen Plan mit kleinen Schritten. Frag mich, welche Programmiersprache ich nehmen möchte und wo der Bot laufen soll. Erklär mir jeden Schritt, bevor wir ihn bauen.
```

## Wann du fertig bist

Das entscheidest du selbst.

- [ ] Ich schicke etwas vom Handy und sehe es im Cockpit.
- [ ] Nur ich kann meinen Bot benutzen.
- [ ] In meinem Repository liegt kein Token, auch nicht in einem alten Commit.
- [ ] Ich kann in zwei Minuten erklären, wie mein Bot funktioniert.
- [ ] Ich habe schon eine Idee, was er als Nächstes können soll.
