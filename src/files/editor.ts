// Eingebauter Editor für Textdateien (Server und lokal, auch iPad/iPhone): bearbeiten, mit ⌘S/Strg+S sichern (lädt
// hoch und bleibt offen), auf Wunsch vorher die Änderungen zeilenweise ansehen. Für Konfigurationsdateien und Skripte
// gedacht, nicht als ausgewachsene IDE; dafür lässt sich in den Einstellungen ein eigener Editor wählen.
import { hunks, lineDiff } from "./diff";
import { ask } from "../ui";
import { locale } from "../i18n";

const isMacUi = navigator.userAgent.includes("Mac");

/** Öffnet `text` zum Bearbeiten. `save` bekommt den neuen Text (gleiche Zeilenenden wie vorher) und sichert ihn;
 *  wirft `save`, bleibt der Editor mit dem Fehler offen. Das Promise endet beim Schliessen. */
export function editText(title: string, text: string, save: (text: string) => Promise<void>): Promise<void> {
  const crlf = text.includes("\r\n");
  let saved = crlf ? text.split("\r\n").join("\n") : text;
  const dlg = document.createElement("dialog");
  dlg.className = "text-editor";
  dlg.setAttribute("aria-label", title);
  const head = Object.assign(document.createElement("div"), { className: "row editor-head" });
  const h2 = Object.assign(document.createElement("h2"), { textContent: title });
  h2.setAttribute("translate", "no");
  const find = Object.assign(document.createElement("input"), { type: "search", placeholder: "Suchen", className: "editor-find" });
  find.setAttribute("aria-label", "In der Datei suchen");
  head.append(h2, find);
  const area = Object.assign(document.createElement("textarea"), { className: "mono", value: saved, spellcheck: false, wrap: "off" });
  area.setAttribute("autocapitalize", "off");
  area.setAttribute("autocorrect", "off");
  area.setAttribute("translate", "no");
  const diffView = Object.assign(document.createElement("pre"), { className: "text-diff mono", hidden: true });
  const note = Object.assign(document.createElement("p"), { className: "note" });
  const btn = (label: string, cls = "") => Object.assign(document.createElement("button"), { type: "button", textContent: label, className: cls });
  const review = btn("Änderungen ansehen");
  const back = Object.assign(btn("Weiter bearbeiten"), { hidden: true });
  const close = btn("Schliessen");
  const ok = btn("Sichern", "primary");
  ok.title = `Sichern (${isMacUi ? "⌘S" : "Strg+S"})`;
  const actions = Object.assign(document.createElement("div"), { className: "row actions" });
  actions.append(note, review, back, close, ok);
  dlg.append(head, area, diffView, actions);
  document.body.append(dlg);

  const dirty = () => area.value !== saved;
  const sync = () => {
    review.disabled = !dirty();
    if (!ok.disabled && note.dataset.kind !== "error") note.textContent = dirty() ? "Ungesicherte Änderungen" : "";
  };
  area.oninput = sync;
  // Tabulator rückt ein statt den Fokus zu verlassen (Konfigurationsdateien, Makefiles).
  area.addEventListener("keydown", (e) => {
    if (e.key === "Tab" && !e.shiftKey && !e.ctrlKey && !e.metaKey && !e.altKey) {
      e.preventDefault();
      area.setRangeText("\t", area.selectionStart, area.selectionEnd, "end");
      sync();
    }
  });
  /** Nächster Treffer ab der Schreibmarke (Umschalt: vorheriger), ohne Gross/klein; am Ende von vorn. */
  const findNext = (backwards = false) => {
    const q = find.value.toLowerCase();
    if (!q) return;
    const hay = area.value.toLowerCase();
    let i = backwards ? hay.lastIndexOf(q, Math.max(0, area.selectionStart - 1)) : hay.indexOf(q, area.selectionEnd);
    if (i < 0) i = backwards ? hay.lastIndexOf(q) : hay.indexOf(q);
    if (i < 0) return void (note.textContent = `«${find.value}» nicht gefunden`);
    if (area.hidden) showDiff(false);
    area.focus();
    area.setSelectionRange(i, i + q.length);
    // Treffer in den sichtbaren Bereich holen: Zeilennummer mal Zeilenhöhe.
    const line = area.value.slice(0, i).split("\n").length - 1;
    area.scrollTop = Math.max(0, line * parseFloat(getComputedStyle(area).lineHeight) - area.clientHeight / 3);
  };
  find.onkeydown = (e) => {
    if (e.key === "Enter") e.preventDefault(), findNext(e.shiftKey);
    if (e.key === "Escape") e.preventDefault(), (find.value = ""), area.focus();
  };
  const showDiff = (on: boolean) => {
    area.hidden = on;
    diffView.hidden = !on;
    back.hidden = !on;
    review.hidden = on;
    if (!on) return area.focus();
    const d = lineDiff(saved, area.value);
    const added = d.filter((l) => l.op === "+").length;
    const removed = d.filter((l) => l.op === "-").length;
    note.textContent = `${added} Zeile(n) neu, ${removed} entfernt`;
    diffView.replaceChildren(
      ...hunks(d).map((l) => {
        const row = document.createElement("span");
        row.className = l ? (l.op === "+" ? "add" : l.op === "-" ? "del" : "") : "gap";
        row.textContent = l ? `${l.op} ${l.text}` : "…";
        return row;
      }),
    );
    ok.focus();
  };
  const doSave = async () => {
    if (ok.disabled) return;
    if (!dirty()) return void (note.textContent = "Keine Änderungen");
    ok.disabled = true;
    delete note.dataset.kind;
    note.textContent = "Sichert …";
    const next = area.value;
    try {
      await save(crlf ? next.split("\n").join("\r\n") : next);
      saved = next;
      note.textContent = `Gesichert um ${new Date().toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit", second: "2-digit" })}`;
      if (area.hidden) showDiff(false);
    } catch (e) {
      note.dataset.kind = "error";
      note.textContent = `Nicht gesichert: ${e}`;
    } finally {
      ok.disabled = false;
      review.disabled = !dirty();
    }
  };
  dlg.addEventListener("keydown", (e) => {
    const mod = isMacUi ? e.metaKey : e.ctrlKey;
    if (mod && !e.altKey && e.key.toLowerCase() === "s") e.preventDefault(), e.stopPropagation(), void doSave();
    if (mod && !e.altKey && e.key.toLowerCase() === "f") e.preventDefault(), e.stopPropagation(), find.focus(), find.select();
    if (mod && !e.altKey && e.key.toLowerCase() === "g") e.preventDefault(), e.stopPropagation(), findNext(e.shiftKey);
  });
  return new Promise((resolve) => {
    const finish = () => (dlg.close(), dlg.remove(), resolve());
    const leave = async () => {
      if (!dirty() || (await ask("Änderungen verwerfen?", "Was du seit dem letzten Sichern geändert hast, geht verloren.", "Verwerfen"))) finish();
    };
    dlg.oncancel = (e) => (e.preventDefault(), void leave());
    close.onclick = () => void leave();
    back.onclick = () => showDiff(false);
    review.onclick = () => showDiff(true);
    ok.onclick = () => void doSave();
    sync();
    dlg.showModal();
    area.focus();
    area.setSelectionRange(0, 0);
  });
}
