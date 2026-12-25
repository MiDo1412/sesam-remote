/** «Ports und Tunnel»: lauschende Dienste des Servers finden und per Schalter auf diesem Gerät öffnen, dazu eigene Tunnel. */
import { invoke } from "@tauri-apps/api/core";
import { api, type Connection } from "./api";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ICON } from "./icons";
import { tr } from "./i18n";
import { enhanceSelect } from "./menu";
import { sheet } from "./shellsettings";

interface Port {
  port: number;
  host: string;
  process: string;
  local: boolean;
}

/** Bekannte Dienste, wenn der Server das Programm nicht nennt; `web`: im Browser zu öffnen. */
const KNOWN: Record<number, string> = {
  22: "SSH", 25: "Mail (SMTP)", 53: "DNS", 80: "Web", 139: "Windows-Freigaben", 143: "Mail (IMAP)", 389: "LDAP", 443: "Web", 445: "Windows-Freigaben", 465: "Mail (SMTP)", 587: "Mail (SMTP)",
  631: "Drucken (CUPS)", 636: "LDAP", 993: "Mail (IMAP)", 1433: "SQL Server", 1521: "Oracle", 1883: "MQTT", 2049: "NFS", 2375: "Docker", 3000: "Web", 3306: "MySQL/MariaDB", 3389: "RDP", 5000: "Web", 5432: "PostgreSQL",
  5672: "RabbitMQ", 5900: "VNC", 5985: "WinRM", 6379: "Redis", 6443: "Kubernetes", 8000: "Web", 8006: "Proxmox", 8080: "Web", 8086: "InfluxDB", 8123: "Home Assistant", 8443: "Web", 9000: "Web", 9090: "Cockpit/Prometheus", 9200: "Elasticsearch",
  9443: "Web", 10250: "Kubernetes", 11211: "Memcached", 11434: "Ollama", 15672: "RabbitMQ", 25565: "Minecraft", 27017: "MongoDB", 32400: "Plex",
};
const NOT_WEB = new Set([22, 25, 53, 139, 143, 389, 445, 465, 587, 636, 993, 1433, 1521, 1883, 2049, 3306, 3389, 5432, 5672, 5900, 6379, 11211, 25565, 27017]);
const HTTPS = new Set([443, 6443, 8006, 8443, 9443, 10250]);
export const webUrl = (port: number, local: number) => (NOT_WEB.has(port) ? null : `${HTTPS.has(port) ? "https" : "http"}://127.0.0.1:${local}/`);

export interface Rule {
  kind: "L" | "R" | "D";
  listen: number;
  host: string;
  port: number;
}
/** Schreibweise wie forward.rs: `L8080 db:5432`, `R9000 localhost:3000`, `D1080`. */
export function parseRule(line: string): Rule | null {
  const m = /^([LRD])\s*(\d+)(?:\s+\[?(.+?)\]?:(\d+))?$/i.exec(line.trim());
  if (!m || (m[1].toUpperCase() !== "D" && !m[4])) return null;
  return { kind: m[1].toUpperCase() as Rule["kind"], listen: Number(m[2]), host: m[3] ?? "", port: Number(m[4] ?? 0) };
}
export const ruleLine = (r: Rule) => `${r.kind}${r.listen}${r.kind === "D" ? "" : ` ${r.host.includes(":") ? `[${r.host}]` : r.host}:${r.port}`}`;
const same = (a: string, b: string) => {
  const [x, y] = [parseRule(a), parseRule(b)];
  return !!x && !!y && ruleLine(x) === ruleLine(y);
};
const loop = (h: string) => ["localhost", "127.0.0.1", "::1"].includes(h);

export const activeForwards = (sid: string) => invoke<string[]>("shell_forwards", { sid });
/** Tunnel zu `host:port` des Servers öffnen; gibt den lokalen Port zurück. */
export const openForward = (sid: string, host: string, port: number) => invoke<number>("shell_forward_open", { sid, host, port });

export async function openPorts(sid: string, c: Connection, changed: () => void) {
  const { dlg } = sheet(
    `<h2>${tr("Ports und Tunnel")}</h2>
    <p class="note span ports-lead"></p>
    <h3 class="sec span">${tr("Dienste auf dem Server")}</h3>
    <div class="certs ports-found span"><p class="note">${tr("Suche Ports …")}</p></div>
    <h3 class="sec span">${tr("Weitere Tunnel")}</h3>
    <div class="certs ports-own span"></div>
    <p class="error span" role="alert"></p>
    <div class="row actions span"><button type="button" data-new>${tr("Neuer Tunnel …")}</button><button value="close" class="primary">${tr("Fertig")}</button></div>`,
    720,
  );
  dlg.classList.add("ports");
  dlg.querySelector(".ports-lead")!.textContent = tr("Ein Schalter öffnet den Dienst auf diesem Gerät, verschlüsselt über SSH, solange die Shell offen ist.");
  const err = dlg.querySelector<HTMLElement>(".error")!;
  const found = dlg.querySelector<HTMLElement>(".ports-found")!;
  const own = dlg.querySelector<HTMLElement>(".ports-own")!;
  let list: Port[] | null = null;
  let failed = "";
  let active: string[] = [];
  let saved = (await api.list()).find((x) => x.id === c.id)?.forwards ?? null; // null: schnelle Verbindung, nichts zu speichern

  const attempt = async (f: () => Promise<unknown>) => {
    err.textContent = "";
    try {
      await f();
    } catch (e) {
      err.textContent = String(e);
    }
    await refresh();
  };
  const refresh = async () => {
    active = await activeForwards(sid).catch(() => []);
    changed();
    draw();
  };
  const save = (next: string[]) =>
    attempt(async () => {
      await invoke("conn_set_forwards", { id: c.id, forwards: next });
      saved = next;
      dispatchEvent(new CustomEvent("sesam:library-changed"));
    });
  const tool = (icon: string, label: string, on: () => void) => {
    const b = Object.assign(document.createElement("button"), { type: "button", className: "tool", innerHTML: icon, title: tr(label) });
    b.setAttribute("aria-label", tr(label));
    b.onclick = on;
    return b;
  };
  const row = (name: string, detail: string, rule: string | null, o: { on: () => void; off: () => void; url?: string | null; copy?: string; remove?: () => void }) => {
    const r = Object.assign(document.createElement("div"), { className: "cert-row" });
    const left = document.createElement("div");
    const n = Object.assign(document.createElement("div"), { className: "cert-host", textContent: name });
    n.setAttribute("translate", "no");
    const d = Object.assign(document.createElement("small"), { className: "note", textContent: detail });
    left.append(n, d);
    const acts = Object.assign(document.createElement("div"), { className: "row-actions" });
    const isOn = !!rule && active.some((a) => same(a, rule));
    if (isOn && o.url) acts.append(tool(ICON.globe, "Im Browser öffnen", () => void openUrl(o.url!)));
    if (isOn && o.copy) acts.append(tool(ICON.copy, "Adresse kopieren", () => void api.clipWrite(o.copy!)));
    if (rule && saved && (isOn || saved.some((s) => same(s, rule)))) {
      const keep = saved.some((s) => same(s, rule));
      const b = tool(ICON.pin, keep ? "Nicht mehr beim Verbinden öffnen" : "Bei jedem Verbinden öffnen", () => void save(keep ? saved!.filter((s) => !same(s, rule)) : [...saved!, rule]));
      b.classList.toggle("on", keep);
      b.setAttribute("aria-pressed", String(keep));
      acts.append(b);
    }
    if (o.remove) acts.append(tool(ICON.trash, "Entfernen", o.remove));
    const sw = Object.assign(document.createElement("input"), { type: "checkbox", className: "switch", checked: isOn });
    sw.setAttribute("aria-label", tr("Tunnel zu {}").replace("{}", name));
    sw.onchange = () => (sw.checked ? o.on() : o.off());
    acts.append(sw);
    r.append(left, acts);
    return r;
  };
  const draw = () => {
    const rules = [...active, ...(saved ?? []).filter((s) => !active.some((a) => same(a, s)))].map((line) => ({ line, r: parseRule(line)! })).filter((x) => x.r);
    const shown = new Set<string>();
    if (list) {
      found.replaceChildren(
        ...list.map((p) => {
          const hit = rules.find(({ r }) => r.kind === "L" && r.port === p.port && (r.host === p.host || (loop(r.host) && loop(p.host))));
          if (hit) shown.add(hit.line);
          const local = hit?.r.listen;
          const what = [p.process, KNOWN[p.port]].filter(Boolean).join(" · ");
          const on = !!hit && active.includes(hit.line);
          return row(`${p.port}${what ? ` · ${what}` : ""}`, on ? tr("Offen auf localhost:{}").replace("{}", String(local)) : p.local ? tr("Nur auf dem Server erreichbar") : p.host === "127.0.0.1" ? tr("Lauscht im ganzen Netz") : tr("Lauscht auf {}").replace("{}", p.host), hit?.line ?? null, {
            on: () => void attempt(() => (hit ? invoke("shell_forward_set", { sid, rule: hit.line, on: true }) : openForward(sid, p.host, p.port))),
            off: () => void attempt(() => invoke("shell_forward_set", { sid, rule: hit!.line, on: false })),
            url: local ? webUrl(p.port, local) : null,
            copy: `localhost:${local}`,
          });
        }),
      );
      if (!list.length) found.textContent = tr("Keine lauschenden Ports gefunden.");
    } else if (failed) found.textContent = failed;
    const rest = rules.filter((x) => !shown.has(x.line));
    own.replaceChildren(
      ...rest.map(({ line, r }) =>
        row(r.kind === "D" ? "SOCKS5-Proxy" : `${r.host}:${r.port}`, r.kind === "R" ? tr("Vom Server aus: Port {} dort führt hierher").replace("{}", String(r.listen)) : `localhost:${r.listen}`, line, {
          on: () => void attempt(() => invoke("shell_forward_set", { sid, rule: line, on: true })),
          off: () => void attempt(() => invoke("shell_forward_set", { sid, rule: line, on: false })),
          url: r.kind === "L" ? webUrl(r.port, r.listen) : null,
          copy: r.kind === "R" ? undefined : `localhost:${r.listen}`,
        }),
      ),
    );
    if (!rest.length) own.textContent = tr("Keine. Zum Beispiel zu einer Datenbank im Netz des Servers, ein SOCKS5-Proxy oder ein Port vom Server hierher.");
  };
  dlg.querySelector<HTMLButtonElement>("[data-new]")!.onclick = () =>
    newTunnel((rule, keep) =>
      attempt(async () => {
        await invoke("shell_forward_set", { sid, rule, on: true });
        if (keep && saved) {
          await invoke("conn_set_forwards", { id: c.id, forwards: [...saved, rule] });
          saved = [...saved, rule];
          dispatchEvent(new CustomEvent("sesam:library-changed"));
        }
      }), !!saved);
  dlg.showModal();
  void refresh();
  try {
    list = await invoke<Port[]>("shell_ports", { sid, id: c.id });
  } catch (e) {
    failed = String(e);
  }
  draw();
}

function newTunnel(done: (rule: string, keep: boolean) => void, canKeep: boolean) {
  const { dlg, form } = sheet(`
    <h2>${tr("Neuer Tunnel")}</h2>
    <label class="span">${tr("Richtung")}<select name="kind"><option value="L">${tr("Dienst im Netz des Servers hier öffnen")}</option><option value="R">${tr("Dienst von hier auf dem Server öffnen")}</option><option value="D">${tr("SOCKS5-Proxy: alles über den Server")}</option></select></label>
    <label data-target>${tr("Ziel-Adresse")}<input name="host" class="mono" spellcheck="false" autocomplete="off" placeholder="db.intern" pattern="[^\\s]+" required /></label>
    <label data-target>${tr("Ziel-Port")}<input name="port" type="number" min="1" max="65535" class="mono" placeholder="5432" required /></label>
    <label class="span"><span data-listen></span><input name="listen" type="number" min="1" max="65535" class="mono" required /></label>
    <label class="option span" ${canKeep ? "" : "hidden"}><span><b>${tr("Bei jedem Verbinden öffnen")}</b></span><input type="checkbox" name="keep" /></label>
    <div class="row actions span"><span></span><button type="button" data-cancel>${tr("Abbrechen")}</button><button type="submit" class="primary">${tr("Öffnen")}</button></div>`);
  const f = form.elements as unknown as Record<string, HTMLInputElement & HTMLSelectElement>;
  let touched = false;
  const show = () => {
    const k = f.kind.value;
    for (const l of form.querySelectorAll<HTMLElement>("[data-target]")) l.hidden = k === "D";
    f.host.disabled = f.port.disabled = k === "D";
    form.querySelector("[data-listen]")!.textContent = k === "R" ? tr("Port auf dem Server") : tr("Port auf diesem Gerät");
    f.host.placeholder = k === "R" ? "localhost" : "db.intern";
    if (!touched) f.listen.value = k === "D" ? "1080" : f.port.value && Number(f.port.value) < 1024 ? String(8000 + Number(f.port.value)) : f.port.value;
  };
  f.listen.oninput = () => void (touched = true);
  f.port.oninput = show;
  f.kind.addEventListener("change", show);
  show();
  enhanceSelect(f.kind);
  dlg.querySelector<HTMLButtonElement>("[data-cancel]")!.onclick = () => dlg.close();
  form.onsubmit = (e: SubmitEvent) => {
    e.preventDefault();
    done(ruleLine({ kind: f.kind.value as Rule["kind"], listen: Number(f.listen.value), host: f.host.value.trim().replace(/^\[|\]$/g, ""), port: Number(f.port.value) }), f.keep.checked);
    dlg.close();
  };
  dlg.showModal();
}
