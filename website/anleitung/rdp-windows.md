# RDP mit Windows

Als Ziel für Remotedesktop eignen sich nur **Windows Pro und Enterprise**; Windows Home bietet
keinen Remotedesktop-Zugang.

## Einrichten

**Einstellungen › System › Remotedesktop** einschalten. Windows öffnet dabei die Firewall für
Port 3389.

Standardmässig dürfen sich Administratoren anmelden. Weitere Konten unter **Remotedesktopbenutzer**
hinzufügen.

## In Sesam

- RDP aktiv, Port 3389.
- Benutzer: das Windows-Konto. Bei einem Microsoft-Konto die E-Mail-Adresse.
- Domäne: nur in einer Firmendomäne, sonst leer lassen.
- Beim ersten Verbinden zeigt Sesam den Fingerabdruck des Zertifikats zum Bestätigen.

## Mehr als der Desktop

Unter *Bearbeiten › Erweitert* gibt es dieselben Einstellungen wie in mstsc, nur übersichtlicher:

- **Darstellung:** «Ausgewogen» lässt das Hintergrundbild weg, «Langsame Leitung» auch Designs und Animationen und
  überträgt 16-Bit-Farben. Für Mobilfunk oder schwache VPNs.
- **Skalierung:** Schrift und Symbole drüben fest auf 100 bis 300 %, sonst wie dieser Bildschirm.
- **Tastatur:** Das Layout, das Windows annimmt, vor allem am Anmeldebildschirm. «Wie dieses Gerät» liest es selbst.
- **Gerätename:** So heisst dieses Gerät drüben (`%CLIENTNAME%`), wichtig für Lizenzen und Druckerzuordnung.
- **Zeitzone:** Windows zeigt deine Ortszeit, wenn auf dem Server die Richtlinie *Umleitung der Zeitzone
  zulassen* an ist (Computerkonfiguration › Administrative Vorlagen › Windows-Komponenten › Remotedesktopdienste ›
  Remotedesktopsitzungs-Host › Geräte- und Ressourcenumleitung).
- **Startprogramm:** Windows startet nur dieses Programm statt des Desktops; mit Arbeitsordner.
- **Verbindungsbroker:** Für Remotedesktopdienste mit Sammlungen. Am einfachsten die .rdp-Datei der Firma importieren,
  dann steht der Wert schon drin.
- **Drucker:** Standarddrucker oder alle. Unter Windows braucht der Server den Treiber des Druckers (ohne Easy Print);
  unter macOS und Linux erscheint drüben der Drucker «Sesam», der hier am Standarddrucker druckt.
- **Smartcards** und **alle Laufwerke** (nur Sesam unter Windows).
- **Zwischenablage:** in beide Richtungen, nur zum Remotecomputer oder nur von ihm, z. B. wenn keine Daten den
  Server verlassen sollen.
- **Alle Monitore:** gleich über alle Bildschirme, wie *Alle Monitore verwenden*.

In der Sitzung: **Windows-Touch** (Touch-Menü) gibt Finger, Gesten und Stift mit Druck und Neigung an Windows weiter,
wie an einem Tablet. Unter *Tasten* sind Win+L, Win+R, Win+E, Win+D, Win+Tab, Win+X, Win+I und Win+Umschalt+S
dazugekommen. **Aufzeichnen** speichert die Sitzung als Video (unter Linux mit dem Paket gstreamer1.0-plugins-bad). Im Kontextmenü der Verbindung: **Als RDP-Datei
speichern** für mstsc oder Kollegen ohne Sesam (ohne Passwort).

## Nur PIN oder kennwortloses Microsoft-Konto

Windows nimmt bei Remotedesktop **kein Windows Hello**: keine PIN, kein Gesicht, kein Fingerabdruck. Es
braucht ein Kennwort. Meldest du dich am PC nur mit PIN an, hast du zwei Wege:

**Microsoft-Konto mit Kennwort (dein gewohnter Desktop).** Hat dein Konto noch ein Kennwort, gib in Sesam
die E-Mail-Adresse und dieses Kennwort ein. Hast du auf account.microsoft.com die **kennwortlose
Anmeldung** eingeschaltet, gibt es kein Kennwort mehr; dann dort unter **Sicherheit › Erweiterte
Sicherheitsoptionen** die kennwortlose Anmeldung wieder ausschalten und ein Kennwort setzen. Danach
einmal am PC mit diesem Kennwort anmelden (Anmeldeoptionen › Schlüssel), damit Windows es kennt.

**Eigenes lokales Konto nur für den Fernzugriff (Microsoft-Konto bleibt kennwortlos).** In einer
PowerShell als Administrator:

```powershell
$pw = Read-Host -AsSecureString "Kennwort für den Fernzugriff"
New-LocalUser -Name "fernzugriff" -Password $pw -PasswordNeverExpires
Add-LocalGroupMember -SID "S-1-5-32-555" -Member "fernzugriff"
```

In Sesam dann Benutzer `fernzugriff` und dieses Kennwort. Das ist ein eigener Desktop, nicht dein
angemeldeter; dafür bleibt dein Microsoft-Konto ohne Kennwort. `S-1-5-32-555` ist die Gruppe
Remotedesktopbenutzer in jeder Windows-Sprache.
