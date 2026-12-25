/** Server-Puls (Zustand von selbst prüfen und melden) und geplante Aufgaben. Läuft im Hauptfenster, solange Sesam offen ist. */
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import { getCurrentWindow, UserAttentionType } from "@tauri-apps/api/window";
import { api, type Connection } from "./api";
import { features } from "./features";
import { checkHealth, pruneHealth, resultNodes, runOn, type Entry, type RunRow } from "./fleet";
import { ICON } from "./icons";
import { locale, tr } from "./i18n";
import { enhanceSelect } from "./menu";
import { isFixed } from "./policy";
import { fresh, isDue, nextRun, taskKey, type Task } from "./schedule";
import { sheet } from "./shellsettings";
import { ask } from "./ui";

/** Mitteilung des Systems; ohne Erlaubnis blinkt nur das Symbol in Dock bzw. Taskleiste. */
export async function notify(title: string, body: string) {
  try {
    if (await isPermissionGranted()) return sendNotification({ title, body });
  } catch {}
  if (!document.hasFocus()) void getCurrentWindow().requestUserAttention(UserAttentionType.Informational).catch(() => {});
}
/** Beim Einschalten fragen, nicht erst mitten in der Nacht. */
export const askNotify = async () => {
  try {
    if (!(await isPermissionGranted())) await requestPermission();
  } catch {}
};

// ---------- Aufgaben ----------

const TASKS = "sesam.tasks";
const RUNS = "sesam.taskRuns";
interface Runs {
  /** Letzter Lauf oder erstes Mal gesehen. */
  last: number;
  runs: { at: number; rows: RunRow[] }[];
}

export function tasks(): Task[] {
  try {
    const v = JSON.parse(localStorage.getItem(TASKS) ?? "[]");
    return Array.isArray(v) ? v.filter((t) => t && typeof t.name === "string" && typeof t.command === "string") : [];
  } catch {
    return [];
  }
}
function saveTasks(list: Task[]) {
  localStorage.setItem(TASKS, JSON.stringify(list));
}
function allRuns(): Record<string, Runs> {
  try {
    return JSON.parse(localStorage.getItem(RUNS) ?? "{}") ?? {};
  } catch {
    return {};
  }
}
function putRuns(key: string, f: (r: Runs) => void) {
  const all = allRuns();
  const r = all[key] ?? { last: Date.now(), runs: [] };
  f(r);
  all[key] = r;
  // Aufgaben, die es nicht mehr gibt, mitnehmen
  const known = new Set(tasks().map(taskKey));
  for (const k of Object.keys(all)) if (!known.has(k)) delete all[k];
  try {
    localStorage.setItem(RUNS, JSON.stringify(all));
  } catch {
    for (const x of Object.values(all)) x.runs = x.runs.slice(0, 1);
    try {
      localStorage.setItem(RUNS, JSON.stringify(all));
    } catch {}
  }
}

const targetsOf = (t: Task, items: Connection[]) => {
  const ids = new Set((t.conns ?? "").split(",").map((x) => x.trim()).filter(Boolean));
  return items.filter((c) => c.sshPort && (ids.size ? ids.has(c.id) : !t.group || c.group === t.group));
};
const bad = (r: RunRow) => !!r.error || r.code !== 0;
const finger = (rows: RunRow[]) => JSON.stringify([...rows].sort((a, b) => a.id.localeCompare(b.id)).map((r) => [r.id, r.code, r.out.trim(), !!r.error]));

const running = new Set<string>();
export async function runTask(t: Task, items: Connection[], quiet: boolean): Promise<void> {
  const key = taskKey(t);
  if (running.has(key)) return;
  running.add(key);
  putRuns(key, (r) => (r.last = Date.now()));
  dispatchEvent(new CustomEvent("sesam:tasks"));
  try {
    const at = Date.now();
    const rows = await runOn(targetsOf(t, items), t.command.replace(/\r/g, ""), () => {}, { quiet });
    for (const r of rows) r.out = r.out.slice(-4000);
    const before = allRuns()[key]?.runs[0];
    putRuns(key, (r) => (r.runs = [{ at, rows }, ...r.runs].slice(0, 10)));
    const failed = rows.filter(bad);
    const mode = t.notify ?? "error";
    if (quiet && (mode === "always" || (mode !== "never" && failed.length) || (mode === "change" && before && finger(before.rows) !== finger(rows))))
      void notify(tr("Aufgabe «{}»").replace("{}", t.name), !rows.length ? tr("Kein Server passt zur Auswahl.") : failed.length ? tr("Fehler auf {}").replace("{}", failed.map((r) => r.name).join(", ")) : mode === "always" ? tr("Auf {} Servern erledigt.").replace("{}", String(rows.length)) : tr("Das Ergebnis hat sich geändert."));
  } finally {
    running.delete(key);
    dispatchEvent(new CustomEvent("sesam:tasks"));
  }
}

// ---------- Takt ----------

/** Meldungen einer Prüfrunde: neue Hinweise; Ausfall erst nach zwei Fehlversuchen, Rückkehr einmal. */
export function pulseNews(c: { name: string }, before: Entry | undefined, now: Entry): string | null {
  if (now.error) return now.fails === 2 && before?.h ? `${c.name}: ${tr("antwortet nicht mehr")}` : null;
  if (before?.error && (before.fails ?? 0) >= 2 && before.h) return `${c.name}: ${tr("ist wieder da")}`;
  const news = fresh(before?.h?.attention ?? [], now.h?.attention ?? []);
  return news.length ? `${c.name}: ${news.map(tr).join(" · ")}` : null;
}

let pulseBusy = false;
async function pulse(items: Connection[], render: () => void) {
  if (pulseBusy) return;
  pulseBusy = true;
  try {
    const list = items.filter((c) => c.sshPort);
    const news: string[] = [];
    let ok = 0;
    await checkHealth(list, (c, before, now) => {
      if (!now.error) ok++;
      const n = pulseNews(c, before, now);
      if (n) news.push(n);
    }, true);
    render();
    // Antwortet gar keiner, fehlt wohl das eigene Netz (Zug, Ruhezustand): nichts melden.
    if (features().pulseNotify && news.length && ok) void notify(news.length === 1 ? "Sesam" : tr("{} Server brauchen Aufmerksamkeit").replace("{}", String(news.length)), news.slice(0, 6).join("\n"));
  } finally {
    pulseBusy = false;
  }
}

export function initWatch(items: () => Connection[], render: () => void) {
  const PULSE = "sesam.pulseAt";
  const tick = () => {
    const list = items();
    if (!list.length) return;
    const f = features();
    const now = Date.now();
    const at = Number(localStorage.getItem(PULSE)) || 0;
    if (f.pulseMinutes > 0 && now - at >= f.pulseMinutes * 60_000) {
      localStorage.setItem(PULSE, String(now));
      pruneHealth(new Set(list.map((c) => c.id)));
      void pulse(list, render);
    }
    if (!f.tasks) return;
    const runs = allRuns();
    for (const t of tasks()) {
      const r = runs[taskKey(t)];
      if (!r) putRuns(taskKey(t), () => {}); // ab jetzt zählen, nicht sofort loslaufen
      else if (isDue(t, r.last, now)) void runTask(t, list, true);
    }
  };
  setInterval(tick, 30_000);
  setTimeout(tick, 8000);
  addEventListener("sesam:plan-task", (e) => editTask(null, (e as CustomEvent<Partial<Task>>).detail));
}

// ---------- Oberfläche ----------

const REPEAT: [string, string][] = [["daily", "Täglich"], ["weekdays", "Montag bis Freitag"], ["weekly", "Wöchentlich"], ["minutes", "Alle … Minuten"]];
const DAYS = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];
const NOTIFY: [string, string][] = [["error", "Bei Fehlern"], ["change", "Bei Fehlern und Änderungen"], ["always", "Immer"], ["never", "Nie"]];

function when(t: Task): string {
  const time = t.time || "08:00";
  if (t.repeat === "minutes") return tr("Alle {} Minuten").replace("{}", String(Math.max(5, Number(t.minutes) || 60)));
  if (t.repeat === "weekly") return `${tr(DAYS[(Number(t.day) || 1) - 1] ?? DAYS[0])}, ${time}`;
  return `${tr(t.repeat === "weekdays" ? "Montag bis Freitag" : "Täglich")}, ${time}`;
}
const stamp = (n: number) => new Date(n).toLocaleString(locale, { dateStyle: "short", timeStyle: "short" });

export function editTask(i: number | null, preset: Partial<Task> = {}, done: () => void = () => void openTasks()) {
  const list = tasks();
  const t: Task = i === null ? { name: "", command: "", ...preset } : list[i];
  const { dlg, form } = sheet(`
    <h2>${tr(i === null ? "Neue Aufgabe" : "Aufgabe")}</h2>
    <label class="span">${tr("Name")}<input name="name" required maxlength="80" placeholder="${tr("z. B. Updates zählen")}" /></label>
    <label class="span">${tr("Befehle")}<textarea name="command" required rows="4" class="mono" spellcheck="false" placeholder="df -h /"></textarea>
      <small class="note">${tr("Läuft ohne Rückfragen; für sudo muss der Server es ohne Passwort erlauben.")}</small></label>
    <label class="span">${tr("Server")}<select name="target"></select></label>
    <label>${tr("Wann")}<select name="repeat"></select></label>
    <label data-for="time">${tr("Uhrzeit")}<input name="time" type="time" required /></label>
    <label data-for="minutes">${tr("Minuten")}<input name="minutes" type="number" min="5" max="10080" required /></label>
    <label data-for="day" class="span">${tr("Wochentag")}<select name="day"></select></label>
    <label class="span">${tr("Melden")}<select name="notify"></select></label>
    <label class="option span"><span><b>${tr("Verpasste Termine nachholen")}</b><small>${tr("Einmal, sobald Sesam wieder läuft. Aufgaben laufen nur, solange Sesam offen ist.")}</small></span><input type="checkbox" name="catchUp" /></label>
    <div class="row actions span">${i === null ? "<span></span>" : `<button type="button" class="danger" data-del>${tr("Löschen")}</button>`}<button type="button" data-cancel>${tr("Abbrechen")}</button><button type="submit" class="primary">${tr("Sichern")}</button></div>`);
  const f = form.elements as unknown as Record<string, HTMLInputElement & HTMLSelectElement>;
  f.repeat.replaceChildren(...REPEAT.map(([v, l]) => new Option(tr(l), v)));
  f.day.replaceChildren(...DAYS.map((d, n) => new Option(tr(d), String(n + 1))));
  f.notify.replaceChildren(...NOTIFY.map(([v, l]) => new Option(tr(l), v)));
  f.name.value = t.name;
  f.command.value = t.command;
  f.repeat.value = t.repeat ?? "daily";
  f.time.value = /^\d\d:\d\d$/.test(t.time ?? "") ? t.time! : "08:00";
  f.minutes.value = t.minutes ?? "60";
  f.day.value = t.day ?? "1";
  f.notify.value = t.notify ?? "error";
  f.catchUp.checked = t.catchUp === "true";
  const show = () => {
    const r = f.repeat.value;
    for (const l of form.querySelectorAll<HTMLElement>("[data-for]")) {
      const on = l.dataset.for === "minutes" ? r === "minutes" : l.dataset.for === "day" ? r === "weekly" : r !== "minutes";
      l.hidden = !on;
      for (const x of l.querySelectorAll<HTMLInputElement>("input, select")) x.disabled = !on;
    }
  };
  f.repeat.addEventListener("change", show);
  show();
  const back = () => (dlg.close(), done());
  dlg.querySelector<HTMLButtonElement>("[data-cancel]")!.onclick = back;
  const del = dlg.querySelector<HTMLButtonElement>("[data-del]");
  if (del && i !== null)
    del.onclick = async () => {
      if (!(await ask(tr("Aufgabe löschen?"), t.name, tr("Löschen")))) return;
      saveTasks(list.filter((_, j) => j !== i));
      back();
    };
  form.onsubmit = (e: SubmitEvent) => {
    e.preventDefault();
    const g = f.target.value;
    const next: Task = { id: t.id ?? crypto.randomUUID(), name: f.name.value.trim(), command: f.command.value.replace(/\r/g, "").trim(), repeat: f.repeat.value as Task["repeat"], notify: f.notify.value as Task["notify"] };
    if (g.startsWith("g:")) next.group = g.slice(2);
    else if (g.startsWith("c:")) next.conns = g.slice(2);
    if (next.repeat === "minutes") next.minutes = f.minutes.value;
    else next.time = f.time.value;
    if (next.repeat === "weekly") next.day = f.day.value;
    if (f.catchUp.checked) next.catchUp = "true";
    if (t.off) next.off = t.off;
    const all = [...list];
    if (i === null) all.push(next);
    else all[i] = next;
    saveTasks(all);
    // Geänderter Zeitplan zählt ab jetzt, sonst liefe ein früherer Termin von heute sofort.
    putRuns(taskKey(next), (r) => (r.last = Date.now()));
    void askNotify();
    back();
  };
  void Promise.all([api.list(), api.groupsList()]).then(([conns, groups]) => {
    const ssh = conns.filter((c) => c.sshPort);
    const several = t.conns?.includes(",") ? [new Option(tr("{} ausgewählte Server").replace("{}", String(t.conns.split(",").length)), `c:${t.conns}`)] : [];
    f.target.replaceChildren(new Option(tr("Alle Server mit SSH"), ""), ...several, ...groups.map((g) => new Option(`${tr("Gruppe")}: ${g.name}`, `g:${g.name}`)), ...ssh.map((c) => new Option(c.name, `c:${c.id}`)));
    f.target.value = t.conns ? `c:${t.conns}` : t.group ? `g:${t.group}` : "";
    if (f.target.selectedIndex < 0) f.target.selectedIndex = 0;
    for (const n of ["target", "repeat", "day", "notify"]) enhanceSelect(f[n]);
  });
  dlg.showModal();
}

/** Liste der Aufgaben: Zeitplan, letzter und nächster Lauf, Ergebnis, sofort ausführen. */
export async function openTasks() {
  const conns = await api.list();
  const fixed = isFixed("tasks.list");
  const { dlg } = sheet(`
    <h2>${tr("Geplante Aufgaben")}</h2>
    <div class="certs tasks span"></div>
    <div class="row actions span"><button type="button" data-new>${tr("Neue Aufgabe …")}</button><button value="close" class="primary">${tr("Fertig")}</button></div>`, 720);
  const box = dlg.querySelector<HTMLElement>(".tasks")!;
  const add = dlg.querySelector<HTMLButtonElement>("[data-new]")!;
  add.disabled = fixed;
  add.onclick = () => (dlg.close(), editTask(null));
  const tool = (icon: string, label: string, on: () => void, disabled = false) => {
    const b = Object.assign(document.createElement("button"), { type: "button", className: "tool", innerHTML: icon, title: tr(label), disabled });
    b.setAttribute("aria-label", tr(label));
    b.onclick = on;
    return b;
  };
  const open = new Set<string>();
  const draw = () => {
    const list = tasks();
    const runs = allRuns();
    box.replaceChildren();
    if (!list.length) box.textContent = tr("Noch keine. Eine Aufgabe führt Befehle zu festen Zeiten auf deinen Servern aus und meldet das Ergebnis.");
    list.forEach((t, i) => {
      const key = taskKey(t);
      const r = runs[key];
      const last = r?.runs[0];
      const n = targetsOf(t, conns).length;
      const row = Object.assign(document.createElement("div"), { className: "cert-row" });
      const left = document.createElement("div");
      const state = running.has(key) ? tr("Läuft …") : last ? `${last.rows.some(bad) ? tr("Fehler") : "OK"} · ${stamp(last.at)}` : tr("Noch nie gelaufen");
      const name = Object.assign(document.createElement("div"), { className: "cert-host", textContent: t.name });
      name.setAttribute("translate", "no");
      left.append(
        name,
        Object.assign(document.createElement("small"), { className: `note${last?.rows.some(bad) ? " bad" : ""}`, textContent: `${when(t)} · ${tr(n === 1 ? "1 Server" : "{} Server").replace("{}", String(n))} · ${state}` }),
        ...(t.off === "true" || !features().tasks ? [] : [Object.assign(document.createElement("small"), { className: "note", textContent: tr("Nächster Lauf: {}").replace("{}", stamp(nextRun(t, r?.last ?? Date.now(), Date.now()))) })]),
      );
      const sw = Object.assign(document.createElement("input"), { type: "checkbox", className: "switch", checked: t.off !== "true", disabled: fixed });
      sw.setAttribute("aria-label", tr("Aufgabe einschalten"));
      sw.onchange = () => {
        const all = tasks();
        if (sw.checked) delete all[i].off;
        else all[i].off = "true";
        saveTasks(all);
        if (sw.checked) putRuns(key, (x) => (x.last = Date.now()));
        draw();
      };
      const acts = Object.assign(document.createElement("div"), { className: "row-actions" });
      acts.append(
        tool(ICON.viewList, "Letztes Ergebnis", () => (open.has(key) ? open.delete(key) : open.add(key), draw()), !last),
        tool(ICON.play, "Jetzt ausführen", () => void runTask(t, conns, false), running.has(key) || !n),
        tool(ICON.rename, "Bearbeiten …", () => (dlg.close(), editTask(i)), fixed),
        sw,
      );
      row.append(left, acts);
      box.append(row);
      if (open.has(key) && last) {
        const res = Object.assign(document.createElement("div"), { className: "multi-results task-result" });
        res.append(...resultNodes(last.rows, last.rows.length));
        box.append(res);
      }
    });
  };
  addEventListener("sesam:tasks", draw);
  dlg.addEventListener("close", () => removeEventListener("sesam:tasks", draw));
  draw();
  dlg.showModal();
}

if (import.meta.env?.DEV) {
  const h = { attention: ["Neustart nötig"] } as Entry["h"];
  console.assert(pulseNews({ name: "a" }, { at: 0, h, fails: 1, error: "x" }, { at: 1, h, error: "x", fails: 2 })?.startsWith("a: ") === true && pulseNews({ name: "a" }, { at: 0, h }, { at: 1, h }) === null, "pulseNews");
}
