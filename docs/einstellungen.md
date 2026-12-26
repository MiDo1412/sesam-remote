# Einstellungen vorgeben

Die IT kann jede Einstellung von Sesam vorgeben, per Datei (Intune, Gruppenrichtlinie, Skript) oder über die
[Sesam-Verwaltung](verwaltung.md). Es gibt zwei Arten:

- **`settings` (fest):** gilt immer und ist in Sesam gesperrt. Die Einstellungen zeigen, dass die IT sie vorgibt.
- **`defaults` (Vorgabe):** gilt, solange die Person nichts anderes gewählt hat. Ändert die IT die Vorgabe später,
  folgt Sesam ihr, sofern die Person den Wert nicht selbst geändert hat.

Sesam prüft jeden Wert. Unbekannte Schlüssel und ungültige Werte übergeht Sesam und meldet sie unter
Einstellungen › Allgemein und, mit Sesam-Verwaltung, unter «Geräte».

## Datei

```json
{
  "format": "sesam-settings-1",
  "settings": { "updates.auto": false, "onlineProbe": false },
  "defaults": { "appearance": "auto", "terminal.fontSize": 14 }
}
```

| System | Ort (nur Administratoren können ihn schreiben) |
|---|---|
| Windows | `%ProgramFiles%\Sesam Remote\settings.json` |
| macOS | `/Library/Application Support/Sesam Remote/settings.json` |
| Linux | `/etc/sesam-remote/settings.json` |
| iPad, iPhone | App-Konfiguration der Geräteverwaltung, Schlüssel `settings` (String), Wert: der ganze Inhalt der Datei |

Sesam liest die Datei beim Start. Mit Sesam-Verwaltung kommen deren Einstellungen beim Start und alle 15 Minuten
dazu; nennen Datei und Verwaltung denselben Schlüssel, gilt die Datei. Kommt eine Änderung während Sesam läuft, wirken
Erscheinungsbild und Shell-Einstellungen sofort, die Sprache beim nächsten Start.

**Windows mit Intune** (Plattformskript als System):

```powershell
$d = Join-Path $env:ProgramFiles 'Sesam Remote'
New-Item -ItemType Directory -Path $d -Force | Out-Null
@'
{ "format": "sesam-settings-1", "settings": { "updates.auto": false } }
'@ | Set-Content -Path (Join-Path $d 'settings.json') -Encoding UTF8
```

**macOS** (Shellskript als root): Datei nach `/Library/Application Support/Sesam Remote/settings.json` schreiben,
`chmod 644`.

## Schlüssel

| Schlüssel | Werte | In Sesam |
|---|---|---|
| `appearance` | `auto`, `light`, `dark` | Allgemein › Erscheinungsbild |
| `language` | `auto`, `de`, `en` | Allgemein › Sprache |
| `systemKeys` | `remote`, `fullscreen`, `local` | Allgemein › Windows- bzw. Mac-Tastenkombinationen |
| `onlineProbe` | `true`, `false` | Allgemein › Erreichbarkeit anzeigen |
| `confirmDisconnect` | `true`, `false` (Standard) | Allgemein › Vor dem Trennen nachfragen |
| `editor` | `sesam`, `system`, `custom` | Allgemein › Bearbeiten mit |
| `editorPath` | Pfad zum Programm (bei `custom`) | Allgemein › Bearbeiten mit |
| `trashDays` | `1`, `3`, `7`, `14`, `30` | Allgemein › Papierkorb auf dem Server |
| `trashMaxMb` | `100`, `500`, `2000`, `10000` | Allgemein › Papierkorb höchstens |
| `files.archiveFormat` | `zip`, `tar.gz`, `tar.xz`, `tar.bz2`, `tar.zst`, `tar`, `7z` | Allgemein › Dateien › Archivformat |
| `files.archiveLevel` | `fast`, `normal`, `best` | Allgemein › Dateien › Komprimierung |
| `files.extract` | `auto`, `folder`, `here` | Allgemein › Dateien › Entpacken |
| `files.showFree` | `true`, `false` | Allgemein › Dateien › Freien Speicher anzeigen |
| `terminal.theme` | ID des Farbschemas, z. B. `auto`, `sesam-dark`, `powershell` | Shell › Farbschema |
| `terminal.fontSize` | 8 bis 32 | Shell › Schriftgrösse |
| `terminal.fontFamily` | Name der Schrift, leer = passend zum Design | Shell › Schriftart |
| `terminal.rightClickCopy` | `true`, `false` | Shell › Rechtsklick kopiert |
| `terminal.memory` | `true`, `false` | Shell › Shell-Ausgaben merken |
| `terminal.memoryDays` | `7`, `30`, `90`, `365` | Shell › Aufbewahren |
| `terminal.notify` | `true`, `false` | Shell › Melden, wenn eine Shell fertig ist |
| `terminal.highlight` | `true`, `false` | Shell › Fehler und Warnungen hervorheben |
| `terminal.highlightRules` | Liste `{"pattern": "regulärer Ausdruck", "color": "red"}`; Farben `red`, `yellow`, `green`, `blue`, `magenta`, `cyan`; fehlt = eingebaute Regeln | Shell › Regeln |
| `terminal.snippets` | Liste `{"name": "…", "text": "…", "group": "…", "os": "linux"}` (`group`, `os` optional); `{{Name}}` fragt nach einem Wert | Shell › Textbausteine für alle Verbindungen |
| `terminal.record` | `true`, `false` | Shell › SSH-Shells aufzeichnen |
| `terminal.recordDays` | `7`, `30`, `90`, `365` | Shell › Aufzeichnung › Aufbewahren |
| `terminal.profiles` | Liste von Profilen wie in Sesam | Terminal |
| `terminal.defaultProfile` | ID eines Profils | Terminal |
| `terminal.profileThemes` | Profil-ID → Design-ID, z. B. `{"pwsh": "powershell"}` | Terminal › Design je Profil |
| `terminal.themes` | Liste von Windows-Terminal-Schemata (wie Sesam sie unter Farbschema › Exportieren ausgibt); in Sesam heissen sie `it:<name>` und kommen zu den Designs dazu | Shell › Farbschema |
| `terminal.memoryExclude` | Liste von Verbindungs-IDs, deren Ausgaben Sesam nie merkt | Shell › Gedächtnis für diese Verbindung |
| `ai.model` | Modellname, leer = Standard | Shell › Fehler erklären |
| `ai.url` | leer oder `http(s)://…` | Shell › Fehler erklären › Eigenes |
| `security.lockMinutes` | `0` (nie), `5`, `10`, `15`, `30`, `60` | Sicherheit › Sesam sperren nach |
| `pulse.minutes` | 0 bis 10080; `0` = nur auf Knopfdruck | Funktionen › Zustand der Server prüfen |
| `pulse.diskLimit` | 50 bis 99 (Prozent) | Funktionen › Platte warnt ab |
| `pulse.notify` | `true`, `false` | Funktionen › Probleme melden |
| `tasks.run` | `true`, `false` | Funktionen › Aufgaben ausführen |
| `tasks.list` | Liste `{"name": "…", "command": "…", "group": "…", "repeat": "daily", "time": "08:00"}`; `repeat` = `daily`, `weekdays`, `weekly` (`day` 1–7), `minutes` (`minutes` ab 5); `notify` = `error`, `change`, `always`, `never`; `catchUp`, `off` = `"true"`. Alle Werte als Text | Funktionen › Aufgaben |
| `features.containers` | `true`, `false` | Funktionen › Container |
| `features.ports` | `true`, `false` | Funktionen › Ports und Tunnel |
| `features.assistant` | `true`, `false` | Funktionen › Assistent |
| `assistant.read` | Liste von Verbindungs-IDs, deren letzte Shell-Zeilen der Assistent bekommt; `[]` = bei keiner | Shell › Assistent › Shell mitlesen |
| `features.kubernetes` | `true`, `false` | Funktionen › Kubernetes |
| `features.mosh` | `true`, `false` | Funktionen › Mosh |
| `features.telnet` | `true`, `false` | Funktionen › Telnet |
| `features.serial` | `true`, `false` | Funktionen › Serielle Konsole |
| `features.share` | `true`, `false` | Funktionen › Gemeinsame Sitzung |
| `features.cloud` | `true`, `false` | Funktionen › Maschinen aus der Cloud |
| `cloud.minutes` | 0 bis 10080; `0` = nur auf Knopfdruck | Funktionen › Abgleichen |
| `cloud.sources` | Liste `{"id": "prod", "name": "Produktion", "kind": "hetzner"}`; `kind` = `hetzner`, `proxmox`, `aws`, `azure`, `openstack`; je nach Anbieter `url`, `account`, `tenant`, `region`, `fingerprint`; dazu `group`, `user`, `address` = `private`, `remove` = `"true"`. Ohne Geheimnis, das trägt jede Person einmal ein | Funktionen › Quellen |
| `updates.auto` | `true`, `false` | Über Sesam › Automatisch aktualisieren (die Windows-Richtlinie `AutoUpdate` geht vor) |

Nicht vorgebbar sind Werte mit Geheimnissen: Passwörter, der API-Schlüssel für «Fehler erklären», die Tresor-Datei
und der Abgleich zwischen Geräten (beides braucht ein Passwort der Person).

Jede neue Einstellung kommt in `src-tauri/src/policy.rs` (`KEYS`), `src/policy.ts` (`CONTROLS`), die Liste in
`manager/src/ui.html` (`SETTINGS`) und die Tabelle oben. `scripts/settings.test.mjs` prüft das in CI: Speichert
Sesam etwas Neues in `localStorage` oder in `sesam.app`/`sesam.terminal`, ohne dass es vorgebbar ist, schlägt der
Test fehl. Reine Bedienzustände (Fenstergrösse, Verlauf) stehen dort in `UI_STATE`.
