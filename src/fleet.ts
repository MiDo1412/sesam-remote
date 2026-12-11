/** Mehrere Server auf einmal: Zustand ohne Agent (nur SSH, nur lesen) und ein Befehl auf vielen Servern mit
 *  Vergleich der Ergebnisse. */
import { invoke } from "@tauri-apps/api/core";
import { HOSTKEY_UNKNOWN, type Connection } from "./api";
import { locale, tr } from "./i18n";

export interface Health {
  os: string;
  load: number | null;
  cpus: number | null;
  disk: number | null;
  mem: number | null;
  reboot: boolean;
  updates: number | null;
  failed: number | null;
  uptime: number | null;
  certDays: number | null;
  attention: string[];
}
type Entry = { at: number; h?: Health; error?: string };

const KEY = "sesam.health";
const store: Record<string, Entry> = (() => {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}") ?? {};
  } catch {
    return {};
  }
})();
const save = () => localStorage.setItem(KEY, JSON.stringify(store));

export const healthOf = (id: string): Entry | undefined => store[id];
/** Braucht Aufmerksamkeit: Hinweise aus der letzten Prüfung (nicht erreichbar zählt nicht, das zeigt der Punkt). */
export const needsAttention = (id: string) => (store[id]?.h?.attention.length ?? 0) > 0;

const nice = (e: unknown) => (String(e).startsWith(HOSTKEY_UNKNOWN) ? "Serverschlüssel noch nicht bestätigt: einmal die Shell öffnen" : String(e));

/** Zustand prüfen, je 4 gleichzeitig; `progress` nach jedem Server. */
export async function checkHealth(conns: Connection[], progress: () => void) {
  const queue = conns.filter((c) => c.sshPort);
  await Promise.all(
    Array.from({ length: 4 }, async () => {
      for (let c = queue.shift(); c; c = queue.shift()) {
        try {
          store[c.id] = { at: Date.now(), h: await invoke<Health>("server_health", { id: c.id }) };
        } catch (e) {
          store[c.id] = { at: Date.now(), error: nice(e) };
        }
        save();
        progress();
      }
    }),
  );
}

/** Kurzfassung für die Details einer Verbindung. */
export function healthFacts(id: string): [string, string][] {
  const e = store[id];
  if (!e) return [];
  const when = new Date(e.at).toLocaleString(locale, { dateStyle: "short", timeStyle: "short" });
  if (!e.h) return [["Zustand", tr(e.error ?? "unbekannt")], ["Geprüft", when]];
  const h = e.h;
  const days = h.uptime != null ? Math.floor(h.uptime / 86400) : null;
  return [
    ["Zustand", h.attention.length ? h.attention.map(tr).join(" · ") : "Alles in Ordnung"],
    ...(h.os ? [["System", h.os] as [string, string]] : []),
    ...(h.load != null ? [["Last", h.cpus ? `${h.load.toFixed(2)} bei ${h.cpus} Kernen` : h.load.toFixed(2)] as [string, string]] : []),
    ...(h.disk != null ? [["Platte", `${h.disk} % belegt`] as [string, string]] : []),
    ...(h.mem != null ? [["Speicher", `${h.mem} % belegt`] as [string, string]] : []),
    ...(h.updates != null ? [["Updates", h.updates ? `${h.updates} ausstehend` : "keine"] as [string, string]] : []),
    ...(days != null ? [["Läuft seit", days === 1 ? "1 Tag" : `${days} Tagen`] as [string, string]] : []),
    ...(h.certDays != null ? [["Zertifikat (443)", h.certDays < 0 ? "abgelaufen" : `noch ${h.certDays} Tage`] as [string, string]] : []),
    ["Geprüft", when],
  ];
}

// ---------- Befehl auf mehreren Servern ----------

/** Ergebnisse nach gleicher Ausgabe (und gleichem Code) zusammenfassen; grösste Gruppe zuerst. */
export function groupResults<T extends { code: number; out: string }>(rows: T[]): T[][] {
  const by = new Map<string, T[]>();
  for (const r of rows) {
    const k = `${r.code}\u0000${r.out.trim()}`;
    by.set(k, [...(by.get(k) ?? []), r]);
  }
  return [...by.values()].sort((a, b) => b.length - a.length);
}

const LAST = "sesam.multiCommand";

/** Dialog: Befehl eingeben, auf allen `conns` (mit SSH) ausführen, Ergebnisse gruppiert nach gleicher Ausgabe. */
export function openMulti(conns: Connection[], title: string) {
  const targets = conns.filter((c) => c.sshPort);
  const dlg = document.createElement("dialog");
  dlg.className = "multi";
  dlg.innerHTML = `<form class="sheet" method="dialog">
      <h2></h2>
      <p class="note multi-targets"></p>
      <textarea class="mono multi-cmd" rows="3" spellcheck="false" autocomplete="off" placeholder="z. B. uptime · df -h / · systemctl is-active nginx"></textarea>
      <div class="multi-results" aria-live="polite"></div>
      <div class="row actions">
        <span class="note multi-hint">Läuft ohne sudo-Rückfrage und ohne Eingaben; Ausgabe höchstens 256 KB je Server.</span>
        <button value="close">Schliessen</button>
        <button type="button" class="primary multi-run">Ausführen</button>
      </div>
    </form>`;
  document.body.append(dlg);
  dlg.querySelector("h2")!.textContent = title;
  dlg.querySelector(".multi-targets")!.textContent = targets.length ? `${targets.length} Server: ${targets.map((c) => c.name).join(", ")}` : "Keine dieser Verbindungen hat SSH.";
  const cmd = dlg.querySelector<HTMLTextAreaElement>(".multi-cmd")!;
  cmd.value = localStorage.getItem(LAST) ?? "";
  const out = dlg.querySelector<HTMLElement>(".multi-results")!;
  const run = dlg.querySelector<HTMLButtonElement>(".multi-run")!;
  run.disabled = !targets.length;
  cmd.onkeydown = (e) => {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) (e.preventDefault(), run.click());
  };
  run.onclick = async () => {
    const command = cmd.value.trim();
    if (!command) return cmd.focus();
    localStorage.setItem(LAST, command);
    run.disabled = true;
    const rows: { c: Connection; code: number; out: string; error?: string }[] = [];
    const paint = () => {
      const groups = groupResults(rows.filter((r) => !r.error));
      const errs = rows.filter((r) => r.error);
      out.replaceChildren(
        ...(rows.length < targets.length ? [Object.assign(document.createElement("p"), { className: "note", textContent: `Läuft … ${rows.length} von ${targets.length} fertig` })] : []),
        ...groups.map((g, i) => {
          const d = document.createElement("details");
          d.className = `multi-group${g[0].code ? " failed" : ""}${i > 0 ? " differs" : ""}`;
          d.open = groups.length > 1 || g.length === rows.length;
          const s = document.createElement("summary");
          const first = g[0].out.trim().split("\n")[0] || "(keine Ausgabe)";
          s.textContent = `${g.length === targets.length ? "Alle" : g.map((r) => r.c.name).join(", ")} · ${g[0].code ? `Code ${g[0].code}` : "OK"}${groups.length > 1 && i > 0 ? " · weicht ab" : ""}`;
          s.title = first;
          const pre = Object.assign(document.createElement("pre"), { className: "mono", textContent: g[0].out.trimEnd() || "(keine Ausgabe)" });
          d.append(s, pre);
          return d;
        }),
        ...errs.map((r) => {
          const p = Object.assign(document.createElement("p"), { className: "multi-error" });
          p.textContent = `${r.c.name}: ${r.error}`;
          return p;
        }),
      );
    };
    paint();
    const queue = [...targets];
    await Promise.all(
      Array.from({ length: 6 }, async () => {
        for (let c = queue.shift(); c; c = queue.shift()) {
          try {
            const [code, text] = await invoke<[number, string]>("ssh_run", { id: c.id, command });
            rows.push({ c, code, out: text });
          } catch (e) {
            rows.push({ c, code: -1, out: "", error: nice(e) });
          }
          paint();
        }
      }),
    );
    run.disabled = false;
    run.textContent = "Erneut ausführen";
  };
  dlg.onclose = () => dlg.remove();
  dlg.showModal();
  cmd.focus();
}

if (import.meta.env.DEV) {
  const g = groupResults([{ code: 0, out: "a\n" }, { code: 0, out: "b" }, { code: 0, out: "a" }, { code: 1, out: "a" }]);
  console.assert(g.length === 3 && g[0].length === 2, "groupResults");
}
