// Aufzeichnungen der Shell abspielen (asciicast v2, src-tauri/src/record.rs). Pausen über zwei Sekunden kürzt der
// Spieler auf zwei Sekunden, Tempo 1×/2×/4×/8×, Schieberegler springt.
import { invoke } from "@tauri-apps/api/core";
import { Terminal } from "@xterm/xterm";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { locale, tr } from "./i18n";
import { ICON } from "./icons";
import { ask, tell } from "./ui";
import { resolveTheme, termSettings } from "./termthemes";
import { enhanceSelect } from "./menu";

interface Entry {
  name: string;
  size: number;
  modified: number;
  title: string;
}

type Ev = [number, string, string];

/** Zeitachse mit gekürzten Pausen. */
export function timeline(events: Ev[], maxIdle = 2): number[] {
  let t = 0;
  let prev = 0;
  return events.map(([at]) => {
    t += Math.max(0, Math.min(at - prev, maxIdle));
    prev = at;
    return t;
  });
}

export function parseCast(text: string): { width: number; height: number; title: string; events: Ev[] } {
  const lines = text.split("\n").filter(Boolean);
  const head = JSON.parse(lines[0] ?? "{}");
  if (head.version !== 2) throw new Error(tr("Keine Aufzeichnung im Format asciicast v2"));
  const events = lines.slice(1).flatMap((l): Ev[] => {
    try {
      const e = JSON.parse(l);
      return Array.isArray(e) && typeof e[0] === "number" && typeof e[2] === "string" ? [e as Ev] : [];
    } catch {
      return []; // abgebrochene letzte Zeile
    }
  });
  return { width: head.width || 80, height: head.height || 24, title: head.title || "", events };
}

const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

export async function playRecording(name: string) {
  const cast = parseCast(await invoke<string>("rec_read", { name }));
  const times = timeline(cast.events);
  const total = times[times.length - 1] ?? 0;
  const dlg = document.createElement("dialog");
  dlg.className = "player";
  dlg.setAttribute("aria-label", tr("Aufzeichnung abspielen"));
  dlg.innerHTML = `<form method="dialog" class="sheet player-sheet">
    <div class="player-head"><h2></h2><small class="note"></small><button type="button" class="tool" value="close" aria-label="${tr("Schliessen")}">${ICON.close}</button></div>
    <div class="player-screen"></div>
    <div class="player-bar">
      <button type="button" class="tool" data-act="play" aria-label="${tr("Abspielen")}"></button>
      <input type="range" min="0" step="0.1" aria-label="${tr("Stelle")}" />
      <span class="note mono" data-pos></span>
      <select aria-label="${tr("Tempo")}"><option value="1">1×</option><option value="2">2×</option><option value="4">4×</option><option value="8">8×</option></select>
    </div></form>`;
  document.body.append(dlg);
  dlg.querySelector("h2")!.textContent = cast.title || name;
  dlg.querySelector(".player-head small")!.textContent = name;
  const screen = dlg.querySelector<HTMLElement>(".player-screen")!;
  const range = dlg.querySelector<HTMLInputElement>("input[type=range]")!;
  const pos = dlg.querySelector<HTMLElement>("[data-pos]")!;
  const speed = dlg.querySelector<HTMLSelectElement>("select")!;
  enhanceSelect(speed);
  const playBtn = dlg.querySelector<HTMLButtonElement>("[data-act=play]")!;
  range.max = String(total);
  const s = termSettings();
  const term = new Terminal({ cols: cast.width, rows: cast.height, disableStdin: true, fontSize: s.fontSize, fontFamily: s.fontFamily || "'JetBrains Mono Variable', 'Cascadia Mono', 'SF Mono', Menlo, Consolas, monospace", theme: resolveTheme(s.theme), scrollback: 5000 });
  term.open(screen);
  screen.style.background = term.options.theme?.background ?? "";
  let i = 0;
  let at = 0;
  let playing = false;
  let raf = 0;
  let prev = 0;
  const show = () => {
    range.value = String(at);
    pos.textContent = `${clock(at)} / ${clock(total)}`;
    playBtn.innerHTML = playing ? "❚❚" : "▶";
    playBtn.setAttribute("aria-label", tr(playing ? "Anhalten" : "Abspielen"));
  };
  const apply = (e: Ev) => {
    if (e[1] === "o") term.write(e[2]);
    else if (e[1] === "r") {
      const [c, r] = e[2].split("x").map(Number);
      if (c > 0 && r > 0) term.resize(c, r);
    }
  };
  const step = (now: number) => {
    at = Math.min(total, at + ((now - prev) / 1000) * Number(speed.value));
    prev = now;
    while (i < cast.events.length && times[i] <= at) apply(cast.events[i++]);
    show();
    if (i >= cast.events.length) return void ((playing = false), show());
    raf = requestAnimationFrame(step);
  };
  const play = () => {
    if (i >= cast.events.length) seek(0);
    playing = true;
    prev = performance.now();
    raf = requestAnimationFrame(step);
    show();
  };
  const pause = () => {
    playing = false;
    cancelAnimationFrame(raf);
    show();
  };
  const seek = (t: number) => {
    term.reset();
    term.resize(cast.width, cast.height);
    i = 0;
    at = t;
    let chunk = "";
    // Bis zur Stelle in einem Rutsch schreiben (schnell auch bei langen Aufzeichnungen).
    while (i < cast.events.length && times[i] <= t) {
      const e = cast.events[i++];
      if (e[1] === "o") chunk += e[2];
      else (term.write(chunk), (chunk = ""), apply(e));
    }
    term.write(chunk);
    show();
  };
  playBtn.onclick = () => (playing ? pause() : play());
  range.oninput = () => seek(Number(range.value));
  dlg.addEventListener("click", (e) => (e.target as HTMLElement).closest("[value=close]") && dlg.close());
  dlg.addEventListener("keydown", (e) => {
    if (e.key === " " && e.target === dlg) (e.preventDefault(), playing ? pause() : play());
  });
  dlg.addEventListener("close", () => {
    cancelAnimationFrame(raf);
    term.dispose();
    dlg.remove();
  });
  dlg.showModal();
  show();
  play();
}

/** Liste der Aufzeichnungen: abspielen, im Ordner zeigen, löschen. */
export async function openRecordings() {
  const list = await invoke<Entry[]>("rec_list").catch(() => [] as Entry[]);
  const dlg = document.createElement("dialog");
  dlg.innerHTML = `<form method="dialog" class="sheet" style="width:min(620px,calc(100vw - 48px))">
    <h2>${tr("Aufzeichnungen")}</h2>
    <p class="note">${tr("Shell-Sitzungen im Format asciicast (wie asciinema), unverschlüsselt auf diesem Gerät.")}</p>
    <div class="certs rec-list"></div>
    <div class="row actions span"><button type="button" data-folder>${tr("Ordner zeigen")}</button><span></span><button type="submit" class="primary">${tr("Fertig")}</button></div></form>`;
  document.body.append(dlg);
  const box = dlg.querySelector<HTMLElement>(".rec-list")!;
  const render = (items: Entry[]) => {
    box.replaceChildren();
    if (!items.length) box.append(Object.assign(document.createElement("p"), { className: "note", textContent: tr("Noch keine Aufzeichnungen. Einschalten unter Einstellungen › Shell › Aufzeichnung.") }));
    for (const e of items) {
      const row = document.createElement("div");
      row.className = "cert-row";
      const text = document.createElement("div");
      const b = Object.assign(document.createElement("b"), { textContent: e.title || e.name });
      const small = Object.assign(document.createElement("small"), { textContent: `${new Date(e.modified).toLocaleString(locale)} · ${(e.size / 1024).toFixed(e.size < 1024 * 100 ? 1 : 0)} KB` });
      text.append(b, small);
      const play = Object.assign(document.createElement("button"), { type: "button", textContent: tr("Abspielen") });
      play.onclick = () => void playRecording(e.name).catch((x) => tell(tr("Nicht abgespielt"), String(x)));
      const del = Object.assign(document.createElement("button"), { type: "button", className: "tool", innerHTML: ICON.trash, title: tr("Löschen") });
      del.setAttribute("aria-label", tr("Löschen"));
      del.onclick = async () => {
        if (!(await ask(tr("Aufzeichnung löschen?"), e.title || e.name, tr("Löschen")))) return;
        await invoke("rec_delete", { name: e.name }).catch((x) => tell(tr("Nicht gelöscht"), String(x)));
        render(await invoke<Entry[]>("rec_list").catch(() => []));
      };
      row.append(text, play, del);
      box.append(row);
    }
  };
  render(list);
  const folderBtn = dlg.querySelector<HTMLButtonElement>("[data-folder]")!;
  // iPad/iPhone: kein Finder; die Dateien liegen im Sesam-Ordner der App.
  folderBtn.hidden = /iPad|iPhone/.test(navigator.userAgent) || (navigator.userAgent.includes("Mac") && navigator.maxTouchPoints > 1);
  folderBtn.onclick = async () => {
    const d = await invoke<string>("rec_dir").catch(() => "");
    if (d) await revealItemInDir(d).catch((x) => tell(tr("Ordner nicht geöffnet"), String(x)));
  };
  dlg.addEventListener("close", () => dlg.remove());
  dlg.showModal();
}

if (import.meta.env?.DEV) {
  const t = timeline([[0.5, "o", "a"], [10, "o", "b"], [10.5, "o", "c"]]);
  console.assert(t.join() === "0.5,2.5,3", "timeline");
  console.assert(parseCast('{"version":2,"width":100,"height":30}\n[1,"o","x"]\n[2,"o"').events.length === 1, "parseCast");
}
