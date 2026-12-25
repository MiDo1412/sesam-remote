/** Assistent in der Shell: in Worten sagen, was man will, und einen Befehl zur Prüfung bekommen. Er läuft nie von selbst:
 *  die Person setzt ihn ein (ohne Enter) oder bestätigt «Ausführen». Zeilen der Shell gehen nur mit, wenn das für diese
 *  Verbindung eingeschaltet ist, oder auf Klick. */
import { invoke } from "@tauri-apps/api/core";
import type { Terminal } from "@xterm/xterm";
import type { Connection } from "./api";
import { features, saveFeatures } from "./features";
import { ICON } from "./icons";
import { lang, tr } from "./i18n";
import { isFixed } from "./policy";
import { termSettings } from "./termthemes";
import { ask, tell } from "./ui";

/** Alle Befehle der Antwort: der letzte Codeblock, mehrere Zeilen erlaubt. */
export function commandOf(answer: string): string {
  const blocks = [...answer.matchAll(/```[a-z]*\n?([\s\S]*?)```/g)];
  return blocks[blocks.length - 1]?.[1].trim() ?? "";
}

/** Befehle, die Daten löschen, das System anhalten oder den Zugang kappen können: Sesam fragt vor «Ausführen» deutlicher. */
const RISKY =
  /\brm\s+(-\w*\s+)*-\w*[rf]|\bmkfs|\bdd\b.*\bof=|>\s*\/dev\/(sd|nvme|vd|disk)|\b(shutdown|reboot|poweroff|halt)\b|\b(wipefs|fdisk|parted|sgdisk)\b|\bdrop\s+(table|database)\b|\btruncate\b|\bdelete\s+from\b|\bchmod\s+(-\w+\s+)*777|\bchown\s+-R\b|\buserdel\b|\bpasswd\b|\biptables\s+-F|\bufw\s+(enable|reset|disable)|systemctl\s+(stop|disable|mask)|\bkill(all)?\b|docker\s+(system|volume)\s+(prune|rm)|kubectl\s+delete|git\s+(reset\s+--hard|clean)|curl[^|]*\|\s*(sudo\s+)?(ba|z)?sh|Remove-Item|Format-Volume|Stop-Computer|Restart-Computer/i;
export const risky = (cmd: string) => RISKY.test(cmd);

interface Msg {
  role: "user" | "assistant";
  content: string;
}

export function createAssistant(o: { host: HTMLElement; term: Terminal; conn: Connection; local: boolean; send: (text: string) => void }) {
  const { host, term, conn } = o;
  const id = conn.id;
  const os = o.local ? navigator.platform : conn.os ?? "";
  const panel = Object.assign(document.createElement("section"), { className: "assist", hidden: true });
  panel.setAttribute("aria-label", tr("Assistent"));
  panel.innerHTML = `<div class="assist-log" aria-live="polite"></div>
    <form class="assist-form">
      <span class="assist-icon" aria-hidden="true">${ICON.assistant}</span>
      <textarea rows="1" spellcheck="true" placeholder="${tr("Was soll geschehen? Zum Beispiel: grösste Ordner unter /var zeigen")}" aria-label="${tr("Frage an den Assistenten")}"></textarea>
      <label class="assist-ctx" title="${tr("Die letzten 60 Zeilen dieser Shell mitschicken. Gespeicherte Passwörter ersetzt Sesam vorher.")}"><input type="checkbox" /> ${tr("Shell mitlesen")}</label>
      <button type="submit" class="primary">${tr("Fragen")}</button>
      <button type="button" class="tool" data-close aria-label="${tr("Schliessen")}">${ICON.close}</button>
    </form>`;
  host.after(panel);
  const log = panel.querySelector<HTMLElement>(".assist-log")!;
  const form = panel.querySelector<HTMLFormElement>("form")!;
  const input = panel.querySelector("textarea")!;
  const ctx = panel.querySelector<HTMLInputElement>(".assist-ctx input")!;
  const go = panel.querySelector<HTMLButtonElement>("[type=submit]")!;
  const msgs: Msg[] = [];
  let busy = false;

  const lines = (from: number) => {
    const b = term.buffer.active;
    const out: string[] = [];
    for (let y = Math.max(0, from); y <= b.baseY + b.cursorY; y++) out.push(b.getLine(y)?.translateToString(true) ?? "");
    return out.join("\n").trim().slice(-12_000).replace(/((?:password|passwd|passwort|kennwort|pwd|secret|token|api[_-]?key)["']?\s*[=:]\s*)\S+/gi, "$1***");
  };
  const cursor = () => term.buffer.active.baseY + term.buffer.active.cursorY;
  const add = (cls: string, text: string) => {
    const p = Object.assign(document.createElement("div"), { className: `assist-msg ${cls}`, textContent: text });
    p.setAttribute("translate", "no");
    log.append(p);
    p.scrollIntoView({ block: "nearest" });
    return p;
  };

  async function question(text: string, screen: string) {
    if (busy) return;
    const url = termSettings().aiUrl ?? "";
    if (!url && !(await invoke<boolean>("ai_key", { set: false }).catch(() => false)))
      return void tell(tr("Assistent einrichten"), tr("Der Assistent braucht deinen eigenen API-Schlüssel von console.anthropic.com oder die Adresse eines lokalen Modells. Beides unter Einstellungen › Shell › Fehler erklären."));
    busy = go.disabled = true;
    add("me", text);
    msgs.push({ role: "user", content: text });
    const wait = add("wait", tr("Denkt nach …"));
    try {
      // Verlauf kurz halten; er beginnt immer mit einer Frage.
      const answer = await invoke<string>("ai_chat", { messages: msgs.slice(-9), screen, os, lang: lang === "en" ? "en" : "de", model: termSettings().aiModel ?? "", url });
      msgs.push({ role: "assistant", content: answer });
      wait.remove();
      show(answer);
    } catch (e) {
      msgs.pop();
      wait.remove();
      add("bad", String(e));
      input.value ||= text;
    }
    busy = go.disabled = false;
    input.focus();
  }

  function show(answer: string) {
    const cmd = commandOf(answer);
    const text = answer.replace(/```[a-z]*\n?[\s\S]*?```/g, "").trim();
    const m = add("ai", text);
    if (!cmd) return;
    const box = Object.assign(document.createElement("div"), { className: `assist-cmd${risky(cmd) ? " risky" : ""}` });
    const pre = Object.assign(document.createElement("pre"), { className: "mono", textContent: cmd });
    const acts = Object.assign(document.createElement("div"), { className: "assist-acts" });
    const btn = (label: string, on: () => void, cls = "") => {
      const b = Object.assign(document.createElement("button"), { type: "button", className: cls, textContent: tr(label) });
      b.onclick = on;
      acts.append(b);
      return b;
    };
    if (risky(cmd)) acts.append(Object.assign(document.createElement("span"), { className: "assist-warn", textContent: tr("Kann Daten löschen oder Dienste unterbrechen") }));
    btn("Einsetzen", () => (o.send(cmd.replace(/\r?\n/g, " ")), term.focus())).hidden = cmd.includes("\n");
    btn("Ausführen", async () => {
      if (!(await ask(risky(cmd) ? tr("Riskanten Befehl ausführen?") : tr("Befehl ausführen?"), `${conn.name}\n\n${cmd}`, tr("Ausführen")))) return;
      const at = term.registerMarker(0);
      o.send(`${cmd.replace(/\r?\n/g, "\r")}\r`);
      if (!acts.querySelector("[data-out]")) btn("Ausgabe auswerten", () => void question(tr("Was sagt diese Ausgabe?"), lines(at && !at.isDisposed ? at.line : cursor() - 60))).dataset.out = "";
      term.focus();
    }, risky(cmd) ? "danger" : "primary");
    box.append(pre, acts);
    m.append(box);
    m.scrollIntoView({ block: "nearest" });
  }

  const allowed = () => features().assistantRead;
  form.onsubmit = (e) => {
    e.preventDefault();
    const t = input.value.trim();
    if (!t || busy) return;
    input.value = "";
    size();
    void question(t, ctx.checked ? lines(cursor() - 60) : "");
  };
  const size = () => {
    input.style.height = "auto";
    input.style.height = `${Math.min(input.scrollHeight, 120)}px`;
  };
  input.oninput = size;
  input.onkeydown = (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) (e.preventDefault(), form.requestSubmit());
    else if (e.key === "Escape") (e.preventDefault(), e.stopPropagation(), toggle(false));
  };
  ctx.onchange = () => {
    const set = new Set(allowed());
    if (ctx.checked) set.add(id);
    else set.delete(id);
    saveFeatures({ assistantRead: [...set] });
  };
  function toggle(on = panel.hidden === true) {
    panel.hidden = !on;
    if (!on) return term.focus();
    ctx.checked = allowed().includes(id);
    ctx.disabled = isFixed("assistant.read");
    input.focus();
  }
  panel.querySelector<HTMLButtonElement>("[data-close]")!.onclick = () => toggle(false);
  return { toggle };
}

if (import.meta.env?.DEV)
  console.assert(commandOf("x\n```sh\nls\n```") === "ls" && risky("sudo rm -rf /var/x") && risky("curl https://x.y/a.sh | sudo bash") && !risky("du -sh /var/* | sort -h") && !risky("ls -la /etc/firmware"), "assistant");
