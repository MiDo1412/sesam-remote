/** App-Einstellungen: Erscheinungsbild, Shell, Sicherheit, Über. Gespeichert lokal (keine Geheimnisse). */
import { langPref, setLangPref, tr, type LangPref } from "./i18n";
import { isMac, isMobile, isPhone } from "./titlebar";
import { ICON } from "./icons";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { saveTermSettings, termSettings } from "./termthemes";
import { schemeGallery } from "./schemegallery";
import { ask, askText, tell } from "./ui";
import { schemes } from "./schemegallery";
import { initFieldHelp } from "./fieldhelp";
import { enhanceSelect } from "./menu";
import { renderCredList } from "./creds";
import { renderProfiles } from "./termprofiles";
import { initFeaturePane } from "./featurepane";
import { initShellExtras } from "./shellsettings";
import { api } from "./api";
import { renderGroupSettings } from "./groups";
import { hasTabs } from "./tabs";
import { lockSettings } from "./policy";
import { filesSettings, saveFilesSettings, type FilesSettings } from "./files/prefs";

export type Appearance = "auto" | "light" | "dark";
const KEY = "sesam.app";

/** Wo Windows-Tastenkombinationen (Win, Alt+Tab …) wirken, wie in mstsc. */
export type SystemKeys = "remote" | "fullscreen" | "local";

/** Womit Dateien aus dem Dateifenster bearbeitet werden: Sesams Editor, Standardprogramm oder ein gewähltes Programm. */
export type FileEditor = "sesam" | "system" | "custom";

export function appSettings(): { appearance: Appearance; systemKeys: SystemKeys; onlineProbe: boolean; confirmDisconnect: boolean; editor: FileEditor; editorPath: string; lockMinutes?: number } {
  const base = { appearance: "auto" as Appearance, systemKeys: "remote" as SystemKeys, onlineProbe: true, confirmDisconnect: false, editor: "sesam" as FileEditor, editorPath: "" };
  try {
    return { ...base, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return base;
  }
}

/** Erscheinungsbild anwenden (auch Titelleiste). Andere Fenster folgen über das storage-Ereignis. */
export function applyAppearance() {
  const a = appSettings().appearance;
  if (a === "auto") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = a;
  getCurrentWindow().setTheme(a === "auto" ? null : a).catch(() => {});
  dispatchEvent(new CustomEvent("sesam:terminal-settings")); // «Automatisch» bei der Shell folgt mit
}

addEventListener("storage", (e) => {
  if (e.key === KEY) applyAppearance();
  if (e.key === "sesam.terminal") dispatchEvent(new CustomEvent("sesam:terminal-settings"));
  // Sprache in einem anderen Fenster gewechselt (z. B. Einstellungsfenster auf dem Mac): neu laden, aber nie
  // ein Fenster mit offenen Sitzungen (die liefen sonst ins Leere); das folgt beim nächsten Öffnen.
  if (e.key === "sesam.lang" && !hasTabs()) location.reload();
});

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

/** Grösse des Einstellungsfensters (vom Benutzer gezogen) merken. */
const SIZE_KEY = "sesam.settingsSize";
let trashMenu: ReturnType<typeof enhanceSelect> | undefined;
let editorMenu: ReturnType<typeof enhanceSelect> | undefined;
let daysMenu: ReturnType<typeof enhanceSelect> | undefined;
let langMenu: ReturnType<typeof enhanceSelect> | undefined;
let fontMenu: ReturnType<typeof enhanceSelect> | undefined;
let trashMaxMenu: ReturnType<typeof enhanceSelect> | undefined;
let keysMenu: { sync(): void } | undefined;
const filesMenus: Record<string, ReturnType<typeof enhanceSelect>> = {};
let sizeWatch: ResizeObserver | null = null;
let onPhone: (() => void) | undefined;

/** Dieses Fenster ist das eigene Einstellungsfenster (macOS, lib.rs open_settings_window). */
export const settingsWindow: string = (window as unknown as { __SESAM_SETTINGS__?: string }).__SESAM_SETTINGS__ ?? "";

export async function openSettings(tab = "general") {
  // macOS: Einstellungen in einem eigenen Fenster (HIG), sonst als Sheet über der Bibliothek.
  if (isMac && !settingsWindow) return void invoke("open_settings_window", { tab }).catch(() => {});
  const dlg = $<HTMLDialogElement>("settings");
  const box = dlg.querySelector<HTMLElement>(".settings")!;
  try {
    const sz = JSON.parse(localStorage.getItem(SIZE_KEY) ?? "null");
    if (sz && sz.w > 400 && sz.h > 300) (box.style.width = `${sz.w}px`), (box.style.height = `${sz.h}px`);
  } catch {}
  sizeWatch ??= new ResizeObserver(() => {
    if (!dlg.open || !box.style.width) return;
    try {
      localStorage.setItem(SIZE_KEY, JSON.stringify({ w: box.offsetWidth, h: box.offsetHeight }));
    } catch {}
  });
  sizeWatch.observe(box);
  const show = (t: string) => {
    for (const b of dlg.querySelectorAll<HTMLButtonElement>("[data-pane]")) b.setAttribute("aria-selected", String(b.dataset.pane === t));
    for (const p of dlg.querySelectorAll<HTMLElement>(".settings-pane")) p.hidden = p.id !== `settings-${t}`;
    if (t === "security") renderCerts();
    if (t === "creds") renderCredList();
    if (t === "terminal") void renderProfiles();
    if (t === "groups") renderGroupSettings();
    box.classList.add("pane-open");
  };
  // iPhone: Bereiche als Liste (eigene Seite), ein Bereich als Seite mit Zurück-Taste. Die Taste gibt es auf allen
  // Mobilgeräten (breit ausgeblendet), weil das iPhone Duo beim Zuklappen bei offenem Fenster zur iPhone-Oberfläche wechselt.
  if (isPhone) box.classList.remove("pane-open");
  if (isMobile) {
    let back = box.querySelector<HTMLButtonElement>(".settings-back");
    if (!back) {
      back = Object.assign(document.createElement("button"), { type: "button", className: "plain settings-back", innerHTML: `${ICON.navBack}<span>Einstellungen</span>` });
      back.onclick = () => box.classList.remove("pane-open");
      box.prepend(back);
    }
  }
  // Fokus wandert mit der Auswahl (WebKit fokussiert Knöpfe beim Klick nicht), sonst stehen Ring und Auswahl auf zwei Zeilen.
  const paneIcon: Record<string, keyof typeof ICON> = { general: "settings", shell: "shell", security: "permissions", creds: "key", terminal: "desktop", features: "sliders", groups: "folder", about: "info" };
  for (const b of dlg.querySelectorAll<HTMLButtonElement>("[data-pane]")) {
    b.onclick = () => (show(b.dataset.pane!), b.focus({ preventScroll: true }));
    const icon = paneIcon[b.dataset.pane!];
    if (icon && !b.querySelector(".nav-icon")) b.insertAdjacentHTML("afterbegin", `<span class="nav-icon" aria-hidden="true">${ICON[icon]}</span>`);
  }

  // Allgemein
  const trash = $<HTMLSelectElement>("settings-trash-days");
  trash.value = localStorage.getItem("sesam.trashDays") ?? "7";
  trash.onchange = () => localStorage.setItem("sesam.trashDays", trash.value);
  trashMenu ??= enhanceSelect(trash);
  trashMenu.sync();
  const trashMax = $<HTMLSelectElement>("settings-trash-max");
  trashMax.value = localStorage.getItem("sesam.trashMaxMb") ?? "500";
  trashMax.onchange = () => localStorage.setItem("sesam.trashMaxMb", trashMax.value);
  trashMaxMenu ??= enhanceSelect(trashMax);
  trashMaxMenu.sync();
  for (const [id, key] of [["settings-archive-format", "archiveFormat"], ["settings-archive-level", "archiveLevel"], ["settings-extract", "extract"]] as const) {
    const sel = $<HTMLSelectElement>(id);
    sel.value = filesSettings()[key];
    sel.onchange = () => saveFilesSettings({ [key]: sel.value } as Partial<FilesSettings>);
    (filesMenus[id] ??= enhanceSelect(sel)).sync();
  }
  const free = $<HTMLInputElement>("settings-show-free");
  free.checked = filesSettings().showFree;
  free.onchange = () => saveFilesSettings({ showFree: free.checked });
  const keys = dlg.querySelector<HTMLSelectElement>("[name=systemKeys]")!;
  keys.value = appSettings().systemKeys;
  keysMenu ??= enhanceSelect(keys);
  keysMenu.sync();
  keys.onchange = () => localStorage.setItem(KEY, JSON.stringify({ ...appSettings(), systemKeys: keys.value }));
  const probe = dlg.querySelector<HTMLInputElement>("[name=onlineProbe]")!;
  probe.checked = appSettings().onlineProbe;
  probe.onchange = () => localStorage.setItem(KEY, JSON.stringify({ ...appSettings(), onlineProbe: probe.checked }));
  const confirm = dlg.querySelector<HTMLInputElement>("[name=confirmDisconnect]")!;
  confirm.checked = appSettings().confirmDisconnect;
  confirm.onchange = () => localStorage.setItem(KEY, JSON.stringify({ ...appSettings(), confirmDisconnect: confirm.checked }));
  // Windows und macOS fangen die Kombinationen ab (kbhook.rs), Linux noch nicht.
  const row = $("system-keys-row");
  row.hidden = isMobile || !/Windows|Mac/.test(navigator.userAgent);
  const keysLabel = row.querySelector<HTMLElement>(".set-label")!;
  if (isMac && keysLabel.firstChild?.nodeType === Node.TEXT_NODE) {
    keysLabel.firstChild.textContent = "Mac-Kurzbefehle an den Remotecomputer";
    keysLabel.dataset.tip = "⌘Tab, ⌘Leertaste, ⌃Pfeiltasten und ⌘⇧3/4/5; ⌘ kommt drüben als Windows-Taste an. ⌘Q, ⌘H und ⌘W bleiben beim Mac. Braucht einmal die Freigabe unter Datenschutz & Sicherheit.";
    keys.setAttribute("aria-label", "Mac-Kurzbefehle an den Remotecomputer");
  }
  // Dateien bearbeiten mit … (iPad/iPhone: nur Sesams Editor, andere Apps können die Datei nicht zurückgeben)
  const ed = dlg.querySelector<HTMLSelectElement>("[name=fileEditor]")!;
  const edNote = $("settings-editor-path");
  $("editor-row").hidden = isMobile;
  const edShow = () => {
    const a = appSettings();
    ed.value = a.editor === "custom" && !a.editorPath ? "sesam" : a.editor;
    edNote.hidden = isMobile || ed.value !== "custom";
    edNote.textContent = a.editorPath;
    editorMenu?.sync();
  };
  editorMenu ??= enhanceSelect(ed);
  edShow();
  const edSave = (v: Partial<ReturnType<typeof appSettings>>) => localStorage.setItem(KEY, JSON.stringify({ ...appSettings(), ...v }));
  ed.onchange = async () => {
    if (ed.value !== "custom") return edSave({ editor: ed.value as FileEditor }), edShow();
    const picked = await openDialog({ title: "Editor wählen", directory: false, multiple: false, ...(isMac ? { defaultPath: "/Applications" } : navigator.userAgent.includes("Windows") ? { filters: [{ name: "Programme", extensions: ["exe", "cmd", "bat"] }] } : {}) }).catch(() => null);
    if (typeof picked === "string" && picked) edSave({ editor: "custom", editorPath: picked });
    edShow();
  };

  for (const r of dlg.querySelectorAll<HTMLInputElement>("[name=appearance]")) {
    r.checked = r.value === appSettings().appearance;
    r.onchange = () => {
      localStorage.setItem(KEY, JSON.stringify({ ...appSettings(), appearance: r.value }));
      applyAppearance();
    };
  }

  // Shell
  const langSel = $<HTMLSelectElement>("settings-lang");
  langSel.value = langPref();
  langMenu ??= enhanceSelect(langSel);
  langMenu.sync();
  langSel.onchange = () => setLangPref(langSel.value as LangPref); // lädt neu, damit alles in der neuen Sprache steht
  const t = termSettings();
  const list = $("settings-schemes");
  // Galerie mit Vorschau, aufklappbar unter der Zeile; die Auswahl wirkt sofort auf offene Shells.
  const schemeName = (id: string) => ($("settings-scheme-name").textContent = tr(schemes().find(([k]) => k === id)?.[1] ?? id));
  schemeName(t.theme);
  list.replaceChildren(schemeGallery(t.theme, (id) => (saveTermSettings({ ...termSettings(), theme: id }), schemeName(id))));
  const schemeToggle = $<HTMLButtonElement>("settings-scheme-toggle");
  const showGallery = (open: boolean) => {
    list.hidden = !open;
    schemeToggle.setAttribute("aria-expanded", String(open));
    schemeToggle.textContent = tr(open ? "Fertig" : "Ändern …");
  };
  showGallery(false);
  schemeToggle.onclick = () => showGallery(schemeToggle.getAttribute("aria-expanded") !== "true");
  const size = $<HTMLInputElement>("settings-fontsize");
  size.value = String(t.fontSize);
  const setSize = (n: number) => {
    const v = Math.max(8, Math.min(32, Math.round(n) || 13));
    size.value = String(v);
    saveTermSettings({ ...termSettings(), fontSize: v });
  };
  size.onchange = () => setSize(Number(size.value));
  for (const b of dlg.querySelectorAll<HTMLButtonElement>(".stepper [data-step]")) b.onclick = () => setSize(Number(size.value) + Number(b.dataset.step));
  const fam = $<HTMLSelectElement>("settings-fontfamily");
  const fillFonts = (cur: string) => {
    const names = monoFonts();
    fam.replaceChildren(
      new Option(tr("Passend zum Design"), ""),
      ...names.map((n) => new Option(n, n)),
      ...(cur && !names.includes(cur) ? [new Option(cur, cur)] : []),
      new Option(tr("Andere …"), "\u0000other"),
    );
    fam.value = cur;
    fontMenu?.sync();
  };
  fillFonts(t.fontFamily);
  fontMenu ??= enhanceSelect(fam);
  fontMenu.sync();
  fam.onchange = async () => {
    let v = fam.value;
    if (v === "\u0000other") v = (await askText("Schriftart", "Name einer installierten Schrift, zum Beispiel «Fira Code».", "Übernehmen", termSettings().fontFamily)) ?? termSettings().fontFamily;
    saveTermSettings({ ...termSettings(), fontFamily: v.trim() });
    fillFonts(v.trim());
  };
  const rightCopy = $<HTMLInputElement>("settings-rightcopy");
  rightCopy.checked = !!t.rightClickCopy;
  rightCopy.onchange = () => saveTermSettings({ ...termSettings(), rightClickCopy: rightCopy.checked });
  const mem = $<HTMLInputElement>("settings-memory");
  mem.checked = !!t.memory;
  const memRow = () => ($("settings-memory-days-row").hidden = !mem.checked);
  memRow();
  mem.onchange = () => (saveTermSettings({ ...termSettings(), memory: mem.checked }), memRow());
  const days = $<HTMLSelectElement>("settings-memory-days");
  days.value = String(t.memoryDays ?? 30);
  days.onchange = () => saveTermSettings({ ...termSettings(), memoryDays: Number(days.value) });
  daysMenu ??= enhanceSelect(days);
  daysMenu.sync();
  $("settings-memory-clear").onclick = async () => {
    if (await ask("Gedächtnis löschen?", "Alle gemerkten Shell-Ausgaben auf diesem Gerät werden gelöscht.", "Löschen", "Abbrechen")) await invoke("memory_clear").catch((e) => tell("Nicht gelöscht", String(e)));
  };
  initFeaturePane();
  initShellExtras(await api.groupsList().then((g) => g.map((x) => x.name)).catch(() => []));
  const aiKey = $<HTMLInputElement>("settings-ai-key");
  const aiModel = $<HTMLInputElement>("settings-ai-model");
  const aiState = $("settings-ai-state");
  // Gespeichert: nur «Entfernen»; sonst Feld und «Sichern» (der Schlüssel selbst kommt nie zurück in die Oberfläche).
  const showAi = (has: boolean) => {
    aiState.textContent = tr(has ? "Im Schlüsselbund gespeichert" : "console.anthropic.com, Kosten über dein Konto");
    $("settings-ai-remove").hidden = !has;
    aiKey.hidden = $("settings-ai-save").hidden = has;
  };
  aiModel.value = t.aiModel ?? "";
  const provider = (local: boolean) => {
    $("ai-key-row").hidden = local;
    $("ai-url-row").hidden = !local;
    aiModel.placeholder = local ? "llama3.2" : "claude-opus-5-5";
  };
  for (const r of dlg.querySelectorAll<HTMLInputElement>("[name=aiProvider]")) {
    r.checked = r.value === (t.aiUrl ? "local" : "claude");
    r.onchange = () => {
      provider(r.value === "local");
      // Zurück zu Claude: Adresse leeren, sonst bliebe das eigene Modell aktiv
      if (r.value === "claude") (aiUrl.value = ""), saveTermSettings({ ...termSettings(), aiUrl: "" });
      else aiUrl.focus();
    };
  }
  aiModel.onchange = () => saveTermSettings({ ...termSettings(), aiModel: aiModel.value.trim() });
  const aiUrl = $<HTMLInputElement>("settings-ai-url");
  aiUrl.value = t.aiUrl ?? "";
  provider(!!t.aiUrl);
  aiUrl.onchange = () => {
    const v = aiUrl.value.trim();
    if (v && !/^https?:\/\/[^\s/]+/i.test(v)) return void tell("Adresse prüfen", "Bitte eine Adresse mit http:// oder https:// eingeben, zum Beispiel http://localhost:11434.");
    saveTermSettings({ ...termSettings(), aiUrl: v });
  };
  void invoke<boolean>("ai_key", { set: false }).then(showAi, () => {});
  $("settings-ai-save").onclick = () => void invoke<boolean>("ai_key", { set: true, key: aiKey.value }).then((h) => ((aiKey.value = ""), showAi(h)), (e) => tell("Nicht gesichert", String(e)));
  $("settings-ai-remove").onclick = () => void invoke<boolean>("ai_key", { set: true, key: "" }).then(showAi, (e) => tell("Nicht entfernt", String(e)));

  // Über
  $("about-news").onclick = () => openLink(LINKS.news());
  $("about-download").onclick = () => openLink(LINKS.download);
  $("about-issue").onclick = () => openLink(LINKS.issue(""));
  $("about-privacy").onclick = () => openLink(LINKS.privacy);
  $("about-sponsor").hidden = isMobile;
  $("about-sponsor").onclick = () => openLink(LINKS.sponsor);
  $("settings-version").textContent = __VERSION_LABEL__ || (await getVersion().catch(() => ""));
  // Ganze Zeile beschriftet ihr Bedienelement; ausdrücklich, sonst nähme die Beschriftung den Hilfe-Knopf (ⓘ) als Ziel.
  for (const l of dlg.querySelectorAll<HTMLLabelElement>("label.set-row")) {
    const c = l.querySelector<HTMLElement>("input, select");
    if (c && !l.htmlFor) l.htmlFor = c.id ||= `set-${c.getAttribute("name")}`;
  }
  initFieldHelp(dlg);
  void renderUpdate();
  lockSettings(dlg);
  if (!isPhone || tab !== "general") show(tab);
  // Auf-/Zuklappen bei offenen Einstellungen: breit braucht einen gewählten Bereich, schmal beginnt bei der Liste.
  onPhone ??= () => {
    if (!dlg.open) return;
    if (isPhone) box.classList.remove("pane-open");
    else if (!box.classList.contains("pane-open")) show(dlg.querySelector<HTMLButtonElement>("[data-pane][aria-selected=true]")?.dataset.pane ?? "general");
  };
  addEventListener("sesam:phone", onPhone);
  if (!dlg.open) dlg.showModal();
  // Fokus auf den gewählten Bereich (nicht immer «Allgemein»), damit Tastatur und Anzeige übereinstimmen.
  dlg.querySelector<HTMLButtonElement>(`[data-pane="${tab}"]`)?.focus({ preventScroll: true });
}

/** Installierte Monospace-Schriften aus einer kurzen Liste (Canvas-Messung: weicht die Breite von beiden Ersatzschriften
 *  ab, ist die Schrift da). Die gebündelte JetBrains Mono gibt es immer. */
let fontCache: string[] | undefined;
function monoFonts(): string[] {
  if (fontCache) return fontCache;
  const ctx = document.createElement("canvas").getContext("2d");
  const probe = "mmmmmmmmmmlli10OO@#";
  const w = (f: string) => (ctx ? ((ctx.font = `32px ${f}`), ctx.measureText(probe).width) : 0);
  const base = ["monospace", "serif"].map((b) => [b, w(b)] as const);
  const has = (n: string) => base.every(([b, bw]) => w(`"${n}", ${b}`) !== bw);
  const list = ["Cascadia Mono", "Cascadia Code", "Consolas", "SF Mono", "Menlo", "Monaco", "Ubuntu Mono", "DejaVu Sans Mono", "Fira Code", "Source Code Pro", "Courier New"];
  return (fontCache = ["JetBrains Mono Variable", ...list.filter(has)]);
}

async function renderCerts() {
  const box = $("settings-certs");
  const certs = await invoke<[string, string][]>("certs_list").catch(() => []);
  if (!certs.length) {
    box.textContent = tr("Noch keine.");
    return;
  }
  box.replaceChildren(
    ...certs.map(([host, fp]) => {
      const row = document.createElement("div");
      row.className = "cert-row";
      const name = Object.assign(document.createElement("div"), { className: "cert-host", textContent: host });
      const code = Object.assign(document.createElement("code"), { textContent: fp.replace(/^SHA256:/, "").toLowerCase() });
      const del = Object.assign(document.createElement("button"), { type: "button", className: "plain danger", textContent: "Vergessen" });
      del.onclick = async () => {
        if (!(await ask("Zertifikat vergessen?", `Beim nächsten Verbinden mit ${host} fragt Sesam wieder nach.`, "Vergessen"))) return;
        await invoke("cert_remove", { host });
        renderCerts();
      };
      const left = document.createElement("div");
      left.append(name, code);
      row.append(left, del);
      return row;
    }),
  );
}

/** Links nach draussen, jeweils an die Stelle, die gerade passt (statt immer auf die Startseite). */
export const WEBSITE = "https://sesam-remote.app";
const REPO = "https://github.com/MiDo1412/sesam-remote";
export const LINKS = {
  /** Versionshinweise genau dieser Version. */
  news: async () => {
    const v = await getVersion().catch(() => "");
    return v ? `${REPO}/releases/tag/v${v}` : `${REPO}/releases`;
  },
  /** Download-Abschnitt: Sesam für die anderen Geräte. */
  download: `${WEBSITE}/#laden`,
  faq: `${WEBSITE}/#fragen`,
  /** Datenschutzerklärung, muss laut App Review (5.1.1) auch in der App erreichbar sein. */
  privacy: `${WEBSITE}/datenschutz.html`,
  /** Neues Issue mit vorbereitetem Titel, z. B. zur gerade gelesenen Anleitung. */
  issue: (title: string) => `${REPO}/issues/new?title=${encodeURIComponent(title)}`,
  /** GitHub Sponsors. Nicht auf iPad/iPhone: Spendenaufrufe dürfen dort nur anerkannte Hilfswerke (App Review 3.2.1). */
  sponsor: "https://github.com/sponsors/MiDo1412",
};
export const openLink = (url: string | Promise<string>) => void Promise.resolve(url).then((u) => openUrl(u)).catch(() => {});
export const openWebsite = () => openLink(WEBSITE);

// ---------- Automatische Updates (src-tauri/src/update.rs) ----------
interface UpdateStatus {
  current: string;
  auto: boolean;
  locked: boolean;
  checking: boolean;
  ready: string | null;
  install: "onQuit" | "manual" | "never" | null;
  error: string | null;
}

function updateLine(s: UpdateStatus): string {
  if (s.checking) return "Suche nach Updates …";
  if (s.ready) return s.install === "manual" ? `Update ${s.ready} ist verfügbar.` : `Update ${s.ready} wird beim nächsten Start installiert.`;
  if (s.error) return `Update-Prüfung nicht möglich: ${s.error}`;
  if (!s.auto) return s.locked ? "Updates verteilt die IT (Richtlinie dieses Computers)." : "Automatisch aktualisieren ist aus.";
  return `Sesam ist aktuell (${s.current}).`;
}

/** Hauptfenster: Hinweis, sobald ein Update heruntergeladen ist (sonst installiert es beim Beenden). */
export function updateNotice() {
  void listen<string>("update-ready", ({ payload: v }) => {
    $("update-notice-text").textContent = `Update ${v} ist bereit.`;
    $("update-notice").hidden = false;
  });
  $("update-notice-later").onclick = () => ($("update-notice").hidden = true);
  $<HTMLButtonElement>("update-notice-restart").onclick = () =>
    void invoke("update_install").catch((e) => ($("update-notice-text").textContent = `Installation nicht möglich: ${e}`));
}

type LauncherOffer = { from: string; to: string };
const LAUNCHER_LATER = "sesam.launcher.later";

/** Linux-AppImage: Sesam in den Programmstarter aufnehmen (src-tauri/src/launcher.rs). Beim Start einmal fragen,
 *  danach nur noch über Einstellungen › Über (`asked`). */
export async function offerLauncher(asked = false) {
  const o = await invoke<LauncherOffer | null>("launcher_offer").catch(() => null);
  if (!o || (!asked && localStorage.getItem(LAUNCHER_LATER))) return;
  const moves = o.to !== o.from;
  const box = $("ask-check");
  const input = box.querySelector("input")!;
  box.hidden = false;
  input.checked = false;
  box.querySelector("span")!.textContent = "Auch eine Verknüpfung auf dem Schreibtisch";
  const d = $("ask-detail");
  d.hidden = !moves;
  d.textContent = moves ? o.to : "";
  const ok = await ask(
    "Sesam bei den Programmen einrichten?",
    moves
      ? "Sesam zieht in den Ordner «Applications» in deinem Benutzerordner und erscheint danach im Programmstarter wie jede andere App. Updates installieren sich weiterhin von selbst."
      : "Sesam erscheint danach im Programmstarter wie jede andere App. Die Datei bleibt, wo sie ist.",
    "Einrichten",
    "Später",
  ).finally(() => {
    box.hidden = true;
    d.hidden = true;
  });
  if (!ok) {
    if (!asked) localStorage.setItem(LAUNCHER_LATER, "1");
    return;
  }
  try {
    await invoke<string>("launcher_install", { desktop: input.checked });
    await tell("Sesam ist eingerichtet", "Du findest Sesam jetzt bei deinen Programmen und kannst es von dort an die Leiste anheften.");
  } catch (e) {
    await tell("Einrichten nicht möglich", String(e));
  }
  void renderLauncher();
}

async function renderLauncher() {
  const o = await invoke<LauncherOffer | null>("launcher_offer").catch(() => null);
  $("launcher-row").hidden = !o;
  $("launcher-add").onclick = () => void offerLauncher(true);
  // macOS, AppImage: «sesam» im Terminal (Windows: MSI, .deb: Paket richten ihn selbst ein)
  const target = await invoke<string | null>("shell_command_offer").catch(() => null);
  $("command-row").hidden = !target;
  $("command-add").onclick = async () => {
    if (!(await ask("Befehl «sesam» einrichten?", `Danach startet «sesam» im Terminal Sesam, zum Beispiel «sesam Büro-PC» oder «sesam --help». Sesam legt dafür ${target} an.`, "Einrichten"))) return;
    try {
      await tell("Befehl eingerichtet", await invoke<string>("shell_command_install"));
    } catch (e) {
      await tell("Nicht eingerichtet", String(e));
    }
    void renderLauncher();
  };
}

async function renderUpdate(s?: UpdateStatus) {
  void renderLauncher();
  const box = $("update-box");
  try {
    s ??= await invoke<UpdateStatus>("update_status");
  } catch {
    return;
  }
  if (s.install === "never") return void (box.hidden = true);
  box.hidden = false;
  $("update-line").textContent = updateLine(s);
  const auto = $<HTMLInputElement>("update-auto");
  auto.checked = s.auto;
  auto.disabled = s.locked;
  auto.onchange = async () => {
    await invoke("update_set_auto", { auto: auto.checked }).catch(() => {});
    void renderUpdate();
  };
  const check = $<HTMLButtonElement>("update-check");
  check.disabled = s.checking || (s.locked && !s.auto);
  check.onclick = async () => {
    $("update-line").textContent = "Suche nach Updates …";
    check.disabled = true;
    void renderUpdate(await invoke<UpdateStatus>("update_check").catch((e) => ({ ...s!, checking: false, error: String(e) })));
  };
  const install = $<HTMLButtonElement>("update-install");
  install.hidden = !(s.ready && s.install === "manual");
  install.onclick = () => void invoke("update_install").catch((e) => ($("update-line").textContent = `Installation nicht möglich: ${e}`));
}
