# Konsole und KI-Assistenten

## Aus der Konsole oder einer anderen Software öffnen

Sesam lässt sich mit Parametern starten, zum Beispiel aus einer Dokumentations-, Ticket- oder Inventarsoftware, die für jedes Gerät ein «Remote-Werkzeug» aufruft. Läuft Sesam schon, öffnet sich die Verbindung als neuer Tab im offenen Fenster.

| System | Programm |
|---|---|
| Windows | `C:\Program Files\Sesam Remote\sesam-remote.exe` |
| macOS | `/Applications/Sesam Remote.app/Contents/MacOS/sesam-remote` |
| Linux (.deb) | `sesam-remote` |

**Kurz: `sesam`.** Unter Windows tippst du im Ausführen-Dialog (Win+R), in cmd oder PowerShell einfach `sesam`, ebenso unter Linux mit dem .deb-Paket. Das richtet die Installation selbst ein; ein Konsolenfenster, das schon vorher offen war, kennt den Befehl erst nach einem Neustart. Auf dem Mac und mit der AppImage richtest du ihn einmal unter *Einstellungen › Über › Befehl «sesam» im Terminal einrichten* ein. Die Konsole bleibt dabei frei: Sesam öffnet sein Fenster und gibt die Eingabe gleich zurück.

```
sesam
sesam "Büro-PC"
sesam --list
```

**Gespeicherte Verbindung** per Name oder ID:

```
sesam "Büro-PC"
sesam "Webserver" --view files
```

**Schnelle Verbindung** zu einer Adresse, ohne etwas in der Bibliothek zu speichern:

```
sesam-remote rdp://10.0.0.5 --user "CONTOSO\mike" --fullscreen
sesam-remote ssh://root@server.example.ch:2222
sesam-remote 10.0.0.7 --protocol ssh --credential "Admin-Schlüssel"
```

Sesam kennt `rdp://`, `vnc://`, `ssh://`, `sftp://`, `ftp://` und `ftps://`. Ein Passwort nimmt Sesam nicht als Parameter an, weil andere Programme auf dem Rechner die Befehlszeile mitlesen können. Es fragt danach oder nimmt gespeicherte Zugangsdaten (`--credential` mit dem Namen aus *Einstellungen › Zugangsdaten*).

| Option | Wirkung |
|---|---|
| `--view desktop\|shell\|files` | Ansicht, sonst die Standardansicht der Verbindung |
| `--user NAME`, `--port NUMMER` | Benutzer und Port der schnellen Verbindung |
| `--protocol rdp\|vnc\|ssh\|sftp\|ftp\|ftps` | Protokoll, wenn die Adresse keins nennt |
| `--credential NAME` | gespeicherte Zugangsdaten für die schnelle Verbindung |
| `--fullscreen` | Desktop gleich im Vollbild |
| `--workspace NAME` | Arbeitsbereich öffnen |
| `--new`, `--quick` | Fenster «Neue Verbindung» bzw. «Schnelle Verbindung» |
| `--list`, `--list --json` | gespeicherte Verbindungen auflisten, ohne Zugangsdaten |
| `--import DATEI` | Verbindungen aus einem Sesam-Export, einer `.rdp`-Datei oder SSH-Konfiguration übernehmen; Sesam zeigt vorher die Auswahl |
| `--export DATEI [--group NAME]` | Verbindungen ohne Passwörter in eine Datei schreiben, ohne Fenster (z. B. für Intune) |
| `--help`, `--version` | Hilfe, Version |

Für eine andere Software trägst du das Programm und als Parameter zum Beispiel `rdp://{Adresse} --user {Benutzer}` ein; die Platzhalter heissen dort je nach Software anders. Fehler meldet Sesam in der Konsole und mit dem Exit-Code: 0 in Ordnung, 2 falscher Aufruf, 3 Verbindung, Zugangsdaten oder Arbeitsbereich nicht gefunden.

Ein Link `sesam://connect?proto=rdp&host=…` aus einer Webseite oder Mail fragt vor dem Verbinden nach und nimmt keine gespeicherten Zugangsdaten mit.

## KI-Assistenten (MCP)

Mit `sesam-remote --mcp` ist Sesam ein MCP-Server: Ein KI-Assistent wie Claude kann deine Verbindungen sehen, sie in Sesam öffnen und den Zustand von Servern lesen. Passwörter und Schlüssel gibt Sesam nie heraus; die Anmeldung macht Sesam selbst mit dem Schlüsselbund dieses Geräts.

| Werkzeug | Was es tut |
|---|---|
| `list_connections` | Verbindungen mit Name, Gruppe, Adresse und Diensten |
| `open_connection` | Verbindung sichtbar in Sesam öffnen |
| `server_status` | Zustand per SSH lesen: Last, Platz, Updates, Neustart nötig, ausgefallene Dienste, Zertifikat |
| `run_command` | Befehl per SSH ausführen, nur auf Verbindungen mit **KI darf Befehle ausführen** |

Befehle sind ab Werk auf jeder Verbindung gesperrt. Freigeben unter *Bearbeiten › Dienste › KI darf Befehle ausführen*, nur für Server, bei denen du das willst. Dein KI-Programm fragt zusätzlich vor jedem Aufruf nach. Den SSH-Hostschlüssel eines neuen Servers bestätigst du einmal in Sesam selbst, über MCP geht das nicht.

**Claude Desktop:** In *Einstellungen › Entwickler › Konfiguration bearbeiten* (Datei `claude_desktop_config.json`) eintragen, Pfad je nach System wie oben:

```json
{
  "mcpServers": {
    "sesam": {
      "command": "C:\\Program Files\\Sesam Remote\\sesam-remote.exe",
      "args": ["--mcp"]
    }
  }
}
```

**Claude Code:** `claude mcp add sesam -- "/Applications/Sesam Remote.app/Contents/MacOS/sesam-remote" --mcp`

Andere MCP-Programme starten denselben Befehl mit `--mcp` über stdio.
