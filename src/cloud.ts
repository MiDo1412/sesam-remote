/** Cloud-Inventar: Quellen (Hetzner, Proxmox, AWS, Azure, OpenStack) verwalten und abgleichen; gelesen wird in src-tauri/src/cloud.rs. */
import { invoke } from "@tauri-apps/api/core";
import { api, CERT_CHANGED, CERT_UNKNOWN } from "./api";
import { features } from "./features";
import { ICON } from "./icons";
import { locale, tr } from "./i18n";
import { enhanceSelect } from "./menu";
import { isFixed } from "./policy";
import { sheet } from "./shellsettings";
import { ask } from "./ui";

/** Alles Text, damit die IT die Liste vorgeben kann; das Geheimnis liegt im Tresor. */
export interface Source {
  id: string;
  kind: string;
  name: string;
  url?: string;
  account?: string;
  tenant?: string;
  region?: string;
  fingerprint?: string;
  group?: string;
  user?: string;
  credentialId?: string;
  address?: string;
  remove?: string;
}
interface Report {
  found: number;
  added: number;
  updated: number;
  removed: number;
  gone: string[];
  noAddress: string[];
  hidden: number;
}
interface State {
  at: number;
  report?: Report;
  error?: string;
}

const SOURCES = "sesam.cloudSources";
const STATE = "sesam.cloudState";
/** Felder je Anbieter: [Feld, Beschriftung, Platzhalter, Pflicht]. */
const KINDS: Record<string, { label: string; secret: string; help: string; fields: [keyof Source, string, string, boolean][] }> = {
  hetzner: { label: "Hetzner Cloud", secret: "API-Token", help: "Hetzner-Konsole › Projekt › Sicherheit › API-Tokens, Berechtigung «Lesen».", fields: [] },
  proxmox: {
    label: "Proxmox VE", secret: "Geheimnis des Tokens",
    help: "Rechenzentrum › Berechtigungen › API-Tokens; Rolle PVEAuditor auf «/vms». Adressen liest Sesam über den QEMU-Gast-Agent (bis Proxmox VE 8 braucht das Token dafür auch VM.Monitor).",
    fields: [["url", "Adresse", "https://pve.example.com:8006", true], ["account", "Token-ID", "sesam@pve!inventar", true]],
  },
  aws: {
    label: "Amazon EC2", secret: "Secret Access Key",
    help: "Eigener IAM-Benutzer nur mit ec2:DescribeInstances und ec2:DescribeRegions.",
    fields: [["account", "Access Key ID", "AKIA…", true], ["region", "Regionen", "leer = alle, sonst eu-central-1,eu-central-2", false]],
  },
  azure: {
    label: "Microsoft Azure", secret: "Client-Geheimnis",
    help: "Entra ID › App-Registrierungen: neue App mit Client-Geheimnis, im Abonnement die Rolle «Leser» zuweisen.",
    fields: [["tenant", "Mandant (ID oder Domäne)", "firma.onmicrosoft.com", true], ["account", "Anwendungs-ID (Client)", "00000000-0000-…", true]],
  },
  openstack: {
    label: "OpenStack (Infomaniak, OVHcloud …)", secret: "Geheimnis",
    help: "Horizon › Identität › Anwendungs-Zugangsdaten, Rolle «reader». Infomaniak: https://api.pub1.infomaniak.cloud/identity.",
    fields: [["url", "Adresse von Keystone", "https://api.pub1.infomaniak.cloud/identity", true], ["account", "ID der Zugangsdaten", "", true], ["region", "Region", "leer = erste", false]],
  },
};

const read = <T>(key: string, fallback: T): T => {
  try {
    return (JSON.parse(localStorage.getItem(key) ?? "null") as T) ?? fallback;
  } catch {
    return fallback;
  }
};
export const sources = (): Source[] => {
  const v = read<Source[]>(SOURCES, []);
  return Array.isArray(v) ? v.filter((s) => s && typeof s.id === "string" && s.kind in KINDS) : [];
};
const states = () => read<Record<string, State>>(STATE, {});
const saveSources = (list: Source[]) => localStorage.setItem(SOURCES, JSON.stringify(list));
function putState(id: string, s: State) {
  const known = new Set(sources().map((x) => x.id));
  localStorage.setItem(STATE, JSON.stringify(Object.fromEntries(Object.entries({ ...states(), [id]: s }).filter(([k]) => k === id || known.has(k)))));
  dispatchEvent(new CustomEvent("sesam:cloud"));
}

const running = new Set<string>();
/** Eine Quelle abgleichen; `secret` nur beim Einrichten (Rust sichert es nach dem ersten Erfolg). */
async function sync(s: Source, secret?: string): Promise<Report> {
  running.add(s.id);
  dispatchEvent(new CustomEvent("sesam:cloud"));
  try {
    const report = await invoke<Report>("cloud_sync", { source: s, secret: secret ?? null });
    running.delete(s.id);
    putState(s.id, { at: Date.now(), report });
    if (report.added || report.updated || report.removed) dispatchEvent(new CustomEvent("sesam:library-changed"));
    return report;
  } catch (e) {
    running.delete(s.id);
    if (secret === undefined) putState(s.id, { at: Date.now(), error: String(e), report: states()[s.id]?.report });
    throw e;
  }
}

/** Von selbst abgleichen: beim Start und dann im eingestellten Takt, nur im Hauptfenster. */
export function initCloud() {
  const tick = async () => {
    const f = features();
    if (!f.cloud || !f.cloudMinutes) return;
    const due = sources().filter((s) => !running.has(s.id) && Date.now() - (states()[s.id]?.at ?? 0) >= f.cloudMinutes * 60_000);
    if (!due.length) return;
    const ready = new Set(await invoke<string[]>("cloud_has_secret", { ids: due.map((s) => s.id) }).catch(() => []));
    for (const s of due) if (ready.has(s.id)) void sync(s).catch(() => {});
  };
  setInterval(() => void tick(), 60_000);
  setTimeout(() => void tick(), 6000);
}

const n = (one: string, many: string, x: number) => tr(x === 1 ? one : many).replace("{}", String(x));
function summary(r: Report) {
  return [
    n("1 Maschine", "{} Maschinen", r.found),
    r.added ? n("1 neu", "{} neu", r.added) : "",
    r.removed ? n("1 entfernt", "{} entfernt", r.removed) : "",
    r.noAddress.length ? n("1 ohne Adresse", "{} ohne Adresse", r.noAddress.length) : "",
    r.gone.length ? n("1 gibt es nicht mehr", "{} gibt es nicht mehr", r.gone.length) : "",
    r.hidden ? n("1 ausgeblendet", "{} ausgeblendet", r.hidden) : "",
  ].filter(Boolean).join(" · ");
}
const stamp = (at: number) => new Date(at).toLocaleString(locale, { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });

/** Quelle anlegen oder ändern: gesichert wird erst, wenn der Anbieter geantwortet hat. */
async function editSource(old: Source | null) {
  const fixed = isFixed("cloud.sources");
  const s: Source = old ?? { id: crypto.randomUUID().slice(0, 8), kind: "hetzner", name: "" };
  const [creds, groups, has] = await Promise.all([api.credsList().catch(() => []), api.groupsList(), invoke<string[]>("cloud_has_secret", { ids: [s.id] }).catch(() => [] as string[])]);
  const { dlg, form } = sheet(`
    <h2>${tr(old ? "Cloud-Quelle" : "Neue Cloud-Quelle")}</h2>
    <label class="span">${tr("Anbieter")}<select name="kind">${Object.entries(KINDS).map(([k, v]) => `<option value="${k}">${tr(v.label)}</option>`).join("")}</select></label>
    <p class="note span" data-help></p>
    <label class="span"><span data-secret></span><input name="secret" type="password" autocomplete="off" spellcheck="false" /></label>
    <label>${tr("Name")}<input name="name" maxlength="60" /></label>
    <label>${tr("Gruppe")}<input name="group" maxlength="60" list="cloud-groups" placeholder="${tr("wie der Name")}" /></label>
    <datalist id="cloud-groups"></datalist>
    <label>${tr("Benutzername")}<input name="user" autocomplete="off" spellcheck="false" placeholder="root" /></label>
    <label>${tr("Zugangsdaten")}<select name="credentialId"></select></label>
    <label class="option span"><span><b>${tr("Interne Adresse benutzen")}</b><small>${tr("Wenn du die Maschinen über VPN oder im selben Netz erreichst.")}</small></span><input type="checkbox" name="address" /></label>
    <label class="option span"><span><b>${tr("Verschwundene Maschinen entfernen")}</b><small>${tr("Sonst bleiben sie in der Bibliothek und sind hier aufgeführt.")}</small></span><input type="checkbox" name="remove" /></label>
    <p class="error span" role="alert"></p>
    <div class="row actions span"><span></span><button type="button" data-cancel>${tr("Abbrechen")}</button><button type="submit" class="primary">${tr("Prüfen und sichern")}</button></div>`);
  const f = form.elements as unknown as Record<string, HTMLInputElement & HTMLSelectElement>;
  const err = form.querySelector<HTMLElement>(".error")!;
  form.querySelector("#cloud-groups")!.replaceChildren(...groups.map((g) => new Option(g.name, g.name)));
  f.credentialId.replaceChildren(new Option(tr("Beim Verbinden fragen"), ""), ...creds.map(([c]) => new Option(c.name, c.id)));
  f.kind.value = s.kind;
  f.name.value = s.name;
  f.group.value = s.group ?? "";
  f.user.value = s.user ?? "";
  f.credentialId.value = s.credentialId ?? "";
  if (f.credentialId.selectedIndex < 0) f.credentialId.selectedIndex = 0;
  f.address.checked = s.address === "private";
  f.remove.checked = s.remove === "true";
  f.secret.placeholder = has.length ? tr("gespeichert, leer lassen = behalten") : "";
  const draw = () => {
    const k = KINDS[f.kind.value];
    form.querySelector("[data-help]")!.textContent = tr(k.help);
    form.querySelector("[data-secret]")!.textContent = tr(k.secret);
    f.name.placeholder = tr(k.label).replace(/ \(.*/, "");
    f.secret.required = !has.length;
    form.querySelectorAll(".x-field").forEach((e) => e.remove());
    form.querySelector("[data-help]")!.after(...k.fields.map(([key, label, ph, must]) => {
      const l = Object.assign(document.createElement("label"), { className: "span x-field" });
      const i = Object.assign(document.createElement("input"), { name: `x-${key}`, className: "mono", placeholder: tr(ph), required: must, spellcheck: false, autocomplete: "off", value: (f.kind.value === s.kind && s[key]) || "" });
      l.append(tr(label), i);
      return l;
    }));
  };
  f.kind.addEventListener("change", draw);
  f.kind.disabled = !!old; // ein anderer Anbieter ist eine andere Quelle
  draw();
  if (fixed) for (const e of form.querySelectorAll<HTMLInputElement>("input, select")) e.disabled = e.name !== "secret";
  for (const x of ["kind", "credentialId"]) enhanceSelect(f[x]);
  const back = () => (dlg.close(), void openCloud());
  form.querySelector<HTMLButtonElement>("[data-cancel]")!.onclick = back;
  const go = form.querySelector<HTMLButtonElement>("[type=submit]")!;
  form.onsubmit = async (ev) => {
    ev.preventDefault();
    const next: Source = fixed ? { ...s } : { id: s.id, kind: f.kind.value, name: f.name.value.trim() || f.name.placeholder };
    if (!fixed) {
      for (const [key] of KINDS[next.kind].fields) next[key] = f[`x-${key}`].value.replace(/\s/g, "");
      if (f.group.value.trim()) next.group = f.group.value.trim();
      if (f.user.value.trim()) next.user = f.user.value.trim();
      if (f.credentialId.value) next.credentialId = f.credentialId.value;
      if (f.address.checked) next.address = "private";
      if (f.remove.checked) next.remove = "true";
      if (s.fingerprint && s.url === next.url) next.fingerprint = s.fingerprint;
    }
    go.disabled = true;
    err.textContent = "";
    try {
      for (;;) {
        try {
          await sync(next, f.secret.value.trim() || undefined);
          break;
        } catch (e) {
          const fp = [CERT_UNKNOWN, CERT_CHANGED].map((p) => String(e).startsWith(p) && String(e).slice(p.length)).find(Boolean);
          if (!fp || fixed) throw e;
          const changed = String(e).startsWith(CERT_CHANGED);
          if (!(await ask(tr(changed ? "Zertifikat hat sich geändert" : "Zertifikat bestätigen"), `${next.url}\nSHA-256 ${fp}\n\n${tr("Dieses Gerät kennt den Aussteller nicht (bei Proxmox üblich). Den Fingerabdruck mit dem auf dem Server vergleichen: Knoten › Zertifikate.")}`, tr("Vertrauen")))) throw tr("Zertifikat nicht bestätigt");
          next.fingerprint = fp;
        }
      }
      if (!fixed) saveSources(old ? sources().map((x) => (x.id === s.id ? next : x)) : [...sources(), next]);
      back();
    } catch (e) {
      err.textContent = tr(String(e).replace(/^CERT_\w+:.*/, "Zertifikat nicht bestätigt"));
      go.disabled = false;
    }
  };
  dlg.showModal();
}

export async function openCloud() {
  const fixed = isFixed("cloud.sources");
  const { dlg } = sheet(`
    <h2>${tr("Cloud-Inventar")}</h2>
    <div class="certs cloud span"></div>
    <div class="row actions span"><button type="button" data-new>${tr("Neue Quelle …")}</button><button value="close" class="primary">${tr("Fertig")}</button></div>`, 720);
  const box = dlg.querySelector<HTMLElement>(".cloud")!;
  const add = dlg.querySelector<HTMLButtonElement>("[data-new]")!;
  add.disabled = fixed;
  add.onclick = () => (dlg.close(), void editSource(null));
  const ready = new Set(await invoke<string[]>("cloud_has_secret", { ids: sources().map((s) => s.id) }).catch(() => []));
  const tool = (icon: string, label: string, on: () => void, disabled = false) => {
    const b = Object.assign(document.createElement("button"), { type: "button", className: "tool", innerHTML: icon, title: tr(label), disabled });
    b.setAttribute("aria-label", tr(label));
    b.onclick = on;
    return b;
  };
  const draw = () => {
    const list = sources();
    const st = states();
    box.replaceChildren();
    if (!list.length) box.textContent = tr("Noch keine Quelle. Sesam holt die Maschinen deines Anbieters als Verbindungen und hält Name und Adresse aktuell. Es liest nur.");
    for (const s of list) {
      const x = st[s.id];
      const row = Object.assign(document.createElement("div"), { className: "cert-row" });
      const left = document.createElement("div");
      const name = Object.assign(document.createElement("div"), { className: "cert-host", textContent: s.name });
      name.setAttribute("translate", "no");
      const small = (text: string, cls = "note", title = "") => Object.assign(document.createElement("small"), { className: cls, textContent: text, title });
      left.append(name, small(running.has(s.id) ? tr("Wird abgeglichen …") : !ready.has(s.id) ? tr("Token fehlt") : x?.report ? `${summary(x.report)} · ${stamp(x.at)}` : tr("Noch nicht abgeglichen"), ready.has(s.id) ? "note" : "note bad"));
      if (x?.error && !running.has(s.id)) left.append(small(tr(x.error.replace(/^CERT_\w+:.*/, "Zertifikat nicht bestätigt")), "note bad"));
      if (x?.report?.noAddress.length) left.append(small(`${tr("Ohne Adresse:")} ${x.report.noAddress.slice(0, 8).join(", ")}${x.report.noAddress.length > 8 ? " …" : ""}`));
      if (x?.report?.gone.length) left.append(small(`${tr("Nicht mehr vorhanden:")} ${x.report.gone.slice(0, 8).join(", ")}${x.report.gone.length > 8 ? " …" : ""}`));
      if (x?.report?.hidden) {
        const b = Object.assign(document.createElement("button"), { type: "button", className: "link", textContent: tr("Ausgeblendete wieder aufnehmen") });
        b.onclick = async () => (await invoke("cloud_unhide", { id: s.id }), void sync(s).catch(() => {}));
        left.append(b);
      }
      const acts = Object.assign(document.createElement("div"), { className: "row-actions" });
      acts.append(
        tool(ICON.refresh, "Jetzt abgleichen", () => void sync(s).catch(() => {}), running.has(s.id) || !ready.has(s.id)),
        tool(ICON.rename, "Bearbeiten …", () => (dlg.close(), void editSource(s))),
        tool(ICON.trash, "Entfernen …", () => void remove(s), fixed),
      );
      row.append(left, acts);
      box.append(row);
    }
  };
  const remove = async (s: Source) => {
    const mine = (await api.list()).filter((c) => c.cloud?.startsWith(`${s.id}/`)).length;
    if (!(await ask(tr("Quelle entfernen?"), `${s.name}. ${tr("Das gespeicherte Token wird gelöscht.")}`, tr("Entfernen")))) return;
    const all = mine > 0 && (await ask(tr("Auch die Verbindungen entfernen?"), n("Eine Verbindung stammt aus dieser Quelle.", "{} Verbindungen stammen aus dieser Quelle.", mine), tr("Entfernen"), tr("Behalten")));
    await invoke("cloud_forget", { id: s.id, connections: all }).catch(() => {});
    saveSources(sources().filter((x) => x.id !== s.id));
    dispatchEvent(new CustomEvent("sesam:library-changed"));
    draw();
  };
  addEventListener("sesam:cloud", draw);
  dlg.addEventListener("close", () => removeEventListener("sesam:cloud", draw));
  draw();
  dlg.showModal();
}
