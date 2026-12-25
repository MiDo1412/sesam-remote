# Welche Zugangsdaten brauche ich?

Sesam fragt nur nach dem, was der Server wirklich verlangt. Felder, die du nicht brauchst, bleiben leer.

| Feld | Wofür | Wann ausfüllen |
|---|---|---|
| **Benutzer** und **Passwort** | Anmeldung am Konto: SSH, SFTP, macOS-Bildschirmfreigabe, VNC mit Benutzername (wayvnc), RDP (solange «Eigene Zugangsdaten für RDP» aus ist) | Fast immer |
| **Eigene Zugangsdaten für RDP** (Schalter beim Dienst RDP) | Nur wenn RDP einen *anderen* Benutzer oder ein anderes Passwort hat als das Konto, z. B. die frei gewählten Zugangsdaten der GNOME-Freigabe | Nur bei GNOME-Freigabe oder Remote-Anmeldung |
| **Eigenes VNC-Passwort** (Schalter beim Dienst VNC) | Das eigene Passwort eines klassischen VNC-Servers (ohne Benutzername) | Nur bei klassischem VNC |
| **SSH-Schlüssel** | Anmeldung per Schlüssel statt Passwort | Optional, nur SSH/SFTP |

Solange die Schalter aus sind, gilt die Anmeldung oben für alle Dienste.

## GNOME (Ubuntu) im Überblick

- **Remote-Anmeldung** (Port 3389): Schalter «Eigene Zugangsdaten für RDP» ein; Benutzer und Passwort sind die Zugangsdaten, die in
  *Einstellungen › System › Remote-Desktop › Remote-Anmeldung* stehen. Danach meldest du dich im
  Anmeldebildschirm mit dem normalen Konto-Passwort an; Sesam übernimmt die Umleitung selbst.
- **Bildschirmfreigabe** (Port 3390 oder wie angezeigt): ebenso, mit Benutzer und Passwort aus
  *Einstellungen › System › Remote-Desktop › Desktopfreigabe* des angemeldeten Benutzers.

## Gespeicherte Zugangsdaten

Nutzen mehrere Verbindungen dasselbe Konto, lege es einmal unter *Einstellungen › Zugangsdaten* an
und wähle es im Verbindungs-Formular unter **Zugangsdaten** aus. Ändert sich das Passwort, passt du
es nur an einer Stelle an. Eigene Zugangsdaten einer Verbindung übernimmst du mit
**Als gespeicherte Zugangsdaten sichern …**.

Gespeicherte Zugangsdaten gelten für Benutzer, Passwort und SSH-Schlüssel. Eigene Zugangsdaten für RDP und
das VNC-Passwort bleiben bei der Verbindung.

Alle Passwörter und Schlüssel liegen im Schlüsselbund des Betriebssystems (Windows-Anmeldeinformationen,
macOS-Schlüsselbund), nie in Klartext-Dateien und nie im Protokoll.

## Zugangsdaten aus Keeper

Nutzt deine Firma Keeper mit dem Zusatzmodul **Secrets Manager**, bleiben Benutzer, Passwort und SSH-Schlüssel
in Keeper. Sesam holt sie bei jedem Verbinden und behält sie nur kurz im Arbeitsspeicher.

1. In Keeper (Admin oder Besitzer des Ordners): *Secrets Manager › Application anlegen*, einen geteilten Ordner
   mit den Server-Einträgen freigeben und unter *Devices* ein Einmal-Token erzeugen.
2. In Sesam: *Einstellungen › Zugangsdaten › Keeper › Verbinden …* und das Token einfügen (z. B. `EU:…`).
   Statt eines Tokens geht auch eine Base64-Konfiguration aus Keeper.
3. **Aus Keeper übernehmen …** wählt einen Eintrag. Er erscheint wie andere Zugangsdaten und lässt sich
   Verbindungen zuweisen. Passwort und Schlüssel änderst du in Keeper, nicht in Sesam.

Sesam liest die Felder *Login*, *Password* und beim Eintragstyp *SSH Keys* den privaten Schlüssel
(das Passwort gilt dann als Passphrase). Sesam sieht nur Einträge in Ordnern, die für die Application
freigegeben sind. Im Schlüsselbund liegt nur die Gerätekonfiguration von Keeper; **Trennen** löscht sie.

Hat der Eintrag einen Einmalcode (Feld *One-Time Code*), beantwortet Sesam die Frage des SSH-Servers nach dem
Code (2FA) selbst. Ist der Code falsch, fragt Sesam wie sonst nach.

Verbindungsdateien, die die IT verteilt, können mit `"secretRef": "keeper:<UID>"` auf einen Keeper-Eintrag
zeigen. Sesam legt dafür beim ersten Verbinden selbst den passenden Zugangsdaten-Eintrag an.

## Ohne Schlüsselbund: verschlüsselte Datei

Unter Linux ohne Secret Service (Server, Raspberry Pi OS Lite, schlanke Fenstermanager) und im portablen Betrieb
kann Sesam Passwörter und Schlüssel in der Datei `tresor.sesam` im Datenordner ablegen: *Einstellungen ›
Zugangsdaten › Geheimnisse › Verschlüsselte Datei …*. Sie ist mit einem eigenen Passwort verschlüsselt, nach dem Sesam
bei jedem Start fragt. Ohne dieses Passwort sind die Geheimnisse verloren; lege darum zusätzlich eine Sicherung an.
