# Komfortfunktionen

## Ein Gerät, drei Türen

Ein Eintrag der Bibliothek ist ein Gerät: Adresse und Anmeldung, dazu die Dienste **Desktop** (RDP oder VNC), **Shell** (SSH) und **Dateien** (SFTP oder FTP). Die Karte zeigt die Dienste als Knöpfe unten rechts; der grün hervorgehobene öffnet sich auch per Doppelklick (*Bearbeiten › Standardansicht*).

Bei einer neuen Verbindung genügt die Adresse: Sesam fragt kurz die üblichen Ports ab (SSH 22, RDP 3389, VNC 5900, FTP 21 und eingetragene) und schaltet die Dienste ein, die antworten. Stellst du einen Schalter selbst um, bleibt deine Wahl.

In einer Sitzung wechselst du oben links zu den anderen Diensten desselben Geräts. Fehlt einer, steht im Menü «…» *Desktop einrichten …* bzw. *Shell einrichten …*.

Gibt es für dasselbe Gerät mehrere Einträge (zum Beispiel einen für die Shell, einen für VNC), bietet das Kontextmenü der Karte *«…» hier übernehmen* an: Der eine Eintrag bekommt die fehlenden Dienste und Zugangsdaten des anderen, dieser verschwindet. Vorher legt Sesam eine Sicherung der Bibliothek an (`library.json.vor-zusammenfuehren-…`). Haben beide denselben Dienst, etwa zwei RDP-Zugänge (Anmeldebildschirm und laufende Sitzung), bleiben es zwei Einträge.

## Online-Status und Aufwecken

In der Bibliothek zeigt ein grüner Punkt vor der Adresse, dass der Rechner antwortet. Fährst du mit der Maus darüber, steht die Latenz in Millisekunden. Ein grauer Punkt heisst «nicht erreichbar». Sesam prüft alle 30 Sekunden, solange die Bibliothek offen ist.

War ein Rechner einmal erreichbar, merkt sich Sesam seine MAC-Adresse (nur im selben Netz möglich). Ist er später aus, erscheint im Detailbereich **Aufwecken und verbinden**: Sesam schickt ein Wake-on-LAN-Signal und verbindet, sobald er antwortet. Die MAC-Adresse lässt sich auch unter *Bearbeiten › Erweitert* eintragen. Wake-on-LAN muss im BIOS/UEFI und bei der Netzwerkkarte eingeschaltet sein.

## Erste Hilfe

Klappt eine Verbindung nicht, öffnet **Erste Hilfe …** (Kontextmenü der Karte oder Leiste «Verbindung getrennt») eine Prüfung Schritt für Schritt: Namensauflösung, Erreichbarkeit, ob der Port offen ist, ob dort wirklich SSH, RDP, VNC bzw. FTP antwortet, die Anmeldung (SSH und RDP) und das Zertifikat bzw. den Hostschlüssel. Jeder Schritt bekommt ein Häkchen oder ein Kreuz mit einer kurzen Erklärung. Sesam ändert dabei nichts und bestätigt keine Schlüssel.

Je nach Befund steht darunter der passende Knopf: **Aufwecken** (schläft das Gerät und ist eine MAC-Adresse bekannt), **Berechtigungen …** (macOS blockiert das lokale Netz), **Über SSH-Tunnel verbinden** (Desktop-Port zu, SSH aber offen), **Zugangsdaten …** (Anmeldung abgelehnt) oder **Verbinden**.

## Desktop freischalten

Hat ein Gerät nur SSH eingetragen, steht auf der Karte bzw. im Kontextmenü **Desktop freischalten …**. Sesam fragt das Gerät per SSH, welches System läuft (nur lesen), und zeigt dann genau, was es mit sudo ausführen würde:

- **Raspberry Pi OS:** `raspi-config nonint do_vnc 0` schaltet VNC ein (wayvnc unter Wayland, RealVNC unter X11), Port 5900.
- **macOS:** Bildschirmfreigabe über `launchctl`, Port 5900. Je nach Version muss die Steuerung einmal am Mac selbst erlaubt werden.
- **Ubuntu mit GNOME:** das Setup-Script von Sesam startet in einer Shell und fragt jeden Schritt nach (RDP, Port 3389).

Erst «Mit sudo ausführen» bzw. «Setup-Script starten» ändert etwas; das sudo-Passwort fragt Sesam bei Bedarf ab und speichert es nicht. Danach trägt Sesam den Desktop in der Verbindung ein. Andere Systeme erkennt Sesam, schaltet dort aber nichts ein.

## Sicher über SSH verbinden

Unter *Bearbeiten › Desktop* schickt **Sicher über SSH verbinden** RDP oder VNC durch einen SSH-Tunnel. Der Desktop-Dienst muss dann nicht offen im Netz stehen. Klassisches VNC, das selbst nicht verschlüsselt, ist so geschützt. Die Verbindung braucht dafür SSH (*Dienste › Shell*); den Schlüssel des Servers einmal in der Shell bestätigen.

## Automatisch wiederverbinden

Bricht eine RDP-Verbindung ab, etwa durch WLAN-Wechsel oder Ruhezustand, verbindet Sesam selbst neu: bis zu fünf Versuche nach 2, 4, 8, 16 und 30 Sekunden. Windows setzt dabei die laufende Sitzung fort. Trennt der Server absichtlich (Abmelden, anderer Benutzer), verbindet Sesam nicht neu.

## Befehlspalette

**Strg+Umschalt+P** (macOS ⌘⇧P) öffnet die Befehlspalette: Namen einer Verbindung oder Aktion tippen, mit den Pfeiltasten wählen, Enter. Sie kennt alle Verbindungen (Desktop, Shell, Dateien), neue und schnelle Verbindungen, neue Terminals, die Einstellungen, die Hilfe und den Zwischenablage-Verlauf.

## Textbausteine und «An alle Shells senden»

In jeder Shell unter **…**:

- **Textbausteine:** häufige Befehle je Verbindung speichern und mit einem Klick einfügen. Endet ein Baustein mit `\n`, wird er gleich ausgeführt. Keine Passwörter speichern, die Bausteine liegen unverschlüsselt.
- **Textbausteine für alle Verbindungen:** unter *Einstellungen › Shell*, mit Namen, auf Wunsch nur für eine Gruppe oder ein System. Jede Zeile wird ausgeführt. `{{Name}}` fragt beim Einfügen nach einem Wert (`journalctl -u {{Dienst}} -f`), `{{host}}`, `{{user}}` und `{{name}}` setzt Sesam selbst ein. Die IT kann Bausteine über die Konfigurationsdatei oder die Sesam-Verwaltung vorgeben (`terminal.snippets`).
- **An alle Shells senden:** Was du tippst, geht zusätzlich an alle anderen offenen Shells, etwa um dasselbe Update auf mehreren Servern zu starten. Nochmals wählen schaltet es aus.

## Beim Verbinden ausführen

Im Blatt der Verbindung unter *Shell und Dateien*: Zeilen, die Sesam nach dem Anmelden in jede neue SSH-Shell tippt, zum Beispiel `cd /var/www` oder `sudo -i`. Bei einer gehaltenen Shell (tmux) nur beim ersten Verbinden des Tabs, damit nichts in eine laufende Sitzung geht. Aus einer importierten Datei übernimmt Sesam diese Zeilen nie; von der IT verteilte Verbindungen dürfen sie mitbringen.

## Wecker

Läuft ein Befehl länger als 15 Sekunden und du bist in einem anderen Tab oder Programm, markiert Sesam den Tab und meldet sich im Dock (macOS) bzw. in der Taskleiste (Windows, Linux), sobald die Eingabeaufforderung zurück ist. Ebenso beim Klingelzeichen der Shell. Der Knopf **Wecker** in der Shell meldet gezielt, wenn der laufende Befehl fertig ist oder ein bestimmter Text erscheint (etwa «Build succeeded» oder «ERROR»). Ausschalten unter *Einstellungen › Shell*.

## Leuchtstift

Fehler (rot), Warnungen (gelb) und Erfolgsmeldungen (grün) hinterlegt Sesam in neuen Zeilen der Shell, in den Farben des Farbschemas; Deutsch und Englisch. Eigene Regeln (regulärer Ausdruck und Farbe) unter *Einstellungen › Shell › Regeln*. In Vollbild-Programmen wie vim, less oder htop bleibt alles, wie es ist.

## Assistent

Der Knopf **Assistent** in der Shell (Strg+Umschalt+J) nimmt entgegen, was geschehen soll, etwa «grösste Ordner unter /var zeigen», und schlägt einen Befehl vor. **Einsetzen** schreibt ihn in die Eingabezeile, **Ausführen** fragt vorher nach; riskante Befehle sind rot markiert. Danach kann er die Ausgabe auswerten.

- Er braucht deinen API-Schlüssel oder die Adresse eines lokalen Modells (*Einstellungen › Shell › Fehler erklären*).
- Er bekommt nur deine Frage und die Art des Systems. **Shell mitlesen** schickt je Verbindung zusätzlich die letzten 60 Zeilen mit; gespeicherte Passwörter und Angaben wie `password=…` ersetzt Sesam vorher.
- Ausschalten: *Einstellungen › Funktionen › Assistent*.

## Container

Läuft auf dem Server Docker oder Podman, listet der Knopf **Container** in der Shell alle Container, laufende zuerst. Pro Container: **Shell im Container** (neuer Tab mit bash, sonst sh), **Protokoll verfolgen**, **Neu starten**, **Stoppen** bzw. **Starten**. Ist der Benutzer nicht in der Gruppe `docker`, nimmt Sesam `sudo`, wenn es ohne Passwort erlaubt ist; sonst sagt Sesam, was fehlt. Sesam installiert nichts auf dem Server.

## Kubernetes

Der Knopf **Kubernetes** in der Shell zeigt Pods, Anwendungen (Deployments, StatefulSets, DaemonSets) und Dienste, Probleme zuoberst. Sesam nimmt das `kubectl` auf dem Server, auch von k3s und microk8s, im lokalen Terminal das dieses Computers. Es gelten die Rechte deiner kubeconfig; Sesam installiert nichts.

- **Shell im Pod**, **Protokoll verfolgen** und **Beschreiben** öffnen einen neuen Tab.
- **Port öffnen …** startet `kubectl port-forward` in einem neuen Tab und holt den Port über SSH hierher. Strg+C im Tab beendet ihn.
- **Neu starten**, **Skalieren …** und **Pod löschen …** fragen vorher.

## Mosh

Mit **Mosh** (in der Verbindung unter «Dienste») bleibt die Shell offen, wenn das WLAN wechselt, das Gerät schläft oder die Leitung aussetzt. Sesam meldet sich über SSH an, startet `mosh-server` und führt die Shell danach verschlüsselt über UDP.

- Auf dem Server: Paket `mosh` installieren (`sudo apt install mosh`, `brew install mosh`), UDP 60000–61000 in der Firewall öffnen.
- Fehlt etwas davon, läuft die Shell über SSH; der Grund steht unten in der Statuszeile.
- Mosh überträgt nur den sichtbaren Bildschirm. Zum Zurückblättern `tmux` oder `less` auf dem Server benutzen.
- Container, Kubernetes, Ports und Hochladen laufen weiter über SSH. Nach einem Netzwechsel brauchen sie «Neu verbinden».
- Über einen Sprungserver geht Mosh nicht.

## Telnet und serielle Konsole

Für Switches, Router und Geräte ohne SSH. In der Verbindung unter **Shell und Dateien** bei «Über» **Telnet** oder **Seriell** wählen.

- **Seriell** (nur an Computern): Adapter einstecken, Sesam schlägt den Anschluss vor. Die Baudrate steht im Handbuch des Geräts; oft 9600 (Switches) oder 115200 (Raspberry Pi, Router). Zeichensalat heisst fast immer: falsche Baudrate. Bleibt es leer, einmal Enter drücken.
- **Telnet** ist unverschlüsselt: Passwort und Eingaben kann jeder im selben Netz mitlesen. Nur für Geräte ohne SSH.
- **Unterbrechung senden** (BREAK) in der Werkzeugleiste, etwa um einen Cisco-Switch beim Start in ROMMON zu bringen.
- Unter Linux braucht der Zugriff auf den Anschluss die Gruppe `dialout`: `sudo usermod -aG dialout $USER`, danach neu anmelden.

## Gemeinsame Sitzung

Der Knopf **Gemeinsame Sitzung** in einer Shell erstellt einen Link. Wer ihn in Sesam öffnet oder unter **Schnelle Verbindung** einfügt, bittet um Einlass; oben im Tab erscheint der Name mit **Zulassen** und **Ablehnen**.

- Neue Personen schauen nur zu. **Darf tippen** schaltest du je Person ein und jederzeit wieder aus. Wer tippen darf, arbeitet mit deinen Rechten.
- Alle sehen dieselbe Grösse wie du; die Schrift passt sich beim Gast an.
- Der Link gilt, bis du die Freigabe beendest oder die Shell schliesst. Er enthält den Schlüssel: nur über einen Weg schicken, dem du vertraust.

**Weg der Verbindung:** direkt im gleichen Netz oder VPN, sonst über den Server der geteilten SSH-Shell. Dafür braucht die andere Person dort eine eigene SSH-Anmeldung in Sesam, und der Server muss Weiterleitungen erlauben (`AllowTcpForwarding`). Lokale Terminals, Telnet, serielle Konsole und Mosh lassen sich nur direkt teilen. Fragt die Firewall des Computers beim ersten Teilen, muss sie Sesam zulassen. Auf iPhone und iPad endet die Freigabe, wenn das System Sesam im Hintergrund anhält.

Ausschalten: Einstellungen › Funktionen, für alle Geräte mit `features.share`.

## Cloud-Inventar

**Einstellungen › Funktionen › Cloud-Inventar** (oder Importieren › Aus der Cloud) holt die Maschinen deines Anbieters als Verbindungen: Linux mit Shell, Windows mit Desktop. Neue kommen von selbst dazu, Name und Adresse bleiben aktuell. Was du an einer Verbindung änderst, bleibt; löschst du eine, kommt sie nicht wieder.

Sesam liest nur. Lege deshalb einen Zugang nur mit Leserechten an:

- **Hetzner Cloud:** Projekt › Sicherheit › API-Tokens, Berechtigung «Lesen».
- **Proxmox VE:** API-Token mit der Rolle PVEAuditor auf `/vms`. Adressen kommen vom QEMU-Gast-Agent; bis Proxmox VE 8 braucht das Token dafür zusätzlich `VM.Monitor`.
- **Amazon EC2:** IAM-Benutzer mit `ec2:DescribeInstances` und `ec2:DescribeRegions`.
- **Microsoft Azure:** App-Registrierung mit Client-Geheimnis und der Rolle «Leser» auf dem Abonnement.
- **OpenStack** (Infomaniak, OVHcloud …): Anwendungs-Zugangsdaten mit der Rolle «reader».

Maschinen ohne Adresse (ausgeschaltet, kein Gast-Agent) zeigt der Dialog an und nimmt sie auf, sobald sie eine haben.

## Server-Puls

Einstellungen › Funktionen › **Zustand der Server prüfen**: Sesam prüft Platte, Speicher, Last, Updates und Zertifikate
aller Verbindungen mit SSH von selbst, solange Sesam offen ist. Es meldet nur Neues; ein Ausfall zählt erst nach zwei
Versuchen. Die Details einer Verbindung zeigen den Verlauf und schätzen, wann die Platte voll ist.

- Von selbst geht es nur mit gespeicherter Anmeldung, ohne Einmalcode und ohne Sicherheitsschlüssel zum Berühren.
- **Platte warnt ab** bestimmt, ab wann «Braucht Aufmerksamkeit» erscheint.

## Geplante Aufgaben

Befehlspalette › **Geplante Aufgaben …**: Befehle täglich, werktags, wöchentlich oder alle … Minuten auf einem Server,
einer Gruppe oder allen. Sesam zeigt das letzte Ergebnis und meldet Fehler, Änderungen oder jeden Lauf. Aufgaben laufen
nur, solange Sesam offen ist; «Verpasste Termine nachholen» holt den letzten Termin beim nächsten Start nach.

## Auf vielen Servern ausrollen

Befehlspalette › **Befehl auf mehreren Servern …** oder Rechtsklick auf eine Gruppe. «Zuerst nur ein Server» führt den
Befehl auf dem ersten aus und wartet dann auf dich, «Beim ersten Fehler anhalten» nimmt einen Server nach dem anderen.
Ergebnisse lassen sich als CSV sichern, der Befehl als Aufgabe planen.

## Aufzeichnung

Unter *Einstellungen › Shell › Aufzeichnung* zeichnet Sesam jede SSH-Shell mit Zeit auf, im offenen Format asciicast v2 (wie asciinema). **Ansehen …** listet die Aufzeichnungen; der Abspieler kürzt lange Pausen, spielt schneller (bis 8×) und springt mit dem Regler. Die Dateien liegen unverschlüsselt im Ordner `recordings` neben der Bibliothek und werden nach der eingestellten Zeit gelöscht; eine Datei wird höchstens 200 MB gross. Passwörter, die der Server beim Tippen nicht anzeigt, stehen nicht darin. Befehlspalette: «Aufzeichnungen der Shell …».

## Sesam sperren

Unter *Einstellungen › Sicherheit › Sesam sperren nach* deckt Sesam nach 5 bis 60 Minuten ohne Bedienung alle Fenster zu; Sitzungen laufen darunter weiter. Entsperren mit Touch ID, Face ID oder dem Gerätepasswort (Mac, iPad, iPhone) bzw. Windows Hello. Unter Linux und auf Windows ohne Hello ist die Sperre ein Sichtschutz ohne Prüfung. Sofort sperren: Befehlspalette › «Sesam sperren».

## Verbindungsqualität

Im Desktop-Tab steht oben links, wie viele Bildaktualisierungen pro Sekunde ankommen, wie viele Bilddaten das sind (entpackt) und die Latenz zum Rechner. Fährst du mit der Maus darüber, erscheinen die Werte ausführlich.

## Zwischenablage-Verlauf

Sesam merkt sich die letzten 25 Texte der Zwischenablage, auch Kopien vom entfernten Rechner, solange Sesam im Vordergrund ist. Sie stehen in der Befehlspalette unter «Zwischenablage: …»; Enter legt den Text wieder in die Zwischenablage. Der Verlauf liegt nur im Arbeitsspeicher und ist nach dem Beenden weg.

## Dateien hinüberreichen

- **Auf die Shell ziehen** (SSH): Sesam lädt die Dateien in den aktuellen Ordner der Shell und setzt die Pfade in die Zeile. Den Ordner kennt Sesam, wenn die Shell ihn meldet (OSC 7, z. B. in der fish-Shell oder mit `vte.sh` unter GNOME); sonst fragt Sesam nach dem Zielordner. Bei einer lokalen Shell kommt nur der Pfad in die Zeile.
- **Auf das Remote-Bild ziehen** (RDP/VNC): Sesam lädt die Dateien über SSH desselben Geräts in dessen Downloads-Ordner (sonst Schreibtisch bzw. `~/Sesam-Ablage`) und zeigt den Pfad. Ohne SSH sagt Sesam, warum es nicht geht; unter RDP hilft ein freigegebener Ordner.
- **Dateifenster:** *… › Dem Ordner der Shell folgen* zieht die rechte Seite mit, wenn eine Shell desselben Geräts den Ordner wechselt (wenn die Shell ihn meldet).
