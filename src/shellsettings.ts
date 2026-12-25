// Einstellungen › Shell: Wecker, Leuchtstift (Regeln), Textbausteine für alle Verbindungen, Aufzeichnung;
// Einstellungen › Sicherheit: App-Sperre. Gesperrt, wenn die IT sie vorgibt (policy.ts CONTROLS).
import { invoke } from "@tauri-apps/api/core";
import { enhanceSelect } from "./menu";
import { isFixed } from "./policy";
import { openRecordings } from "./player";
import { DEFAULT_RULES, HL_COLORS, saveTeamSnippets, type HlRule, type Snippet } from "./shellplus";
import { saveTermSettings, termSettings } from "./termthemes";
import { tr } from "./i18n";
import { ICON } from "./icons";
import { ask } from "./ui";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
let menus: { sync(): void }[] = [];

const COLOR_LABEL: Record<string, string> = { red: "Rot", yellow: "Gelb", green: "Grün", blue: "Blau", magenta: "Violett", cyan: "Türkis" };
const OS_LABEL: [string, string][] = [["", "Alle Systeme"], ["linux", "Linux"], ["ubuntu", "Ubuntu"], ["raspberry", "Raspberry Pi"], ["macos", "macOS"], ["windows", "Windows"]];

function snippets(): Snippet[] {
  try {
    const v = JSON.parse(localStorage.getItem("sesam.snippets") ?? "[]");
    return Array.isArray(v) ? v : [];
  } catch {
    return [];
  }
}

/** Kleiner Dialog mit Formular; räumt sich beim Schliessen weg. */
export function sheet(html: string, width = 560): { dlg: HTMLDialogElement; form: HTMLFormElement } {
  const dlg = document.createElement("dialog");
  dlg.innerHTML = `<form class="sheet" method="dialog" style="width:min(${width}px,calc(100vw - 48px))">${html}</form>`;
  document.body.append(dlg);
  dlg.addEventListener("close", () => dlg.remove());
  return { dlg, form: dlg.querySelector("form")! };
}

/** Baustein anlegen oder ändern. */
function editSnippet(i: number | null, groups: string[]) {
  const list = snippets();
  const s = i === null ? { name: "", text: "" } : list[i];
  const { dlg, form } = sheet(`
    <h2>${tr(i === null ? "Neuer Textbaustein" : "Textbaustein")}</h2>
    <label class="span">${tr("Name")}<input name="name" required maxlength="80" placeholder="${tr("z. B. Webserver neu laden")}" /></label>
    <label class="span">${tr("Text oder Befehle")}<textarea name="text" required rows="4" class="mono" spellcheck="false" placeholder="sudo systemctl reload nginx&#10;journalctl -u {{Dienst}} -f"></textarea>
      <small class="note">${tr("Eine Zeile je Befehl, jede Zeile wird ausgeführt. {{Name}} fragt beim Einfügen nach einem Wert; {{host}}, {{user}} und {{name}} setzt Sesam ein.")}</small></label>
    <label>${tr("Nur für Gruppe")}<select name="group"></select></label>
    <label>${tr("Nur für System")}<select name="os"></select></label>
    <div class="row actions span">${i === null ? "<span></span>" : `<button type="button" class="danger" data-del>${tr("Löschen")}</button>`}<button type="button" data-cancel>${tr("Abbrechen")}</button><button type="submit" class="primary">${tr("Sichern")}</button></div>`);
  const f = form.elements as unknown as Record<string, HTMLInputElement & HTMLSelectElement>;
  f.group.replaceChildren(new Option(tr("Alle Gruppen"), ""), ...[...new Set([...groups, s.group ?? ""].filter(Boolean))].map((g) => new Option(g, g)));
  f.os.replaceChildren(...OS_LABEL.map(([v, l]) => new Option(tr(l), v)));
  f.name.value = s.name;
  f.text.value = s.text;
  f.group.value = s.group ?? "";
  f.os.value = s.os ?? "";
  enhanceSelect(f.group);
  enhanceSelect(f.os);
  dlg.querySelector<HTMLButtonElement>("[data-cancel]")!.onclick = () => dlg.close();
  const del = dlg.querySelector<HTMLButtonElement>("[data-del]");
  if (del && i !== null)
    del.onclick = async () => {
      if (!(await ask(tr("Textbaustein löschen?"), s.name, tr("Löschen")))) return;
      saveTeamSnippets(list.filter((_, j) => j !== i));
      dlg.close();
      renderSnippets(groups);
    };
  form.onsubmit = (e) => {
    e.preventDefault();
    const next: Snippet = { name: f.name.value.trim(), text: f.text.value.replace(/\r/g, "").replace(/\s+$/, "") };
    if (f.group.value) next.group = f.group.value;
    if (f.os.value) next.os = f.os.value;
    const all = [...list];
    if (i === null) all.push(next);
    else all[i] = next;
    saveTeamSnippets(all);
    dlg.close();
    renderSnippets(groups);
  };
  dlg.showModal();
}

function renderSnippets(groups: string[]) {
  const box = $("settings-snippets");
  const fixed = isFixed("terminal.snippets");
  const list = snippets();
  box.replaceChildren();
  if (!list.length) box.textContent = tr("Noch keine. Eigene je Verbindung legst du in der Shell unter «Textbausteine» an.");
  list.forEach((s, i) => {
    const row = Object.assign(document.createElement("button"), { type: "button", className: "cert-row plain" });
    row.disabled = fixed;
    const left = document.createElement("div");
    const where = [s.group, OS_LABEL.find(([v]) => v === s.os)?.[1]].filter(Boolean).map((x) => tr(x!)).join(" · ");
    left.append(Object.assign(document.createElement("div"), { className: "cert-host", textContent: s.name || s.text.split("\n")[0] }), Object.assign(document.createElement("code"), { textContent: s.text.split("\n").join(" ⏎ ").slice(0, 90) }));
    row.append(left, Object.assign(document.createElement("small"), { className: "note", textContent: where || tr("Alle Verbindungen") }));
    row.onclick = () => editSnippet(i, groups);
    box.append(row);
  });
  $<HTMLButtonElement>("snippet-new").disabled = fixed;
  $<HTMLButtonElement>("snippet-new").onclick = () => editSnippet(null, groups);
}

/** Regeln des Leuchtstifts: Ausdruck und Farbe je Zeile, zurück auf die eingebauten. */
function editRules() {
  let rules: HlRule[] = structuredClone(termSettings().highlightRules ?? DEFAULT_RULES);
  const { dlg, form } = sheet(`
    <h2>${tr("Regeln für den Leuchtstift")}</h2>
    <p class="note span">${tr("Regulärer Ausdruck, Gross-/Kleinschreibung egal. Farben aus dem Schema der Shell.")}</p>
    <div class="hl-rules span"></div>
    <div class="row actions span"><button type="button" data-add>${tr("Regel hinzufügen")}</button><button type="button" data-reset>${tr("Eingebaute Regeln")}</button><button type="button" data-cancel>${tr("Abbrechen")}</button><button type="submit" class="primary">${tr("Sichern")}</button></div>`, 680);
  const box = dlg.querySelector<HTMLElement>(".hl-rules")!;
  const draw = () => {
    box.replaceChildren(
      ...rules.map((r, i) => {
        const row = Object.assign(document.createElement("div"), { className: "hl-rule" });
        const input = Object.assign(document.createElement("input"), { className: "mono", value: r.pattern, spellcheck: false });
        input.setAttribute("aria-label", tr("Ausdruck"));
        const check = () => {
          try {
            new RegExp(input.value, "gi");
            input.setCustomValidity("");
          } catch {
            input.setCustomValidity(tr("Kein gültiger regulärer Ausdruck"));
          }
        };
        input.oninput = () => ((r.pattern = input.value), check());
        check();
        const sel = document.createElement("select");
        sel.setAttribute("aria-label", tr("Farbe"));
        sel.append(...HL_COLORS.map((c) => new Option(tr(COLOR_LABEL[c]), c)));
        sel.value = r.color;
        sel.onchange = () => (r.color = sel.value);
        const swatch = Object.assign(document.createElement("span"), { className: `hl-swatch hl-${r.color}` });
        sel.addEventListener("change", () => (swatch.className = `hl-swatch hl-${sel.value}`));
        const del = Object.assign(document.createElement("button"), { type: "button", className: "tool", innerHTML: ICON.trash, title: tr("Entfernen") });
        del.setAttribute("aria-label", tr("Entfernen"));
        del.onclick = () => (rules.splice(i, 1), draw());
        row.append(swatch, input, sel, del);
        enhanceSelect(sel);
        return row;
      }),
    );
  };
  draw();
  dlg.querySelector<HTMLButtonElement>("[data-add]")!.onclick = () => (rules.push({ pattern: "", color: "blue" }), draw(), box.querySelector<HTMLInputElement>(".hl-rule:last-child input")?.focus());
  dlg.querySelector<HTMLButtonElement>("[data-reset]")!.onclick = () => ((rules = structuredClone(DEFAULT_RULES)), draw());
  dlg.querySelector<HTMLButtonElement>("[data-cancel]")!.onclick = () => dlg.close();
  form.onsubmit = (e) => {
    e.preventDefault();
    const keep = rules.filter((r) => r.pattern.trim());
    const same = JSON.stringify(keep) === JSON.stringify(DEFAULT_RULES);
    const t = termSettings();
    // Gleich wie eingebaut: Feld weglassen, dann bekommt man spätere Verbesserungen der eingebauten Regeln mit.
    if (same) delete t.highlightRules;
    else t.highlightRules = keep;
    saveTermSettings(t);
    dlg.close();
    showRuleState();
  };
  dlg.showModal();
}

function showRuleState() {
  const r = termSettings().highlightRules;
  $("settings-hl-state").textContent = r ? tr("{} eigene").replace("{}", String(r.length)) : tr("Eingebaut: Fehler, Warnungen, Erfolg");
}

export function initShellExtras(groups: string[]) {
  const t = termSettings();
  const notify = $<HTMLInputElement>("settings-notify");
  notify.checked = t.notify !== false;
  notify.onchange = () => saveTermSettings({ ...termSettings(), notify: notify.checked });
  const hl = $<HTMLInputElement>("settings-highlight");
  const hlRow = () => ($("settings-hl-row").hidden = !hl.checked);
  hl.checked = t.highlight !== false;
  hlRow();
  hl.onchange = () => (saveTermSettings({ ...termSettings(), highlight: hl.checked }), hlRow());
  showRuleState();
  $<HTMLButtonElement>("settings-hl-edit").onclick = editRules;
  $<HTMLButtonElement>("settings-hl-edit").disabled = isFixed("terminal.highlightRules");
  renderSnippets(groups);

  const rec = $<HTMLInputElement>("settings-record");
  const recRow = () => ($("settings-record-days-row").hidden = !rec.checked);
  rec.checked = !!t.record;
  recRow();
  rec.onchange = () => (saveTermSettings({ ...termSettings(), record: rec.checked }), recRow());
  const days = $<HTMLSelectElement>("settings-record-days");
  days.value = String(t.recordDays ?? 30);
  days.onchange = () => saveTermSettings({ ...termSettings(), recordDays: Number(days.value) });
  $<HTMLButtonElement>("settings-record-open").onclick = () => void openRecordings();
  void invoke<unknown[]>("rec_list")
    .then((l) => ($("settings-record-state").textContent = l.length ? tr("{} gespeichert").replace("{}", String(l.length)) : ""))
    .catch(() => {});

  const lock = $<HTMLSelectElement>("settings-lock");
  let app: Record<string, unknown> = {};
  try {
    app = JSON.parse(localStorage.getItem("sesam.app") ?? "{}");
  } catch {}
  lock.value = String(app.lockMinutes ?? 0);
  lock.onchange = () => {
    let a: Record<string, unknown> = {};
    try {
      a = JSON.parse(localStorage.getItem("sesam.app") ?? "{}");
    } catch {}
    localStorage.setItem("sesam.app", JSON.stringify({ ...a, lockMinutes: Number(lock.value) }));
  };
  const apple = navigator.userAgent.includes("Mac") || /iPad|iPhone/.test(navigator.userAgent);
  $("settings-lock-sub").textContent = apple ? tr("Entsperren mit Touch ID oder Face ID") : navigator.userAgent.includes("Windows") ? tr("Entsperren mit Windows Hello") : tr("Sichtschutz, ohne Prüfung");

  if (!menus.length) menus = [enhanceSelect(days), enhanceSelect(lock)];
  for (const m of menus) m.sync();
}
