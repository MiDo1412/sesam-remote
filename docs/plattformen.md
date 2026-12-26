# Plattformen: welche Funktion wo

Grundsatz (Mike, 11.11.2026): **alle Funktionen überall, wo es geht**, mit Namen, wie sie die jeweilige
Plattform nennt. Wo etwas nicht geht, steht hier der Grund und der Ersatz. Neue Funktionen tragen sich hier
ein.

Legende: **✓** vorhanden · **↻** ersetzt durch … · **✗** nicht möglich, weil … · **…** noch nicht gebaut.
Windows und Linux: Stand aus dem Code; auf echten Geräten zuletzt nicht geprüft (kein Windows-Rechner erreichbar).

## Vertrieb

| | macOS | Windows | Linux | iPad |
|---|---|---|---|---|
| Wege | Download von der Website, signiert (Developer ID) und notarisiert; **kein** Mac App Store (Entscheid 11.11.2026) | Website und/oder Microsoft Store | Download (Pakete des Tauri-Bundlers: `.deb`, `.rpm`, AppImage) | App Store |
| Details | `docs/app-store.md` | `docs/app-store.md` | – | `docs/app-store.md` |
| Automatische Updates | ✓ still, beim Beenden | ✓ portabel still; MSI: Hinweis bzw. per Intune-Richtlinie aus | ✓ AppImage still; .deb mit Hinweis und Passwortabfrage | ↻ App Store |

## Verbinden

| Funktion | macOS | Windows | Linux | iPad |
|---|---|---|---|---|
| Bibliothek, Gruppen, Suche, Karten/Liste | ✓ | ✓ | ✓ | ✓ |
| Kontextmenü (Neue Verbindung, Bearbeiten …) | ✓ Rechtsklick | ✓ Rechtsklick | ✓ Rechtsklick | ↻ lange drücken |
| Schnelle Verbindung | ✓ | ✓ | ✓ | ✓ |
| Remotedesktop RDP | ✓ | ✓ | ✓ | ✓ (auf dem Gerät noch ungeprüft) |
| VNC | ✓ | ✓ | ✓ | ✓ |
| SSH-Shell | ✓ | ✓ | ✓ | ✓ |
| Dateien SFTP/FTP | ✓ | ✓ | ✓ | ✓ |
| Lokale Seite im Dateifenster | ✓ ganzer Rechner | ✓ ganzer Rechner | ✓ ganzer Rechner | ✓ Sesam-Ordner plus gewählte Ordner aus «Dateien» (iCloud Drive, Auf meinem iPad, USB, Freigaben) als Orte; «Dateien wählen …» für einzelne Dateien |
| Lokales Terminal | ✓ Terminal | ✓ Windows-Terminal-Profile | ✓ | ✗ iPadOS startet keine fremden Programme |
| Erkennung der Shells (zsh, bash, fish, Nushell, PowerShell, xonsh, Elvish) und Interpreter | ✓ PATH, `/etc/shells`, `/etc/paths(.d)`, Homebrew, `/usr/local/microsoft/powershell/7` (auch aus dem Finder gestartet) | ✓ PATH, Programme, WinGet-Links, Scoop, WSL, Git Bash, Visual Studio | ✓ PATH, `/etc/shells`, `/opt/microsoft/powershell/7`, Snap, Linuxbrew, Nix, `~/.local/bin` | – |
| Online-Status, Aufwecken (Wake-on-LAN) | ✓ | ✓ | ✓ | ✓ |
| Erste Hilfe | ✓ | ✓ | ✓ | ✓ |
| Desktop freischalten | ✓ | ✓ | ✓ | ✓ |
| Türöffner, Ports und Tunnel (Dienste über SSH) | ✓ | ✓ | ✓ | ✓ |
| Assistent in der Shell (eigener Schlüssel oder lokales Modell) | ✓ | ✓ | ✓ | ✓ |
| Kubernetes über den Server | ✓ | ✓ | ✓ | ✓ |
| Kubernetes mit dem kubectl dieses Geräts | ✓ | ✓ | ✓ | – |
| Gemeinsame Sitzung (Shell per Link teilen und mitmachen) | ✓ | ✓ | ✓ | ✓ |
| Cloud-Inventar (Hetzner, Proxmox, AWS, Azure, OpenStack) | ✓ | ✓ | ✓ | ✓ |
| Mosh (Shell über UDP, übersteht Netzwechsel und Ruhezustand) | ✓ | ✓ | ✓ | ✓ |
| Telnet-Konsole | ✓ | ✓ | ✓ | ✓ |
| Serielle Konsole (USB-Adapter, COM-Anschluss) | ✓ | ✓ | ✓ | – (iPadOS gibt Apps keinen Zugriff) |
| Server-Puls, geplante Aufgaben (solange Sesam offen ist) | ✓ | ✓ | ✓ | ✓ |
| Rechtsklick kopiert die Markierung (Einstellungen › Shell, aus) | ✓ | ✓ | ✓ | ✓ mit Maus/Trackpad |
| Beim Verbinden ausführen (Befehle nach dem Anmelden) | ✓ | ✓ | ✓ | ✓ |
| Wecker: melden, wenn ein Befehl fertig ist, Text erscheint oder die Shell klingelt | ✓ Tab markiert, Dock-Symbol springt | ✓ Tab markiert, Taskleiste blinkt | ✓ Tab markiert, Fenster verlangt Aufmerksamkeit (je nach Desktop) | ↻ Tab markiert, solange Sesam vorne ist (iPadOS trennt im Hintergrund nach etwa 30 s) |
| Leuchtstift (Fehler, Warnungen, Erfolg farbig; eigene Regeln) | ✓ | ✓ | ✓ | ✓ |
| Container-Türen (Docker, Podman: Shell, Protokoll, Start/Stopp) | ✓ | ✓ | ✓ | ✓ |
| Textbausteine für alle Verbindungen, mit Platzhaltern, auch von der IT | ✓ | ✓ | ✓ | ✓ |
| Shell-Aufzeichnung (asciicast) mit Abspieler | ✓ «Ordner zeigen» im Finder | ✓ im Explorer | ✓ im Dateimanager | ✓ ohne «Ordner zeigen» |
| Gehaltene Shell (tmux, «Nahtlos») | ✓ | ✓ | ✓ | ✓ wichtig, weil iPadOS Verbindungen im Hintergrund trennt |
| Geteilte Ansicht (zwei Sitzungen in einem Fenster) | ✓ «Geteilte Ansicht» | ✓ «Bereich teilen» | ✓ «Bereich teilen» | ✓ «Geteilte Ansicht», hochkant automatisch untereinander |
| Durchreiche (Dateien auf Shell/Remote-Bild ziehen) | ✓ | ✓ | ✓ | ✓ aus «Dateien» (Split View, Slide Over) ziehen; nur Dateien, keine Ordner |
| Mehrfachauswahl, Tastatur, Gummiband | ✓ wie Finder (Enter benennt um, ⌘↓ öffnet) | ✓ wie Explorer (Enter öffnet, F2) | ✓ wie Explorer | ✓ Tippen, «Alle auswählen» im Menü, mit Tastatur wie am Mac; «Auswählen» mit Häkchen |
| Vorschau (Leertaste), Suche in Unterordnern, Ordnergrösse, Spaltenbreite | ✓ | ✓ | ✓ | ✓ (Vorschau über «…»/lange drücken) |
| Datei vom Server im Standardprogramm bearbeiten, beim Sichern hochladen | ✓ | ✓ | ✓ | ✗ kein Standardprogramm unter iPadOS |
| Rückfrage vor dem Überschreiben, Ordner zusammenführen | ✓ | ✓ | ✓ | ✓ |
| Papierkorb auf dem Server, Rückgängig | ✓ ⌘Z | ✓ Strg+Z | ✓ Strg+Z | ✓ (⌘Z mit Tastatur) |
| Werkzeugleiste je Seite (Neuer Ordner, Neue Datei, Umbenennen, Löschen) | ✓ lokal in den Papierkorb | ✓ lokal in den Papierkorb | ✓ lokal in den Papierkorb (Freedesktop) | ✓ lokal endgültig (iPadOS hat keinen Papierkorb); iPhone: «…» je Seite |
| Archive erstellen (ZIP, TAR, TAR.GZ/XZ/BZ2/ZST, 7Z) und entpacken, Inhalt ansehen; auf dem Server mit zip/tar/7z/bsdtar/python3 dort | ✓ lokal alle Formate (ZIP/TAR/TAR.GZ eingebaut, andere mit `tar` des Systems) | ✓ lokal alle Formate (`tar.exe` von Windows 10/11) | ✓ lokal alle Formate | ✓ lokal ZIP, TAR, TAR.GZ (eingebaut); auf dem Server alle |
| ZIP mit Passwort (AES-256) | ✓ lokal erstellen und entpacken; auf dem Server nur erstellen | ✓ ebenso | ✓ ebenso | ✓ ebenso |
| Kopieren, Ausschneiden, Einfügen, Duplizieren, Verschieben/Kopieren nach …, auf Ordner ziehen (Alt = kopieren) | ✓ | ✓ | ✓ | ✓ (Ziehen mit Finger/Maus) |
| Verknüpfung (Symlink) erstellen | ✓ | ✓ Entwicklermodus oder Administrator | ✓ | ✓ nur auf dem Server |
| Rechte ändern mit Vorlagen, Besitzer/Gruppe aus der Liste des Servers, Ordner und Dateien getrennt | ✓ Server und lokal | ✓ Server; lokal regelt Windows die Rechte | ✓ Server und lokal | ✓ nur auf dem Server |
| Eigenschaften (Grösse mit Inhalt, Zeiten, Rechte, Besitzer, Art) und Prüfsumme MD5/SHA-1/SHA-256/SHA-512 mit Vergleich | ✓ | ✓ | ✓ | ✓ |
| Im Inhalt suchen (Text in Dateien, rekursiv) | ✓ | ✓ | ✓ | ✓ |
| Mehrere umbenennen (Ersetzen mit Regex, Muster mit Nummer, Gross/klein) | ✓ | ✓ | ✓ | ✓ |
| Freier Speicher je Seite | ✓ | ✓ | ✓ | ✓ |
| Mit Administratorrechten (sudo auf dem Server) | ✓ | ✓ | ✓ | ✓ |

## Bedienung

| Funktion | macOS | Windows | Linux | iPad |
|---|---|---|---|---|
| Tastenkürzel an den Remotecomputer | ✓ «Mac-Tastenkürzel» (Bedienungshilfen) | ✓ «Windows-Tastenkombinationen» | … noch nicht | ✗ ⌘Tab, ⌘Leertaste, Globus, ⌘H bleiben bei iPadOS; ↻ Zusatzleiste und «Tasten senden» |
| Bildschirmtastatur mit Zusatzleiste | – (nicht nötig) | ✓ Touch-Geräte | ✓ Touch-Geräte | ✓ |
| Touch im Remote-Bild (Touchpad/Direkt je Verbindung, auch im Vollbild umschaltbar, Zoom) | – | ✓ Touch-Geräte | ✓ Touch-Geräte | ✓ |
| Grössere Touch-Ziele | – | – | – | ✓ (44 pt) |
| Vollbild | ✓ F11 | ✓ F11 | ✓ F11 | ✓ ohne Leisten, Statusleiste und Home-Leiste; Griff oben in der Mitte holt die Verbindungsleiste |
| Seitenleiste und Details ein-/ausblenden | ✓ | ✓ | ✓ | ✓ Details als Blatt, Seitenleiste im Hochformat eingeklappt |
| Eigene Fenster (Abkoppeln) | ✓ | ✓ | ✓ | ✗ eine App, ein Fenster; ↻ Tabs |
| Einstellungen | ✓ eigenes Fenster (⌘,) | ✓ Dialog | ✓ Dialog | ✓ Blatt |
| Menüleiste | ✓ native | ↻ Menü «☰» in der Titelleiste | ↻ Menü «☰» | ✗ gibt es nicht; ↻ Knöpfe und Kontextmenüs |
| Befehlspalette | ✓ ⌘⇧P | ✓ Strg+Umschalt+P | ✓ | ✓ mit Tastatur |
| Fenstermaterial (Design «Inhalt und Glas») | ✓ Vibrancy, Liquid Glass ab macOS 26 | ✓ Mica (Windows 11; Windows 10 deckend; ungeprüft) | – deckend | ↻ Glas in der App (CSS) |
| Designs (Terminal), darunter Sesam Tiefsee, Graphit, Wald, Abend (hell/dunkel, WCAG-Kontrast) | ✓ | ✓ | ✓ | ✓ |
| Website sesam-remote.app | ✓ Menü «Hilfe» › «Sesam Remote-Website», «Über Sesam», Hilfe-Fenster, Befehlspalette | ✓ «Über Sesam», Hilfe-Fenster, Befehlspalette | ✓ wie Windows | ✓ «Über Sesam», Hilfe, Befehlspalette mit Tastatur |

## System

| Funktion | macOS | Windows | Linux | iPad |
|---|---|---|---|---|
| Zugangsdaten | ✓ Schlüsselbund | ✓ Anmeldeinformationsverwaltung | ✓ Secret Service | ✓ Schlüsselbund |
| Zugangsdaten aus Keeper (Secrets Manager, inkl. SSH-Einmalcode) | ✓ | ✓ | ✓ | ✓ |
| Verschlüsselte Datei statt Schlüsselbund (`tresor.sesam`) | ✓ portabel | ✓ portabel | ✓ ohne Secret Service, portabel | – Schlüsselbund ist immer da |
| Sesam sperren nach Inaktivität | ✓ Touch ID / Mac-Passwort | ✓ Windows Hello (ohne Hello: Sichtschutz) | ↻ Sichtschutz ohne Prüfung (kein einheitlicher Systemdialog) | ✓ Face ID / Touch ID / Gerätecode |
| Passwort anzeigen mit Bestätigung | ✓ Touch ID / Mac-Passwort | … Windows Hello noch nicht | … | ✓ Face ID / Touch ID / Gerätecode |
| Verschlüsselte Sicherung (Export/Import) | ✓ | ✓ | ✓ | ✓ (Datei über «Dateien») |
| Verbindungen exportieren/importieren ohne Passwörter (`sesam-connections-1`, docs/verteilen.md) | ✓ | ✓ | ✓ | ✓ (Datei über «Dateien») |
| Von der IT verteilte Verbindungen beim Start | ✓ Ordner `/Library/Application Support/Sesam Remote/managed` | ✓ Ordner `%ProgramFiles%\Sesam Remote\managed` oder Richtlinie `ManagedConnections` (auch Netzfreigabe) | ✓ Ordner `/etc/sesam-remote/managed` | ↻ App-Konfiguration der Geräteverwaltung, Schlüssel `connections` (ungeprüft) |
| Verbindungen aus der Sesam-Verwaltung ([verwaltung.md](verwaltung.md)), signiert, alle 15 Min. | ✓ `manager.json` (ungeprüft) | ✓ Richtlinie `ManagerUrl`/`ManagerKey`/`ManagerToken`, Gruppen über UPN (ungeprüft) | ✓ `/etc/sesam-remote/manager.json` (geprüft) | ↻ App-Konfiguration `managerUrl` usw., UPN über `userPrincipalName` (ungeprüft) |
| Einstellungen vorgeben (fest oder Vorgabe, [einstellungen.md](einstellungen.md)) | ✓ `settings.json` (ungeprüft) | ✓ `%ProgramFiles%\Sesam Remote\settings.json` (ungeprüft) | ✓ `/etc/sesam-remote/settings.json` (geprüft) | ↻ App-Konfiguration `settings` (ungeprüft) |
| Gemeinsame Zwischenablage Text | ✓ | ✓ | ✓ | ✓ nur im Vordergrund; Einfügen mit Bestätigung von iOS |
| Zwischenablage Dateien und Bilder | ✓ | ✓ | ✓ | … noch nicht |
| Kurzbefehl «Verbindung öffnen» | ↻ Kurzbefehl mit der Aktion «URL öffnen» und `sesam://open?id=…` (eigene Aktion siehe unten) | – | – | ✓ |
| Verknüpfung zu einer Verbindung | ✓ «Verknüpfung auf dem Schreibtisch» | ✓ «Verknüpfung auf dem Desktop» | ✓ | ↻ Kurzbefehl «Verbindung öffnen» (App «Kurzbefehle», Spotlight, Siri, Home-Bildschirm) |
| Zuletzt verwendete Verbindungen am App-Symbol | ✓ Dock-Menü (Rechtsklick aufs Symbol im Dock) | ✓ Sprungliste (Rechtsklick aufs Symbol in der Taskleiste; auf Windows noch ungeprüft) | – (je nach Desktop; nicht gebaut) | … Widget «Zuletzt verwendet»: Code bereit, braucht die App Group (siehe unten) |
| `sesam://`-Links | ✓ | ✓ | ✓ | ✓ |
| Freigabe «Lokales Netzwerk» | ✓ Systemeinstellungen | – (nicht nötig) | – | ✓ Abfrage beim ersten Verbinden |
| Berechtigungen einrichten (Dialog) | ✓ | – (nicht nötig) | – | – (iPadOS fragt selbst) |
| H.264 im Remote-Bild | ✓ VideoToolbox | ✓ Media Foundation | … | ✓ VideoToolbox (wie am Mac; mit echtem RDP-Server auf dem iPad noch ungeprüft) |
| RDP-Ordnerfreigabe | ✓ | ✓ | ✓ | ✗ kein freier Dateizugriff |
| RDP-Ton | ✓ | ✓ | ✓ | ✓ |
| RDP auf den Windows-Anmeldebildschirm (ohne NLA) | ✓ | ✓ | ✓ | ✓ |
| Passkeys und Sicherheitsschlüssel über RDP (MS-RDPEWA) | … geplant (CTAP2 über USB samt PIN) | ✓ Windows Hello und Sicherheitsschlüssel (webauthn.dll; mit echtem Server noch ungeprüft) | … geplant | ✗ kein freier Zugriff auf Sicherheitsschlüssel |
| RDP mit Microsoft Entra ID (RDSAAD) | ✓ Anmeldefenster von Microsoft (mit echtem Entra-PC noch ungeprüft) | ✓ (ungeprüft) | ✓ (ungeprüft) | ✓ Anmeldeseite als Blatt über der App (eigener WKWebView, ungeprüft; Passkeys im Blatt nicht, MFA per App/SMS ja) |
| RDP-Drucker | ✓ Drucker «Sesam» an den Standarddrucker (CUPS, PostScript) | ✓ Standarddrucker oder alle Drucker (geprüft an Windows Server 2025; Server braucht den passenden Treiber; ohne Easy Print) | ✓ wie macOS | ✗ keine Druckaufträge von Apps an andere Apps |
| RDP-Smartcards | … nicht gebaut (bräuchte ein PC/SC-Backend) | ✓ WinSCard (Kanal geprüft, mit echter Karte noch nicht) | … nicht gebaut | ✗ kein Zugriff auf Kartenleser |
| RDP: alle Laufwerke | ↻ «Ordner freigeben» (ein Ordner) | ✓ alle Laufwerksbuchstaben (geprüft an Windows Server 2025) | ↻ «Ordner freigeben» | ✗ |
| RDP: Touch und Stift wie ein Windows-Tablet (MS-RDPEI) | ✓ Stift/Tablett, falls vorhanden | ✓ Touchscreen und Stift (Protokoll geprüft an Windows Server 2025) | ✓ | ✓ Finger und Apple Pencil (Druck, Neigung) |
| RDP: Zeitzone, Tastaturlayout, Gerätename wie mstsc | ✓ Layout aus der Eingabequelle | ✓ | ✓ Layout aus setxkbmap (X11) | ✓ Layout fest wählbar, «Wie dieses Gerät» = Server-Standard |
| RDP: Darstellung, Skalierung, Startprogramm, Verbindungsbroker, Zwischenablage nur in eine Richtung | ✓ | ✓ | ✓ | ✓ |
| RDP: alle Monitore beim Verbinden | ✓ | ✓ | ✓ | – (ein Bildschirm) |
| Sitzung als Video aufzeichnen (RDP, VNC) | ✓ MP4 | ✓ WebM/MP4 (WebView2) | ✓ MP4 (geprüft; braucht gstreamer1.0-plugins-bad, sonst Hinweis) | ✓ MP4 (ungeprüft) |
| Verbindung als .rdp-Datei speichern | ✓ | ✓ | ✓ | – |
| Arbeitsbereiche (Tabs mit Teilung sichern, Seitenleiste, Befehlspalette, sesam://workspace-Link) | ✓ + Dock-Menü | ✓ + Sprungliste | ✓ | ✓ (Link für Kurzbefehle) |
| Abgleich nimmt Arbeitsbereiche mit | ✓ | ✓ | ✓ | ✓ Ordner aus «Dateien» (z. B. iCloud Drive) als Lesezeichen; Abgleich beim Start und beim Zurückkehren in die App (ungeprüft) |
| Server-Zustand ohne Agent + Ordner «Braucht Aufmerksamkeit» | ✓ | ✓ | ✓ | ✓ (ungeprüft) |
| Befehl auf mehreren Servern mit Vergleich | ✓ | ✓ | ✓ | ✓ (ungeprüft) |
| Shell-Gedächtnis (verschlüsselt, durchsuchbar) | ✓ | ✓ | ✓ | ✓ (ungeprüft) |
| «Erklären» mit eigenem Claude-Schlüssel | ✓ | ✓ | ✓ | ✓ (ungeprüft) |
| SSH mit FIDO2-Sicherheitsschlüssel (`ed25519-sk`, `ecdsa-sk`) | ✓ USB (Sesam fragt PIN, Hinweis zum Berühren; ungeprüft mit echtem Schlüssel) | ✓ über Windows (webauthn.dll, eigenes Systemfenster; ungeprüft mit echtem Schlüssel) | ✓ USB (braucht Zugriff auf hidraw, udev-Regel wie bei libfido2) | ✗ Apps haben keinen USB-HID-Zugang; über den SSH-Agenten eines anderen Geräts nicht möglich |

## iPad: Grenzen von iPadOS

- **Hintergrund:** Wechselt man die App, trennt iPadOS nach etwa 30 Sekunden alle Verbindungen. Beim
  Zurückkommen verbindet Sesam neu; eine gehaltene Shell (tmux, «Nahtlos») läuft auf dem Server weiter.
- **Systemkürzel:** ⌘Tab, ⌘Leertaste, Globus-Taste und ⌘H bleiben bei iPadOS und kommen nicht beim
  Remotecomputer an; dafür gibt es die Zusatzleiste und «Tasten senden».
- **Dateien:** nur Ordner, die man in der Auswahl von «Dateien» freigibt (Sesam merkt sie sich als Orte), und der
  eigene Ordner «Auf meinem iPad › Sesam Remote». Dateien aus iCloud, die nicht geladen sind, öffnet iPadOS erst nach dem Laden.
- **Zwischenablage:** nur solange Sesam vorne ist; iOS kann beim Einfügen um Bestätigung bitten.
- **Kein lokales Terminal, keine Verknüpfungen auf dem Schreibtisch**; ersetzt durch den Kurzbefehl «Verbindung öffnen».

## iPhone: gleiche Funktionen wie auf dem iPad, eigene Oberfläche

Gleicher Code und gleiche App wie auf dem iPad (`isPhone` in `src/titlebar.ts`, Stil in `src/phone.css`). Es gelten
dieselben Grenzen wie oben, mit «iPhone» statt «iPad». Was anders aussieht, weil der Bildschirm schmal ist:

- **Tab-Leiste unten** wie in iOS-Apps: Verbindungen, Sitzungen (offene Shells, Desktops, Dateien, mit Zahl) und
  Einstellungen. Sie verschwindet, solange die Tastatur offen ist; über den Einstellungen hängt sie im Blatt
  (`markTab` in `src/main.ts`), weil ein modales Blatt den Rest der Seite sperrt.
- **Startseite ist die Liste aller Verbindungen;** Gruppen stehen als Filter-Chips unter der Suche (langes Drücken:
  Gruppenmenü), keine eigene Gruppen-Seite. Verbindungen als Zeilen mit kleinem Vorschaubild; die Knöpfe Desktop,
  Shell und Dateien rechts verbinden direkt, Tippen auf die Zeile öffnet die Details. Kein Wechsel Kacheln/Liste.
- **Suche** unter dem grossen Titel, «Schnelle Verbindung» und «Neue Verbindung» als Symbole oben rechts.
- **Terminal:** Wischen scrollt den Verlauf mit Schwung (`touchScroll` in `src/shell.ts`, als Mausrad an xterm:
  Verlauf, in less/vim Pfeiltasten, bei Programmen mit Maus deren Rad).
- **Sitzung hochkant:** oben Zurück, Tabs und Geteilte Ansicht, darunter die Werkzeuge; Seltenes im Menü «…».
  Quer: eine Leiste wie auf dem iPad.
- **Dateien:** eine Seite auf einmal, Umschalter «iPhone» / Server oben; übertragen mit «Hochladen» und
  «Herunterladen» statt Ziehen. Ohne Auswahl öffnet «Hochladen» die Dateiauswahl von iOS.
- **Einstellungen** über den ganzen Bildschirm: Liste der Bereiche, ein Bereich als eigene Seite.
- **Blätter** (Verbindung bearbeiten, Schnelle Verbindung) in einer Spalte.
- Im App Store erst mit Geräteauswahl «iPhone, iPad» (`TARGETED_DEVICE_FAMILY = "1,2"` in `src-tauri/gen/apple`);
  bis zur Freigabe durch Mike bleibt es bei «2» (nur iPad), weil Apple eine einmal veröffentlichte Geräteart nicht
  mehr entfernen lässt.

Vorschau im Browser: `website-tools/phone.mjs` (wie `shot.mjs`, mit iPhone-Kennung und Touch).

### iPhone Duo (faltbar) und schmale Fenster

- **Zugeklappt** (Aussenbildschirm 466 × 678 pt) die iPhone-Oberfläche, **aufgeklappt** (Innenbildschirm 951 × 669 pt)
  die iPad-Oberfläche mit Seitenleiste und Details. Massgebend ist die schmale Seite des Fensters (`< 600 pt` =
  iPhone-Oberfläche), nicht das Gerät; dasselbe gilt für ein iPad in schmaler Split View.
- **Wechsel ohne Neuladen:** `isPhone` (`src/titlebar.ts`) folgt der Fenstergrösse; bei einem Wechsel kommt das Ereignis
  `sesam:phone`. Bibliothek, Einstellungen, Tab-Leiste und offene Dateien-Tabs schalten um; offene Sitzungen, Blätter
  und Auswahl bleiben. Was beim Start nur für eine Oberfläche gebaut wurde (Umschalter «iPhone»/Server, Zurück in den
  Einstellungen), wird auf allen Mobilgeräten angelegt und in der anderen per CSS ausgeblendet.
- **Grösse aus `outerWidth`/`outerHeight`:** `screen` bleibt beim Aufklappen auf dem Wert des Aussenbildschirms stehen
  (und zeigt in Split View den ganzen Bildschirm). Das Viewport-Meta-Tag rechnet die Breite daraus.
- **Kamera seitlich:** Zugeklappt meldet iOS nur die Seite der Statusleiste (`safe-area-inset-right` 84 pt); um 180°
  gedreht liegt die Kamera aber gegenüber, darum quer beidseitig wie bei jedem iPhone. Aufgeklappt melden WebKit
  und UIKit die Kamera auch quer als oben 82 pt (`screen.orientation` bleibt hochkant); die Statusleiste liegt quer
  in beiden Lagen rechts, darum reserviert `fixSafeArea()` dann nur rechts. Ränder werden nach dem Start nach 0,5 s
  noch einmal gelesen, weil WebKit sie anfangs ohne `resize` nachliefert. Blätter stehen in der Mitte des freien
  Bereichs (`translate` um die halbe Differenz der Ränder).
- **Tab-Leiste:** Auf Touch-Geräten eine Leiste (Werkzeuge neben den Tabs) erst ab 600 px Viewport-Breite (iPhone
  quer, iPad); darunter zwei Leisten (iPhone hochkant, Duo zu und quer, Duo offen und hochkant), sonst wird der
  aktive Tab auf wenige Buchstaben gequetscht.
- Testen: Simulator «iPhone Duo», Zustand zu / halb offen / offen; Gerätename in Texten aus der Kennung
  («Auf meinem iPhone»), nicht aus der Oberfläche.

## Widget einschalten (iPad, bezahltes Entwicklerprogramm)

Der Code liegt bereit: `src-tauri/gen/apple/SesamWidget/SesamWidget.swift` (Widget «Zuletzt verwendet», klein,
mittel, gross; ein Tipp öffnet `sesam://open?id=…`). Die App schreibt die Liste selbst nach `widget.json` im
Ordner der App Group (`src-tauri/src/jumps.rs`); ohne App Group tut sie nichts. Das kostenlose Team kann keine
App Group ausstellen, darum ist das Widget noch in keinem Ziel und die App baut wie bisher.

Mit dem bezahlten Team:
1. Auf developer.apple.com die App Group `group.ch.sesam.remote` anlegen und der App-ID `ch.sesam.remote` geben.
2. In `sesam-remote_iOS/sesam-remote_iOS.entitlements` den Schlüssel `com.apple.security.application-groups`
   mit `group.ch.sesam.remote` eintragen.
3. In `project.yml` ein Ziel `SesamWidget` (Typ `app-extension`, Plattform iOS, ab iOS 16, Quelle
   `SesamWidget`, Bundle-ID `ch.sesam.remote.widget`, `NSExtensionPointIdentifier` =
   `com.apple.widgetkit-extension`, eigene Entitlements mit derselben App Group) anlegen, im App-Ziel unter
   `dependencies` mit `embed: true` eintragen, dann `xcodegen generate` (ohne Team-ID im Repository).

## Papierkorb und Web-Verzeichnis

- **SFTP:** Gelöschtes und Ersetztes landet in `~/.sesam-papierkorb/` im Home des Benutzers. Das ist bei
  normalen Servern ausserhalb des Web-Verzeichnisses. Ist das Home selbst das Web-Verzeichnis (manche
  Webhoster: Home = `public_html`, `www` oder `htdocs`), wäre der Papierkorb über das Web erreichbar; dann im
  Webserver `.sesam-papierkorb` sperren oder den Papierkorb in den Einstellungen auf 0 MB stellen.
- **FTP:** kein Papierkorb auf dem Server. Alte Fassungen beim Ersetzen sichert Sesam auf diesem Computer
  (Daten der App, je Server, gleiche Aufbewahrung wie der Papierkorb).

## Nächste Schritte

- iPad: Widget einschalten, sobald das bezahlte Programm da ist (siehe oben).
- macOS: eigene Kurzbefehl-Aktion «Verbindung öffnen». App Intents verlangen Swift-Code und Metadaten, die
  Xcode beim Bauen erzeugt; Tauri baut die Mac-App ohne Xcode-Projekt. Machbar über ein kleines Swift-Paket
  plus den Schritt `appintentsmetadataprocessor` im Build. Bis dahin: Kurzbefehl mit «URL öffnen».
- Windows: Sprungliste auf einem echten Windows-Rechner prüfen, Windows Hello vor dem Anzeigen von Passwörtern.
- Linux: Tastenkürzel an den Remotecomputer.
- Dateifenster: nach einem Verbindungsabbruch bei FTP (REST) und SCP fortsetzen (SFTP kann es), zuletzt besuchte Ordner je
  Verbindung, Bearbeiten auf dem iPad (dort gibt es kein Standardprogramm; denkbar über «Teilen»).

## Sprachen (Deutsch, Englisch)

Der Code schreibt deutsche Texte. `src/i18n.ts` übersetzt auf Englisch, was im DOM erscheint (Text, `title`,
`aria-label`, `placeholder`), mit dem Wörterbuch `src/i18n/en.json`: feste Texte und Vorlagen mit `{}` für
eingesetzte Werte (`{0}`, `{1}` bei anderer Reihenfolge). Die Menüleiste der Desktop-Apps (Rust) übersetzt der
Befehl `relabel_menu`, Titel der System-Dateidialoge `tr()`. Nutzerdaten bleiben unberührt (`[translate=no]`,
Terminal, Namen, Pfade). Code, der Beschriftungen als Schlüssel liest, nimmt `deText()` oder ein `data-`-Attribut.

- Sprache: Einstellungen › Allgemein › Sprache (Automatisch = Systemsprache, sonst Englisch), lokal gespeichert.
- Neue Texte: `node scripts/i18n.mjs check` listet, was im Wörterbuch fehlt; vor jedem Release laufen lassen.
- App Store: Hauptsprache Deutsch, `CFBundleLocalizations` de und en (`project.yml`, Info.plist).
