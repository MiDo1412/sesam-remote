/** Gespeicherte Zugangsdaten: Liste in den Einstellungen, Bearbeiten-Dialog, Auswahl im Verbindungs-Sheet. */
import { locale, tr } from "./i18n";
import { api, CERT_CHANGED, CERT_UNKNOWN, HOSTKEY_UNKNOWN, type Connection, type Cred } from "./api";
import { ask, askHostKey, askPassword, tell } from "./ui";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { openMenu } from "./menu";
import { ICON } from "./icons";
import { invoke } from "@tauri-apps/api/core";
import { isMobile } from "./titlebar";

const byId = (id: string) => document.getElementById(id)!;

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

export async function renderCredList() {
  const box = $("settings-cred-list");
  const all = await api.credsList().catch(() => []);
  if (!all.length) return void (box.textContent = "Noch keine gespeicherten Zugangsdaten.");
  const q = ($<HTMLInputElement>("cred-search").value || "").trim().toLowerCase();
  const list = all.filter(([c, users]) => !q || [c.name, c.user, ...users].some((t) => t.toLowerCase().includes(q)));
  if (!list.length) return void (box.textContent = "Keine Zugangsdaten passen zur Suche.");
  box.replaceChildren(
    ...list.map(([c, users]) => {
      const row = document.createElement("div");
      row.className = "cert-row";
      const left = document.createElement("div");
      left.append(
        Object.assign(document.createElement("div"), { className: "cert-host", textContent: c.name }),
        Object.assign(document.createElement("code"), {
          textContent: `${c.user || "ohne Benutzername"} · ${[c.hasPassword && "Passwort", c.hasKey && "SSH-Schlüssel"].filter(Boolean).join(", ") || "ohne Geheimnis"}${c.keeper ? " · aus Keeper" : ""}`,
        }),
        Object.assign(document.createElement("small"), {
          className: `cred-users${users.length ? "" : " unused"}`,
          textContent: `${users.length ? users.join(", ") : "Von keiner Verbindung verwendet"}${c.lastUsed ? ` · zuletzt ${new Date(c.lastUsed * 1000).toLocaleDateString(locale)}` : ""}`,
        }),
      );
      const edit = Object.assign(document.createElement("button"), { type: "button", textContent: "Bearbeiten …" });
      edit.onclick = () => openCred(c);
      const more = Object.assign(document.createElement("button"), { type: "button", className: "tool", innerHTML: ICON.more });
      more.setAttribute("aria-haspopup", "menu");
      more.setAttribute("aria-label", `Weitere Aktionen für ${c.name}`);
      more.onclick = () => void credMenu(more, c, users);
      edit.className = "cred-edit";
      const actions = document.createElement("div");
      actions.className = "row-actions";
      actions.append(edit, more);
      // Ganze Zeile öffnet die Zugangsdaten (schmal ist «Bearbeiten …» ausgeblendet)
      row.onclick = (e) => !(e.target as HTMLElement).closest("button") && openCred(c);
      row.append(left, actions);
      return row;
    }),
  );
}

const changed = () => (renderCredList(), dispatchEvent(new CustomEvent("sesam:creds-changed")));

/** Weitere Aktionen: Schlüssel, Passwort zeigen, duplizieren, löschen. */
async function credMenu(anchor: HTMLElement, c: Cred, users: string[]) {
  const mac = navigator.userAgent.includes("Mac");
  const v = await openMenu(anchor, [
    { value: "edit", label: "Bearbeiten …", icon: ICON.rename },
    { value: "gen", separator: true, label: c.hasKey ? "Neuen SSH-Schlüssel erzeugen …" : "SSH-Schlüssel erzeugen (Ed25519)", icon: ICON.plus, disabled: !!c.keeper },
    { value: "pub", label: "Öffentlichen Schlüssel kopieren", icon: ICON.copy, disabled: !c.hasKey },
    { value: "install", label: "Schlüssel auf einem Server eintragen …", icon: ICON.upload, disabled: !c.hasKey },
    { value: "test", label: "Zugang testen …", icon: ICON.key, disabled: !users.length, separator: true },
    { value: "reveal", label: "Passwort anzeigen …", icon: ICON.eye, disabled: !c.hasPassword },
    { value: "dup", label: "Duplizieren", icon: ICON.copy },
    { value: "del", label: "Löschen …", icon: ICON.trash, separator: true },
  ]);
  try {
    if (v === "edit") return void openCred(c);
    if (v === "gen") {
      if (c.hasKey && !(await ask("Neuen Schlüssel erzeugen?", "Der bisherige private Schlüssel wird ersetzt. Server, auf denen nur der alte eingetragen ist, nehmen dann keine Anmeldung mit diesen Zugangsdaten mehr an.", "Ersetzen"))) return;
      const pub = await api.credGenerateKey(c.id);
      await api.clipWrite(pub);
      changed();
      tell("SSH-Schlüssel erzeugt", `Der öffentliche Schlüssel liegt in der Zwischenablage. Über «Schlüssel auf einem Server eintragen …» bringst du ihn auf einen Server.\n\n${pub}`);
    } else if (v === "pub") {
      await api.clipWrite(await api.credPublicKey(c.id));
      tell("Kopiert", "Der öffentliche Schlüssel liegt in der Zwischenablage (eine Zeile für ~/.ssh/authorized_keys).");
    } else if (v === "install") await installKey(c);
    else if (v === "test") await testCred(c);
    else if (v === "reveal") {
      // shortcut: Windows Hello fehlt noch (docs/offene-punkte.md); bis dahin dort klar sagen statt still sperren.
      if (!mac) return tell("Noch nicht unter Windows", "Gespeicherte Passwörter zeigt Sesam nur nach einer Bestätigung durch das System. Unter Windows kommt das mit Windows Hello; bis dahin geht es nur auf dem Mac (Touch ID).");
      const pw = await api.credReveal(c.id);
      if (await ask(`Passwort von «${c.name}»`, pw, "Kopieren", "Schliessen")) await api.clipWrite(pw);
    } else if (v === "dup") {
      await api.credDuplicate(c.id, crypto.randomUUID(), `${c.name} (Kopie)`);
      changed();
    } else if (v === "del") {
      if (!(await ask("Zugangsdaten löschen?", users.length ? `Verwendet von: ${users.join(", ")}. Diese Verbindungen fallen auf «Eigene» zurück (dann ohne Passwort).` : "Benutzername und Geheimnisse werden entfernt.", "Löschen"))) return;
      await api.credDelete(c.id);
      changed();
    }
  } catch (e) {
    if (String(e) !== "Nicht bestätigt") tell("Nicht ausgeführt", String(e));
  }
}

/** Verbindung wählen (nur solche, die diese Zugangsdaten nutzen), dann anmelden und gleich wieder trennen:
 *  über RDP oder VNC, wenn sie dort zugewiesen sind, sonst über SSH (ohne SSH über FTP). */
async function testCred(c: Cred) {
  const conns = (await api.list()).filter((x) => [x.credentialId, x.rdpCredentialId, x.vncCredentialId].includes(c.id));
  const id = await pickConnection(conns, "Zugang testen", `Sesam meldet sich mit «${c.name}» an der gewählten Verbindung an und trennt gleich wieder.`, "Testen");
  if (!id) return;
  const name = conns.find((x) => x.id === id)?.name ?? "";
  let trust: string | null = null;
  for (;;) {
    try {
      return tell("Zugang funktioniert", await api.credTest(id, c.id, trust));
    } catch (e) {
      const msg = String(e);
      if (trust === null && msg.startsWith(HOSTKEY_UNKNOWN) && (trust = await askHostKey(name, msg))) continue;
      const changed = msg.startsWith(CERT_CHANGED);
      if (trust === null && (changed || msg.startsWith(CERT_UNKNOWN))) {
        const fp = msg.slice((changed ? CERT_CHANGED : CERT_UNKNOWN).length);
        const text = changed
          ? `Das Zertifikat von «${name}» ist nicht mehr dasselbe wie beim letzten Mal. Das kann ein Angriff sein. Nur fortfahren, wenn das Zertifikat auf dem Server erneuert wurde.`
          : `«${name}» zeigt dieses Zertifikat. Vergleiche den Fingerabdruck mit dem Server, bevor du ihm vertraust.`;
        if (await ask(changed ? "Zertifikat hat sich geändert" : "Unbekanntes Zertifikat", `${text}\n\nSHA-256\n${fp.replace(/^SHA256:/, "").toLowerCase()}`, changed ? "Neuem Zertifikat vertrauen" : "Vertrauen und prüfen")) {
          trust = fp;
          continue;
        }
        return;
      }
      return tell("Anmeldung fehlgeschlagen", msg);
    }
  }
}

/** Auswahl einer Verbindung im Rückfrage-Dialog. */
async function pickConnection(conns: Connection[], title: string, text: string, ok: string): Promise<string | null> {
  if (!conns.length) return (await tell(title, "Keine passende Verbindung in der Bibliothek."), null);
  const sel = document.createElement("select");
  sel.append(...conns.map((x) => new Option(`${x.name} (${x.user ? `${x.user}@` : ""}${x.address})`, x.id)));
  byId("ask-text").after(sel);
  try {
    return (await ask(title, text, ok)) ? sel.value : null;
  } finally {
    sel.remove();
  }
}

/** Wie ssh-copy-id: Verbindung wählen, mit ihrer bisherigen Anmeldung verbinden und den Schlüssel eintragen. */
async function installKey(c: Cred) {
  const conns = (await api.list()).filter((x) => x.sshPort);
  const id = await pickConnection(conns, "Schlüssel eintragen", `Sesam meldet sich mit der bisherigen Anmeldung der Verbindung an und ergänzt ~/.ssh/authorized_keys um den öffentlichen Schlüssel von «${c.name}». Danach kann die Verbindung diese Zugangsdaten nutzen.`, "Eintragen");
  if (!id) return;
  const name = conns.find((x) => x.id === id)?.name ?? "";
  let trust: string | null = null;
  for (;;) {
    try {
      return tell("Erledigt", await api.credInstallKey(c.id, id, trust));
    } catch (e) {
      if (trust === null && String(e).startsWith(HOSTKEY_UNKNOWN) && (trust = await askHostKey(name, String(e)))) continue;
      throw e;
    }
  }
}

/** Dialog zum Anlegen/Ändern. Gibt die gespeicherten Daten zurück oder null. */
export function openCred(existing: Cred | null): Promise<Cred | null> {
  const dlg = $<HTMLDialogElement>("cred-dlg");
  const form = $<HTMLFormElement>("cred-form");
  const f = form.elements as unknown as Record<string, HTMLInputElement>;
  const cred: Cred = existing ?? { id: crypto.randomUUID(), name: "", user: "", hasPassword: false, hasKey: false };
  f.name.value = cred.name;
  f.user.value = cred.user;
  f.password.value = "";
  f.key.value = "";
  // Keeper: Passwort und Schlüssel liegen dort, hier nur Name (und der Benutzer zur Anzeige).
  for (const el of [f.password, f.key]) el.closest("label")!.hidden = !!cred.keeper;
  f.user.readOnly = !!cred.keeper;
  $("cred-pw-hint").textContent = cred.hasPassword ? "Gespeichert. Leer lassen, um es zu behalten." : "";
  $("cred-error").textContent = "";
  dlg.showModal();
  return new Promise((resolve) => {
    $("cred-cancel").onclick = () => (dlg.close(), resolve(null));
    form.onsubmit = async (ev) => {
      ev.preventDefault();
      try {
        const key = f.key.value.trim();
        const saved = await api.credSave({ ...cred, name: f.name.value.trim(), user: f.user.value.trim() }, f.password.value || undefined, key ? key + "\n" : undefined);
        dlg.close();
        renderCredList();
        dispatchEvent(new CustomEvent("sesam:creds-changed"));
        resolve(saved);
      } catch (e) {
        $("cred-error").textContent = String(e);
      }
    };
  });
}

/** Schlüsseldatei wählen (auf iPad/iPhone über «Dateien») und ihren Inhalt ins Feld übernehmen; gespeichert wird wie eingefügt. */
export async function pickKeyFile(field: HTMLTextAreaElement, error: HTMLElement) {
  // Ohne Filter: OpenSSH-Schlüssel haben meist keine Endung (id_ed25519), PEM-Dateien .pem, .key oder .cer.
  const p = await openDialog({ multiple: false, title: tr("Privater SSH-Schlüssel") }).catch(() => null);
  if (typeof p !== "string") return;
  try {
    field.value = (await api.readKeyFile(p)).trim();
    error.textContent = "";
  } catch (e) {
    error.textContent = String(e);
  }
}

export function initCreds() {
  const form = $<HTMLFormElement>("cred-form");
  form.querySelector<HTMLButtonElement>(".key-file")!.onclick = () => void pickKeyFile(form.elements.namedItem("key") as HTMLTextAreaElement, $("cred-error"));
  $("cred-new").onclick = () => openCred(null);
  $("cred-search").oninput = () => void renderCredList();
  // Sicherung: eine mit eigenem Passwort verschlüsselte .sesam-Datei mit Bibliothek und Zugangsdaten.
  const more = $("cred-more");
  more.innerHTML = ICON.more;
  more.onclick = async () => {
    const v = await openMenu(more, [
      { value: "export", label: "Sicherung erstellen …", icon: ICON.download },
      { value: "import", label: "Sicherung einlesen …", icon: ICON.upload },
    ]);
    if (v === "export") void exportBackup().catch((e) => tell("Nicht gesichert", String(e)));
    if (v === "import") void importBackup().catch((e) => tell("Nicht eingelesen", String(e)));
  };
  void initSync();
  void showManaged();
  void initKeeper();
  void initVault();
}

interface VaultStatus {
  file: boolean;
  locked: boolean;
  system: boolean;
  portable: boolean;
}

/** Tresor-Datei statt Schlüsselbund (src-tauri/src/vault.rs, `file`): beim Start entsperren, ein- und ausschalten. */
async function initVault() {
  const status = () => invoke<VaultStatus>("vault_status");
  const show = async () => {
    const s = await status().catch(() => null);
    if (!s) return;
    $("vault-block").hidden = !(s.file || !s.system || s.portable);
    $("vault-state").textContent = s.file
      ? `In «tresor.sesam»${s.locked ? " (gesperrt)" : ""}`
      : s.system
        ? "Im Schlüsselbund des Systems"
        : "Kein Schlüsselbund erreichbar: verschlüsselte Datei einschalten";
    $("vault-on").hidden = s.file;
    $("vault-off").hidden = !s.file || !s.system;
    return s;
  };
  $("vault-on").onclick = async () => {
    const pw = await askPassword("Verschlüsselte Datei", "Passwort für die Datei (mindestens 8 Zeichen). Sesam fragt bei jedem Start danach; ohne dieses Passwort sind die Geheimnisse verloren.", "Weiter");
    if (!pw) return;
    if ((await askPassword("Passwort wiederholen", "Bitte dasselbe Passwort noch einmal.", "Einschalten")) !== pw) return tell("Nicht eingeschaltet", "Die beiden Passwörter sind nicht gleich.");
    try {
      const n = await invoke<number>("vault_file_on", { password: pw });
      tell("Eingeschaltet", `${n} Geheimnisse liegen jetzt in «tresor.sesam». Die Einträge im Schlüsselbund bleiben unverändert liegen.`);
    } catch (e) {
      tell("Nicht eingeschaltet", String(e));
    }
    await show();
  };
  $("vault-off").onclick = async () => {
    if (!(await ask("Zurück zum Schlüsselbund?", "Sesam schreibt alle Geheimnisse aus «tresor.sesam» in den Schlüsselbund des Systems und löscht danach die Datei.", "Zurückschreiben"))) return;
    try {
      tell("Erledigt", `${await invoke<number>("vault_file_off")} Geheimnisse liegen wieder im Schlüsselbund.`);
    } catch (e) {
      tell("Nicht umgestellt", String(e));
    }
    await show();
  };
  // Beim Start: gesperrte Datei gleich entsperren, sonst scheitert jede Anmeldung mit gespeichertem Passwort.
  for (let s = await show(); s?.file && s.locked; s = await show()) {
    const pw = await askPassword("Tresor entsperren", "Passwort der Datei «tresor.sesam». Ohne Entsperren meldet sich Sesam ohne gespeicherte Passwörter an.", "Entsperren");
    if (!pw) break;
    await invoke("vault_unlock", { password: pw }).catch((e) => tell("Nicht entsperrt", String(e)));
  }
}

/** Von der IT verteilte Verbindungen (src-tauri/src/managed.rs): Quellen und Fehler, damit die IT sieht, was ankam. */
async function showManaged() {
  const st = await api.managedStatus().catch(() => null);
  const p = $("managed-state");
  p.hidden = !st || (!st.sources.length && !st.errors.length);
  if (!st || p.hidden) return;
  const list = st.sources.map(([n, k]) => `${tr(n)} (${k})`).join(", ");
  p.textContent = [`${tr("Von der IT verteilt")}: ${list}${st.location ? ` · ${st.location}` : ""}`, ...st.errors.map((e) => `${tr("Nicht übernommen")}: ${tr(e)}`)].join("\n");
}

/** Keeper Secrets Manager (src-tauri/src/keeper.rs): Gerät verbinden, Einträge als Zugangsdaten übernehmen, trennen. */
async function initKeeper() {
  const show = async (msg = "") => {
    const on = await api.keeperStatus().catch(() => false);
    $("keeper-state").textContent = on ? `Verbunden${msg ? ` · ${msg}` : ""}` : msg || "Nicht verbunden";
    $("keeper-add").hidden = $("keeper-off").hidden = !on;
    $("keeper-setup").hidden = on;
  };
  $("keeper-setup").onclick = async () => {
    const token = await askPassword("Keeper verbinden", "Einmal-Token aus Keeper (z. B. «EU:…») oder eine Base64-Konfiguration einfügen. Das Token gilt nur einmal und nur für dieses Gerät.", "Verbinden");
    if (!token) return;
    try {
      await show(`${await api.keeperConnect(token)} Einträge freigegeben`);
    } catch (e) {
      tell("Keeper nicht verbunden", String(e));
    }
  };
  $("keeper-add").onclick = () => void addFromKeeper().catch((e) => tell("Keeper nicht erreichbar", String(e)));
  $("keeper-off").onclick = async () => {
    if (!(await ask("Keeper trennen?", "Dieses Gerät holt keine Zugangsdaten mehr aus Keeper. Verbindungen mit Keeper-Zugangsdaten melden sich erst wieder an, wenn Keeper neu verbunden ist. In Keeper selbst ändert sich nichts.", "Trennen"))) return;
    await api.keeperDisconnect().catch((e) => tell("Nicht getrennt", String(e)));
    await show();
  };
  await show();
}

/** Keeper-Eintrag wählen und als Zugangsdaten anlegen (nur der Verweis, keine Geheimnisse). */
async function addFromKeeper() {
  const known = new Set((await api.credsList()).map(([c]) => c.keeper).filter(Boolean));
  const items = (await api.keeperItems()).filter((i) => !known.has(i.uid));
  if (!items.length) return tell("Aus Keeper übernehmen", "Keine neuen Einträge. Sesam sieht nur Einträge in Ordnern, die in Keeper für diese Application freigegeben sind.");
  const sel = document.createElement("select");
  sel.append(...items.map((i) => new Option(`${i.title}${i.user ? ` (${i.user})` : ""}`, i.uid)));
  byId("ask-text").after(sel);
  let ok: boolean;
  try {
    ok = await ask("Aus Keeper übernehmen", "Welcher Keeper-Eintrag? Danach kannst du ihn wie andere Zugangsdaten Verbindungen zuweisen.", "Übernehmen");
  } finally {
    sel.remove();
  }
  const i = items.find((x) => x.uid === sel.value);
  if (!ok || !i) return;
  await api.credSave({ id: crypto.randomUUID(), name: i.title, user: i.user, hasPassword: i.hasPassword, hasKey: i.hasKey, keeper: i.uid });
  changed();
}

/** Abgleich über einen Ordner einrichten, auslösen, ausschalten (src-tauri/src/sync.rs). iPad/iPhone: Ordner aus «Dateien»
 *  (etwa iCloud Drive), gemerkt als Lesezeichen. */
async function initSync() {
  const state = $("sync-state");
  const show = async (msg = "") => {
    const folder = await invoke<string | null>("sync_status");
    state.textContent = folder ? `${folder}${msg ? ` · ${msg}` : ""}` : msg || "Aus";
    state.title = folder ?? "";
    $("sync-run").hidden = $("sync-more").hidden = !folder;
    $("sync-setup").hidden = !!folder;
  };
  const run = async (f: () => Promise<string>) => {
    try {
      await show(await f());
      changed();
      dispatchEvent(new CustomEvent("sesam:library-changed"));
    } catch (e) {
      await show();
      tell("Abgleich nicht möglich", String(e));
    }
  };
  const more = $("sync-more");
  more.innerHTML = ICON.more;
  more.onclick = async () => {
    const v = await openMenu(more, [
      { value: "folder", label: "Anderer Ordner …", icon: ICON.folder },
      { value: "off", label: "Ausschalten …", icon: ICON.close, separator: true },
    ]);
    if (v === "folder") void setup();
    if (v === "off" && (await ask("Abgleich ausschalten?", "Dieses Gerät gleicht nicht mehr ab. Die Datei im Ordner und die anderen Geräte bleiben, wie sie sind.", "Ausschalten")))
      await run(() => invoke<string>("sync_setup", { folder: null, password: null }));
  };
  const setup = async () => {
    const picked = isMobile ? await api.folderPick().catch((e) => (tell("Ordner nicht verfügbar", String(e)), null)) : null;
    const folder = isMobile ? picked?.path : await openDialog({ directory: true, multiple: false });
    if (typeof folder !== "string") return;
    const password = await askPassword("Passwort für den Abgleich", "Auf allen Geräten dasselbe Passwort (mindestens 8 Zeichen). Ohne dieses Passwort lässt sich die Datei im Ordner nicht öffnen.", "Weiter");
    if (password) await run(() => invoke<string>("sync_setup", { folder, password, bookmark: picked?.bookmark ?? null }));
  };
  $("sync-setup").onclick = () => void setup();
  $("sync-run").onclick = () => void run(async () => (await invoke<[string, boolean] | null>("sync_now"))?.[0] ?? "");
  await show();
}

async function exportBackup() {
  const pw = await askPassword("Sicherung verschlüsseln", "Passwort für die Datei (mindestens 8 Zeichen). Ohne dieses Passwort lässt sie sich nicht öffnen.", "Weiter");
  if (!pw) return;
  if ((await askPassword("Passwort wiederholen", "Bitte dasselbe Passwort noch einmal.", "Weiter")) !== pw) return tell("Nicht gesichert", "Die beiden Passwörter sind nicht gleich.");
  const file = await saveDialog({ defaultPath: `Sesam-Sicherung-${new Date().toISOString().slice(0, 10)}.sesam`, filters: [{ name: tr("Sesam-Sicherung"), extensions: ["sesam"] }] });
  if (file) tell("Gesichert", await api.backupExport(file, pw));
}

async function importBackup() {
  const file = await openDialog({ multiple: false, filters: [{ name: tr("Sesam-Sicherung"), extensions: ["sesam"] }] });
  if (typeof file !== "string") return;
  const pw = await askPassword("Sicherung öffnen", "Passwort der Sicherung", "Öffnen");
  if (!pw) return;
  const p = await api.backupPreview(file, pw);
  const line = (label: string, l: string[]) => (l.length ? `${label} (${l.length}): ${l.join(", ")}` : `${label}: keine`);
  // Aus fremden Sicherungen heikel: Weiterleitungen öffnen Ports, ein freigegebener Ordner zeigt dem Server lokale Dateien.
  const warn = [
    ...(p.withForwards.length ? [`Achtung, mit Port-Weiterleitungen: ${p.withForwards.join(", ")}`] : []),
    ...(p.withSharedFolder.length ? [`Achtung, gibt einen lokalen Ordner frei: ${p.withSharedFolder.join(", ")}`] : []),
  ];
  const text = [line("Neue Verbindungen", p.newConnections), line("Neue Zugangsdaten", p.newCredentials), line("Schon vorhanden, bleibt unverändert", [...p.knownConnections, ...p.knownCredentials]), ...warn].join("\n");
  if (!p.newConnections.length && !p.newCredentials.length) return tell("Nichts Neues", text);
  if (!(await ask("Einlesen?", text, "Zusammenführen"))) return;
  tell("Eingelesen", await api.backupImport(file, pw));
  changed();
  dispatchEvent(new CustomEvent("sesam:library-changed"));
}

export async function adoptFromConnection(connId: string, suggested: string) {
  const name = suggested || "Zugangsdaten";
  try {
    return await api.credFromConnection(connId, crypto.randomUUID(), name);
  } catch (e) {
    tell("Nicht übernommen", String(e));
    return null;
  }
}
