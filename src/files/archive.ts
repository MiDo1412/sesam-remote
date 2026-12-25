// Dialoge rund um Archive: «Komprimieren …» (Name, Format, Stufe, Passwort) und «Inhalt ansehen».
import type { ArchiveItem } from "../api";
import { enhanceSelect } from "../menu";
import { isFixed } from "../policy";
import { el, formatSize } from "./format";
import { FORMATS, filesSettings, saveFilesSettings, type ArchiveFormat, type ArchiveLevel } from "./prefs";

const HINT: Record<ArchiveFormat, string> = {
  zip: "Öffnet sich überall, auch per Doppelklick in Windows und macOS.",
  "tar.gz": "Standard unter Linux, behält Rechte und Verknüpfungen.",
  "tar.xz": "Kleiner als TAR.GZ, braucht länger.",
  "tar.bz2": "Älteres Format, kleiner als TAR.GZ.",
  "tar.zst": "Schnell und klein (Zstandard), braucht zstd zum Entpacken.",
  tar: "Ohne Kompression, nur zusammengefasst.",
  "7z": "Meist am kleinsten, braucht 7-Zip zum Öffnen.",
};

export interface ArchiveChoice {
  name: string;
  format: ArchiveFormat;
  level: ArchiveLevel;
  password: string;
}

/** `local`: auf diesem Gerät (Passwort für ZIP möglich); `onlyRust`: iPad/iPhone ohne tar des Systems. */
export async function askArchive(what: string, base: string, local: boolean, onlyRust: boolean): Promise<ArchiveChoice | null> {
  const pref = filesSettings();
  const formats = FORMATS.filter((f) => !onlyRust || f.rust);
  const dlg = document.createElement("dialog");
  dlg.className = "archive-dlg";
  dlg.setAttribute("aria-labelledby", "archive-title");
  dlg.innerHTML = `<form class="sheet" method="dialog">
      <h2 id="archive-title">Komprimieren</h2>
      <p class="note archive-what span"></p>
      <label class="span">Name<span class="archive-name"><input name="name" autocomplete="off" spellcheck="false" required /><span class="archive-ext mono"></span></span></label>
      <label>Format<select name="format">${formats.map((f) => `<option value="${f.value}">${f.label}</option>`).join("")}</select></label>
      <label>Komprimierung<select name="level"><option value="fast">Schnell</option><option value="normal">Normal</option><option value="best">Klein</option></select></label>
      <p class="note archive-hint span"></p>
      <label class="span archive-pw">Passwort (freiwillig)<input name="password" type="password" autocomplete="new-password" placeholder="ohne Passwort" /></label>
      <p class="note span archive-pw-note">Verschlüsselt mit AES-256. Öffnen z. B. mit 7-Zip, Keka, WinRAR oder Sesam; das Archivprogramm von Windows und macOS kann es nicht.</p>
      <div class="row actions"><span></span><button type="button" class="archive-cancel">Abbrechen</button><button type="submit" class="primary">Erstellen</button></div>
    </form>`;
  document.body.append(dlg);
  dlg.querySelector(".archive-what")!.textContent = what;
  const f = dlg.querySelector("form")!;
  const name = f.elements.namedItem("name") as HTMLInputElement;
  const format = f.elements.namedItem("format") as HTMLSelectElement;
  const level = f.elements.namedItem("level") as HTMLSelectElement;
  const pw = f.elements.namedItem("password") as HTMLInputElement;
  const ext = dlg.querySelector<HTMLElement>(".archive-ext")!;
  const hint = dlg.querySelector<HTMLElement>(".archive-hint")!;
  name.value = base;
  format.value = formats.some((x) => x.value === pref.archiveFormat) ? pref.archiveFormat : "zip";
  level.value = pref.archiveLevel;
  enhanceSelect(format);
  enhanceSelect(level);
  const lock = (sel: HTMLSelectElement, off: boolean) => ((sel.disabled = off), ((sel.nextElementSibling as HTMLButtonElement).disabled = off));
  lock(format, isFixed("files.archiveFormat"));
  const sync = () => {
    const fm = format.value as ArchiveFormat;
    ext.textContent = FORMATS.find((x) => x.value === fm)!.ext;
    hint.textContent = HINT[fm];
    lock(level, fm === "tar" || isFixed("files.archiveLevel"));
    const withPw = local && fm === "zip";
    for (const e of dlg.querySelectorAll<HTMLElement>(".archive-pw, .archive-pw-note")) e.hidden = !withPw;
  };
  format.onchange = sync;
  sync();
  const ok = await new Promise<boolean>((resolve) => {
    dlg.querySelector<HTMLButtonElement>(".archive-cancel")!.onclick = () => dlg.close();
    f.onsubmit = (ev) => {
      ev.preventDefault();
      const n = name.value.trim();
      if (!n || /[/\\]/.test(n) || n === "." || n === "..") return name.setCustomValidity("Bitte einen Namen ohne / oder \\"), f.reportValidity(), name.setCustomValidity("");
      resolve(true);
      dlg.close();
    };
    dlg.onclose = () => resolve(false);
    dlg.showModal();
    name.select();
  });
  dlg.remove();
  if (!ok) return null;
  const fm = format.value as ArchiveFormat;
  // Die zuletzt gewählte Art merken (ausser die IT gibt sie vor).
  if (!isFixed("files.archiveFormat") && !isFixed("files.archiveLevel")) saveFilesSettings({ archiveFormat: fm, archiveLevel: level.value as ArchiveLevel });
  return { name: name.value.trim() + FORMATS.find((x) => x.value === fm)!.ext, format: fm, level: level.value as ArchiveLevel, password: fm === "zip" && local ? pw.value : "" };
}

/** Inhalt eines Archivs als Liste mit Suchfeld; Antwort «here»/«folder» = entpacken, null = geschlossen. */
export async function showArchive(title: string, items: ArchiveItem[], folderName: string): Promise<"here" | "folder" | null> {
  const dlg = document.createElement("dialog");
  dlg.className = "archive-view";
  dlg.setAttribute("aria-labelledby", "archive-view-title");
  dlg.innerHTML = `<form class="sheet" method="dialog">
      <h2 id="archive-view-title"></h2>
      <input type="search" class="archive-find" placeholder="Im Archiv suchen" aria-label="Im Archiv suchen" />
      <p class="note archive-sum"></p>
      <div class="archive-list" role="list"></div>
      <div class="row actions"><button type="submit" value="" class="plain">Schliessen</button><span></span><button type="submit" value="here">Hier entpacken</button><button type="submit" value="folder" class="primary archive-folder"></button></div>
    </form>`;
  document.body.append(dlg);
  dlg.querySelector("h2")!.textContent = title;
  dlg.querySelector(".archive-folder")!.textContent = `In «${folderName}» entpacken`;
  const files = items.filter((i) => !i.name.endsWith("/"));
  const total = files.reduce((s, i) => s + (i.size ?? 0), 0);
  dlg.querySelector(".archive-sum")!.textContent = `${files.length} ${files.length === 1 ? "Datei" : "Dateien"}${total ? `, entpackt ${formatSize(total)}` : ""}${items.length >= 20000 ? " (nur die ersten 20 000 Einträge)" : ""}`;
  const list = dlg.querySelector<HTMLElement>(".archive-list")!;
  const draw = (q: string) =>
    list.replaceChildren(
      ...items
        .filter((i) => !q || i.name.toLowerCase().includes(q))
        .slice(0, 2000)
        .map((i) => {
          const row = el("div", `archive-row${i.name.endsWith("/") ? " dir" : ""}`);
          row.setAttribute("role", "listitem");
          const depth = i.name.replace(/\/$/, "").split("/").length - 1;
          const n = el("span", "archive-item mono", i.name.replace(/\/$/, "").split("/").pop()!);
          n.style.paddingLeft = `${depth * 14}px`;
          n.title = i.name;
          row.append(n, el("span", "archive-size", i.size != null && !i.name.endsWith("/") ? formatSize(i.size) : ""));
          return row;
        }),
    );
  draw("");
  dlg.querySelector<HTMLInputElement>(".archive-find")!.oninput = (e) => draw((e.target as HTMLInputElement).value.toLowerCase());
  const v = await new Promise<string>((resolve) => {
    dlg.onclose = () => resolve(dlg.returnValue);
    dlg.showModal();
  });
  dlg.remove();
  return v === "here" || v === "folder" ? v : null;
}
