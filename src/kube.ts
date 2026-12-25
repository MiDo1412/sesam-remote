/** Kubernetes: Pods, Deployments und Dienste eines Clusters, über das kubectl auf dem Server (oder dieses Computers).
 *  Shell, Protokoll, Beschreibung und Port-Weiterleitung laufen als Befehl in einem neuen Tab, sichtbar und mit Strg+C zu beenden. */
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import type { Connection } from "./api";
import { ICON } from "./icons";
import { tr } from "./i18n";
import { enhanceSelect, openMenu } from "./menu";
import { openForward, webUrl } from "./ports";
import { sheet } from "./shellsettings";
import { ask, askText } from "./ui";

interface Cluster {
  tool: number;
  contexts: string[];
  context: string;
  namespaces: string[];
  namespace: string;
}
interface Item {
  kind: "pod" | "deployment" | "statefulset" | "daemonset" | "service";
  ns: string;
  name: string;
  state: string;
  ready: [number, number];
  restarts: number;
  created: string;
  parts: string[];
  node: string;
}
/** Wie `TOOLS` in kube.rs. */
const TOOLS = ["kubectl", "k3s kubectl", "microk8s kubectl", "sudo kubectl", "sudo k3s kubectl", "sudo microk8s kubectl"];
const KEY = "sesam.kube";

/** Befehl für einen neuen Tab. Namen prüft Sesam noch einmal: sie landen in einer Shell (sh, PowerShell oder cmd). */
export function kubeCommand(tool: number, context: string, i: Pick<Item, "ns" | "name" | "kind">, what: "shell" | "logs" | "describe" | "forward", o: { container?: string; port?: string; local?: number } = {}): string {
  const word = (s: string) => {
    if (!/^[A-Za-z0-9][A-Za-z0-9._:/@-]*$/.test(s)) throw new Error(`Ungültiger Name «${s}»`);
    return s;
  };
  const pre = `${TOOLS[tool]}${context ? ` --context=${word(context)}` : ""} -n ${word(i.ns)}`;
  const target = `${i.kind}/${word(i.name)}`;
  const c = o.container ? ` -c ${word(o.container)}` : "";
  if (what === "shell") return `${pre} exec -it ${target}${c} -- sh -c "command -v bash >/dev/null && exec bash || exec sh"\r`;
  if (what === "logs") return `${pre} logs -f --tail=200 ${target}${i.kind === "pod" ? c || " --all-containers" : " --all-containers"}\r`;
  if (what === "describe") return `${pre} describe ${target}\r`;
  return `${pre} port-forward ${target} ${o.local}:${word(o.port ?? "")}\r`;
}

const age = (iso: string) => {
  const m = Math.max(0, (Date.now() - Date.parse(iso)) / 60_000);
  if (!Number.isFinite(m)) return "";
  return m < 60 ? tr("{} Min.").replace("{}", String(Math.round(m))) : m < 2880 ? tr("{} Std.").replace("{}", String(Math.round(m / 60))) : tr("{} Tage").replace("{}", String(Math.round(m / 1440)));
};
const good = (i: Item) => (i.kind === "pod" ? (i.state === "Running" && i.ready[0] >= i.ready[1]) || i.state === "Succeeded" : i.kind === "service" || i.state === "Bereit");
const waiting = (i: Item) => i.state === "Angehalten" || ["Pending", "ContainerCreating", "PodInitializing", "Terminating"].includes(i.state);

export async function openKube(sid: string, c: Connection, openTab: (command: string) => void, status: (text: string) => void) {
  const { dlg, form } = sheet(
    `<h2>Kubernetes</h2>
    <div class="kube-bar span">
      <select name="context" aria-label="${tr("Cluster")}" hidden></select>
      <select name="ns" aria-label="Namespace"></select>
      <div class="segmented" role="radiogroup" aria-label="${tr("Ansicht")}">
        <label><input type="radio" name="kind" value="pods" checked />Pods</label>
        <label><input type="radio" name="kind" value="work" />${tr("Anwendungen")}</label>
        <label><input type="radio" name="kind" value="services" />${tr("Dienste")}</label>
      </div>
      <input type="search" name="q" placeholder="${tr("Suchen")}" aria-label="${tr("Suchen")}" />
    </div>
    <div class="certs kube-list span" aria-live="polite">${tr("Suche den Cluster …")}</div>
    <p class="error span" role="alert"></p>
    <div class="row actions span"><span></span><button value="close" class="primary">${tr("Fertig")}</button></div>`,
    860,
  );
  dlg.classList.add("kube");
  const f = form.elements as unknown as { context: HTMLSelectElement; ns: HTMLSelectElement; q: HTMLInputElement };
  const box = dlg.querySelector<HTMLElement>(".kube-list")!;
  const err = dlg.querySelector<HTMLElement>(".error")!;
  const kind = () => form.querySelector<HTMLInputElement>("[name=kind]:checked")!.value;
  let cl: Cluster;
  let items: Item[] = [];
  let seq = 0;
  let menus: { sync(): void }[] = [];
  const saved = (): Record<string, { context?: string; ns?: string }> => {
    try {
      return JSON.parse(localStorage.getItem(KEY) ?? "{}") ?? {};
    } catch {
      return {};
    }
  };
  const remember = () => localStorage.setItem(KEY, JSON.stringify({ ...saved(), [c.id]: { context: cl.context, ns: f.ns.value } }));

  const connect = async (context: string) => {
    err.textContent = "";
    box.textContent = tr("Suche den Cluster …");
    try {
      cl = await invoke<Cluster>("kube_open", { sid, context });
    } catch (e) {
      box.textContent = String(e);
      return false;
    }
    f.context.replaceChildren(...cl.contexts.map((x) => new Option(x, x)));
    f.context.value = cl.context;
    const list = cl.namespaces.length ? cl.namespaces : [cl.namespace];
    f.ns.replaceChildren(...(cl.namespaces.length ? [new Option(tr("Alle Namespaces"), "*")] : []), ...list.map((x) => new Option(x, x)));
    const last = saved()[c.id];
    f.ns.value = last?.context === cl.context && [...f.ns.options].some((x) => x.value === last.ns) ? last.ns! : list.includes(cl.namespace) ? cl.namespace : list[0];
    if (!menus.length) menus = [...(cl.contexts.length > 1 ? [enhanceSelect(f.context)] : []), enhanceSelect(f.ns)];
    menus.forEach((m) => m.sync());
    return true;
  };
  const load = async (quiet = false) => {
    const my = ++seq;
    if (!quiet) box.textContent = tr("Lädt …");
    try {
      const l = await invoke<Item[]>("kube_list", { sid, tool: cl.tool, context: cl.context, ns: f.ns.value, kind: kind() });
      if (my !== seq) return;
      items = l;
      err.textContent = "";
      draw();
    } catch (e) {
      if (my !== seq) return;
      if (!quiet) box.textContent = "";
      err.textContent = String(e);
    }
  };
  const run = (cmd: string) => (dlg.close(), openTab(cmd));
  const act = async (i: Item, action: string, replicas = 0) => {
    err.textContent = "";
    try {
      await invoke("kube_act", { sid, tool: cl.tool, context: cl.context, ns: i.ns, kind: i.kind, name: i.name, action, replicas });
    } catch (e) {
      err.textContent = String(e);
    }
    void load(true);
  };
  const container = async (i: Item, at: HTMLElement) =>
    i.parts.length < 2 ? (i.parts[0] ?? "") : await openMenu(at, i.parts.map((p, n) => ({ value: p, label: p, icon: ICON.container, section: n ? undefined : tr("Container") })));
  const shellIn = async (i: Item, at: HTMLElement) => {
    const p = await container(i, at);
    if (p !== null) run(kubeCommand(cl.tool, cl.context, i, "shell", { container: p }));
  };
  const forward = async (i: Item, at: HTMLElement) => {
    const port =
      i.kind === "service" && i.parts.length
        ? i.parts.length === 1
          ? i.parts[0]
          : await openMenu(at, i.parts.map((p, n) => ({ value: p, label: p, section: n ? undefined : tr("Port") })))
        : (await askText(tr("Port öffnen"), tr("Port der Anwendung im Pod:"), tr("Öffnen"), "80"))?.trim();
    if (!port) return;
    if (!/^\d{1,5}$/.test(port) || Number(port) < 1 || Number(port) > 65535) return void (err.textContent = tr("Kein gültiger Port."));
    const there = 30000 + Math.floor(Math.random() * 10000);
    run(kubeCommand(cl.tool, cl.context, i, "forward", { port, local: there }));
    // Auf dem Server hört kubectl nur auf 127.0.0.1: über SSH hierher holen.
    try {
      const here = sid ? await openForward(sid, "127.0.0.1", there) : there;
      status(tr("{} ist hier offen: {}").replace("{}", `${i.name}:${port}`).replace("{}", `localhost:${here}`));
      const url = webUrl(Number(port), here);
      if (url) setTimeout(() => void openUrl(url), 2500);
    } catch (e) {
      status(String(e));
    }
  };
  const more = async (i: Item, at: HTMLElement) => {
    const work = i.kind !== "pod" && i.kind !== "service";
    const v = await openMenu(at, [
      { value: "describe", label: "Beschreiben", icon: ICON.info, section: `${i.ns} / ${i.name}` },
      ...(i.kind === "daemonset" ? [] : [{ value: "forward", label: "Port öffnen …", icon: ICON.tunnel }]),
      ...(work ? [{ value: "restart", label: "Neu starten", icon: ICON.refresh, separator: true }] : []),
      ...(work && i.kind !== "daemonset" ? [{ value: "scale", label: "Skalieren …", icon: ICON.sliders }] : []),
      ...(i.kind === "pod" ? [{ value: "delete", label: "Pod löschen …", icon: ICON.trash, separator: true }] : []),
    ]);
    if (v === "describe") run(kubeCommand(cl.tool, cl.context, i, "describe"));
    else if (v === "forward") void forward(i, at);
    else if (v === "restart" && (await ask(`${i.name} ${tr("neu starten")}?`, tr("Kubernetes ersetzt die Pods nacheinander."), tr("Neu starten")))) void act(i, "restart");
    else if (v === "delete" && (await ask(tr("Pod löschen?"), `${i.ns} / ${i.name}\n\n${tr("Gehört er zu einer Anwendung, startet Kubernetes einen neuen.")}`, tr("Löschen")))) void act(i, "delete");
    else if (v === "scale") {
      const n = (await askText(tr("Skalieren"), tr("Wie viele Pods soll {} haben?").replace("{}", i.name), tr("Skalieren"), String(i.ready[1])))?.trim();
      if (n && /^\d{1,3}$/.test(n)) void act(i, "scale", Number(n));
      else if (n) err.textContent = tr("Bitte eine Zahl von 0 bis 999.");
    }
  };
  const tool = (icon: string, label: string, on: (b: HTMLElement) => void) => {
    const b = Object.assign(document.createElement("button"), { type: "button", className: "tool", innerHTML: icon, title: tr(label) });
    b.setAttribute("aria-label", tr(label));
    b.onclick = () => on(b);
    return b;
  };
  const draw = () => {
    if (box.querySelector("[aria-expanded=true]")) return; // offenes Menü nicht unter der Maus wegziehen
    const q = f.q.value.trim().toLowerCase();
    const all = f.ns.value === "*";
    const list = items.filter((i) => !q || `${i.ns}/${i.name} ${i.state}`.toLowerCase().includes(q));
    // Probleme zuerst.
    list.sort((a, b) => Number(good(a)) - Number(good(b)) || a.ns.localeCompare(b.ns) || a.name.localeCompare(b.name));
    const top = box.scrollTop;
    box.replaceChildren(
      ...list.map((i) => {
        const row = Object.assign(document.createElement("div"), { className: `cert-row kube-row ${good(i) ? "ok" : waiting(i) ? "wait" : "bad"}` });
        const left = document.createElement("div");
        const name = Object.assign(document.createElement("div"), { className: "cert-host", textContent: i.name });
        name.setAttribute("translate", "no");
        const facts = [
          all ? i.ns : "",
          tr(i.state),
          i.ready[1] ? `${i.ready[0]}/${i.ready[1]}` : "",
          i.kind === "pod" || i.kind === "service" ? "" : { deployment: "Deployment", statefulset: "StatefulSet", daemonset: "DaemonSet" }[i.kind],
          i.kind === "service" ? i.parts.join(", ") : "",
          i.restarts ? tr(i.restarts === 1 ? "1 Neustart" : "{} Neustarts").replace("{}", String(i.restarts)) : "",
          age(i.created),
          i.node,
        ];
        left.append(name, Object.assign(document.createElement("small"), { className: "note", textContent: facts.filter(Boolean).join(" · ") }));
        const acts = Object.assign(document.createElement("div"), { className: "row-actions" });
        if (i.kind === "pod" && i.state === "Running") acts.append(tool(ICON.shell, "Shell im Pod", (b) => void shellIn(i, b)));
        if (i.kind !== "service") acts.append(tool(ICON.viewList, "Protokoll verfolgen", () => run(kubeCommand(cl.tool, cl.context, i, "logs"))));
        else acts.append(tool(ICON.tunnel, "Port öffnen …", (b) => void forward(i, b)));
        acts.append(tool(ICON.more, "Weitere Aktionen", (b) => void more(i, b)));
        row.append(left, acts);
        return row;
      }),
    );
    box.scrollTop = top;
    if (!list.length) box.textContent = tr("Nichts gefunden.");
  };
  f.context.onchange = async () => (await connect(f.context.value)) && (remember(), void load());
  f.ns.onchange = () => (remember(), void load());
  f.q.oninput = draw;
  f.q.onkeydown = (e) => void (e.key === "Enter" && e.preventDefault());
  for (const r of form.querySelectorAll<HTMLInputElement>("[name=kind]")) r.onchange = () => void load();
  dlg.showModal();
  if (!(await connect(saved()[c.id]?.context ?? "")) && !(saved()[c.id]?.context && (await connect("")))) return;
  await load();
  const timer = setInterval(() => (dlg.isConnected && !document.hidden ? void load(true) : !dlg.isConnected && clearInterval(timer)), 5000);
  dlg.addEventListener("close", () => clearInterval(timer));
}

if (import.meta.env?.DEV)
  console.assert(
    kubeCommand(0, "kind", { ns: "shop", name: "api-1", kind: "pod" }, "logs", {}) === "kubectl --context=kind -n shop logs -f --tail=200 pod/api-1 --all-containers\r" &&
      kubeCommand(1, "", { ns: "a", name: "web", kind: "service" }, "forward", { port: "80", local: 30001 }) === "k3s kubectl -n a port-forward service/web 30001:80\r",
    "kubeCommand",
  );
