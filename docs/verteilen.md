# Verbindungen weitergeben und in Firmen verteilen

Sesam kann Verbindungen ohne Passwörter als Datei exportieren und wieder einlesen. Dieselbe Datei kann die IT auf
viele Computer verteilen (Intune, Jamf, Gruppenrichtlinie, Skript): Sesam übernimmt sie bei jedem Start, hält sie
aktuell und entfernt, was aus der Datei verschwindet. Code: `src-tauri/src/managed.rs`.

| Weg | Wofür | Passwörter |
|---|---|---|
| **Exportieren / Importieren** (Ablage › Exportieren …, Menü einer Gruppe, Befehlspalette) | Verbindungen an Kolleginnen weitergeben, Vorlage für die IT | nie in der Datei |
| **Von der IT verteilt** (Ordner bzw. Richtlinie, siehe unten) | Gleiche Verbindungen auf allen Firmengeräten | nie in der Datei; jeder setzt seine eigenen |
| Sicherung (Einstellungen › Zugangsdaten › … › Sicherung erstellen, `.sesam`) | eigene Geräte, Umzug | verschlüsselt mit eigenem Passwort |

## Dateiformat `sesam-connections-1`

JSON, UTF-8. Am einfachsten in Sesam einrichten und exportieren; die Datei enthält dann nur, was vom Standard abweicht.

```json
{
  "format": "sesam-connections-1",
  "groups": [{ "name": "Server", "color": "blue" }],
  "connections": [
    { "id": "ts-01", "name": "Terminalserver", "address": "ts01.firma.local", "group": "Server",
      "rdpPort": 3389, "rdpDomain": "FIRMA", "rdpUser": "%USERNAME%", "rdpGateway": "rdg.firma.ch" },
    { "id": "web-01", "name": "Webserver", "address": "web01.firma.ch", "group": "Server",
      "sshPort": 22, "defaultView": "shell" }
  ]
}
```

- **`format`**: Pflicht. Eine neuere Version (`sesam-connections-2` …) meldet eine ältere Sesam-Version als «bitte aktualisieren».
- **`id`**: empfohlen, Buchstaben, Ziffern und `-`, höchstens 64 Zeichen. Fehlt sie, bildet Sesam eine feste ID aus Name
  und Adresse; ändert sich eines davon, gilt die Verbindung dann als neu.
- **Felder**: dieselben wie in der Bibliothek (`library.rs`, `Connection`, Namen in camelCase), z. B. `name`, `address`,
  `group`, `os`, `vncPort`, `sshPort`, `rdpPort`, `ftpPort`, `telnetPort`, `serial` (`"COM3 9600 8N1 none"`), `mosh`, `user`, `rdpUser`, `rdpDomain`, `rdpGateway`, `jumpHost`,
  `forwards`, `defaultView`, `sharedClipboard`, `startupCommand` (Befehle nach dem Anmelden, eine Zeile je Befehl;
  nur aus verteilten Dateien und der Sesam-Verwaltung, «Importieren» lässt sie weg).
  Für RDP ausserdem `rdpPerformance` (`""`, `balanced`, `low`),
  `rdpScale` (0 = wie das Gerät, sonst 100–500), `rdpKeyboardLayout` (Windows-Layout-ID wie `00000807`, leer = wie das
  Gerät), `rdpClientName`, `rdpStartProgram`, `rdpStartDir`, `rdpLoadBalance` (Verbindungsbroker), `rdpPrinters`
  (`""`, `default`, `all`), `rdpSmartcard`, `rdpDrives` (nur Windows), `rdpClipboard` (`""`, `toRemote`,
  `fromRemote`), `rdpAllMonitors`, `rdpTimeZone`, `rdpMicrophone`. **Dienste, die nicht genannt sind, sind aus** (keine Ports = keine
  Dienste); ist nur `rdpPort` genannt, öffnet der Desktop per RDP.
- **Nie in der Datei** (werden beim Einlesen ignoriert): Passwörter, Schlüssel, zugewiesene Zugangsdaten
  (`credentialId` …), zuletzt benutzt, eigenes Bild. Ein Export lässt dazu den lokalen Ordner (`sharedFolder`) weg.
- **Platzhalter** in allen Texten, pro Benutzer aufgelöst: `%USERNAME%`, `%USERDOMAIN%` (Windows), `%USERPRINCIPALNAME%`
  (Windows mit AD/Entra, z. B. `anna@firma.ch`). Unbekannte bleiben stehen.
- Höchstens 5000 Verbindungen je Datei, 8 MB.
- Ein Export enthält Platzhalter schon aufgelöst und eigene Werte (etwa den eigenen Benutzernamen). Für die Verteilung
  deshalb die Originaldatei pflegen oder den Export danach von Hand anpassen.

## Importieren (von Hand)

Ablage › Importieren … › «Datei wählen» nimmt Sesam-Exporte wie `.rdp`-Dateien und SSH-Konfigurationen: Auswahlliste,
was schon da ist, ist abgewählt. Aus einer fremden Datei kommen Agent-Weiterleitung, lokaler Ordner, «Alle Laufwerke»
und Smartcards nie mit (präparierte .rdp-Dateien sind ein bekannter Angriffsweg);
Verbindungen mit Port-Weiterleitungen sind in der Liste markiert. Danach sind es eigene Verbindungen.

## Von der IT verteilt

Sesam liest beim Start jede `*.json` in diesem Ordner (nur mit Administratorrechten beschreibbar):

| System | Ort |
|---|---|
| Windows | `%ProgramFiles%\Sesam Remote\managed\` – oder die Richtlinie `HKLM\Software\Policies\Sesam Remote` › `ManagedConnections` (REG_SZ): Pfad zu einer Datei oder einem Ordner, auch auf einer Freigabe (`\\server\it$\sesam\firma.json`). Die Richtlinie ersetzt den Standardordner. |
| macOS | `/Library/Application Support/Sesam Remote/managed/` |
| Linux | `/etc/sesam-remote/managed/` |
| iPad, iPhone | App-Konfiguration der Geräteverwaltung (Managed App Configuration), Schlüssel `connections`, Typ String, Wert: der ganze Inhalt der Datei |

Was dann gilt:

- **Neu, geändert, entfernt**: Neue Einträge kommen dazu, geänderte werden nachgeführt, Einträge, die aus der Datei
  verschwinden (oder deren Datei gelöscht wird), verschwinden samt dazu gespeicherten Passwörtern. Eigene Verbindungen
  der Benutzer bleiben unberührt.
- **Gesperrt ist, was die Datei setzt.** Felder, die in der Datei stehen, sind im Formular gesperrt und werden beim
  Speichern beibehalten. Was die Datei offen lässt (etwa `user`), setzt jeder selbst; das bleibt über Starts erhalten.
  So kann die IT Adresse und Ports vorgeben und den Benutzernamen den Leuten überlassen, oder ihn mit `%USERNAME%` setzen.
- **Zugangsdaten** weisen die Benutzer selbst zu (Einstellungen › Zugangsdaten), Passwörter geben sie beim ersten
  Verbinden ein. Verteilte Verbindungen haben in der Bibliothek ein Schloss; «Löschen» gibt es für sie nicht.
- **Fehler**: Eine Datei, die sich nicht lesen lässt, lässt ihre Verbindungen stehen, wie sie waren (lieber veraltet
  als weg). Ungültige Einträge werden übersprungen. Was ankam und was nicht, steht in Einstellungen › Zugangsdaten
  unter «Von der IT verteilt» und im Diagnose-Log (`sesam.log`).
- **Abgleich zwischen Geräten** nimmt verteilte Verbindungen nicht mit; jedes Gerät bekommt sie von der IT.
- Änderungen an der Datei gelten beim nächsten Start von Sesam.

## Intune

### Windows

Sesam selbst: MSI wie in `docs/intune.md`. Für die Verbindungen eine zweite Win32-App oder ein Plattformskript:

```powershell
# Install-SesamVerbindungen.ps1, als System ausführen
$dir = Join-Path $env:ProgramFiles 'Sesam Remote\managed'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
Copy-Item -Path "$PSScriptRoot\firma.json" -Destination $dir -Force
```

Erkennung: Datei `%ProgramFiles%\Sesam Remote\managed\firma.json` vorhanden (bei neuer Fassung «Geändert am» oder
eine Versionsnummer im Dateinamen). Deinstallation: Datei löschen, dann verschwinden die Verbindungen beim nächsten Start.

Zentral auf einer Freigabe statt auf jedem Gerät: Richtlinie per Einstellungskatalog/OMA-URI oder Skript setzen,

```powershell
New-Item -Path 'HKLM:\Software\Policies\Sesam Remote' -Force | Out-Null
Set-ItemProperty -Path 'HKLM:\Software\Policies\Sesam Remote' -Name ManagedConnections -Value '\\fs01\it$\sesam\firma.json'
```

dann ändert die IT nur noch die Datei auf der Freigabe. Ist die Freigabe beim Start nicht erreichbar, bleibt der letzte Stand.

### macOS

Shell-Skript (Geräte › macOS › Skripts, als root):

```sh
#!/bin/sh
dir="/Library/Application Support/Sesam Remote/managed"
mkdir -p "$dir"
cat > "$dir/firma.json" <<'JSON'
{ "format": "sesam-connections-1", "connections": [ … ] }
JSON
chmod 644 "$dir/firma.json"
```

### iPad und iPhone

Apps › App-Konfigurationsrichtlinien › Hinzufügen › Verwaltete Geräte, App «Sesam Remote», Konfigurationsdesigner:
Schlüssel `connections`, Typ «Zeichenfolge», Wert: Inhalt der exportierten Datei. Die App muss über Intune
(VPP/Apple Business Manager) zugewiesen sein; sonst gibt iOS ihr die Konfiguration nicht. Noch nicht auf einem
verwalteten Gerät geprüft.

### Linux

Datei per Konfigurationsverwaltung (Ansible, Puppet, Paket) nach `/etc/sesam-remote/managed/` legen.

## Zentral verwalten

Statt Dateien zu verteilen, kann die IT die [Sesam-Verwaltung](verwaltung.md) betreiben: Pakete je Entra-Gruppe oder
Person in einer Web-Oberfläche, signiert ausgeliefert, mit Geräteübersicht. Beides lässt sich kombinieren.
