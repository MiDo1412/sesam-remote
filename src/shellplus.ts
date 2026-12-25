// Zusätze der Shell (docs/hilfe/komfort.md): Leuchtstift, Wecker, Container-Türen, Textbausteine fürs Team,
// Aufzeichnung. Jede Einstellung steht auch in der Konfigurationsdatei und in der Sesam-Verwaltung (policy.rs KEYS).
import type { IDecoration, IDisposable, Terminal } from "@xterm/xterm";
import { invoke } from "@tauri-apps/api/core";
import type { Connection } from "./api";
import { termSettings } from "./termthemes";
import { askText, tell } from "./ui";
import { tr } from "./i18n";

// ---------- Leuchtstift ----------

export interface HlRule {
  /** Regulärer Ausdruck (ohne Schrägstriche), Gross-/Kleinschreibung egal. */
  pattern: string;
  /** red, yellow, green, blue, magenta, cyan: Farbe aus dem Schema der Shell. */
  color: string;
}

export const DEFAULT_RULES: HlRule[] = [
  { pattern: "\\b(error|errors|failed|failure|fatal|panic|denied|refused|exception|traceback|critical|fehler|fehlgeschlagen|verweigert)\\b", color: "red" },
  { pattern: "\\b(warn|warning|warnings|deprecated|timeout|timed out|warnung|veraltet)\\b", color: "yellow" },
  { pattern: "\\b(success|successful|successfully|passed|active \\(running\\)|healthy|erfolgreich)\\b", color: "green" },
];

export const HL_COLORS = ["red", "yellow", "green", "blue", "magenta", "cyan"] as const;

/** Regeln aus den Einstellungen; ungültige Ausdrücke fallen still weg (die Einstellungen melden sie beim Eingeben). */
export function compileRules(rules: HlRule[]): { re: RegExp; color: string }[] {
  return rules.flatMap((r) => {
    try {
      return r.pattern ? [{ re: new RegExp(r.pattern, "gi"), color: r.color }] : [];
    } catch {
      return [];
    }
  });
}

/** `#rrggbb` aus zwei Farben gemischt (xterm-Dekorationen kennen nur dieses Format). */
export function mix(a: string, b: string, t: number): string {
  const p = (h: string) => {
    const m = /^#?([0-9a-f]{6})/i.exec(h);
    const n = m ? parseInt(m[1], 16) : 0;
    return [n >> 16, (n >> 8) & 255, n & 255];
  };
  const [x, y] = [p(a), p(b)];
  return "#" + x.map((v, i) => Math.round(v + (y[i] - v) * t).toString(16).padStart(2, "0")).join("");
}

/** Treffer in neuen Zeilen farbig hinterlegen. Nur der normale Puffer (nicht vim, less, htop im Vollbild). */
export function highlighter(term: Terminal): IDisposable {
  const decos: IDecoration[] = [];
  let rules = compileRules(termSettings().highlightRules ?? DEFAULT_RULES);
  let last: ReturnType<Terminal["registerMarker"]> | undefined; // letzte geprüfte Zeile (wandert mit, wenn der Verlauf vorne kürzt)
  let timer = 0;
  const scan = () => {
    timer = 0;
    const s = termSettings();
    const b = term.buffer.active;
    if (s.highlight === false || b.type !== "normal" || !rules.length) return;
    const cursor = b.baseY + b.cursorY;
    // Die Zeile mit dem Cursor ist vielleicht noch nicht fertig (Eingabe, Fortschritt): erst prüfen, wenn sie oben ist.
    let y = last && !last.isDisposed && last.line >= 0 ? last.line + 1 : Math.max(0, cursor - term.rows);
    y = Math.max(y, cursor - 2000);
    if (y >= cursor) return;
    const theme = term.options.theme ?? {};
    const bg = theme.background ?? "#000000";
    for (; y < cursor; y++) {
      const text = b.getLine(y)?.translateToString(true) ?? "";
      if (!text.trim()) continue;
      for (const r of rules) {
        r.re.lastIndex = 0;
        for (const m of text.matchAll(r.re)) {
          if (!m[0]) break;
          const fg = (theme as Record<string, string | undefined>)[r.color] ?? "#ff5555";
          const marker = term.registerMarker(y - cursor);
          // shortcut: Spalte = Zeichenindex; vor breiten Zeichen (Emoji, CJK) sitzt die Markierung versetzt.
          const d = marker && term.registerDecoration({ marker, x: m.index!, width: Math.min(m[0].length, term.cols - m.index!), backgroundColor: mix(bg, fg, 0.28), layer: "bottom" });
          if (d) decos.push(d);
        }
      }
    }
    last?.dispose();
    last = term.registerMarker(-1);
    // Höchstens 800 Markierungen: älteste weg (der Verlauf ist ohnehin weit oben).
    while (decos.length > 800) decos.shift()!.dispose();
  };
  const sub = term.onWriteParsed(() => void (timer ||= window.setTimeout(scan, 120)));
  const onSettings = () => (rules = compileRules(termSettings().highlightRules ?? DEFAULT_RULES));
  addEventListener("sesam:terminal-settings", onSettings);
  return {
    dispose() {
      clearTimeout(timer);
      sub.dispose();
      removeEventListener("sesam:terminal-settings", onSettings);
      for (const d of decos) d.dispose();
      last?.dispose();
    },
  };
}

// ---------- Wecker ----------

/** Sieht die letzte Zeile wie eine Eingabeaufforderung aus? (bash, zsh, fish, PowerShell, root) */
export const looksLikePrompt = (line: string) => /(?<!\d)[$#%>❯›»]$/.test(line.trimEnd()) && line.length < 300;

/** Text ohne Steuersequenzen, für «Melden, wenn … erscheint». */
export const plainText = (s: string) => s.replace(/\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b[@-_]/g, "");

export const duration = (ms: number) => {
  const s = Math.round(ms / 1000);
  return s < 90 ? tr("{} Sekunden").replace("{}", String(s)) : s < 5400 ? tr("{} Minuten").replace("{}", String(Math.round(s / 60))) : tr("{} Stunden").replace("{}", (s / 3600).toFixed(1));
};

// ---------- Container-Türen ----------

export interface Container {
  engine: "docker" | "podman";
  sudo: boolean;
  name: string;
  image: string;
  status: string;
  running: boolean;
}
export interface Listing {
  containers: Container[];
  denied: string[];
  none: boolean;
}
export const containerList = (sid: string) => invoke<Listing>("shell_containers", { sid });
export const containerAction = (sid: string, c: Container, action: "start" | "stop" | "restart") =>
  invoke<void>("shell_container_action", { sid, engine: c.engine, sudo: c.sudo, name: c.name, action });

/** Befehl, den die neue Shell tippt: bash, sonst sh im Container; mit sudo, wenn der Server es so verlangt. */
export function containerCommand(c: Container, what: "shell" | "logs"): string {
  const pre = c.sudo ? "sudo " : "";
  // Name kommt nur so vom Server (containers.rs valid_name); hier noch einmal prüfen, er landet in einer Shell.
  if (!/^[A-Za-z0-9][A-Za-z0-9_.-]*$/.test(c.name)) throw new Error("Ungültiger Containername");
  return what === "shell"
    ? `${pre}${c.engine} exec -it ${c.name} sh -c 'command -v bash >/dev/null && exec bash || exec sh'\r`
    : `${pre}${c.engine} logs -f --tail 200 ${c.name}\r`;
}

// ---------- Textbausteine fürs Team ----------

export interface Snippet {
  name: string;
  text: string;
  /** Nur für Verbindungen dieser Gruppe bzw. mit diesem System (leer = alle). */
  group?: string;
  os?: string;
}

/** Bausteine aus den Einstellungen (eigene oder von der IT), passend zu dieser Verbindung. */
export function teamSnippets(c: Connection): Snippet[] {
  try {
    const all = JSON.parse(localStorage.getItem("sesam.snippets") ?? "[]") as Snippet[];
    return all.filter((s) => s && typeof s.text === "string" && (!s.group || s.group === c.group) && (!s.os || s.os === c.os || (s.os === "linux" && ["ubuntu", "raspberry"].includes(c.os))));
  } catch {
    return [];
  }
}

export function saveTeamSnippets(list: Snippet[]) {
  localStorage.setItem("sesam.snippets", JSON.stringify(list));
}

/** Platzhalter {{Name}} der Reihe nach abfragen; null = abgebrochen. Eingebaute: {{user}}, {{host}}, {{name}}. */
export async function fillPlaceholders(text: string, c: Connection): Promise<string | null> {
  const known: Record<string, string> = { user: c.user, host: c.address, name: c.name };
  const asked: Record<string, string> = {};
  for (const m of text.matchAll(/\{\{\s*([^}]{1,40}?)\s*\}\}/g)) {
    const k = m[1];
    if (k in known || k in asked) continue;
    const v = await askText(k, tr("Wert für «{}» in diesem Textbaustein.").replace("{}", k), tr("Einfügen"));
    if (v === null) return null;
    asked[k] = v;
  }
  return text.replace(/\{\{\s*([^}]{1,40}?)\s*\}\}/g, (_, k: string) => known[k] ?? asked[k] ?? "");
}

// ---------- Aufzeichnung (asciicast v2) ----------

/** Zeichnet die Ausgabe einer Shell auf; schreibt alle zwei Sekunden in die Datei. */
export function castRecorder(c: Connection, term: Terminal) {
  let name = "";
  let start = 0;
  let buf = "";
  let timer = 0;
  let full = false;
  const dec = new TextDecoder();
  const flush = () => {
    clearTimeout(timer);
    timer = 0;
    if (!buf || !name) return;
    const lines = buf;
    buf = "";
    void invoke<boolean>("rec_append", { name, lines, days: termSettings().recordDays ?? 30 })
      .then((ok) => (full ||= !ok))
      .catch((e) => {
        full = true;
        void tell(tr("Aufzeichnung angehalten"), String(e));
      });
  };
  const begin = () => {
    const d = new Date();
    const p = (n: number) => String(n).padStart(2, "0");
    const slug = c.name.normalize("NFKD").replace(/[^A-Za-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 60) || "shell";
    name = `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}-${slug}.cast`;
    start = performance.now();
    buf = JSON.stringify({ version: 2, width: term.cols, height: term.rows, timestamp: Math.floor(Date.now() / 1000), title: c.name, env: { TERM: "xterm-256color" } }) + "\n";
    full = false;
  };
  return {
    get active() {
      return !!name;
    },
    feed(bytes: Uint8Array) {
      if (!termSettings().record || full) return;
      if (!name) begin();
      const t = ((performance.now() - start) / 1000).toFixed(3);
      buf += `[${t},"o",${JSON.stringify(dec.decode(bytes, { stream: true }))}]\n`;
      if (buf.length > 256 * 1024) flush();
      else timer ||= window.setTimeout(flush, 2000);
    },
    resize(cols: number, rows: number) {
      if (name) buf += `[${((performance.now() - start) / 1000).toFixed(3)},"r","${cols}x${rows}"]\n`;
    },
    /** Neue Datei beim nächsten Verbinden. */
    end() {
      flush();
      name = "";
    },
  };
}

if (import.meta.env?.DEV) {
  console.assert(mix("#000000", "#ffffff", 0.5) === "#808080", "mix");
  console.assert(looksLikePrompt("mike@pi:~$ ") && looksLikePrompt("root@x:/# ") && looksLikePrompt("PS C:\\Users\\m> ") && looksLikePrompt("~ ❯ ") && !looksLikePrompt("Downloading 45%"), "prompt");
  console.assert(plainText("\x1b[31mFehler\x1b[0m\x1b]0;titel\x07 da") === "Fehler da", "plain");
  console.assert(compileRules([{ pattern: "(", color: "red" }, { pattern: "ok", color: "green" }]).length === 1, "rules");
  console.assert(containerCommand({ engine: "docker", sudo: true, name: "web", image: "", status: "", running: true }, "logs") === "sudo docker logs -f --tail 200 web\r", "cmd");
}
