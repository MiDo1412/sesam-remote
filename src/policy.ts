// Einstellungen der IT (src-tauri/src/policy.rs, docs/einstellungen.md): feste Werte in die Ablage der Oberfläche
// schreiben und in den Einstellungen sperren; Vorgaben nur, solange die Person nichts anderes gewählt hat.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { tr } from "./i18n";

export interface Policy {
  settings: Record<string, unknown>;
  defaults: Record<string, unknown>;
  /** Schlüssel → Ablage: `sesam.app#appearance` (Feld im JSON) oder `sesam.trashDays` (Zeichenfolge); `app:` = Rust. */
  stores: Record<string, string>;
  sources: string[];
  errors: string[];
}

let current: Policy = { settings: {}, defaults: {}, stores: {}, sources: [], errors: [] };
export const policy = () => current;
export const isFixed = (key: string) => key in current.settings;

/** Zuletzt angewandte Vorgaben: Hat die Person den Wert seither nicht geändert, folgt er einer neuen Vorgabe. */
const APPLIED = "sesam.policyDefaults";

function read(store: string): unknown {
  const [key, field] = store.split("#");
  const raw = localStorage.getItem(key);
  if (!field) return raw === null ? undefined : raw;
  try {
    return (JSON.parse(raw ?? "{}") as Record<string, unknown>)[field];
  } catch {
    return undefined;
  }
}

function write(store: string, v: unknown) {
  const [key, field] = store.split("#");
  if (!field) return localStorage.setItem(key, typeof v === "string" ? v : JSON.stringify(v));
  let o: Record<string, unknown> = {};
  try {
    o = JSON.parse(localStorage.getItem(key) ?? "{}");
  } catch {}
  localStorage.setItem(key, JSON.stringify({ ...o, [field]: v }));
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b) || String(a) === String(b);

/** Werte in die Ablage schreiben. Antwort: hat sich etwas geändert? */
export function applyPolicy(p: Policy): boolean {
  let changed = false;
  let applied: Record<string, unknown> = {};
  try {
    applied = JSON.parse(localStorage.getItem(APPLIED) ?? "{}");
  } catch {}
  const set = (store: string, v: unknown) => {
    if (same(read(store), v)) return;
    write(store, v);
    changed = true;
  };
  for (const [k, v] of Object.entries(p.settings)) if (!p.stores[k]?.startsWith("app:")) set(p.stores[k], v);
  for (const [k, v] of Object.entries(p.defaults)) {
    const store = p.stores[k];
    if (!store || store.startsWith("app:")) continue;
    const now = read(store);
    if (now === undefined || (k in applied && same(now, applied[k]))) set(store, v);
    applied[k] = v;
  }
  localStorage.setItem(APPLIED, JSON.stringify(applied));
  return changed;
}

/** Beim Start: anwenden und, falls sich etwas geändert hat, neu laden (Sprache und Design gelten ab dem Laden).
 *  Spätere Änderungen (Sesam-Verwaltung alle 15 Minuten) laden nicht neu, offene Sitzungen bleiben. */
export async function initPolicy(onChange: () => void) {
  let first = true;
  const refresh = async () => {
    current = await invoke<Policy>("settings_policy").catch(() => current);
    if (!applyPolicy(current)) return void (first = false);
    if (first && !sessionStorage.getItem("sesam.policyReloaded")) {
      sessionStorage.setItem("sesam.policyReloaded", "1");
      return location.reload();
    }
    first = false;
    onChange();
  };
  await listen("settings-policy", () => void refresh()).catch(() => {});
  await refresh();
}

/** Einstellung → Bedienelemente in den Einstellungen. */
const CONTROLS: Record<string, string> = {
  appearance: "[name=appearance]",
  language: "#settings-lang",
  systemKeys: "[name=systemKeys]",
  onlineProbe: "[name=onlineProbe]",
  confirmDisconnect: "[name=confirmDisconnect]",
  editor: "[name=fileEditor]",
  editorPath: "[name=fileEditor]",
  trashDays: "#settings-trash-days",
  trashMaxMb: "#settings-trash-max",
  "files.archiveFormat": "#settings-archive-format",
  "files.archiveLevel": "#settings-archive-level",
  "files.extract": "#settings-extract",
  "files.showFree": "#settings-show-free",
  "terminal.theme": "#settings-schemes",
  "terminal.fontSize": "#settings-fontsize",
  "terminal.fontFamily": "#settings-fontfamily",
  "terminal.rightClickCopy": "#settings-rightcopy",
  "terminal.memory": "#settings-memory",
  "terminal.memoryDays": "#settings-memory-days",
  "terminal.notify": "#settings-notify",
  "terminal.highlight": "#settings-highlight",
  "terminal.highlightRules": "#settings-hl-edit",
  "terminal.snippets": "#snippet-new",
  "terminal.record": "#settings-record",
  "terminal.recordDays": "#settings-record-days",
  "security.lockMinutes": "#settings-lock",
  "terminal.profiles": "#settings-profiles",
  "terminal.defaultProfile": "#settings-profiles",
  "terminal.profileThemes": "#settings-profiles",
  "terminal.themes": "", // kommen zu den Designs dazu, nichts zu sperren
  "terminal.memoryExclude": "", // Schalter je Verbindung in der Shell (recall.ts)
  "pulse.minutes": "[data-feature=pulseMinutes]",
  "pulse.diskLimit": "[data-feature=pulseDisk]",
  "pulse.notify": "[data-feature=pulseNotify]",
  "tasks.run": "[data-feature=tasks]",
  "tasks.list": "", // ansehen und starten bleibt möglich; ändern sperrt watch.ts
  "features.containers": "[data-feature=containers]",
  "features.ports": "[data-feature=ports]",
  "features.assistant": "[data-feature=assistant]",
  "assistant.read": "", // Häkchen je Verbindung im Assistenten (assistant.ts)
  "features.kubernetes": "[data-feature=kubernetes]",
  "features.telnet": "[data-feature=telnet]",
  "features.mosh": "[data-feature=mosh]",
  "features.serial": "[data-feature=serial]",
  "features.share": "[data-feature=share]",
  "features.cloud": "[data-feature=cloud]",
  "cloud.minutes": "[data-feature=cloudMinutes]",
  "cloud.sources": "", // Dialog zeigt sie gesperrt, das Token trägt jede Person selbst ein (cloud.ts)
  "ai.model": "#settings-ai-model",
  "ai.url": "#settings-ai-url, [name=aiProvider]",
};

/** Feste Werte in den Einstellungen sperren und den Hinweis zeigen. */
export function lockSettings(root: HTMLElement) {
  for (const k of Object.keys(CONTROLS).filter((k) => CONTROLS[k]))
    for (const el of root.querySelectorAll<HTMLElement>(CONTROLS[k])) {
      const fixed = isFixed(k);
      if (el instanceof HTMLInputElement || el instanceof HTMLSelectElement) el.disabled = fixed;
      else el.inert = fixed; // Galerie und Profilliste: ganze Gruppe
      el.classList.toggle("it-locked", fixed);
      el.title = fixed ? tr("Von der IT vorgegeben") : "";
      // Aufbereitete Auswahl (menu.ts): der Knopf neben dem versteckten <select>.
      const btn = el.tagName === "SELECT" ? el.nextElementSibling : null;
      if (btn instanceof HTMLButtonElement && btn.classList.contains("menu-button")) btn.disabled = fixed;
    }
  const note = root.querySelector<HTMLElement>("#settings-policy");
  if (!note) return;
  const n = Object.keys(current.settings).length;
  note.hidden = !n && !current.errors.length;
  note.textContent = [
    n ? tr("{} Einstellungen gibt deine IT vor ({}). Sie sind hier gesperrt.").replace("{}", String(n)).replace("{}", current.sources.map(tr).join(", ")) : "",
    ...current.errors.map((e) => tr("Einstellungen der IT: {}").replace("{}", e)),
  ]
    .filter(Boolean)
    .join("\n");
}
