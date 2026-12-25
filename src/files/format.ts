// Kleine Helfer und Typen der Dateiansicht (Grösse, Datum, Dateityp, Rechte).
import { locale } from "../i18n";
import type { Entry, Listing } from "../api";

export const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = "") => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

const num = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 });
export function formatSize(n: number) {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let i = -1;
  do {
    n /= 1024;
    i++;
  } while (n >= 1024 && i < units.length - 1);
  return `${num.format(n)} ${units[i]}`;
}

export function formatDate(secs: number | null) {
  if (secs === null) return "";
  const d = new Date(secs * 1000);
  const now = new Date();
  const time = d.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === now.toDateString()) return `${new Intl.RelativeTimeFormat(locale, { numeric: "auto" }).format(0, "day")}, ${time}`;
  return d.toLocaleDateString(locale, { day: "numeric", month: "short", ...(d.getFullYear() !== now.getFullYear() && { year: "numeric" }) });
}

export type Side = "local" | "remote";

export type SortKey = "name" | "size" | "date";

/** Dateityp grob nach Endung, für das Symbol in der Liste. */
export function fileKind(name: string, dir: boolean) {
  if (dir) return "dir";
  const ext = name.toLowerCase().split(".").pop() ?? "";
  if (["png", "jpg", "jpeg", "gif", "webp", "svg", "heic", "bmp"].includes(ext)) return "img";
  if (["zip", "gz", "tgz", "xz", "bz2", "7z", "rar", "zst", "tar"].includes(ext)) return "zip";
  if (["pdf"].includes(ext)) return "pdf";
  if (["sh", "ps1", "py", "js", "ts", "rs", "go", "c", "h", "cpp", "java", "rb", "php", "json", "yml", "yaml", "toml", "conf", "ini", "service", "html", "css", "xml"].includes(ext)) return "code";
  if (["csv", "tsv", "xls", "xlsx", "numbers", "ods"].includes(ext)) return "table";
  if (["mp3", "wav", "flac", "m4a", "ogg", "mp4", "mov", "mkv", "avi", "webm"].includes(ext)) return "media";
  if (["md", "txt", "log", "rtf", "doc", "docx", "odt", "pages"].includes(ext)) return "txt";
  return "file";
}

// Symbole je Typ (Ordner bzw. Blatt mit Eselsohr), Farbe über die Klasse (--kind-*).
const FOLDER = `<svg viewBox="0 0 20 16" width="18" height="15" aria-hidden="true"><path d="M1 3.5A1.5 1.5 0 0 1 2.5 2h4.6l1.8 1.8h8.6A1.5 1.5 0 0 1 19 5.3v8.2a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 1 13.5z" fill="currentColor"/><path d="M1 6h18" stroke="#fff" stroke-opacity=".35"/></svg>`;
const SHEET = `<svg viewBox="0 0 16 20" width="14" height="17" aria-hidden="true"><path d="M2.5 1h7.3L14 5.2v12.3a1.5 1.5 0 0 1-1.5 1.5h-10A1.5 1.5 0 0 1 1 17.5v-15A1.5 1.5 0 0 1 2.5 1z" fill="currentColor"/><path d="M9.8 1v3.7a.5.5 0 0 0 .5.5H14" fill="#fff" fill-opacity=".45"/></svg>`;
/** Symbol-Element für einen Eintrag der Dateiliste. */
export function fileIcon(name: string, dir: boolean) {
  const kind = fileKind(name, dir);
  const s = el("span", `icon ${kind}`);
  s.innerHTML = kind === "dir" ? FOLDER : SHEET;
  return s;
}

export interface Pane {
  side: Side;
  root: HTMLElement;
  body: HTMLElement;
  pathEl: HTMLElement;
  listing: Listing | null;
  selected: Set<string>;
  /** Ausgangspunkt für Umschalt-Klick und die Zeile mit dem Tastatur-Fokus. */
  anchor: string | null;
  cursor: string | null;
  /** Suche in Unterordnern: Treffer mit relativem Pfad; `token` bricht eine alte Suche ab. */
  deepOn: boolean;
  deep: Entry[] | null;
  token: number;
  /** iPad: Tippen wählt dazu/weg (Häkchen). */
  selectMode: boolean;
  /** Pfad-Trenner der Seite. */
  sep: string;
  sort: SortKey;
  desc: boolean;
  hidden: boolean;
  filter: string;
  /** Verlauf für Zurück/Vorwärts. */
  back: string[];
  fwd: string[];
  nav: { back: HTMLButtonElement; fwd: HTMLButtonElement; up: HTMLButtonElement };
  /** Freier Platz am Ort (unten in der Werkzeugzeile). */
  free?: HTMLElement;
  /** Ergebnis von «Im Inhalt suchen»: Treffer mit relativem Pfad. */
  found?: { q: string; entries: Entry[] } | null;
}

/** 0o755 → «rwxr-xr-x» (mit d für Ordner). */
export function permText(m: number, dir: boolean) {
  const r = [6, 3, 0].map((s) => ["r", "w", "x"].map((ch, i) => ((m >> (s + 2 - i)) & 1 ? ch : "-")).join("")).join("");
  return (dir ? "d" : "-") + r;
}
