/** Mehrere Server auf einmal: Zustand ohne Agent (nur SSH, nur lesen) und ein Befehl auf vielen Servern mit
 *  Vergleich der Ergebnisse. */
import { invoke } from "@tauri-apps/api/core";
import { api, HOSTKEY_UNKNOWN, type Connection } from "./api";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { locale, tr } from "./i18n";
import { features } from "./features";
import { daysUntilFull } from "./schedule";
import { tell } from "./ui";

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
/** `fails`: Prüfungen ohne Antwort in Folge; `log`: Verlauf als [Zeit, Platte %, Speicher %, Last je Kern in %]. */
export type Entry = { at: number; h?: Health; error?: string; fails?: number; log?: Point[] };
type Point = [number, number | null, number | null, number | null];
/** Verlauf: höchstens ein Punkt je Stunde, 30 Tage. */
const LOG_EVERY = 55 * 60_000;
const LOG_MAX = 720;

const KEY = "sesam.health";
const store: Record<string, Entry> = (() => {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}") ?? {};
  } catch {
    return {};
  }
})();
const save = () => {
  try {
    localStorage.setItem(KEY, JSON.stringify(store));
  } catch {
    // Speicher voll (sehr viele Server): Verlauf kürzen, der letzte Stand bleibt.
    for (const e of Object.values(store)) e.log = e.log?.slice(-48);
    try {
      localStorage.setItem(KEY, JSON.stringify(store));
    } catch {}
  }
};
/** Einträge gelöschter Verbindungen wegräumen. */
export function pruneHealth(ids: Set<string>) {
  for (const id of Object.keys(store)) if (!ids.has(id)) delete store[id];
}

export const healthOf = (id: string): Entry | undefined => store[id];
/** Braucht Aufmerksamkeit: Hinweise aus der letzten Prüfung (nicht erreichbar zählt nicht, das zeigt der Punkt). */
export const needsAttention = (id: string) => (store[id]?.h?.attention.length ?? 0) > 0;

const nice = (e: unknown) => (String(e).startsWith(HOSTKEY_UNKNOWN) ? "Serverschlüssel noch nicht bestätigt: einmal die Shell öffnen" : String(e));

/** Zustand prüfen, je 4 gleichzeitig; `progress` nach jedem Server mit dem vorherigen Stand.
 *  `quiet`: von selbst gestartet, ohne Dialoge für Einmalcode oder Sicherheitsschlüssel. */
export async function checkHealth(conns: Connection[], progress: (c: Connection, before: Entry | undefined, now: Entry) => void, quiet = false) {
  const queue = conns.filter((c) => c.sshPort);
  await Promise.all(
    Array.from({ length: 4 }, async () => {
      for (let c = queue.shift(); c; c = queue.shift()) {
        const before = store[c.id];
        const at = Date.now();
        try {
          const h = await invoke<Health>("server_health", { id: c.id, diskLimit: features().pulseDisk, quiet });
          const log = before?.log ?? [];
          if (at - (log[log.length - 1]?.[0] ?? 0) > LOG_EVERY) log.push([at, h.disk, h.mem, h.load != null && h.cpus ? Math.round((h.load / h.cpus) * 100) : null]);
          const full = daysUntilFull(log.filter((p) => p[1] != null).map((p) => [p[0], p[1]!]));
          if (full != null && full <= 14 && !h.attention.some((a) => a.startsWith("Platte"))) h.attention.push(`Platte in etwa ${full} Tagen voll`);
          store[c.id] = { at, h, log: log.slice(-LOG_MAX) };
        } catch (e) {
          // Von selbst: letzter bekannter Stand bleibt sichtbar, bis die Person selbst prüft.
          store[c.id] = { at, h: quiet ? before?.h : undefined, error: nice(e), fails: (before?.fails ?? 0) + 1, log: before?.log };
        }
        save();
        progress(c, before, store[c.id]);
      }
    }),
  );
}

/** Verlauf der Platte und des Speichers als kleine Kurve (letzte 30 Tage); null, solange es weniger als drei Punkte gibt. */
export function healthChart(id: string): HTMLElement | null {
  const log = store[id]?.log ?? [];
  if (log.length < 3) return null;
  const [t0, t1] = [log[0][0], log[log.length - 1][0]];
  const line = (i: 1 | 2) => log.filter((p) => p[i] != null).map((p) => `${(((p[0] - t0) / (t1 - t0 || 1)) * 200).toFixed(1)},${(48 - (Math.min(100, p[i]!) / 100) * 46).toFixed(1)}`).join(" ");
  const box = document.createElement("figure");
  box.className = "pulse-chart";
  box.innerHTML = `<svg viewBox="0 0 200 50" preserveAspectRatio="none" role="img"><path d="M0 48H200" class="axis"/><polyline class="mem" points="${line(2)}"/><polyline class="disk" points="${line(1)}"/></svg><figcaption><span class="disk">Platte</span><span class="mem">Speicher</span><span class="when"></span></figcaption>`;
  const days = Math.round((t1 - t0) / 86_400_000);
  box.querySelector("svg")!.setAttribute("aria-label", tr("Verlauf von Platte und Speicher"));
  box.querySelector(".when")!.textContent = days < 1 ? "seit heute" : days === 1 ? "1 Tag" : `${days} Tage`;
  return box;
}

/** Kurzfassung für die Details einer Verbindung. */
export function healthFacts(id: string): [string, string][] {
  const e = store[id];
  if (!e) return [];
  const when = new Date(e.at).toLocaleString(locale, { dateStyle: "short", timeStyle: "short" });
  if (!e.h) return [["Zustand", tr(e.error ?? "unbekannt")], ["Geprüft", when]];
  const h = e.h;
  const last = e.error ? tr(e.error) : "";
  const days = h.uptime != null ? Math.floor(h.uptime / 86400) : null;
  return [
    ...(last ? [["Letzte Prüfung", last] as [string, string]] : []),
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

export interface RunRow {
  id: string;
  name: string;
  code: number;
  out: string;
  error?: string;
}

/** Befehl auf mehreren Servern ausführen, höchstens sechs gleichzeitig. `stop`: nach dem ersten Fehler keinen weiteren
 *  Server mehr beginnen (dann auch nur einer nach dem anderen). */
export async function runOn(conns: Connection[], command: string, onRow: (r: RunRow) => void, o: { quiet?: boolean; stop?: boolean } = {}): Promise<RunRow[]> {
  const queue = [...conns];
  const rows: RunRow[] = [];
  let failed = false;
  await Promise.all(
    Array.from({ length: o.stop ? 1 : 6 }, async () => {
      for (let c = queue.shift(); c && !(o.stop && failed); c = queue.shift()) {
        let r: RunRow;
        try {
          const [code, out] = await invoke<[number, string]>("ssh_run", { id: c.id, command, quiet: !!o.quiet });
          r = { id: c.id, name: c.name, code, out };
        } catch (e) {
          r = { id: c.id, name: c.name, code: -1, out: "", error: nice(e) };
        }
        failed ||= !!r.error || r.code !== 0;
        rows.push(r);
        onRow(r);
      }
    }),
  );
  return rows;
}

/** Ergebnisse, gleiche Ausgaben zusammengefasst. */
export function resultNodes(rows: RunRow[], total: number): HTMLElement[] {
  const groups = groupResults(rows.filter((r) => !r.error));
  return [
    ...groups.map((g, i) => {
      const d = document.createElement("details");
      d.className = `multi-group${g[0].code ? " failed" : ""}${i > 0 ? " differs" : ""}`;
      d.open = groups.length > 1 || g.length === rows.length;
      const s = document.createElement("summary");
      s.textContent = `${g.length === total && total > 1 ? "Alle" : g.map((r) => r.name).join(", ")} · ${g[0].code ? `Code ${g[0].code}` : "OK"}${groups.length > 1 && i > 0 ? " · weicht ab" : ""}`;
      s.title = g[0].out.trim().split("\n")[0] || "(keine Ausgabe)";
      d.append(s, Object.assign(document.createElement("pre"), { className: "mono", textContent: g[0].out.trimEnd() || "(keine Ausgabe)" }));
      return d;
    }),
    ...rows.filter((r) => r.error).map((r) => Object.assign(document.createElement("p"), { className: "multi-error", textContent: `${r.name}: ${r.error}` })),
  ];
}

/** CSV für Excel und Co.: Anführungszeichen verdoppeln; Zellen, die wie eine Formel beginnen, als Text (kein Ausführen beim Öffnen). */
export function toCsv(rows: RunRow[]): string {
  const cell = (v: string) => `"${(/^[=+\-@\t\r]/.test(v) ? `'${v}` : v).replace(/"/g, '""')}"`;
  return `\ufeff${[tr("Server;Code;Ausgabe"), ...rows.map((r) => [cell(r.name), r.error ? "" : r.code, cell((r.error ?? r.out).trimEnd())].join(";"))].join("\r\n")}\r\n`;
}
async function exportRows(rows: RunRow[]) {
  const d = new Date();
  const file = await saveDialog({ defaultPath: `sesam-${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}.csv`, filters: [{ name: "CSV", extensions: ["csv"] }] });
  if (file) await api.saveBytes(file, new TextEncoder().encode(toCsv(rows))).catch((e) => tell("Nicht gesichert", String(e)));
}

const LAST = "sesam.multiCommand";

/** Dialog: Befehl auf allen `conns` (mit SSH) ausführen, Ergebnisse nach gleicher Ausgabe gruppiert. Zum Ausrollen zuerst
 *  nur ein Server und/oder Stopp beim ersten Fehler. */
export function openMulti(conns: Connection[], title: string, group = "") {
  const targets = conns.filter((c) => c.sshPort);
  const dlg = document.createElement("dialog");
  dlg.className = "multi";
  dlg.innerHTML = `<form class="sheet" method="dialog">
      <h2></h2>
      <p class="note multi-targets"></p>
      <textarea class="mono multi-cmd" rows="3" spellcheck="false" autocomplete="off" placeholder="z. B. uptime · df -h / · systemctl is-active nginx"></textarea>
      <small class="note">Läuft ohne sudo-Rückfrage und ohne Eingaben; Ausgabe höchstens 256 KB je Server.</small>
      <div class="multi-opts">
        <label><input type="checkbox" name="canary" /> Zuerst nur ein Server</label>
        <label><input type="checkbox" name="stop" /> Beim ersten Fehler anhalten</label>
      </div>
      <div class="multi-results" aria-live="polite"></div>
      <div class="row actions">
        <span></span>
        <button type="button" class="multi-export" hidden>Als CSV sichern …</button>
        <button type="button" class="multi-plan">Planen …</button>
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
  const box = (n: string) => dlg.querySelector<HTMLInputElement>(`[name=${n}]`)!;
  const exp = dlg.querySelector<HTMLButtonElement>(".multi-export")!;
  const plan = dlg.querySelector<HTMLButtonElement>(".multi-plan")!;
  plan.hidden = !features().tasks;
  plan.onclick = () => {
    dlg.close();
    dispatchEvent(new CustomEvent("sesam:plan-task", { detail: { command: cmd.value.trim(), group, conns: group ? "" : targets.map((c) => c.id).join(",") } }));
  };
  box("canary").closest("label")!.hidden = targets.length < 2;
  box("stop").closest("label")!.hidden = targets.length < 2;
  run.disabled = !targets.length;
  cmd.onkeydown = (e) => {
    if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) (e.preventDefault(), run.click());
  };
  let rows: RunRow[] = [];
  let rest: Connection[] = []; // nach dem ersten Server noch offen
  let ran = "";
  exp.onclick = () => void exportRows(rows);
  // Befehl geändert: der erste Server zählt nicht mehr, wieder von vorn.
  cmd.oninput = () => rest.length && cmd.value.trim() !== ran && ((rest = []), (run.textContent = "Ausführen"));
  run.onclick = async () => {
    const command = cmd.value.trim();
    if (!command) return cmd.focus();
    localStorage.setItem(LAST, command);
    ran = command;
    run.disabled = true;
    const more = rest.length > 0;
    const todo = more ? rest : box("canary").checked && targets.length > 1 ? targets.slice(0, 1) : targets;
    rest = more || todo.length === targets.length ? [] : targets.slice(1);
    if (!more) rows = [];
    const paint = (busy: boolean) =>
      out.replaceChildren(
        ...(busy ? [Object.assign(document.createElement("p"), { className: "note", textContent: `Läuft … ${rows.length} von ${more ? targets.length : todo.length} fertig` })] : []),
        ...resultNodes(rows, targets.length),
      );
    paint(true);
    await runOn(todo, command, (r) => (rows.push(r), paint(true)), { stop: box("stop").checked });
    paint(false);
    const skipped = (more ? targets.length : todo.length) - rows.length;
    if (skipped > 0) out.append(Object.assign(document.createElement("p"), { className: "multi-error", textContent: `Angehalten: ${skipped} Server nicht begonnen.` }));
    run.disabled = false;
    exp.hidden = !rows.length;
    run.textContent = rest.length ? `Auf den übrigen ${rest.length} ausführen` : "Erneut ausführen";
  };
  dlg.onclose = () => dlg.remove();
  dlg.showModal();
  cmd.focus();
}

if (import.meta.env.DEV) {
  const g = groupResults([{ code: 0, out: "a\n" }, { code: 0, out: "b" }, { code: 0, out: "a" }, { code: 1, out: "a" }]);
  console.assert(g.length === 3 && g[0].length === 2, "groupResults");
  console.assert(toCsv([{ id: "1", name: 'a"b', code: 0, out: "=1+1\n" }]).includes(`"a""b";0;"'=1+1"`), "toCsv");
}
