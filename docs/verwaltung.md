# Sesam-Verwaltung

Die Sesam-Verwaltung ist ein kleiner Dienst, den eine Firma selbst betreibt (Docker). Die IT legt dort
**Pakete** an: Verbindungen und [Einstellungen](einstellungen.md), die an alle Geräte, an Entra-Gruppen oder an
einzelne Personen gehen. Sesam holt beim Start und danach alle 15 Minuten, was für die angemeldete Person gilt.

Die Oberfläche hat:

- **Übersicht:** Geräte, Personen, Pakete, Geräte mit Fehlern, Sesam-Versionen, letzte Änderungen und was bei der
  Einrichtung noch fehlt.
- **Pakete:** Verbindungen direkt eintragen oder einen Sesam-Export laden, Einstellungen als Vorgabe oder fest,
  Empfänger mit Suche nach Entra-Gruppen, Verlauf mit den letzten 50 Fassungen zum Zurückholen.
- **Geräte:** Suche und Filter (aktiv, mit Fehlern, länger weg, alte Version), Details mit den Fehlern, die Sesam
  meldet, Export als CSV.
- **Wer bekommt was:** für eine Person die Pakete, Verbindungen, Einstellungen und Entra-Gruppen, dazu
  Überschneidungen zwischen Paketen.
- **Protokoll:** wer wann was geändert hat.
- **Einrichtung:** Werte und fertige Skripte für Windows, macOS, Linux, iPad und iPhone zum Kopieren oder Herunterladen.

Sie ist freiwillig. Ohne sie verteilt die IT Verbindungsdateien wie in [verteilen.md](verteilen.md) beschrieben;
beides lässt sich kombinieren. Die Verbindungen aus der Verwaltung erscheinen in Sesam wie verteilte Dateien:
mit Schloss, gesperrten Feldern, nicht löschbar, ohne Passwörter.

## Sicherheit in Kürze

- **Signiert:** Jede Antwort ist mit einem Ed25519-Schlüssel des Dienstes signiert. Sesam prüft die Signatur mit dem
  öffentlichen Schlüssel aus der Richtlinie, nie mit einem Schlüssel vom Server. Eine veränderte Antwort oder ein
  falscher Server wird abgelehnt; Sesam behält dann den letzten gültigen Stand.
- **Nur HTTPS** mit vollständiger Zertifikatsprüfung (Vertrauensspeicher des Systems).
- **Keine Geheimnisse:** Pakete enthalten keine Passwörter oder Schlüssel. Zugangsdaten bleiben pro Person im
  Schlüsselbund des Systems (oder in Keeper).
- **Firmentoken:** Geräte melden sich mit einem gemeinsamen Token. Die Person meldet das Gerät selbst (UPN); wer das
  Token kennt, kann die Verbindungsliste einer anderen Person abrufen. Die Liste enthält Namen, Adressen und Ports,
  aber keine Zugangsdaten. Wo das nicht reicht: die Verwaltung nur im Firmennetz oder über VPN erreichbar machen.
- **Verwaltungsoberfläche:** Anmeldung mit Microsoft Entra (nur Personen mit der App-Rolle `Sesam.Admin`) oder,
  ohne Entra, mit einem Passwort. Sitzungen laufen nach 8 Stunden ab.

## Installieren

```sh
cd manager
docker build -t sesam-manager .
docker run -d --name sesam-manager --restart unless-stopped \
  -p 127.0.0.1:8080:8080 -v sesam-data:/data \
  -e SESAM_PUBLIC_URL=https://sesam.firma.ch \
  -e SESAM_ENTRA_TENANT=firma.onmicrosoft.com \
  -e SESAM_ENTRA_CLIENT_ID=… -e SESAM_ENTRA_CLIENT_SECRET=… \
  sesam-manager
```

Oder mit `docker compose up -d` und den Werten in einer `.env` neben [manager/compose.yaml](../manager/compose.yaml).

Der Dienst spricht nur HTTP. Davor gehört ein Reverse Proxy mit gültigem Zertifikat (Caddy, Traefik, nginx,
Azure Application Gateway), der `https://sesam.firma.ch` auf Port 8080 weiterleitet.

Im Volume `/data` liegen die Datenbank, der Signierschlüssel (`signing.key`) und das Firmentoken (`client-token`).
**Das Volume sichern:** Geht `signing.key` verloren, braucht jedes Gerät den neuen öffentlichen Schlüssel.

| Variable | Bedeutung |
|---|---|
| `SESAM_PUBLIC_URL` | Öffentliche Adresse mit `https://`, für die Entra-Anmeldung und die Einrichtungsseite |
| `SESAM_ENTRA_TENANT` | Mandant (Domäne oder ID) |
| `SESAM_ENTRA_CLIENT_ID`, `SESAM_ENTRA_CLIENT_SECRET` | App-Registrierung, siehe unten |
| `SESAM_ADMIN_ROLE` | App-Rolle für die Verwaltung, Standard `Sesam.Admin` |
| `SESAM_ADMIN_PASSWORD_HASH` | Statt oder neben Entra: Passwort-Hash, erzeugt mit `echo -n 'Passwort' \| docker run --rm -i sesam-manager hash-password` |
| `SESAM_CLIENT_TOKEN` | Firmentoken selbst vorgeben (mindestens 32 Zeichen); sonst erzeugt der Dienst eines |
| `SESAM_DATA`, `SESAM_LISTEN` | Datenordner (`/data`) und Adresse (`0.0.0.0:8080`) |

## Entra einrichten

1. **Entra ID › App-Registrierungen › Neue Registrierung**, Name «Sesam-Verwaltung», nur dieser Mandant.
   Umleitungs-URI (Web): `https://sesam.firma.ch/auth/callback`.
2. **Zertifikate & Geheimnisse:** Geheimen Clientschlüssel anlegen → `SESAM_ENTRA_CLIENT_SECRET`.
3. **App-Rollen:** Rolle `Sesam.Admin` anlegen (zulässige Mitglieder: Benutzer/Gruppen).
4. **Unternehmensanwendungen › Sesam-Verwaltung › Benutzer und Gruppen:** die IT-Personen oder eine Gruppe der Rolle
   zuweisen. Optional unter *Eigenschaften* «Zuweisung erforderlich» einschalten.
5. **API-Berechtigungen:** Microsoft Graph, *Anwendungsberechtigung* `GroupMember.Read.All`, Administratorzustimmung
   erteilen. Damit liest der Dienst, in welchen Gruppen eine Person ist (auch verschachtelt), und findet Gruppen
   nach Namen.

Ohne Schritt 5 funktionieren Ziele «Alle Geräte» und «Person», aber keine Gruppen.

## Pakete anlegen

1. In Sesam die Verbindungen einrichten, dann **Ablage › Exportieren …** (ohne Passwörter).
2. In der Verwaltung **Pakete › Neu**, Datei laden, Empfänger wählen:
   - **Alle Geräte**
   - **Entra-Gruppe** mit ihrer Objekt-ID (Entra › Gruppen › Übersicht)
   - **Person** mit ihrem Anmeldenamen (UPN, `anna@firma.ch`; auf macOS und Linux der lokale Benutzername)
3. **Sichern.** Die Geräte holen die Änderung bei der nächsten Abfrage (spätestens nach 15 Minuten oder beim
   nächsten Start von Sesam).

Bekommt eine Person dieselbe Verbindung (gleiche ID) oder Einstellung aus mehreren Paketen, gilt das Paket, das im
Alphabet zuerst kommt; «Wer bekommt was» zeigt solche Überschneidungen. Feste Einstellungen schlagen Vorgaben.
Löscht die IT ein Paket, entfernt Sesam dessen Verbindungen. Platzhalter wie `%USERNAME%` funktionieren wie in
[verteilen.md](verteilen.md).

Unter **Geräte** steht jedes Gerät, das sich gemeldet hat: Person, Computer, System, Sesam-Version, Anzahl
Verbindungen, Pakete und letzte Abfrage.

## Geräte anbinden

Die Seite **Einrichtung** der Verwaltung zeigt die drei Werte und fertige Skripte mit eingesetzten Werten.

| | Adresse | Öffentlicher Schlüssel | Firmentoken |
|---|---|---|---|
| Windows (Registry, HKLM\Software\Policies\Sesam Remote) | `ManagerUrl` | `ManagerKey` | `ManagerToken` |
| macOS (`/Library/Application Support/Sesam Remote/manager.json`) | `url` | `key` | `token` |
| Linux (`/etc/sesam-remote/manager.json`) | `url` | `key` | `token` |
| iPad/iPhone (App-Konfigurationsrichtlinie) | `managerUrl` | `managerKey` | `managerToken` |

**Windows mit Intune:** Plattformskript (als System, 64-Bit) oder als Teil der Win32-App:

```powershell
$k = 'HKLM:\Software\Policies\Sesam Remote'
New-Item -Path $k -Force | Out-Null
Set-ItemProperty -Path $k -Name ManagerUrl   -Value 'https://sesam.firma.ch'
Set-ItemProperty -Path $k -Name ManagerKey   -Value '<öffentlicher Schlüssel>'
Set-ItemProperty -Path $k -Name ManagerToken -Value '<Firmentoken>'
```

Sesam sendet unter Windows den Anmeldenamen aus `whoami /upn`; auf Entra- und AD-Geräten ist das der UPN, also
funktionieren Gruppenziele.

**macOS mit Intune:** Shellskript (als root), siehe Einrichtungsseite. Sesam kennt dort nur den lokalen
Benutzernamen; Ziele «Alle Geräte» oder «Person» mit diesem Namen verwenden.

**iPad und iPhone:** Apps › App-Konfigurationsrichtlinien › Verwaltete Geräte › Sesam Remote, Konfigurations-
designer oder XML:

```xml
<dict>
  <key>managerUrl</key><string>https://sesam.firma.ch</string>
  <key>managerKey</key><string>öffentlicher Schlüssel</string>
  <key>managerToken</key><string>Firmentoken</string>
  <key>userPrincipalName</key><string>{{userprincipalname}}</string>
</dict>
```

Mit `userPrincipalName` (Intune setzt das Token pro Person ein) funktionieren auch auf dem iPad Gruppenziele.

In Sesam zeigt **Einstellungen › Zugangsdaten** den Stand: «Sesam-Verwaltung: n Verbindungen» oder den Fehler,
z. B. «Signatur der Verwaltung stimmt nicht» (falscher Schlüssel in der Richtlinie).

## Betrieb

- **Aktualisieren:** `docker build` mit dem neuen Stand, Container neu starten. Daten bleiben im Volume.
- **Firmentoken wechseln:** `SESAM_CLIENT_TOKEN` setzen oder `client-token` im Volume löschen und neu starten, dann die
  Richtlinie anpassen. Geräte mit altem Token behalten ihren letzten Stand, bis die neue Richtlinie ankommt.
- **Schlüssel wechseln:** `signing.key` löschen und neu starten, neuen öffentlichen Schlüssel verteilen. Bis dahin
  lehnen die Geräte neue Antworten ab und behalten ihren Stand.
- **Gesundheit:** `GET /healthz` antwortet `ok`.
