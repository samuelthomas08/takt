# Takt

[![Prüfung](https://github.com/samuelthomas08/takt/actions/workflows/ci.yml/badge.svg)](https://github.com/samuelthomas08/takt/actions/workflows/ci.yml)
[![Neueste Fassung](https://img.shields.io/github/v/release/samuelthomas08/takt?label=Fassung)](https://github.com/samuelthomas08/takt/releases/latest)
[![Lizenz: MIT](https://img.shields.io/badge/Lizenz-MIT-blue.svg)](LICENSE)
![Windows 10 und 11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4)

**Eine Done-Liste für deinen Arbeitstag.** Takt stoppt mit, woran du arbeitest, und zeigt im Kalender, welches Ticket du wann gemacht hast. Die Tickets kommen von deinem [YouTrack](https://www.jetbrains.com/youtrack/)-Board. Daneben gibt es den Tagesplan, der die offenen Tickets auf deine Arbeitszeit verteilt.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/gemacht-dunkel.png">
  <img src="docs/gemacht-hell.png" alt="Die Seite „Gemacht“: links die laufende Uhr und die Tickets, rechts der Kalender mit den gestoppten Zeiten">
</picture>

> **In English:** Takt is a small Windows desktop app that tracks the time you spend on YouTrack tickets and shows what you did when as a calendar, plus a day plan built from your board. Written in Rust with Dioxus. The interface is German.

## Was Takt kann

- **Mitstoppen statt planen.** Ein Klick oder Strg+K startet die Uhr auf einem Ticket. Im Kalender steht danach, was du wirklich gemacht hast.
- **Nachtragen und ändern mit der Maus.** Blöcke ziehen, verlängern, umhängen. Jede Änderung nimmt Strg+Z zurück.
- **Tagesplan aus dem Board.** Takt verteilt die offenen Tickets nach Termin, Priorität und Schätzung auf deine Arbeitszeit. Der Plan folgt der Uhr: Das laufende Ticket steht vorn, gestoppte Zeit ist sofort abgezogen.
- **Kleine Anzeige am Bildschirm.** Ist das Fenster zu, zeigt eine schwebende Pille die laufende Zeit in der Farbe des Projekts.
- **Eine Farbe je Projekt**, hell und dunkel nach der Einstellung von Windows.
- **Liest nur.** Takt ändert in YouTrack nichts. Gestoppte Zeiten bleiben auf deinem PC, der API-Schlüssel liegt in der Anmeldeinformationsverwaltung von Windows.
- **Klein.** Das Programm hat knapp 8 MB und braucht weder Electron noch ein Konto, zum Einrichten auch keine Adminrechte.
- **Updates in der App.** Gibt es eine neuere Fassung, steht das oben im Fenster. Ein Klick lädt sie und spielt sie ein.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/geplant-dunkel.png">
  <img src="docs/geplant-hell.png" alt="Die Seite „Geplant“: die offenen Tickets, auf die Arbeitszeit des Tages verteilt">
</picture>

<img src="docs/anzeige.png" alt="Die kleine Anzeige am Bildschirm: zugeklappt mit der Zeit, unter der Maus mit Ticket und Titel" width="560">

## Starten

1. Von der Seite [Releases](https://github.com/samuelthomas08/takt/releases/latest) `Takt-Setup` laden und öffnen.
2. „Einrichten“ wählen. Takt steht danach im Startmenü und startet.

<img src="docs/einrichten.png" alt="Das Fenster von Takt-Setup: links zwei Schalter und der Knopf „Einrichten“, rechts ein Tagesplan als Bild" width="720">

Das Setup legt Takt nur für dich an, unter `%LOCALAPPDATA%\Programs\Takt`, und braucht keine Adminrechte. Zwei Schalter entscheiden, ob Takt mit Windows startet und ob eine Verknüpfung auf dem Desktop liegt. Wer nichts einrichten will, nimmt die ZIP-Datei von derselben Seite: entpacken und `Takt.exe` öffnen, `WebView2Loader.dll` muss im selben Ordner liegen.

Takt braucht Windows 10 oder 11 mit der WebView2-Laufzeit, die bei Windows 11 dabei ist. Das Programm ist nicht signiert. Windows fragt deshalb beim ersten Start nach: „Weitere Informationen“ → „Trotzdem ausführen“. Wer lieber selbst baut, findet den Weg unter „Entwickeln“.

**Entfernen:** in Windows unter Einstellungen → Apps → Installierte Apps. Takt fragt, ob Einstellungen und gestoppte Zeiten bleiben sollen.

Beim ersten Start fragt Takt nach zwei Dingen:

1. **Adresse deines Boards**, zum Beispiel `https://youtrack.example.com/agiles/12-3/current`.
2. **API-Schlüssel.** Den legst du in YouTrack in deinem Profil unter „Kontosicherheit“ als neues Token an. Der Knopf „Schlüssel in YouTrack erstellen“ öffnet die Seite. Takt bewahrt den Schlüssel in der Anmeldeinformationsverwaltung von Windows auf, nie in einer Datei.

Mit „Mit Beispielen ansehen“ lässt sich alles ohne YouTrack ausprobieren.

**Umstieg von Tagwerk**, der früheren Fassung mit Anmeldefenster: Beim ersten Start übernimmt Takt Einstellungen und eigene Reihenfolge aus `%APPDATA%\Tagwerk`. Der alte Ordner bleibt, wie er ist. Das alte Programm kannst du danach deinstallieren.

## Updates

Takt fragt beim Start und danach alle sechs Stunden bei GitHub nach der neuesten Fassung. Gibt es eine, steht oben im Fenster „Update“ mit der Nummer. Unter Einstellungen → Updates steht, was neu ist. „Jetzt aktualisieren“ lädt das Setup, prüft Größe und Prüfsumme, schließt Takt, spielt die neue Fassung ein und startet sie wieder. Von selbst wird nichts eingespielt.

- Die Anfrage geht an `api.github.com` und enthält nichts über dich, dein Board oder deine Zeiten. Geladen wird nur von den Releases dieses Projekts.
- Der Schalter „Nach Updates suchen“ stellt die Suche ab. Von Hand geht sie weiter.
- Liegt Takt aus der ZIP-Datei in einem eigenen Ordner, landet die neue Fassung in demselben Ordner.

## Gemacht

Die Seite „Gemacht“ zeigt links die Uhr und rechts den Kalender mit allem, was gestoppt wurde.

- **Uhr starten:** auf den Pfeil vor einem Ticket klicken, oder mit Strg+K suchen und Enter drücken. Ein Stichwort ohne Ticket geht auch, zum Beispiel „Daily“.
- **Anhalten und weitermachen:** „Pause“ in der Karte oder die Taste P. Ein anderes Ticket zu starten beendet das laufende.
- **Nachtragen:** im Kalender über eine freie, vergangene Zeit ziehen und sagen, woran es war.
- **Ändern:** Blöcke verschieben, an Ober- und Unterkante ziehen oder anklicken und die Zeiten tippen. Dort lässt sich auch das Ticket ändern oder der Eintrag löschen. Gestoppte Zeit rastet auf fünf Minuten, Einträge überschneiden sich nie und liegen nie in der Zukunft.
- **Farben:** Jedes Projekt (der Teil der Ticketnummer vor dem Strich, etwa „APP“) hat eine eigene Farbe, im Kalender wie in den Listen. Ändern lässt sie sich unter Einstellungen → Tickets.
- **Unterbrechung:** War Takt oder der PC bei laufender Uhr aus, endet sie beim letzten Lebenszeichen. Ein Hinweis bietet an, sie stattdessen durchlaufen zu lassen.

Jede Änderung lässt sich mit Strg+Z zurücknehmen.

## Kleine Anzeige am Bildschirm

Steht das Fenster von Takt nicht vorn, schwebt eine kleine Anzeige über den anderen Fenstern, zuerst unten links über der Taskleiste. Sie bleibt auch, wenn das Fenster geschlossen ist.

- **Läuft die Uhr**, zeigt sie die gestoppte Zeit als Stunden und Minuten, etwa 1:07, in der Farbe des Projekts. Sonst zeigt sie mit einem Pausenzeichen, was heute schon gestoppt ist.
- **Maus darüber:** Sie klappt auf und nennt das Ticket, den Titel und seit wann die Uhr läuft.
- **Klick:** öffnet das Fenster wieder.
- **Ziehen:** verschiebt sie an einen anderen Platz, auch auf die Taskleiste. Takt merkt sich den Platz.
- **Rechtsklick:** „Takt öffnen“, „Pause“ oder „Weitermachen“, „Takt beenden“.

Das Schließen des Fensters beendet Takt deshalb nicht: Die Uhr läuft weiter. Ganz beenden lässt sich Takt über den Rechtsklick auf die Anzeige. Wer das nicht möchte, schaltet unter Einstellungen → Arbeitszeit „Im Hintergrund weiterlaufen“ aus. Dann gibt es keine Anzeige, und Schließen beendet Takt.

Bei einem Film, Spiel oder Vortrag im Vollbild blendet sich die Anzeige aus.

## Geplant

Die Seite „Geplant“ legt die offenen Tickets auf deine Arbeitszeit, immer ab jetzt. Sie folgt der Uhr:

1. Läuft die Uhr, steht ihr Ticket vorn, egal was die Reihenfolge sonst sagt. Sein Block reicht vom Start der Uhr bis dorthin, wo seine Schätzung aufgebraucht ist. Links steht dieselbe Karte wie auf „Gemacht“.
2. Steht die Uhr, zeigt die Karte links, womit es weitergeht, und startet die Uhr dafür. Das ist zuerst, was du auf „Als Nächstes“ gesetzt hast, dann das Ticket, an dem du zuletzt gestoppt hast, dann Tickets aus Spalten mit der Einstellung „Zuerst“, zum Beispiel „In Arbeit“.
3. Danach zählen Termine bis übermorgen, dann die Priorität, dann spätere Termine und zuletzt die Reihenfolge auf dem Board.
4. Eingeplant wird die Schätzung abzüglich der Zeit, die schon hineingeflossen ist: was in YouTrack erfasst oder in Takt gestoppt ist, je nachdem, was mehr ist. Gestoppte Zeit verkürzt den Plan also sofort und zählt nach dem Buchen in YouTrack nicht doppelt. Fehlt die Schätzung, nimmt Takt eine Stunde an und zeichnet den Block gestrichelt.

Blöcke lassen sich mit der Maus verschieben, an der Unterkante verlängern und abhaken. Der Block der laufenden Uhr bleibt, wo er ist.

Der Plan nimmt nichts an: Was gemacht ist, weiß nur die Uhr. Ein Ticket, an dem du ohne Uhr gearbeitet hast, bleibt mit seiner ganzen Zeit im Plan, bis du es abhakst oder die Zeit in YouTrack buchst.

| Kürzel | Wirkung |
| --- | --- |
| Strg+K | Suchen. Auf „Gemacht“ startet Enter die Uhr |
| P | Uhr anhalten oder weitermachen |
| Strg+Z | Letzte Änderung zurücknehmen |
| Strg+R, F5 | Board jetzt lesen |
| Strg+, | Einstellungen |
| D, W | Tages- und Wochenansicht |
| ←, →, T | Blättern, zurück zu heute |
| Alt+↑, Alt+↓ | Ausgewählten Block verschieben |

## Wenn Tickets oder Schätzungen fehlen

- **Schätzung fehlt:** Takt nimmt das Schätzfeld des Boards, sonst bekannte Namen wie „Estimation“ oder „Schätzung“. Heißt euer Feld anders, den Namen unter Einstellungen → Tickets eintragen.
- **Spalten, die nicht in den Plan sollen** (zum Beispiel „Warten“): unter Einstellungen → Tickets auf „Nicht einplanen“ stellen. Über die Suche lässt sich für solche Tickets trotzdem Zeit stoppen.
- **Schlüssel abgelehnt oder abgelaufen:** Der Hinweis oben führt zu Einstellungen → YouTrack. Dort einen neuen Schlüssel einfügen.

## Wo die Daten liegen

Unter `%APPDATA%\Takt`:

| Datei | Inhalt |
| --- | --- |
| `times.json` | Gestoppte Zeiten, ein Eintrag je Zeile. `times.sicherung.json` ist der letzte lesbare Stand davor |
| `state.json` | Einstellungen samt Farben der Projekte, zuletzt gelesene Tickets, eigene Eingriffe in den Plan |
| `window.json` | Lage des Fensters |
| `badge.json` | Platz der kleinen Anzeige am Bildschirm |

Der API-Schlüssel liegt bei Windows unter Anmeldeinformationsverwaltung → Windows-Anmeldeinformationen, im Eintrag mit „Takt“ im Namen. „Trennen“ in den Einstellungen löscht ihn und die gelesenen Tickets. Gestoppte Zeiten bleiben.

## Entwickeln

Takt ist in Rust geschrieben. Die Oberfläche entsteht mit [Dioxus](https://dioxuslabs.com) und wird von der WebView2-Ansicht gezeichnet, die Windows mitbringt. Gebraucht wird nur [rustup](https://rustup.rs) und einmal die Werkzeugkette, die `rust-toolchain.toml` festlegt. Visual Studio ist nicht nötig.

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal --component clippy --component rustfmt
```

| Befehl | Zweck |
| --- | --- |
| `cargo run` | Takt zum Entwickeln starten |
| `cargo test --workspace` | Tests für Planung, Zeiterfassung und die YouTrack-Anbindung |
| `cargo clippy --workspace --all-targets` | Prüfung des Codes |
| `cargo fmt --all` | Einheitliche Form |
| `cargo build --release` | Fertiges Programm in `target\release`: `Takt.exe` und `WebView2Loader.dll` gehören zusammen |
| `cargo build --release -p takt-setup` | Danach: `Takt-Setup.exe`, in dem das eben gebaute Takt steckt |

**Aussehen ändern** (braucht Node.js): Die Klassen stehen in `src/ui`, die eigenen Regeln in `assets/tailwind.css`. Daraus entsteht `assets/app.css`, das ins Programm eingebettet wird. Nach jeder Änderung an Klassen:

```powershell
npm install
```

```powershell
npm run css
```

Klassennamen müssen im Quelltext ausgeschrieben sein. Zusammengesetzte Namen findet Tailwind nicht. Werte, die sich erst zur Laufzeit ergeben, gehören in `style`.

**Ganze App testen:** `npm run test:ui` nach `cargo build`. Der Lauf startet Takt unsichtbar gegen ein nachgebautes YouTrack (`test/ui/youtrack.mjs`) und steuert es fern. Dafür kennt das Entwicklerprogramm (nicht das fertige) ein paar Umgebungsvariablen:

| Variable | Wirkung |
| --- | --- |
| `TAKT_DATA` | Eigener Datenordner statt `%APPDATA%\Takt`. Die Marke oben links heißt dann „Testlauf“ |
| `TAKT_NOW` | Gestellte Uhr, zum Beispiel `2026-12-10T10:07:00`. Sie läuft von dort weiter |
| `TAKT_HIDDEN` | `1` hält das Fenster unsichtbar |
| `TAKT_SETUP` | Ordner, in dem Einrichten und Entfernen alles anlegen: Programm, Startmenü, Desktop. Windows erfährt nichts davon |
| `TAKT_UPDATE` | Adresse, unter der die Update-Suche statt GitHub fragt. Ohne sie sucht das Entwicklerprogramm nie |

**Einrichten und Updates testen:** `npm run test:setup` nach `cargo build` und `cargo build -p takt-setup`. Der Lauf richtet Takt in einem Testordner ein, lässt die App von einem nachgebauten GitHub eine neuere Fassung laden und einspielen und entfernt alles wieder.

Ein Schlüssel steht nur in einem Fall in einer Datei: in einem Testlauf gegen ein YouTrack auf dem eigenen Rechner. Für jede andere Adresse gilt auch im Testlauf die Anmeldeinformationsverwaltung.

**Aufbau:**

- `core/` enthält alles ohne Oberfläche: Planung (`planner.rs`, `day.rs`), Zeiterfassung (`track.rs`), YouTrack (`youtrack.rs`, `fields.rs`), die Update-Suche (`update.rs`) und Beispieldaten.
- `src/` ist das Programm: Zustand und Abläufe (`store.rs`), Dateien und Schlüssel (`files.rs`), Windows (`system.rs`, `window.rs`), die kleine Anzeige am Bildschirm (`badge.rs`), Einrichten und Entfernen (`setup.rs`) und die Oberfläche in `src/ui`.
- `setup/` ist `Takt-Setup.exe`: Es trägt das fertige Takt in sich, packt es aus und startet es mit `--einrichten`. Das Fenster des Setups ist also Takt selbst.
- `assets/` enthält Stylesheet, Schrift, Symbol und `page.js`, das einzige JavaScript: Es reicht Tasten und Mausbewegungen weiter, die die Oberfläche sonst nicht erreichen.
- `vendor/` enthält `WebView2Loader.dll` und drei kleine angepasste Pakete, mit denen der Bau ohne Visual Studio gelingt. Die Gründe stehen in den Dateien selbst.

**Veröffentlichen:** Fassung in `Cargo.toml` hochzählen, den Abschnitt in `CHANGELOG.md` schreiben, dann ein Tag wie `v2.1.0` hochladen. `.github/workflows/release.yml` baut daraus Setup und ZIP-Datei und legt das Release an. Erst damit finden ältere Fassungen das Update.

## Lizenz

Takt steht unter der [MIT-Lizenz](LICENSE). Die Schrift [Geist](https://github.com/vercel/geist-font) steht unter der SIL Open Font License (`assets/fonts/LICENSE.txt`). `WebView2Loader.dll` stammt von Microsoft und gehört zur WebView2-Laufzeit.
