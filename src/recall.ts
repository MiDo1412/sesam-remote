/** Shell-Gedächtnis (Ausgaben verschlüsselt merken und durchsuchen) und «Erklären» mit dem eigenen Claude-Schlüssel. */
import { invoke } from "@tauri-apps/api/core";
import type { Connection } from "./api";
import { lang, locale } from "./i18n";
import { saveTermSettings, termSettings } from "./termthemes";
import { isFixed } from "./policy";
import { ask, tell } from "./ui";

export const remembers = (c: Connection) => !!termSettings().memory && !(termSettings().memoryExclude ?? []).includes(c.id);

/** Ausgabe sammeln und alle paar Sekunden (oder ab 16 KB) verschlüsselt ablegen. */
export function recorder(c: Connection) {
  const dec = new TextDecoder();
  let buf = "";
  let timer = 0;
  const flush = () => {
    clearTimeout(timer);
    timer = 0;
    if (!buf) return;
    const text = buf;
    buf = "";
    void invoke("memory_append", { conn: c.id, name: c.name, text, days: termSettings().memoryDays ?? 30 }).catch((e) => console.warn("Gedächtnis:", e));
  };
  return {
    feed(bytes: Uint8Array) {
      if (!remembers(c)) return void (buf = "");
      buf += dec.decode(bytes, { stream: true });
      if (buf.length > 16384) flush();
      else if (!timer) timer = window.setTimeout(flush, 5000);
    },
    flush,
  };
}

/** Antwort false: die IT gibt die Liste vor. */
export function toggleExclude(c: Connection) {
  if (isFixed("terminal.memoryExclude")) return false;
  const s = termSettings();
  const ex = new Set(s.memoryExclude ?? []);
  if (ex.has(c.id)) ex.delete(c.id);
  else ex.add(c.id);
  saveTermSettings({ ...s, memoryExclude: [...ex] });
  return true;
}

/** Letzter Codeblock der Antwort = vorgeschlagener Befehl (eine Zeile). */
export function suggested(answer: string): string | null {
  const blocks = [...answer.matchAll(/```[a-z]*\n?([\s\S]*?)```/g)];
  const cmd = blocks[blocks.length - 1]?.[1].trim();
  return cmd && !cmd.includes("\n") ? cmd : null;
}

/** Markierten Text erklären lassen; liefert den Befehl, falls der Nutzer ihn übernehmen will. */
export async function explain(text: string, os: string): Promise<string | null> {
  const url = termSettings().aiUrl ?? "";
  const has = url || (await invoke<boolean>("ai_key", { set: false }).catch(() => false));
  if (!has) {
    await tell("Erklären einrichten", "Für «Erklären» braucht Sesam deinen eigenen API-Schlüssel von console.anthropic.com oder die Adresse eines lokalen Modells. Beides unter Einstellungen › Shell › Fehler erklären.");
    return null;
  }
  let answer: string;
  try {
    answer = await invoke<string>("ai_explain", { text, os, lang: lang === "en" ? "en" : "de", model: termSettings().aiModel ?? "", url });
  } catch (e) {
    await tell("Erklären nicht möglich", String(e));
    return null;
  }
  const cmd = suggested(answer);
  const body = answer.replace(/```[a-z]*\n?[\s\S]*?```/g, "").trim();
  if (!cmd) return void (await tell("Erklärung", body)), null;
  return (await ask("Erklärung", `${body}\n\nVorschlag: ${cmd}`, "Befehl übernehmen", "Schliessen")) ? cmd : null;
}

interface Entry {
  t: number;
  c: string;
  n: string;
  x: string;
}

/** Suchen im Gedächtnis: Treffer mit Zeit und Server, Klick zeigt die ganze Ausgabe. */
export function openRecall() {
  const dlg = document.createElement("dialog");
  dlg.className = "multi recall";
  dlg.innerHTML = `<form class="sheet" method="dialog">
      <h2>Shell-Gedächtnis</h2>
      <input type="search" class="recall-q" placeholder="Befehl, Ausgabe oder Server suchen …" autocomplete="off" spellcheck="false" />
      <div class="multi-results recall-hits" aria-live="polite"></div>
      <div class="row actions"><span class="note multi-hint recall-hint"></span><button value="close">Schliessen</button></div>
    </form>`;
  document.body.append(dlg);
  const q = dlg.querySelector<HTMLInputElement>(".recall-q")!;
  const hits = dlg.querySelector<HTMLElement>(".recall-hits")!;
  const hint = dlg.querySelector<HTMLElement>(".recall-hint")!;
  if (!termSettings().memory) hint.textContent = "Ausgeschaltet: Einstellungen › Shell › Gedächtnis.";
  let seq = 0;
  const run = async () => {
    const my = ++seq;
    const list = await invoke<Entry[]>("memory_search", { query: q.value }).catch((e) => (hint.textContent = String(e), []));
    if (my !== seq) return;
    const words = q.value.toLowerCase().split(/\s+/).filter(Boolean);
    hits.replaceChildren(
      ...list.map((e) => {
        const d = document.createElement("details");
        d.className = "multi-group";
        const s = document.createElement("summary");
        const lines = e.x.split("\n");
        const at = Math.max(0, lines.findIndex((l) => words.some((w) => l.toLowerCase().includes(w))));
        s.textContent = `${new Date(e.t).toLocaleString(locale, { dateStyle: "medium", timeStyle: "short" })} · ${e.n} · ${lines[at]?.trim().slice(0, 120) ?? ""}`;
        d.append(s, Object.assign(document.createElement("pre"), { className: "mono", textContent: e.x.trimEnd() }));
        return d;
      }),
    );
    if (!list.length && termSettings().memory) hint.textContent = q.value ? "Nichts gefunden." : "Noch nichts gemerkt.";
    else if (list.length) hint.textContent = list.length >= 100 ? "Die neuesten 100 Treffer." : "";
  };
  let t = 0;
  q.oninput = () => (clearTimeout(t), (t = window.setTimeout(run, 250)));
  dlg.onclose = () => dlg.remove();
  dlg.showModal();
  q.focus();
  void run();
}

if (import.meta.env.DEV) console.assert(suggested("Port belegt.\n```bash\nss -ltnp\n```") === "ss -ltnp" && suggested("nichts") === null, "suggested");
