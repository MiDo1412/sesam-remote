import { invoke, Channel } from "@tauri-apps/api/core";
import { features } from "./features";
import { isMobile } from "./titlebar";

export interface Connection {
  id: string;
  name: string;
  group: string;
  address: string;
  vncPort: number | null;
  sshPort: number | null;
  rdpPort: number | null;
  rdpDomain: string;
  /** Eigener RDP-Benutzer; leer = Benutzer der Verbindung */
  rdpUser: string;
  /** "" Windows/anderer Server, "login" GNOME-Anmeldebildschirm, "session" laufende Sitzung übernehmen */
  rdpTarget: "" | "login" | "session";
  rdpSessionUser: string;
  desktopProtocol: "vnc" | "rdp";
  user: string;
  defaultView: "desktop" | "shell" | "files";
  orientation: "landscape" | "portrait";
  /** Touch-Bedienung: Zeiger schieben wie auf einem Touchpad oder direkt tippen; fehlt = Touchpad. */
  touchMode?: "touchpad" | "direct" | "native";
  sharedClipboard: boolean;
  playAudio: boolean;
  rdpMicrophone: boolean;
  /** Zertifikat nicht prüfen (unsicher, nur für Tests). */
  skipCertCheck: boolean;
  os: "" | "ubuntu" | "linux" | "macos" | "windows" | "raspberry";
  customThumb: boolean;
  credentialId: string | null;
  /** Gespeicherte Zugangsdaten nur für RDP, VNC bzw. das RD-Gateway */
  rdpCredentialId: string | null;
  vncCredentialId: string | null;
  gatewayCredentialId: string | null;
  /** RDP nur mit Kerberos. */
  rdpNoNtlm: boolean;
  rdpLoginScreen?: boolean;
  rdpWebauthn?: boolean;
  rdpEntra?: boolean;
  /** KDC oder KDC-Proxy-URL; leer = per DNS. */
  rdpKdc: string;
  /** RD-Gateway host[:port]; leer = direkt. */
  rdpGateway: string;
  /** Leer = gleiche Zugangsdaten wie die Verbindung. */
  rdpGatewayUser: string;
  /** RDP-Darstellung: "" beste, "balanced" ohne Hintergrund/Animationen, "low" langsame Leitung */
  rdpPerformance?: "" | "balanced" | "low";
  /** Windows-Layout-ID wie «00000807»; leer = wie dieses Gerät */
  rdpKeyboardLayout?: string;
  /** Gerätename auf dem Server; leer = Rechnername */
  rdpClientName?: string;
  /** Statt des Desktops starten (mstsc «Programme») */
  rdpStartProgram?: string;
  rdpStartDir?: string;
  /** Verbindungsbroker (loadbalanceinfo) */
  rdpLoadBalance?: string;
  /** Drucker: "" aus, Standarddrucker oder alle */
  rdpPrinters?: "" | "default" | "all";
  rdpSmartcard?: boolean;
  /** Alle Laufwerke (nur Windows) */
  rdpDrives?: boolean;
  /** Richtung der Zwischenablage: "" beide */
  rdpClipboard?: "" | "toRemote" | "fromRemote";
  /** Skalierung in %, 0 = wie dieses Gerät */
  rdpScale?: number;
  rdpAllMonitors?: boolean;
  rdpTimeZone?: boolean;
  sharedFolder: string;
  fitToWindow: boolean;
  hasPassword: boolean;
  hasVncPassword: boolean;
  hasRdpPassword: boolean;
  hasGatewayPassword: boolean;
  hasKey: boolean;
  /** Dateiübertragung: SFTP, sonst SCP ("auto") oder fest. */
  fileTransfer: "auto" | "sftp" | "scp";
  /** null = FTP aus */
  ftpPort: number | null;
  /** FTPS explizit (AUTH TLS), implizit oder unverschlüsselt */
  ftpSecurity: "explicit" | "implicit" | "none";
  /** VNC-Bildqualität (JPEG-Stufe) */
  vncQuality: "balanced" | "high" | "low" | "lossless";
  ftpActive: boolean;
  /** Bei SSH und FTP: womit «Dateien» verbindet */
  filesVia: "ssh" | "ftp";
  /** Veraltete SSH-Algorithmen (SHA-1, CBC, 3DES, ssh-rsa) zusätzlich anbieten. */
  sshLegacy: boolean;
  /** Sekunden, 0 = aus */
  sshKeepalive: number;
  sshCompression: boolean;
  /** Aus dem Cloud-Inventar: «<Quelle>/<Maschine>», "" = eigene; Name beim Anbieter */
  cloud: string;
  cloudName: string;
  /** Telnet-Konsole, null = aus */
  telnetPort: number | null;
  /** Serielle Konsole an diesem Computer: «COM3 115200 8N1 none», "" = aus */
  serial: string;
  /** Shell über Mosh (UDP): bleibt bei Netzwechsel und Ruhezustand bestehen */
  mosh: boolean;
  /** Portweiterleitungen der Shell: «L8080 localhost:80», «R9000 localhost:3000», «D1080» */
  forwards: string[];
  /** Sprungserver: ID einer anderen Verbindung, "" = direkt */
  jumpHost: string;
  /** Zuerst mit dem SSH-Agenten anmelden (Pageant / Windows-OpenSSH-Agent). */
  sshAgent: boolean;
  /** Agent an den Server weiterreichen (nur Shell, nur mit sshAgent). */
  agentForward: boolean;
  lastUsed: string | null;
  /** MAC-Adresse für Wake-on-LAN (selbst ermittelt oder eingetragen). */
  mac: string;
  /** Desktop durch einen SSH-Tunnel. */
  sshTunnel: boolean;
  /** "" = aus, "tmux" = Shell auf dem Server halten. */
  persistShell?: string;
  /** Befehle, die Sesam nach dem Anmelden in die Shell tippt (eine Zeile je Befehl). */
  startupCommand?: string;
  /** KI-Assistenten dürfen über MCP Befehle ausführen (ab Werk aus). */
  aiCommands?: boolean;
  /** Von der IT verteilt: Name der Quelle («firma.json»); leer = eigene Verbindung (src-tauri/src/managed.rs). */
  managed?: string;
  /** Von der Quelle festgelegte Felder; im Formular gesperrt. */
  managedKeys?: string[];
}

export interface Cred {
  id: string;
  name: string;
  user: string;
  hasPassword: boolean;
  hasKey: boolean;
  /** Zuletzt für eine Anmeldung benutzt (Sekunden seit 1970). */
  lastUsed?: number | null;
  /** UID eines Keeper-Eintrags: Anmeldung kommt beim Verbinden aus Keeper. */
  keeper?: string | null;
}

/** Eintrag aus Keeper zur Auswahl (ohne Geheimnisse). */
export interface KeeperItem {
  uid: string;
  title: string;
  user: string;
  hasPassword: boolean;
  hasKey: boolean;
}

/** Gruppe der Seitenleiste (Reihenfolge, Farbe); Mitglieder über `Connection.group`. */
/** Benannte Anordnung offener Tabs (src-tauri/src/library.rs `Workspace`). */
export interface Workspace {
  name: string;
  tabs: { conn: string; kind: "desktop" | "shell" | "files" }[];
  split?: { a: number; b: number; dir: "right" | "down"; ratio: number } | null;
  active: number;
}

export interface Group {
  name: string;
  /** "" oder eine Vorgabe aus GROUP_COLORS (groups.ts) */
  color: string;
}

export type ShellEvent = { kind: "data"; data: number[] } | { kind: "closed"; reason: string } | { kind: "note"; text: string }
  /** Nur beim Gast einer gemeinsamen Sitzung (share.ts). */
  | { kind: "size"; cols: number; rows: number } | { kind: "typing"; allowed: boolean };

/** Präfix eines Fehlers bei unbekanntem Host: `HOSTKEY_UNKNOWN:<Algorithmus>|<SHA256-Fingerabdruck>` */
export const HOSTKEY_UNKNOWN = "HOSTKEY_UNKNOWN:";
/** VNC über TLS: `CERT_UNKNOWN:<SHA256>` bzw. `CERT_CHANGED:<SHA256>` */
/** Anzeigeskalierung dieses Bildschirms in Prozent (Windows «Skalierung», macOS Retina), für RDP. */
const displayScale = () => Math.min(500, Math.max(100, Math.round((devicePixelRatio || 1) * 100)));
export const CERT_UNKNOWN = "CERT_UNKNOWN:";
export const CERT_CHANGED = "CERT_CHANGED:";

export interface Entry {
  name: string;
  dir: boolean;
  size: number;
  /** Sekunden seit 1970 */
  modified: number | null;
  /** Unix-Rechte, nur bei SFTP */
  perm: number | null;
}
export interface Listing {
  path: string;
  /** null = oberste Ebene; "" = Laufwerksliste (Windows) */
  parent: string | null;
  entries: Entry[];
}
export interface ArchiveItem {
  name: string;
  size: number | null;
}
export type CopyOp = "copy" | "move" | "link";
/** Eigenschaften (src-tauri/src/fileops.rs Props). */
export interface Props {
  kind: string;
  size: number;
  modified: number | null;
  accessed: number | null;
  created: number | null;
  perm: number | null;
  owner: string;
  group: string;
  link: string | null;
  links: number | null;
  describe: string;
}
export type Progress =
  | { state: "running"; done: number; total: number; file: string }
  | { state: "done"; target: string; trashed?: string }
  | { state: "failed"; error: string };

/** Womit «Desktop» verbindet: RDP, wenn nur RDP an ist oder bei beiden RDP gewählt ist. */
export const desktopProtocol = (c: Connection): "vnc" | "rdp" | null =>
  c.rdpPort && (!c.vncPort || c.desktopProtocol === "rdp") ? "rdp" : c.vncPort ? "vnc" : null;

/** Womit «Shell» verbindet: SSH, sonst Telnet oder die serielle Schnittstelle (nur an Computern). */
export const shellVia = (c: Connection): "ssh" | "telnet" | "serial" | null =>
  c.sshPort ? "ssh" : c.telnetPort && features().telnet ? "telnet" : c.serial && !isMobile && features().serial ? "serial" : null;
/** «SSH · 22», «Telnet · 23», «COM3 · 9600» für Anzeigen; "" ohne Shell. */
export const shellLabel = (c: Connection) => {
  const via = shellVia(c);
  const [port, baud] = c.serial?.split(/ (?=\d+ \w{3} \w+$)/) ?? [];
  return via === "ssh" ? `SSH · ${c.sshPort}` : via === "telnet" ? `Telnet · ${c.telnetPort}` : via === "serial" ? `${port} · ${baud?.split(" ")[0]}` : "";
};

/** Womit «Dateien» verbindet; wie `Connection::files_over_ftp` in library.rs. */
export const filesProtocol = (c: Connection): "ssh" | "ftp" | null =>
  c.ftpPort && (!c.sshPort || c.filesVia === "ftp") ? "ftp" : c.sshPort ? "ssh" : null;

/** Kurzname des FTP-Dienstes für Anzeigen. */
export const ftpLabel = (c: Connection) => (c.ftpSecurity === "none" ? "FTP (unverschlüsselt)" : "FTPS");

/** Kanal-Nachrichten mit Bilddaten: kleine kommen als ArrayBuffer, grosse (über den IPC-Abruf) teils als
 *  Bytefeld (Uint8Array oder number[]). Als DataView ohne Kopie (bei Bytefeldern über deren Ausschnitt). */
export function asDataView(m: unknown): DataView {
  if (m instanceof ArrayBuffer) return new DataView(m);
  if (ArrayBuffer.isView(m)) return new DataView(m.buffer, m.byteOffset, m.byteLength);
  if (Array.isArray(m)) return new DataView(new Uint8Array(m).buffer);
  throw new Error(`Unerwartete Bilddaten: ${Object.prototype.toString.call(m)}`);
}

// Selbstprüfung im Entwicklungsbuild.
if (import.meta.env.DEV) {
  const v = new Uint8Array([9, 1, 2, 3]).subarray(1);
  console.assert(asDataView(v).getUint8(0) === 1 && asDataView(v).byteLength === 3 && asDataView([0, 5]).byteLength === 2 && asDataView(new ArrayBuffer(3)).byteLength === 3, "asDataView");
}

// Wie titlebar.ts isMobile (hier ohne Import, damit api.ts unabhängig bleibt).
const mobileDevice = /iPad|iPhone|Android/.test(navigator.userAgent) || (navigator.userAgent.includes("Mac") && navigator.maxTouchPoints > 1);

export const api = {
  list: () => invoke<Connection[]>("library_list"),
  /** Geheimnisse: undefined = unverändert, "" = löschen */
  save: (connection: Connection, secrets: { password?: string; vncPassword?: string; rdpPassword?: string; gatewayPassword?: string; sshKey?: string }) =>
    invoke<Connection>("library_save", { connection, ...secrets }),
  remove: (id: string) => invoke<void>("library_delete", { id }),
  rdpCheck: (id: string, trust?: string, remember?: boolean) => invoke<void>("rdp_check", { id, trust, remember }),
  rdpPorts: (host: string, port: number, user: string, password: string | undefined, id: string | undefined, trust: string | null) =>
    invoke<[string, number][]>("rdp_ports", { host, port, user, password, id, trust }),
  groupsList: () => invoke<Group[]>("groups_list"),
  groupsSave: (groups: Group[]) => invoke<void>("groups_save", { groups }),
  workspacesList: () => invoke<Workspace[]>("workspaces_list"),
  workspacesSave: (workspaces: Workspace[]) => invoke<void>("workspaces_save", { workspaces }),
  groupRename: (from: string, to: string) => invoke<void>("group_rename", { from, to }),
  groupDelete: (name: string) => invoke<void>("group_delete", { name }),
  /** Zugangsdaten mit den Namen der Verbindungen, die sie nutzen. */
  credsList: () => invoke<[Cred, string[]][]>("creds_list"),
  credGenerateKey: (id: string) => invoke<string>("cred_generate_key", { id }),
  credPublicKey: (id: string) => invoke<string>("cred_public_key", { id }),
  credInstallKey: (id: string, connection: string, trust: string | null) => invoke<string>("cred_install_key", { id, connection, trust }),
  credReveal: (id: string) => invoke<string>("cred_reveal", { id }),
  credTest: (connection: string, credential: string, trust: string | null) => invoke<string>("cred_test", { connection, credential, trust }),
  backupExport: (file: string, password: string) => invoke<string>("backup_export", { file, password }),
  backupPreview: (file: string, password: string) =>
    invoke<{ newConnections: string[]; knownConnections: string[]; newCredentials: string[]; knownCredentials: string[]; withForwards: string[]; withSharedFolder: string[] }>("backup_preview", { file, password }),
  connectionsExport: (file: string, ids: string[]) => invoke<string>("connections_export", { file, ids }),
  managedStatus: () => invoke<{ location: string; sources: [string, number][]; errors: string[] }>("managed_status"),
  backupImport: (file: string, password: string) => invoke<string>("backup_import", { file, password }),
  credDuplicate: (id: string, newId: string, name: string) => invoke<Cred>("cred_duplicate", { id, newId, name }),
  credSave: (cred: Cred, password?: string, sshKey?: string) => invoke<Cred>("cred_save", { cred, password, sshKey }),
  credDelete: (id: string) => invoke<void>("cred_delete", { id }),
  keeperStatus: () => invoke<boolean>("keeper_status"),
  keeperConnect: (token: string) => invoke<number>("keeper_connect", { token }),
  keeperDisconnect: () => invoke<void>("keeper_disconnect"),
  keeperItems: () => invoke<KeeperItem[]>("keeper_items"),
  credFromConnection: (id: string, credId: string, name: string) => invoke<Cred>("cred_from_connection", { id, credId, name }),
  readKeyFile: (path: string) => invoke<string>("read_key_file", { path }),
  quickSave: (quickId: string, id: string, name: string, group: string) => invoke<Connection>("quick_save", { quickId, id, name, group }),
  quickRegister: (connection: Connection, password?: string, keyFile?: string) => invoke<string>("quick_register", { connection, password, keyFile }),
  shellOpen: (id: string, cols: number, rows: number, trust: string | null, onEvent: (e: ShellEvent) => void, slot = 0) => {
    const ch = new Channel<ShellEvent>();
    ch.onmessage = onEvent;
    return invoke<string>("shell_open", { id, cols, rows, trust, slot, onEvent: ch });
  },
  shellUpload: (sid: string, files: string[], dir: string) => invoke<string[]>("shell_upload", { sid, files, dir }),
  shellHeldList: (sid: string) => invoke<[string, boolean, number][]>("shell_held_list", { sid }),
  shellHeldKill: (sid: string, name: string) => invoke<void>("shell_held_kill", { sid, name }),
  connSetPersist: (id: string, on: boolean) => invoke<void>("conn_set_persist", { id, on }),
  /** Laufende Shell an dieses Fenster hängen (Tab abkoppeln/andocken). */
  shellAttach: (sid: string, onEvent: (e: ShellEvent) => void) => {
    const ch = new Channel<ShellEvent>();
    ch.onmessage = onEvent;
    return invoke<void>("shell_attach", { sid, onEvent: ch });
  },
  desktopAttach: (sid: string, onFrame: (v: DataView) => void) => {
    const ch = new Channel<ArrayBuffer>();
    ch.onmessage = (m) => onFrame(asDataView(m));
    return invoke<void>("desktop_attach", { sid, onEvent: ch });
  },
  /** Lokales Terminal (PTY) mit einem Profil starten; Schreiben/Grösse/Schliessen wie bei der SSH-Shell. */
  /** Zwischenablage über das System statt navigator.clipboard (das fragt in WebView2 nach einer Berechtigung). */
  // iPad: Lesen nur nach Bestätigung durch den Nutzer; die Webansicht zeigt dafür «Einsetzen» an (Schreiben geht direkt).
  clipRead: () => (mobileDevice ? navigator.clipboard.readText() : invoke<string>("clip_read")),
  /** Erreichbarkeit (Latenz in ms, null = nicht erreichbar); merkt sich dabei die MAC-Adresse. */
  connReach: (id: string) => invoke<number | null>("conn_reach", { id }),
  connWake: (id: string) => invoke<void>("conn_wake", { id }),
  clipWrite: (text: string) => invoke<void>("clip_write", { text }),
  termOpen: (profile: { command: string; args: string[]; cwd?: string; env?: Record<string, string> }, cols: number, rows: number, onEvent: (e: ShellEvent) => void) => {
    const ch = new Channel<ShellEvent>();
    ch.onmessage = onEvent;
    return invoke<string>("term_open", { profile: { command: profile.command, args: profile.args, cwd: profile.cwd ?? null, env: profile.env ?? {} }, cols, rows, onEvent: ch });
  },
  /** Fehler mit `MOSH:` am Anfang: über SSH weitermachen. */
  moshOpen: (id: string, cols: number, rows: number, trust: string | null, onEvent: (e: ShellEvent) => void) => {
    const ch = new Channel<ShellEvent>();
    ch.onmessage = onEvent;
    return invoke<string>("mosh_open", { id, cols, rows, trust, onEvent: ch });
  },
  lineOpen: (id: string, via: string, cols: number, rows: number, onEvent: (e: ShellEvent) => void) => {
    const ch = new Channel<ShellEvent>();
    ch.onmessage = onEvent;
    return invoke<string>("line_open", { id, via, cols, rows, onEvent: ch });
  },
  shellWrite: (sid: string, data: Uint8Array) => invoke<void>("shell_write", { sid, data: Array.from(data) }),
  sshPromptAnswer: (id: number, answers: string[] | null) => invoke<void>("ssh_prompt_answer", { id, answers }),
  shellResize: (sid: string, cols: number, rows: number) => invoke<void>("shell_resize", { sid, cols, rows }),
  shellClose: (sid: string) => invoke<void>("shell_close", { sid }),
  /** Binärrahmen: 0 Rechteck, 1 Grösse, 3 Ende, 4 Glocke, 5 Hinweis, 6 Mauszeiger (siehe lib.rs `frame`). */
  /** remember: bestätigten Fingerabdruck speichern (sonst nur diese Verbindung). */
  vncOpen: (id: string, trust: string | null, remember: boolean, onFrame: (v: DataView) => void) => {
    const ch = new Channel<ArrayBuffer>();
    ch.onmessage = (m) => onFrame(asDataView(m));
    return invoke<string>("vnc_open", { id, trust, remember, onEvent: ch });
  },
  desktopAck: (sid: string) => invoke<void>("desktop_ack", { sid }),
  shellProbe: (sid: string) =>
    invoke<{ model: string; osId: string; temp: number | null; undervoltNow: boolean; undervoltSinceBoot: boolean }>("shell_probe", { sid }),
  connSetOs: (id: string, os: string) => invoke<boolean>("conn_set_os", { id, os }),
  probeServices: (address: string, ports: number[]) => invoke<number[]>("probe_services", { address, ports }),
  libraryMerge: (target: string, source: string) => invoke<string>("library_merge", { target, source }),
  vncPointer: (sid: string, mask: number, x: number, y: number) => invoke<void>("vnc_pointer", { sid, mask, x, y }),
  vncKey: (sid: string, down: boolean, keysym: number) => invoke<void>("vnc_key", { sid, down, keysym }),
  vncSetSize: (sid: string, width: number, height: number) => invoke<boolean>("vnc_set_size", { sid, width, height }),
  vncClipboardSync: (sid: string) => invoke<void>("vnc_clipboard_sync", { sid }),
  vncClose: (sid: string) => invoke<void>("vnc_close", { sid }),
  rdpTouch: (sid: string, id: number, phase: number, x: number, y: number, pressure?: number) => invoke<void>("rdp_touch", { sid, id, phase, x, y, pressure: pressure ?? null }),
  rdpPen: (sid: string, p: { x: number; y: number; contact: boolean; leave: boolean; pressure: number; tiltX: number; tiltY: number; eraser: boolean; barrel: boolean }) => invoke<void>("rdp_pen", { sid, ...p }),
  /** Verbindung als .rdp-Datei (Text, ohne Passwort). */
  rdpFileText: (id: string) => invoke<string>("rdp_file_text", { id }),
  rdpOpen: (id: string, trust: string | null, remember: boolean, width: number, height: number, onFrame: (v: DataView) => void) => {
    const ch = new Channel<ArrayBuffer>();
    ch.onmessage = (m) => onFrame(asDataView(m));
    return invoke<string>("rdp_open", { id, trust, remember, width, height, scale: displayScale(), onEvent: ch });
  },
  rdpPointer: (sid: string, x: number, y: number, buttons: number) => invoke<void>("rdp_pointer", { sid, x, y, buttons }),
  rdpWheel: (sid: string, vertical: boolean, units: number) => invoke<void>("rdp_wheel", { sid, vertical, units }),
  rdpKey: (sid: string, code: string, key: string, down: boolean, altgr: boolean) => invoke<void>("rdp_key", { sid, code, key, down, altgr }),
  rdpReleaseAll: (sid: string) => invoke<void>("rdp_release_all", { sid }),
  rdpSetMonitors: (sid: string, monitors: { left: number; top: number; width: number; height: number; primary: boolean }[]) =>
    invoke<void>("rdp_set_monitors", { sid, monitors }),
  /** `scale`: fest eingestellte Skalierung der Verbindung (0 = wie dieses Gerät). */
  rdpSetSize: (sid: string, width: number, height: number, scale = 0) => invoke<void>("rdp_set_size", { sid, width, height, scale: scale || displayScale() }),
  rdpClose: (sid: string) => invoke<void>("rdp_close", { sid }),
  /** scp: Server ohne SFTP, Übertragung über SCP (eingeschränkt). */
  /** trust: SSH-Host-Schlüssel oder (FTPS) Zertifikat; remember: Zertifikat merken. */
  sftpOpen: (id: string, trust: string | null, remember = true) => invoke<{ sid: string; scp: boolean }>("sftp_open", { id, trust, remember }),
  sftpList: (sid: string, path: string) => invoke<Listing>("sftp_list", { sid, path }),
  sftpMkdir: (sid: string, dir: string, name: string) => invoke<string>("sftp_mkdir", { sid, dir, name }),
  sftpRename: (sid: string, path: string, name: string) => invoke<string>("sftp_rename", { sid, path, name }),
  sftpRemove: (sid: string, path: string) => invoke<void>("sftp_remove", { sid, path }),
  sftpClose: (sid: string) => invoke<void>("sftp_close", { sid }),
  sftpChmod: (sid: string, path: string, mode: number) => invoke<void>("sftp_chmod", { sid, path, mode }),
  sftpTouch: (sid: string, dir: string, name: string) => invoke<string>("sftp_touch", { sid, dir, name }),
  sftpOwner: (sid: string, path: string) => invoke<string>("sftp_owner", { sid, path }),
  sftpSetPerms: (sid: string, path: string, mode: number | null, owner: string | null, recursive: boolean, sudo: boolean, password?: string, fileMode?: number | null) =>
    invoke<void>("sftp_set_perms", { sid, path, mode, owner, recursive, sudo, password, fileMode: fileMode ?? null }),
  // Archive, Kopieren/Verschieben, Eigenschaften, Suche (src-tauri/src/fileops.rs)
  sftpArchive: (sid: string, dir: string, names: string[], out: string, format: string, level: string, sudo: boolean, password?: string) =>
    invoke<string>("sftp_archive", { sid, dir, names, out, format, level, sudo, password }),
  sftpExtract: (sid: string, archive: string, destDir: string, mode: string, sudo: boolean, password?: string) => invoke<string>("sftp_extract", { sid, archive, destDir, mode, sudo, password }),
  sftpArchiveList: (sid: string, archive: string) => invoke<ArchiveItem[]>("sftp_archive_list", { sid, archive }),
  sftpCopy: (sid: string, op: CopyOp, src: string, destDir: string, name: string, sudo: boolean, password?: string) => invoke<void>("sftp_copy", { sid, op, src, destDir, name, sudo, password }),
  sftpProps: (sid: string, path: string) => invoke<Props>("sftp_props", { sid, path }),
  sftpCount: (sid: string, path: string) => invoke<[number, number, number]>("sftp_count", { sid, path }),
  sftpHash: (sid: string, path: string, algo: string) => invoke<string>("sftp_hash", { sid, path, algo }),
  sftpFree: (sid: string, path: string) => invoke<[number, number]>("sftp_free", { sid, path }),
  sftpGrep: (sid: string, dir: string, text: string, kase: boolean, hidden: boolean) => invoke<string[]>("sftp_grep", { sid, dir, text, case: kase, hidden }),
  sftpOwners: (sid: string) => invoke<[string[], string[]]>("sftp_owners", { sid }),
  localArchive: (dir: string, names: string[], out: string, format: string, level: string, password?: string) => invoke<string>("local_archive", { dir, names, out, format, level, password: password || null }),
  localExtract: (archive: string, destDir: string, mode: string, password?: string) => invoke<string>("local_extract", { archive, destDir, mode, password: password || null }),
  localArchiveList: (archive: string) => invoke<ArchiveItem[]>("local_archive_list", { archive }),
  localCopy: (op: CopyOp, src: string, destDir: string, name: string) => invoke<string>("local_copy", { op, src, destDir, name }),
  localProps: (path: string) => invoke<Props>("local_props", { path }),
  localCount: (path: string) => invoke<[number, number, number]>("local_count", { path }),
  localHash: (path: string, algo: string) => invoke<string>("local_hash", { path, algo }),
  localFree: (path: string) => invoke<[number, number]>("local_free", { path }),
  localChmod: (path: string, mode: number, recursive: boolean, fileMode?: number | null) => invoke<void>("local_chmod", { path, mode, recursive, fileMode: fileMode ?? null }),
  localGrep: (dir: string, text: string, kase: boolean, hidden: boolean) => invoke<Entry[]>("local_grep", { dir, text, case: kase, hidden }),
  sftpTrash: (sid: string, path: string) => invoke<string>("sftp_trash", { sid, path }),
  sftpSize: (sid: string, path: string) => invoke<number>("sftp_size", { sid, path }),
  sftpTrashSlot: (sid: string) => invoke<string>("sftp_trash_slot", { sid }),
  sftpRestore: (sid: string, trashed: string, original: string) => invoke<void>("sftp_restore", { sid, trashed, original }),
  sftpTrashCleanup: (sid: string, days: number) => invoke<number>("sftp_trash_cleanup", { sid, days }),
  sftpTempdir: (sid: string) => invoke<string>("sftp_tempdir", { sid }),
  sftpSudoMove: (sid: string, from: string, destDir: string, replace: boolean, password?: string) => invoke<void>("sftp_sudo_move", { sid, from, destDir, replace, password }),
  /** `op`: remove, rename (arg = neuer Name), mkdir/touch (arg = Name), fetch (arg = temporärer Ordner). */
  sftpSudoOp: (sid: string, op: string, path: string, arg: string, password?: string) => invoke<void>("sftp_sudo_op", { sid, op, path, arg, password }),
  /** SHA-256 auf dem Server (sha256sum über SSH). */
  sftpSha256: (sid: string, path: string) => invoke<string>("sftp_sha256", { sid, path }),
  localSha256: (path: string) => invoke<string>("local_sha256", { path }),
  localMkdir: (dir: string, name: string) => invoke<string>("local_mkdir", { dir, name }),
  localRename: (path: string, name: string) => invoke<string>("local_rename", { path, name }),
  localTouch: (dir: string, name: string) => invoke<string>("local_touch", { dir, name }),
  localTrash: (paths: string[]) => invoke<void>("local_trash", { paths }),
  localList: (path: string) => invoke<Listing>("local_list", { path }),
  localHome: () => invoke<string>("local_home"),
  localRead: (path: string, max: number) => invoke<ArrayBuffer>("local_read", { path, max }),
  saveBytes: (path: string, data: Uint8Array) => invoke<void>("save_bytes", { path, data: Array.from(data) }),
  localTemp: (sub: string) => invoke<string>("local_temp", { sub }),
  localOpen: (path: string, app?: string) => invoke<void>("local_open", { path, app: app || null }),
  folderPick: () => invoke<{ path: string; bookmark: string } | null>("folder_pick"),
  folderOpen: (bookmark: string) => invoke<{ path: string; bookmark: string }>("folder_open", { bookmark }),
  folderClose: (path: string) => invoke<void>("folder_close", { path }),
  localImport: (paths: string[], dir: string) => invoke<string[]>("local_import", { paths, dir }),
  /** upload: lokal → Server; sonst Server → lokal. `replace`: gleichnamige Datei ersetzen (nur nach Rückfrage). Gibt die Übertragungs-ID zurück. */
  /** `backup` (FTP-Ersetzen): alte Fassung vorher auf diesen Computer sichern; false beim Zurückholen. */
  transferStart: (sid: string, upload: boolean, src: string, destDir: string, onProgress: (p: Progress) => void, replace = false, backup = true) => {
    const ch = new Channel<Progress>();
    ch.onmessage = onProgress;
    return invoke<string>("transfer_start", { sid, upload, src, destDir, replace, backup, onProgress: ch });
  },
  transferCancel: (tid: string) => invoke<void>("transfer_cancel", { tid }),
  transferPause: (tid: string, paused: boolean) => invoke<void>("transfer_pause", { tid, paused }),
};
