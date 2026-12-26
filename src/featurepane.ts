/** Einstellungen › Funktionen: jedes Bedienelement mit `data-feature` schreibt sein Feld in `sesam.features`. */
import { features, saveFeatures, type Features } from "./features";
import { tr } from "./i18n";
import { enhanceSelect } from "./menu";
import { openCloud, sources } from "./cloud";
import { isMobile } from "./titlebar";
import { askNotify, openTasks, tasks } from "./watch";

const $ = (id: string) => document.getElementById(id)!;
const menus = new Map<HTMLSelectElement, { sync(): void }>();

export function initFeaturePane() {
  const f = features();
  for (const el of $("settings-features").querySelectorAll<HTMLInputElement | HTMLSelectElement>("[data-feature]")) {
    const k = el.dataset.feature as keyof Features;
    if (el instanceof HTMLInputElement) {
      el.checked = !!f[k];
      if (k === "serial") el.closest("label")!.hidden = isMobile;
      el.onchange = () => (saveFeatures({ [k]: el.checked }), el.checked && k === "pulseNotify" && void askNotify());
    } else {
      // Vorgabe der IT ausserhalb der Liste (z. B. 45 Minuten): als eigenen Eintrag zeigen.
      const v = String(f[k]);
      if (![...el.options].some((o) => o.value === v)) el.add(new Option(k !== "pulseDisk" ? tr("Alle {} Minuten").replace("{}", v) : `${v} %`, v));
      el.value = v;
      el.onchange = () => {
        saveFeatures({ [k]: Number(el.value) });
        if (k === "pulseMinutes" && Number(el.value) && features().pulseNotify) void askNotify();
      };
      if (!menus.has(el)) menus.set(el, enhanceSelect(el));
      menus.get(el)!.sync();
    }
  }
  const count = () => {
    const n = tasks().length;
    $("settings-tasks-state").textContent = n ? tr(n === 1 ? "1 Aufgabe" : "{} Aufgaben").replace("{}", String(n)) : tr("Noch keine");
  };
  count();
  $("settings-tasks").onclick = () => void openTasks().then(() => document.querySelector("dialog:has(.tasks)")?.addEventListener("close", count));
  const clouds = () => ($("settings-cloud-state").textContent = sources().map((x) => x.name).join(", ") || tr("Noch keine"));
  clouds();
  $("settings-cloud").onclick = () => void openCloud();
  removeEventListener("sesam:cloud", cloudState);
  cloudState = clouds;
  addEventListener("sesam:cloud", cloudState);
}
let cloudState: () => void = () => {};
