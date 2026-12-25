/** Einstellungen › Terminal: Standardprofil wählen, eigene Profile anlegen/ändern/löschen. */
import { allProfiles, customProfiles, defaultProfileId, profileThemeChoice, saveCustomProfiles, setDefaultProfile, setProfileTheme, systemTheme, themeChoices, type TermProfile } from "./terminal";
import { termSettings } from "./termthemes";
import { schemeGallery, schemePreview, schemes } from "./schemegallery";
import { tr } from "./i18n";
import { ask } from "./ui";
import { ICON } from "./icons";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

export async function renderProfiles() {
  const box = $("settings-profiles");
  const all = await allProfiles();
  const def = defaultProfileId() || all[0]?.id;
  box.replaceChildren(
    ...all.map((p) => {
      const row = document.createElement("label");
      row.className = "cert-row profile-row";
      const radio = Object.assign(document.createElement("input"), { type: "radio", name: "termDefault", value: p.id, checked: p.id === def });
      radio.onchange = () => setDefaultProfile(p.id);
      const text = document.createElement("div");
      text.append(
        Object.assign(document.createElement("div"), { className: "cert-host", textContent: p.name }),
        Object.assign(document.createElement("div"), { className: "cmd", textContent: [p.command, ...p.args].join(" ") }),
      );
      // Design je Profil: echte Vorschau; Klick klappt darunter die Wahl auf (Systemvorbild, wie «Shell» oder ein eigenes aus der Galerie).
      const choice = profileThemeChoice(p);
      const designWrap = document.createElement("button");
      designWrap.type = "button";
      designWrap.className = "profile-design";
      designWrap.setAttribute("aria-expanded", "false");
      designWrap.title = "Design ändern";
      const showDesign = (c: string) => {
        const id = c === "" ? systemTheme(p) : c === "global" ? termSettings().theme : c;
        designWrap.setAttribute("aria-label", `Design für ${p.name}: ${tr(schemes().find(([k]) => k === id)?.[1] ?? id)}`);
        designWrap.replaceChildren(schemePreview(id)[0]);
      };
      showDesign(choice);
      designWrap.onclick = (e) => {
        e.preventDefault(); // Klick im Label wählt sonst das Standardprofil
        const open = row.nextElementSibling?.classList.contains("profile-pick");
        box.querySelectorAll(".profile-pick").forEach((x) => x.remove());
        box.querySelectorAll(".profile-design").forEach((x) => x.setAttribute("aria-expanded", "false"));
        if (open) return;
        designWrap.setAttribute("aria-expanded", "true");
        row.after(designPicker(p, profileThemeChoice(p), showDesign));
      };
      row.append(radio, text, designWrap);
      if (p.custom) {
        const edit = Object.assign(document.createElement("button"), { type: "button", className: "tool", innerHTML: ICON.rename, title: "Bearbeiten" });
        edit.setAttribute("aria-label", `«${p.name}» bearbeiten`);
        edit.onclick = (e) => (e.preventDefault(), void editProfile(p));
        const del = Object.assign(document.createElement("button"), { type: "button", className: "tool danger", innerHTML: ICON.trash, title: "Löschen" });
        del.setAttribute("aria-label", `«${p.name}» löschen`);
        del.onclick = async (e) => {
          e.preventDefault();
          if (!(await ask("Profil löschen?", `«${p.name}» wird entfernt.`, "Löschen"))) return;
          saveCustomProfiles(customProfiles().filter((x) => x.id !== p.id));
          void renderProfiles();
        };
        const actions = document.createElement("div");
        actions.className = "row-actions";
        actions.append(edit, del);
        row.append(actions);
      }
      return row;
    }),
  );
}

/** Aufgeklappte Design-Wahl unter einem Profil: Vorbild des Systems, wie unter «Shell» oder eines aus der Galerie. */
function designPicker(p: TermProfile, choice: string, changed: (v: string) => void) {
  const panel = document.createElement("div");
  panel.className = "profile-pick";
  const seg = document.createElement("div");
  seg.className = "segmented";
  seg.setAttribute("role", "radiogroup");
  seg.setAttribute("aria-label", `Design für ${p.name}`);
  const sys = tr(schemes().find(([k]) => k === systemTheme(p))?.[1] ?? "Standard");
  const pick = (v: string) => (setProfileTheme(p.id, v), changed(v));
  const gallery = schemeGallery(choice && choice !== "global" ? choice : "", (id) => pick(id));
  for (const [v, l] of [["", "Vorbild des Systems"], ["global", "Wie bei «Shell»"], ["own", "Eigenes"]] as const) {
    const lab = document.createElement("label");
    const r = Object.assign(document.createElement("input"), { type: "radio", name: `pdesign-${p.id}`, value: v, checked: v === "own" ? !!choice && choice !== "global" : v === choice });
    r.onchange = () => ((gallery.hidden = v !== "own"), v !== "own" && pick(v));
    lab.append(r, l);
    if (!v) lab.title = sys;
    seg.append(lab);
  }
  gallery.hidden = !choice || choice === "global";
  panel.append(seg, gallery);
  return panel;
}

/** Dialog für ein eigenes Profil. Umgebungsvariablen als Zeilen NAME=Wert. */
function editProfile(existing: TermProfile | null): Promise<void> {
  const dlg = document.createElement("dialog");
  dlg.innerHTML = `
    <form class="sheet" method="dialog" style="width:min(560px,calc(100vw - 48px))">
      <h2>Terminal-Profil</h2>
      <label class="span">Name<input name="name" required /></label>
      <label class="span">Programm<input name="command" required class="mono" spellcheck="false" placeholder="z. B. C:\\\\Program Files\\\\PowerShell\\\\7\\\\pwsh.exe oder /bin/zsh" /></label>
      <label class="span">Argumente<input name="args" class="mono" spellcheck="false" placeholder="durch Leerzeichen getrennt, z. B. -NoLogo" /></label>
      <label class="span">Startordner<input name="cwd" class="mono" spellcheck="false" placeholder="leer = persönlicher Ordner" /></label>
      <label class="span">Umgebungsvariablen<textarea name="env" rows="3" class="mono" spellcheck="false" placeholder="NAME=Wert, eine pro Zeile"></textarea></label>
      <label>Farbschema<select name="theme"></select></label>
      <label>Schrift<input name="font" placeholder="wie in den Einstellungen" /></label>
      <div class="row actions span"><span></span><button type="button" data-cancel>Abbrechen</button><button type="submit" class="primary">Sichern</button></div>
    </form>`;
  document.body.append(dlg);
  const form = dlg.querySelector("form")!;
  const f = form.elements as unknown as Record<string, HTMLInputElement>;
  const theme = form.elements.namedItem("theme") as HTMLSelectElement;
  theme.replaceChildren(...themeChoices().map(([v, l]) => new Option(l, v)));
  const p = existing;
  f.name.value = p?.name ?? "";
  f.command.value = p?.command ?? "";
  f.args.value = p?.args.join(" ") ?? "";
  f.cwd.value = p?.cwd ?? "";
  f.env.value = Object.entries(p?.env ?? {}).map(([k, v]) => `${k}=${v}`).join("\n");
  theme.value = p?.theme ?? "";
  f.font.value = p?.font ?? "";
  dlg.showModal();
  return new Promise((resolve) => {
    const done = () => (dlg.close(), dlg.remove(), resolve());
    dlg.querySelector<HTMLButtonElement>("[data-cancel]")!.onclick = done;
    form.onsubmit = (ev) => {
      ev.preventDefault();
      const env = Object.fromEntries(
        f.env.value
          .split("\n")
          .map((l) => l.trim())
          .filter((l) => l.includes("="))
          .map((l) => [l.slice(0, l.indexOf("=")).trim(), l.slice(l.indexOf("=") + 1)]),
      );
      const next: TermProfile = {
        id: p?.id ?? `custom-${crypto.randomUUID().slice(0, 8)}`,
        name: f.name.value.trim(),
        command: f.command.value.trim(),
        args: f.args.value.trim() ? f.args.value.trim().split(/\s+/) : [],
        icon: "shell",
        cwd: f.cwd.value.trim() || undefined,
        env,
        theme: theme.value || undefined,
        font: f.font.value.trim() || undefined,
        custom: true,
      };
      saveCustomProfiles([...customProfiles().filter((x) => x.id !== next.id), next]);
      done();
      void renderProfiles();
    };
  });
}

export function initProfileSettings() {
  const b = document.getElementById("profile-new");
  if (b) b.onclick = () => void editProfile(null);
}
