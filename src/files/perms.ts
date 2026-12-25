// Dialog «Berechtigungen» (Server und, auf macOS/Linux, dieser Computer): Rechte als Häkchen, Zahl oder Vorlage,
// Besitzer und Gruppe mit Auswahl der Benutzer des Servers, rekursiv gleich oder getrennt für Ordner und Dateien.
import type { Entry } from "../api";

export interface PermsResult {
  mode: number;
  start: number;
  newOwner: string | null;
  recursive: boolean;
  /** Rekursiv getrennt: Rechte für Dateien darin (`mode` gilt dann für Ordner). */
  fileMode: number | null;
}

const PRESETS: [string, string, number, boolean | null][] = [
  ["644", "Datei: alle lesen, du schreibst", 0o644, false],
  ["600", "Datei: nur du", 0o600, false],
  ["755", "Ordner oder Programm", 0o755, null],
  ["700", "Nur du (Ordner/Programm)", 0o700, null],
  ["775", "Gruppe darf schreiben", 0o775, null],
  ["664", "Datei: Gruppe darf schreiben", 0o664, false],
];

/** `owners`: Benutzer und Gruppen des Servers (Vorschläge), `null` = ohne Besitzer-Feld (lokal). `sudoNote`: Hinweis zu sudo. */
export async function askPerms(path: string, e: Entry, owner: string | null, owners: [string[], string[]] | null = null, sudoNote = true): Promise<PermsResult | null> {
  const dlg = document.createElement("dialog");
  dlg.className = "perms-dlg";
  dlg.setAttribute("aria-labelledby", "perms-title");
  const who = ["Besitzer", "Gruppe", "Andere"];
  const id = Math.random().toString(36).slice(2);
  dlg.innerHTML = `<form class="sheet" method="dialog">
      <h2 id="perms-title">Berechtigungen</h2>
      <p class="note perms-path mono"></p>
      <table class="perms-grid"><thead><tr><th></th><th>Lesen</th><th>Schreiben</th><th>Ausführen</th></tr></thead><tbody>${who
        .map((w, i) => `<tr><th scope="row">${w}</th>${[4, 2, 1].map((b) => `<td><input type="checkbox" data-bit="${b << (3 * (2 - i))}" aria-label="${w}: ${b === 4 ? "Lesen" : b === 2 ? "Schreiben" : "Ausführen"}" /></td>`).join("")}</tr>`)
        .join("")}</tbody></table>
      <div class="perms-presets" role="group" aria-label="Vorlagen"></div>
      <label class="row">Als Zahl<input name="octal" class="mono" inputmode="numeric" maxlength="4" size="5" /></label>
      <label class="row perms-owner">Besitzer:Gruppe<input name="owner" class="mono" autocomplete="off" spellcheck="false" placeholder="benutzer:gruppe" list="perms-owners-${id}" /></label>
      <datalist id="perms-owners-${id}"></datalist>
      <fieldset class="perms-rec"><legend>Was darin liegt</legend>
        <label class="check"><input type="radio" name="rec" value="none" checked />Nur diesen Ordner</label>
        <label class="check"><input type="radio" name="rec" value="same" />Alles darin gleich (rekursiv)</label>
        <label class="check"><input type="radio" name="rec" value="split" />Ordner und Dateien getrennt</label>
        <label class="row perms-files" hidden>Dateien darin<input name="files" class="mono" inputmode="numeric" maxlength="4" size="5" value="644" /></label>
      </fieldset>
      <p class="note perms-sudo">Wo dein Benutzer keine Rechte hat, fragt Sesam, ob es mit Administratorrechten (sudo) wiederholen soll.</p>
      <div class="row actions"><span></span><button type="button" class="perms-cancel">Abbrechen</button><button type="submit" class="primary">Übernehmen</button></div>
    </form>`;
  document.body.append(dlg);
  dlg.querySelector(".perms-path")!.textContent = path;
  const f = dlg.querySelector("form")!;
  const bits = [...dlg.querySelectorAll<HTMLInputElement>("[data-bit]")];
  const octal = f.elements.namedItem("octal") as HTMLInputElement;
  const own = f.elements.namedItem("owner") as HTMLInputElement;
  const filesMode = f.elements.namedItem("files") as HTMLInputElement;
  dlg.querySelector<HTMLElement>(".perms-rec")!.hidden = !e.dir;
  dlg.querySelector<HTMLElement>(".perms-owner")!.hidden = owner === null;
  dlg.querySelector<HTMLElement>(".perms-sudo")!.hidden = !sudoNote;
  if (owners) {
    const dl = dlg.querySelector("datalist")!;
    const [users, groups] = owners;
    // Vorschläge: «benutzer:gruppe» für die eigene Gruppe jedes Benutzers, dazu alle Gruppen mit «:gruppe».
    for (const v of [...users.map((u) => (groups.includes(u) ? `${u}:${u}` : u)), ...groups.map((g) => `:${g}`)].slice(0, 2000)) dl.append(Object.assign(document.createElement("option"), { value: v }));
  }
  const start = e.perm ?? (e.dir ? 0o755 : 0o644);
  const special = start & 0o7000;
  const fromBits = () => bits.reduce((m, b) => m | (b.checked ? +b.dataset.bit! : 0), special);
  const show = (m: number) => {
    bits.forEach((b) => (b.checked = (m & +b.dataset.bit!) !== 0));
    octal.value = m.toString(8).padStart(3, "0");
  };
  show(start);
  own.value = owner ?? "";
  const presets = dlg.querySelector<HTMLElement>(".perms-presets")!;
  for (const [code, label, m, forDir] of PRESETS) {
    if (forDir === false && e.dir) continue;
    const b = Object.assign(document.createElement("button"), { type: "button", className: "chip mono", textContent: code, title: label });
    b.setAttribute("aria-label", `${code}: ${label}`);
    b.onclick = () => show(m | special);
    presets.append(b);
  }
  bits.forEach((b) => (b.onchange = () => (octal.value = fromBits().toString(8).padStart(3, "0"))));
  octal.oninput = () => /^[0-7]{3,4}$/.test(octal.value) && bits.forEach((b) => (b.checked = (parseInt(octal.value, 8) & +b.dataset.bit!) !== 0));
  const rec = () => (f.querySelector<HTMLInputElement>("input[name=rec]:checked")?.value ?? "none") as "none" | "same" | "split";
  for (const r of dlg.querySelectorAll<HTMLInputElement>("input[name=rec]")) r.onchange = () => (dlg.querySelector<HTMLElement>(".perms-files")!.hidden = rec() !== "split");
  const ok = await new Promise<boolean>((resolve) => {
    dlg.querySelector<HTMLButtonElement>(".perms-cancel")!.onclick = () => dlg.close();
    f.onsubmit = (ev) => {
      ev.preventDefault();
      for (const i of [octal, ...(rec() === "split" ? [filesMode] : [])])
        if (!/^[0-7]{3,4}$/.test(i.value)) return i.setCustomValidity("Drei oder vier Ziffern von 0 bis 7, z. B. 644"), f.reportValidity(), i.setCustomValidity("");
      resolve(true);
      dlg.close();
    };
    dlg.onclose = () => resolve(false);
    dlg.showModal();
  });
  dlg.remove();
  if (!ok) return null;
  const mode = parseInt(octal.value, 8);
  const newOwner = owner !== null && own.value.trim() && own.value.trim() !== owner ? own.value.trim() : null;
  const r = e.dir ? rec() : "none";
  return { mode, start, newOwner, recursive: r !== "none", fileMode: r === "split" ? parseInt(filesMode.value, 8) : null };
}
