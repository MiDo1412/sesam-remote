# SSH und SFTP

SSH bietet die Shell, SFTP den Dateitransfer (Ansicht «Dateien») und die Übergabe von Dateien und
Bildern über die gemeinsame Zwischenablage.

## Linux

```
sudo apt install openssh-server
```

```
sudo systemctl enable --now ssh
```

Port 22 in der Firewall öffnen (bei aktivem ufw):

```
sudo ufw allow 22/tcp
```

## macOS

**Systemeinstellungen › Allgemein › Teilen › Entfernte Anmeldung** einschalten.

## Mit Schlüssel statt Passwort anmelden

Sesam nimmt **ed25519-, ECDSA- und RSA-Schlüssel** im OpenSSH-Format, als PEM-Datei (`BEGIN RSA PRIVATE KEY`,
`BEGIN PRIVATE KEY`, `BEGIN EC PRIVATE KEY`, wie sie Azure, AWS oder OpenSSL ausgeben) oder als PuTTY-Datei
(`.ppk`, Version 2 und 3). Ist der Schlüssel mit einer Passphrase geschützt, gilt das Passwort der Verbindung
als Passphrase. Einen neuen Schlüssel auf diesem Computer erzeugen:

```
ssh-keygen -t ed25519
```

Den öffentlichen Schlüssel auf den Server bringen:

```
ssh-copy-id <benutzer>@<server>
```

Unter Windows ohne `ssh-copy-id` den Inhalt von `%USERPROFILE%\.ssh\id_ed25519.pub` auf dem
Server ans Ende von `~/.ssh/authorized_keys` anfügen.

**In Sesam:** im Sheet bei «SSH-Schlüssel» «Schlüssel einfügen oder Datei wählen …» wählen und mit
«Datei wählen …» die Schlüsseldatei öffnen (`id_ed25519` ohne `.pub`, `.pem` oder `.ppk`; auf iPad und iPhone
über «Dateien») oder ihren Inhalt einfügen. Der Schlüssel liegt danach verschlüsselt im Tresor, die Datei
braucht Sesam nicht mehr.

## Beim ersten Verbinden

Sesam zeigt den Fingerabdruck des Servers. Vergleichen mit:

```
ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
```

## Erweitert

Im Sheet unter «Erweitert»:

- **Dateiübertragung:** Automatisch nimmt SFTP und weicht auf SCP aus, wenn der Server kein SFTP hat.
  Mit SCP geht Hoch- und Herunterladen und «Neuer Ordner», aber kein Umbenennen und Löschen.
- **Sprungserver:** eine andere Verbindung aus der Bibliothek, über die Sesam weiterverbindet
  (wie `ssh -J`). Den Sprungserver vorher einmal direkt öffnen und seinen Fingerabdruck bestätigen.
- **SSH-Agent:** nimmt die Schlüssel aus Pageant oder dem OpenSSH-Agenten von Windows.
  «Agent weiterreichen» nur bei Servern, denen du vertraust.
- **Portweiterleitungen:** je Zeile eine Regel, aktiv solange eine Shell offen ist.
  `L8080 localhost:80` macht Port 80 des Servers hier unter `localhost:8080` erreichbar,
  `R9000 localhost:3000` macht Port 3000 dieses Computers auf dem Server unter Port 9000 erreichbar,
  `D1080` ist ein SOCKS5-Proxy auf `localhost:1080`.
- **Keepalive, Kompression, veraltete Algorithmen:** für instabile Leitungen und alte Server.

## Shell auf dem Server halten (tmux)

Unter *Bearbeiten › Dienste › Shell auf dem Server halten* läuft die Shell in einer tmux-Sitzung auf dem Server. Bricht die Verbindung ab (Ruhezustand, WLAN-Wechsel, VPN), läuft dort alles weiter; Sesam verbindet neu und hängt dieselbe Sitzung wieder an. Jeder Shell-Tab einer Verbindung hat seine eigene Sitzung (`sesam-…-0`, `-1` …).

Sesam stellt tmux so ein, dass es sich wie ein normales Terminal anfühlt: keine Statuszeile, keine tmux-Tastenkürzel, das Mausrad blättert im Verlauf. Markierst du Text mit der Maus, landet er beim Loslassen in der Zwischenablage dieses Rechners (tmux schickt ihn per OSC 52). Ganz normal wie ohne tmux markierst du mit gedrückter Wahltaste (⌥, Mac) bzw. Umschalttaste (Windows). Bei sehr altem tmux (vor 2.2) bleiben einzelne dieser Einstellungen aus.

Fehlt tmux auf dem Server, startet eine normale Shell mit einem Hinweis; Sesam installiert nichts. Unter *… › Gehaltene Sitzungen* siehst du die Sesam-Sitzungen auf diesem Server, auch verwaiste, und kannst sie beenden.

Nach dem ersten Abbruch einer Shell fragt Sesam einmal, ob es sie künftig halten soll.

## Türöffner: Dienste auf dem Server im Browser

Startest du auf dem Server etwas, das nur dort lauscht (ein Entwicklungsserver, Grafana, die Weboberfläche eines Geräts), zeigt die Shell meist eine Adresse wie `http://localhost:3000`, `127.0.0.1:8080`, `0.0.0.0:8000` oder `[::1]:9000`. Fährst du mit der Maus darüber, unterstreicht Sesam sie; ⌘-Klick (Mac) bzw. Strg+Klick öffnet sie im Browser dieses Computers. Dafür leitet Sesam einen freien Port auf `127.0.0.1` hier über die bestehende SSH-Verbindung zu diesem Port auf dem Server weiter; im Netz ist dabei nichts zusätzlich offen.

Mit der Shell schliessen sich auch ihre Türen.

## Ports und Tunnel

Der Knopf **Ports und Tunnel** in der Shell listet die Dienste, die auf dem Server lauschen, mit Programm und Port. Ein Schalter öffnet den Dienst auf diesem Gerät, wenn möglich unter demselben Port (Ports unter 1024 plus 8000, also 80 auf 8080); die Weltkugel öffnet ihn im Browser. Die **Stecknadel** öffnet den Tunnel bei jedem Verbinden wieder.

**Neuer Tunnel …** öffnet Dienste im Netz des Servers (etwa eine Datenbank), umgekehrt einen Dienst von hier auf dem Server, oder einen SOCKS5-Proxy, der alles über den Server schickt. Tunnel lauschen hier nur auf `127.0.0.1` und enden mit der Shell. Programme anderer Benutzer sieht Sesam nur, wenn sudo ohne Passwort erlaubt ist.

## Papierkorb auf dem Server und Rückgängig

Was du im Dateifenster löschst oder beim Hochladen ersetzt, löscht Sesam nicht sofort: es kommt in einen versteckten Papierkorb im Home des Benutzers auf dem Server (`~/.sesam-papierkorb/<Datum-Zeit>/`). In der Übertragungsliste steht dazu **Rückgängig**; ⌘Z (Mac) bzw. Strg+Z holt das zuletzt Gelöschte zurück. Nach 7 Tagen (einstellbar unter *Einstellungen › Allgemein*) räumt Sesam beim nächsten Verbinden auf.

Liegt etwas auf einem anderen Dateisystem als das Home (z. B. ein eingehängtes Laufwerk), lässt es sich nicht in den Papierkorb verschieben. Dann fragt Sesam, ob es endgültig löschen soll. Mit Administratorrechten (sudo) Gelöschtes kommt ebenfalls in den Papierkorb; Rückgängig holt es dann mit sudo zurück.

Ersetzt du eine Datei, die deinem Benutzer nicht gehört (z. B. in `/etc`), kopiert Sesam die alte Fassung nach Rückfrage mit sudo in deinen Papierkorb und merkt sich Besitzer und Rechte. Rückgängig schreibt sie mit sudo an den alten Ort zurück, wieder mit dem ursprünglichen Besitzer und den ursprünglichen Rechten.

Grosse Dateien und Ordner (Standard: über 500 MB, einstellbar unter *Einstellungen › Allgemein*) legt Sesam nicht still in den Papierkorb, sondern fragt, ob ohne Papierkorb gelöscht bzw. ersetzt werden soll.

Bei FTP gibt es keinen Papierkorb; dort löscht Sesam nach Rückfrage endgültig.
