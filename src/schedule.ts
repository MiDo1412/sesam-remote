/** Zeitpläne für Aufgaben und die Vorhersage «Platte voll»: reine Logik ohne Oberfläche (scripts/schedule.test.mjs). */

/** Geplante Aufgabe. Alle Werte als Zeichenfolge, so wie sie auch in settings.json und der Verwaltung stehen. */
export interface Task {
  id?: string;
  name: string;
  command: string;
  /** Nur Server dieser Gruppe; leer = alle mit SSH, ausser `conns` nennt welche. */
  group?: string;
  /** IDs von Verbindungen, durch Komma getrennt. */
  conns?: string;
  /** Standard: täglich. */
  repeat?: "minutes" | "daily" | "weekdays" | "weekly";
  minutes?: string;
  /** HH:MM, Ortszeit dieses Geräts. */
  time?: string;
  /** Wöchentlich: 1 = Montag … 7 = Sonntag. */
  day?: string;
  /** Wann melden: bei Fehlern (Standard), wenn sich die Ausgabe ändert, immer, nie. */
  notify?: "error" | "change" | "always" | "never";
  /** "true": einen verpassten Termin nachholen, sobald Sesam wieder läuft. */
  catchUp?: string;
  /** "true": pausiert. */
  off?: string;
}

const GRACE = 5 * 60_000;
export const taskKey = (t: Task) => t.id || t.name;
const everyMs = (t: Task) => Math.max(5, Math.round(Number(t.minutes)) || 60) * 60_000;
function clock(t: Task): [number, number] {
  const m = /^(\d{1,2}):(\d{2})$/.exec(t.time ?? "");
  return m && Number(m[1]) < 24 && Number(m[2]) < 60 ? [Number(m[1]), Number(m[2])] : [8, 0];
}
function fits(t: Task, d: Date) {
  const iso = d.getDay() || 7;
  return t.repeat === "weekdays" ? iso < 6 : t.repeat === "weekly" ? iso === (Number(t.day) || 1) : true;
}

/** Letzter Termin bis `now` bzw. nächster danach (nicht für «alle … Minuten»). */
function slot(t: Task, now: number, dir: -1 | 1): number {
  const [h, m] = clock(t);
  for (let i = 0; i <= 8; i++) {
    const d = new Date(now);
    d.setDate(d.getDate() + i * dir); // Kalendertag statt 24 Stunden: Sommerzeit
    d.setHours(h, m, 0, 0);
    if (fits(t, d) && (dir < 0 ? d.getTime() <= now : d.getTime() > now)) return d.getTime();
  }
  return dir < 0 ? 0 : Infinity;
}

/** Jetzt fällig? `last`: letzter Lauf (oder erstes Mal gesehen). */
export function isDue(t: Task, last: number, now: number): boolean {
  if (t.off === "true") return false;
  if (t.repeat === "minutes") return now - last >= everyMs(t);
  const due = slot(t, now, -1);
  return due > last && (t.catchUp === "true" || now - due <= GRACE);
}
export function nextRun(t: Task, last: number, now: number): number {
  return t.repeat === "minutes" ? Math.max(now, last + everyMs(t)) : slot(t, now, 1);
}

/** Tage, bis der Wert 100 % erreicht (Ausgleichsgerade); null: zu wenig Verlauf, stabil oder sinkend. Punkte: [Zeit ms, Prozent]. */
export function daysUntilFull(points: [number, number][]): number | null {
  if (points.length < 4) return null;
  const DAY = 86_400_000;
  const end = points[points.length - 1][0];
  if (end - points[0][0] < DAY) return null;
  const xs = points.map(([t]) => (t - end) / DAY);
  const n = points.length;
  const mx = xs.reduce((a, b) => a + b, 0) / n;
  const my = points.reduce((a, [, y]) => a + y, 0) / n;
  const slope = points.reduce((a, [, y], i) => a + (xs[i] - mx) * (y - my), 0) / xs.reduce((a, x) => a + (x - mx) ** 2, 0);
  if (!(slope > 0.05)) return null;
  return Math.max(0, Math.round((100 - (my - slope * mx)) / slope));
}

/** Hinweise, die es vorher nicht gab; Zahlen zählen nicht («Platte zu 91 %» → «92 %» ist nichts Neues). */
export function fresh(before: string[], after: string[]): string[] {
  const norm = (s: string) => s.replace(/[\d.]+/g, "#");
  const old = new Set(before.map(norm));
  return after.filter((s) => !old.has(norm(s)));
}
