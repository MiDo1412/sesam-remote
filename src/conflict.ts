/** Rückfrage, wenn es im Ziel schon ein Element mit demselben Namen gibt: beide Fassungen nebeneinander, Knöpfe, die
 *  sagen, was passiert, und die Wahl für dieses oder alle weiteren Elemente. Sesam überschreibt nie still; was ersetzt
 *  wird, kommt in den Papierkorb (Server) bzw. wird gesichert (FTP) und lässt sich mit «Rückgängig» zurückholen. */
import type { Entry } from "./api";
import { tr, locale } from "./i18n";

export type Choice = "replace" | "skip" | "keep" | "newer" | "merge";
export interface Decision {
  choice: Choice | null; // null = abgebrochen
  all: boolean;
}
export interface ConflictOpts {
  /** Ordner zusammenführen anbieten (Übertragen ja, Kopieren/Verschieben auf derselben Seite nein). */
  merge?: boolean;
  /** Name, unter dem «Beide behalten» die neue Fassung ablegt. */
  keepName?: string;
  /** Was mit der ersetzten Fassung passiert (eine kurze Zeile), leer = nichts sagen. */
  safety?: string;
  /** Verb für den Vorgang: «kopieren», «verschieben», «hochladen» … */
  verb?: string;
}

const size = (n: number) => {
  if (n < 1024) return `${n} B`;
  const u = ["KB", "MB", "GB", "TB"];
  let i = -1;
  do (n /= 1024), i++;
  while (n >= 1024 && i < u.length - 1);
  return `${n.toFixed(n < 10 ? 1 : 0)} ${u[i]}`;
};
const when = (s: number | null) => (s ? new Date(s * 1000).toLocaleString(locale, { dateStyle: "medium", timeStyle: "short" }) : "unbekannt");

/** «bericht.pdf» → «bericht (2).pdf» wie sftp::numbered. */
export const numbered = (name: string, n: number, dir: boolean) => {
  const i = name.lastIndexOf(".");
  return !dir && i > 0 ? `${name.slice(0, i)} (${n})${name.slice(i)}` : `${name} (${n})`;
};

/** `src`/`dst`: neue Fassung und die im Ziel; `from`/`to`: Orte (z. B. «Dieser Computer», Servername); `dir`: Zielordner;
 *  `rest`: weitere Konflikte nach diesem. */
export function askConflict(src: Entry, dst: Entry, from: string, to: string, dir: string, rest: number, opts: ConflictOpts = { merge: true }): Promise<Decision> {
  const folder = src.dir && dst.dir;
  const merge = folder && opts.merge !== false;
  const keepName = opts.keepName ?? numbered(src.name, 2, src.dir);
  const dlg = document.createElement("dialog");
  dlg.className = "conflict";
  dlg.setAttribute("aria-labelledby", "conflict-title");
  const newer = (src.modified ?? 0) > (dst.modified ?? 0) ? "src" : (src.modified ?? 0) < (dst.modified ?? 0) ? "dst" : "";
  const side = (cls: string, label: string, e: Entry, isNew: boolean) => `
    <div class="conflict-side ${cls}${isNew ? " newer" : ""}">
      <div class="conflict-label">${label}${isNew ? ' <span class="conflict-badge">neuer</span>' : ""}</div>
      <div class="conflict-where"></div>
      <div class="conflict-meta">${e.dir ? "Ordner" : size(e.size)} · ${when(e.modified)}</div>
    </div>`;
  dlg.innerHTML = `<form class="sheet" method="dialog">
      <h2 id="conflict-title"></h2>
      <p class="note conflict-text"></p>
      <div class="conflict-sides">${side("old", "Schon im Ziel", dst, newer === "dst")}${side("new", "Neu", src, newer === "src")}</div>
      <div class="conflict-choices" role="group" aria-label="Was tun?">
        <button type="submit" value="${merge ? "merge" : "replace"}" class="primary conflict-choice"><b></b><small></small></button>
        <button type="submit" value="keep" class="conflict-choice"><b>Beide behalten</b><small></small></button>
        ${folder ? "" : '<button type="submit" value="newer" class="conflict-choice conflict-newer"><b>Nur ersetzen, wenn neuer</b><small></small></button>'}
        <button type="submit" value="skip" class="conflict-choice"><b>Nicht <span class="verb"></span></b><small>Das Vorhandene bleibt unverändert.</small></button>
      </div>
      <label class="conflict-all check"${rest ? "" : " hidden"}><input type="checkbox" /> <span></span></label>
      <div class="row actions"><span></span><button type="submit" value="">Alles abbrechen</button></div>
    </form>`;
  const q = <T extends HTMLElement>(s: string) => dlg.querySelector<T>(s)!;
  q("h2").textContent = folder ? `Ordner «${src.name}» gibt es schon` : `«${src.name}» gibt es schon`;
  q(".conflict-text").textContent = `${tr(to)}: ${dir || "/"}`;
  q(".conflict-text").title = dir;
  q(".old .conflict-where").textContent = to;
  q(".new .conflict-where").textContent = from;
  const main = q(".conflict-choice.primary");
  main.querySelector("b")!.textContent = merge ? "Zusammenführen" : "Ersetzen";
  main.querySelector("small")!.textContent = merge ? "Inhalt kommt in den vorhandenen Ordner; bei gleichen Dateien fragt Sesam einzeln." : opts.safety ?? "Die bisherige Fassung wird überschrieben.";
  q(".conflict-choice[value=keep] small").textContent = `Die neue Fassung heisst dann «${keepName}».`;
  const nv = dlg.querySelector(".conflict-newer small");
  if (nv) nv.textContent = newer === "src" ? "Hier: ja, die neue Fassung ist neuer." : newer === "dst" ? "Hier: nein, die vorhandene ist neuer – sie bleibt." : "Hier: nein, beide gleich alt – die vorhandene bleibt.";
  for (const v of dlg.querySelectorAll(".verb")) v.textContent = opts.verb ?? "übertragen";
  q(".conflict-all span").textContent = `Für die ${rest === 1 ? "nächste gleiche Frage" : `übrigen ${rest} Konflikte`} genauso`;
  document.body.append(dlg);
  dlg.showModal();
  main.focus();
  return new Promise((resolve) =>
    dlg.addEventListener(
      "close",
      () => {
        const all = dlg.querySelector<HTMLInputElement>(".conflict-all input")!.checked;
        dlg.remove();
        resolve({ choice: (dlg.returnValue || null) as Choice | null, all });
      },
      { once: true },
    ),
  );
}
