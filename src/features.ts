/** Schalter und Werte der Zusatzfunktionen (Einstellungen › Funktionen, `sesam.features`); alle auch per IT vorgebbar. */
export interface Features {
  /** Server-Puls: Zustand von selbst prüfen, alle … Minuten; 0 = nur auf Knopfdruck. */
  pulseMinutes: number;
  /** Ab so viel Prozent braucht die Platte Aufmerksamkeit. */
  pulseDisk: number;
  pulseNotify: boolean;
  /** Geplante Aufgaben ausführen. */
  tasks: boolean;
  /** Knöpfe und Befehle der Shell. */
  containers: boolean;
  kubernetes: boolean;
  ports: boolean;
  /** Konsole ohne SSH. */
  telnet: boolean;
  serial: boolean;
  mosh: boolean;
  /** Maschinen aus der Cloud als Verbindungen, abgleichen alle … Minuten; 0 = nur auf Knopfdruck. */
  cloud: boolean;
  cloudMinutes: number;
  /** Shell per Link teilen und mitmachen. */
  share: boolean;
  assistant: boolean;
  /** Verbindungen, deren letzte Shell-Zeilen der Assistent mitlesen darf (IDs). */
  assistantRead: string[];
}
export const FEATURES = "sesam.features";
const BASE: Features = { pulseMinutes: 0, pulseDisk: 90, pulseNotify: true, tasks: true, containers: true, kubernetes: true, ports: true, telnet: true, serial: true, mosh: true, cloud: true, cloudMinutes: 60, share: true, assistant: true, assistantRead: [] };

export function features(): Features {
  try {
    const v = { ...BASE, ...JSON.parse(localStorage.getItem(FEATURES) ?? "{}") } as Features;
    // Vorgaben der IT kommen als Zeichenfolge («30»).
    return { ...v, pulseMinutes: Number(v.pulseMinutes) || 0, pulseDisk: Number(v.pulseDisk) || 90, cloudMinutes: Number(v.cloudMinutes) || 0, assistantRead: Array.isArray(v.assistantRead) ? v.assistantRead : [] };
  } catch {
    return BASE;
  }
}
export function saveFeatures(v: Partial<Features>) {
  localStorage.setItem(FEATURES, JSON.stringify({ ...features(), ...v }));
  dispatchEvent(new CustomEvent("sesam:features"));
}
