// App-Sperre (Einstellungen › Sicherheit, `security.lockMinutes`): nach Minuten ohne Bedienung deckt Sesam alle
// Fenster zu; entsperrt wird mit Touch ID/Face ID bzw. Windows Hello. Sitzungen laufen darunter weiter.
import { invoke } from "@tauri-apps/api/core";
import { tr } from "./i18n";
import { ICON, onApple } from "./icons";

const KEY = "sesam.app";
const minutes = () => {
  try {
    return Number(JSON.parse(localStorage.getItem(KEY) ?? "{}").lockMinutes ?? 0) || 0;
  } catch {
    return 0;
  }
};

let last = Date.now();
let cover: HTMLElement | null = null;

const isApple = onApple || /iPad|iPhone/.test(navigator.userAgent) || (navigator.userAgent.includes("Mac") && navigator.maxTouchPoints > 1);
const how = () => (isApple ? tr("Mit Touch ID, Face ID oder dem Gerätepasswort") : navigator.userAgent.includes("Windows") ? tr("Mit Windows Hello") : "");

export function lockNow() {
  if (cover) return;
  (document.activeElement as HTMLElement | null)?.blur();
  cover = document.createElement("div");
  cover.className = "app-lock";
  cover.setAttribute("role", "dialog");
  cover.setAttribute("aria-modal", "true");
  cover.setAttribute("aria-label", tr("Sesam ist gesperrt"));
  const box = document.createElement("div");
  box.className = "app-lock-box";
  const icon = Object.assign(document.createElement("div"), { className: "app-lock-icon", innerHTML: ICON.lock });
  const h = Object.assign(document.createElement("h2"), { textContent: tr("Sesam ist gesperrt") });
  const p = Object.assign(document.createElement("p"), { className: "note", textContent: tr("Offene Sitzungen laufen weiter.") });
  const btn = Object.assign(document.createElement("button"), { type: "button", className: "primary", textContent: tr("Entsperren") });
  const sub = Object.assign(document.createElement("small"), { className: "note", textContent: how() });
  const err = Object.assign(document.createElement("p"), { className: "error" });
  btn.onclick = async () => {
    btn.disabled = true;
    err.textContent = "";
    try {
      // `false`: dieses System kann nicht prüfen (Linux, Windows ohne Hello), die Sperre ist dort ein Sichtschutz
      // (steht so in den Einstellungen).
      await invoke<boolean>("app_unlock");
      unlock();
    } catch (e) {
      err.textContent = String(e);
      btn.disabled = false;
    }
  };
  box.append(icon, h, p, btn, sub, err);
  cover.append(box);
  document.body.append(cover);
  btn.focus();
}

function unlock() {
  cover?.remove();
  cover = null;
  last = Date.now();
}

/** Tasten und Klicks gehen nicht an die Sitzungen darunter, solange gesperrt. */
function guard(e: Event) {
  if (!cover || cover.contains(e.target as Node)) return;
  e.stopPropagation();
  e.preventDefault();
}

export function initAppLock() {
  const seen = () => void (last = Date.now());
  for (const ev of ["pointerdown", "pointermove", "keydown", "wheel", "touchstart"]) addEventListener(ev, (e) => (cover ? guard(e) : seen()), { capture: true, passive: false });
  // shortcut: Tasten, die unter Windows der Tastatur-Hook direkt an RDP gibt, sieht die Seite nicht; Mausbewegung zählt.
  setInterval(() => {
    const m = minutes();
    if (m && !cover && Date.now() - last > m * 60_000) lockNow();
  }, 10_000);
}
