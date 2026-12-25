// «Eigenschaften» einer Datei oder eines Ordners (beide Seiten): Ort, Art, Grösse bzw. Inhalt, Zeiten, Rechte,
// Besitzer, Verknüpfungsziel und Prüfsummen (MD5 bis SHA-512) mit Abgleich gegen einen eingefügten Wert.
import type { Props } from "../api";
import { locale } from "../i18n";
import { el, formatSize, permText } from "./format";

export interface PropsSource {
  name: string;
  path: string;
  where: string;
  props: Props;
  /** Ordner: (Dateien, Ordner, Byte). */
  count?: () => Promise<[number, number, number]>;
  hash?: (algo: string) => Promise<string>;
  /** Öffnet den Rechte-Dialog; nur wo Rechte gehen. */
  editPerms?: () => void;
  copy: (text: string) => void;
}

const when = (s: number | null) => (s ? new Date(s * 1000).toLocaleString(locale, { dateStyle: "medium", timeStyle: "medium" }) : "");

export function showProps(src: PropsSource) {
  const p = src.props;
  const dir = p.kind === "Ordner";
  const dlg = document.createElement("dialog");
  dlg.className = "props-dlg";
  dlg.setAttribute("aria-labelledby", "props-title");
  dlg.innerHTML = `<form class="sheet" method="dialog">
      <h2 id="props-title"></h2>
      <dl class="props-list"></dl>
      <div class="props-hash" hidden>
        <h3 class="sec">Prüfsumme</h3>
        <div class="segmented props-algo" role="radiogroup" aria-label="Verfahren">${["md5", "sha1", "sha256", "sha512"].map((a, i) => `<label><input type="radio" name="algo" value="${a}"${i === 2 ? " checked" : ""} />${a === "md5" ? "MD5" : a.replace("sha", "SHA-")}</label>`).join("")}</div>
        <div class="props-hash-row"><code class="props-hash-out mono" translate="no"></code><button type="button" class="props-hash-run">Berechnen</button><button type="button" class="plain props-hash-copy" hidden>Kopieren</button></div>
        <label class="props-expect">Mit erwartetem Wert vergleichen<input class="mono" autocomplete="off" spellcheck="false" placeholder="Prüfsumme hier einfügen" /></label>
        <p class="note props-match" aria-live="polite"></p>
      </div>
      <div class="row actions"><span></span><button type="submit" class="primary">Fertig</button></div>
    </form>`;
  document.body.append(dlg);
  dlg.querySelector("h2")!.textContent = src.name;
  const dl = dlg.querySelector<HTMLElement>(".props-list")!;
  const row = (label: string, value: string | HTMLElement, mono = false) => {
    if (value === "") return;
    const dd = el("dd", mono ? "mono" : "");
    if (typeof value === "string") dd.textContent = value;
    else dd.append(value);
    if (mono) dd.setAttribute("translate", "no");
    dl.append(el("dt", "", label), dd);
    return dd;
  };
  const pathBox = el("span", "props-path");
  const pathText = el("span", "mono", src.path);
  pathText.setAttribute("translate", "no");
  const copyPath = el("button", "plain", "Kopieren") as HTMLButtonElement;
  copyPath.type = "button";
  copyPath.onclick = () => (src.copy(src.path), (copyPath.textContent = "Kopiert"));
  pathBox.append(pathText, copyPath);
  row("Ort", src.where);
  row("Pfad", pathBox);
  row("Art", p.describe && p.kind !== "Ordner" ? `${p.kind} · ${p.describe}` : p.kind);
  if (p.link != null) row("Ziel der Verknüpfung", p.link, true);
  if (dir && src.count) {
    const box = el("span", "props-count");
    const b = el("button", "plain", "Inhalt zählen") as HTMLButtonElement;
    b.type = "button";
    b.onclick = async () => {
      b.disabled = true;
      b.textContent = "Zähle …";
      try {
        const [f, d, bytes] = await src.count!();
        box.textContent = `${formatSize(bytes)} · ${f.toLocaleString(locale)} ${f === 1 ? "Datei" : "Dateien"}, ${d.toLocaleString(locale)} ${d === 1 ? "Ordner" : "Ordner"}`;
      } catch (e) {
        box.textContent = String(e);
      }
    };
    box.append(b);
    row("Inhalt", box);
  } else if (!dir) row("Grösse", `${formatSize(p.size)} (${p.size.toLocaleString(locale)} Byte)`);
  row("Geändert", when(p.modified));
  row("Zuletzt geöffnet", when(p.accessed));
  row("Erstellt", when(p.created));
  if (p.perm != null) {
    const box = el("span", "props-perm");
    box.append(el("span", "mono", `${permText(p.perm, dir)} (${p.perm.toString(8).padStart(3, "0")})`));
    if (src.editPerms) {
      const b = el("button", "plain", "Ändern …") as HTMLButtonElement;
      b.type = "button";
      b.onclick = () => (dlg.close(), src.editPerms!());
      box.append(b);
    }
    row("Rechte", box);
  }
  if (p.owner) row("Besitzer", p.group ? `${p.owner} : ${p.group}` : p.owner, true);
  if (p.links != null && p.links > 1 && !dir) row("Harte Links", String(p.links));
  // Prüfsumme nur für Dateien; rechnet erst beim Öffnen des Abschnitts bzw. beim Wechsel des Verfahrens.
  if (!dir && src.hash && p.link == null) {
    const box = dlg.querySelector<HTMLElement>(".props-hash")!;
    box.hidden = false;
    const out = box.querySelector<HTMLElement>(".props-hash-out")!;
    const copy = box.querySelector<HTMLButtonElement>(".props-hash-copy")!;
    const expect = box.querySelector<HTMLInputElement>(".props-expect input")!;
    const match = box.querySelector<HTMLElement>(".props-match")!;
    let token = 0;
    const compare = () => {
      const want = expect.value.trim().toLowerCase().replace(/^.*?([0-9a-f]{32,128}).*$/, "$1");
      match.className = "note props-match";
      if (!want || !out.dataset.value) return void (match.textContent = "");
      // Länge verrät das Verfahren: passend umschalten, wenn jemand eine andere Prüfsumme einfügt.
      const algo = { 32: "md5", 40: "sha1", 64: "sha256", 128: "sha512" }[want.length];
      const cur = box.querySelector<HTMLInputElement>("input[name=algo]:checked")!.value;
      if (algo && algo !== cur) {
        box.querySelector<HTMLInputElement>(`input[value=${algo}]`)!.checked = true;
        return void run();
      }
      if (want.length !== out.dataset.value.length) return void (match.textContent = "Das ist keine Prüfsumme dieses Verfahrens.");
      const ok = want === out.dataset.value;
      match.textContent = ok ? "✓ Stimmt überein" : "✕ Stimmt nicht überein";
      match.classList.add(ok ? "ok" : "bad");
    };
    const run = async () => {
      const algo = box.querySelector<HTMLInputElement>("input[name=algo]:checked")!.value;
      const t = ++token;
      out.textContent = "Rechne …";
      delete out.dataset.value;
      copy.hidden = true;
      try {
        const h = await src.hash!(algo);
        if (t !== token) return;
        out.textContent = h;
        out.dataset.value = h;
        copy.hidden = false;
      } catch (e) {
        if (t === token) out.textContent = String(e);
      }
      compare();
    };
    // Erst auf Wunsch rechnen (grosse Dateien auf dem Server brauchen Zeit), danach bei jedem Wechsel.
    const go = box.querySelector<HTMLButtonElement>(".props-hash-run")!;
    let started = false;
    const start = () => ((started = true), (go.hidden = true), void run());
    go.onclick = start;
    for (const r of box.querySelectorAll<HTMLInputElement>("input[name=algo]")) r.onchange = () => started && void run();
    copy.onclick = () => (src.copy(out.dataset.value ?? ""), (copy.textContent = "Kopiert"));
    expect.oninput = () => (started ? compare() : expect.value.trim() && start());
  }
  dlg.onclose = () => dlg.remove();
  dlg.showModal();
}
