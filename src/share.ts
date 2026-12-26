/** Gemeinsame Sitzung: eine Shell per Link zeigen, auf Wunsch mittippen lassen. Leitung und Schlüssel in src-tauri/src/share.rs. */
import { Channel, invoke } from "@tauri-apps/api/core";
import { FitAddon } from "@xterm/addon-fit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { Terminal } from "@xterm/xterm";
import { api, type Connection, type ShellEvent } from "./api";
import { features } from "./features";
import { tr } from "./i18n";
import { ICON } from "./icons";
import { createKeyboard, isTouch, termSequence } from "./osk";
import { sheet } from "./shellsettings";
import { openTab, toolButton, toolSep, type TabCtx, type TabHandle } from "./tabs";
import { resolveTheme, termSettings, themeFont } from "./termthemes";
import { askText, tell } from "./ui";

const NAME = "sesam.shareName";
const FONT = "'JetBrains Mono Variable', 'Cascadia Mono', 'SF Mono', Menlo, Consolas, monospace";

const base64 = (b: Uint8Array) => {
  let s = "";
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
};

// ---------- Teilen ----------

type HostEvent = { kind: "ask"; guest: number; name: string; from: string } | { kind: "input"; guest: number; data: number[] } | { kind: "left"; guest: number };
interface Guest {
  id: number;
  name: string;
  from: string;
  allowed: boolean;
  typing: boolean;
  /** Noch nicht gesendet, in dieser Reihenfolge; `null` = bekommt noch nichts. */
  out: (Uint8Array | { cols: number; rows: number })[] | null;
  busy: boolean;
}

export function createShare(o: { ctx: TabCtx; conn: Connection; local: boolean; term: Terminal; sid: () => string | null; snapshot: () => string }) {
  const { ctx, term } = o;
  let on: { sid: string; link: string } | null = null;
  let guests: Guest[] = [];
  let paint = () => {};
  const btn: HTMLButtonElement = toolButton(ICON.share, "Gemeinsame Sitzung", () => (o.sid() ? open() : void tell("Nicht verbunden", "Teilen lässt sich nur eine laufende Shell.")), { secondary: true });
  const here = () => guests.filter((g) => g.allowed);
  const update = () => {
    btn.classList.toggle("on", !!on);
    btn.hidden = !on; // sonst im Menü «…»; solange geteilt wird, immer sichtbar
    btn.title = on ? tr("Gemeinsame Sitzung ({} dabei)").replace("{}", String(here().length)) : tr("Gemeinsame Sitzung");
    paint();
  };

  async function pump(g: Guest) {
    if (g.busy) return;
    g.busy = true;
    try {
      while (on && g.out?.length) {
        const size = g.out[0] instanceof Uint8Array ? null : (g.out.shift() as { cols: number; rows: number });
        const n = g.out.findIndex((x) => !(x instanceof Uint8Array));
        const parts = g.out.splice(0, n < 0 ? g.out.length : n) as Uint8Array[];
        const data = new Uint8Array(parts.reduce((a, p) => a + p.length, 0));
        let at = 0;
        for (const p of parts) (data.set(p, at), (at += p.length));
        await invoke("share_send", { sid: on.sid, guest: g.id, data: base64(data), cols: size?.cols, rows: size?.rows });
      }
    } catch {
      gone(g.id);
    } finally {
      g.busy = false;
    }
  }
  const push = (x: Uint8Array | { cols: number; rows: number }) => {
    for (const g of guests) if (g.out) (g.out.push(x), void pump(g));
  };
  term.onResize(({ cols, rows }) => push({ cols, rows }));

  function gone(id: number) {
    const g = guests.find((x) => x.id === id);
    if (!g) return;
    guests = guests.filter((x) => x !== g);
    bar(g)?.remove();
    if (g.allowed) ctx.status.textContent = tr("{} ist nicht mehr dabei").replace("{}", g.name);
    update();
  }
  const permit = (g: Guest) => invoke("share_permit", { sid: on!.sid, guest: g.id, allowed: true, typing: g.typing });
  function remove(g: Guest) {
    if (on) void invoke("share_permit", { sid: on.sid, guest: g.id, allowed: false, typing: false }).catch(() => {});
    gone(g.id);
  }
  async function admit(g: Guest) {
    bar(g)?.remove();
    try {
      g.allowed = true;
      await permit(g);
    } catch {
      return gone(g.id);
    }
    // Alles bis hierher steckt im Bild, alles danach kommt hinten an: Beginn der Warteschlange und Marke im selben Zug.
    g.out = [];
    const later = g.out;
    g.busy = true;
    term.write("", () => {
      g.out = [{ cols: term.cols, rows: term.rows }, new TextEncoder().encode(o.snapshot()), ...later];
      g.busy = false;
      void pump(g);
    });
    ctx.status.textContent = tr("{} schaut mit").replace("{}", g.name);
    update();
  }

  // Anfrage als Leiste im Tab statt als Dialog: ein Enter beim Tippen in der Shell soll niemanden zulassen.
  const bars = Object.assign(document.createElement("div"), { className: "share-asks" });
  ctx.pane.append(bars);
  const bar = (g: Guest) => bars.querySelector(`[data-guest="${g.id}"]`);
  function request(g: Guest) {
    const el = Object.assign(document.createElement("div"), { className: "share-ask" });
    el.dataset.guest = String(g.id);
    el.setAttribute("role", "alert");
    const text = Object.assign(document.createElement("span"), { textContent: tr("{} möchte mitschauen").replace("{}", `${g.name} (${g.from})`) });
    const no = Object.assign(document.createElement("button"), { type: "button", textContent: tr("Ablehnen") });
    const yes = Object.assign(document.createElement("button"), { type: "button", className: "primary", textContent: tr("Zulassen") });
    no.onclick = () => remove(g);
    yes.onclick = () => (void admit(g), term.focus());
    el.append(text, no, yes);
    bars.append(el);
    ctx.attention(text.textContent!);
  }

  const onEvent = (e: HostEvent) => {
    if (!on) return;
    if (e.kind === "ask") {
      const g: Guest = { id: e.guest, name: e.name.trim() || tr("Gast"), from: e.from === "127.0.0.1" ? tr("über den Server") : e.from, allowed: false, typing: false, out: null, busy: false };
      guests.push(g);
      request(g);
      update();
    } else if (e.kind === "input") void api.shellWrite(on.sid, new Uint8Array(e.data)).catch(() => {});
    else gone(e.guest);
  };

  async function start() {
    const sid = o.sid();
    if (!sid) return;
    const ch = new Channel<HostEvent>();
    ch.onmessage = onEvent;
    const link = await invoke<string>("share_start", { sid, conn: o.conn.id, name: o.conn.name, onEvent: ch });
    if (sid !== o.sid()) return void invoke("share_stop", { sid }); // inzwischen getrennt
    on = { sid, link };
    update();
  }
  function stop() {
    if (!on) return;
    void invoke("share_stop", { sid: on.sid }).catch(() => {});
    on = null;
    guests = [];
    bars.replaceChildren();
    update();
  }

  function open() {
    const { dlg, form } = sheet("", 520);
    form.classList.add("share");
    paint = () => {
      if (!on) {
        form.innerHTML = `<h2>${tr("Gemeinsame Sitzung")}</h2>
          <p class="note span">${tr("Wer den Link hat und Sesam benutzt, kann um Einlass bitten. Du lässt jede Person einzeln zu und entscheidest, wer tippen darf. Alles ist verschlüsselt und läuft direkt, ohne fremden Server.")}</p>
          <p class="note span">${tr(o.local || !o.conn.sshPort ? "Beide müssen im selben Netz oder VPN sein." : "Der Weg: gleiches Netz oder VPN, sonst über diesen Server, wenn die andere Person dort eine eigene SSH-Anmeldung hat.")}</p>
          <div class="row actions span"><button type="button" data-close>${tr("Abbrechen")}</button><button type="button" class="primary" data-start>${tr("Link erstellen")}</button></div>`;
        form.querySelector<HTMLButtonElement>("[data-start]")!.onclick = async (e) => {
          const b = e.currentTarget as HTMLButtonElement;
          b.disabled = true;
          await start().catch((err) => (dlg.close(), tell("Nicht geteilt", String(err))));
        };
      } else {
        form.innerHTML = `<h2>${tr("Gemeinsame Sitzung")}</h2>
          <label class="span">${tr("Link")}<span class="share-link"><input class="mono" readonly /><button type="button" class="primary" data-copy>${tr("Kopieren")}</button></span>
            <small class="note">${tr("Gilt, bis du die Freigabe beendest oder die Shell schliesst. In Sesam öffnen oder unter «Schnelle Verbindung» einfügen.")}</small></label>
          <div class="certs span"></div>
          <div class="row actions span"><button type="button" class="danger" data-stop>${tr("Freigabe beenden")}</button><button type="button" data-close>${tr("Schliessen")}</button></div>`;
        const link = form.querySelector("input")!;
        link.value = on.link;
        link.onfocus = () => link.select();
        form.querySelector<HTMLButtonElement>("[data-copy]")!.onclick = async (e) => {
          const b = e.currentTarget as HTMLButtonElement;
          await api.clipWrite(link.value).then(() => (b.textContent = tr("Kopiert")), (err) => tell("Nicht kopiert", String(err)));
        };
        form.querySelector<HTMLButtonElement>("[data-stop]")!.onclick = () => (stop(), dlg.close());
        const list = form.querySelector<HTMLElement>(".certs")!;
        if (!guests.length) list.textContent = tr("Noch niemand da");
        for (const g of guests) {
          const row = Object.assign(document.createElement("div"), { className: "cert-row" });
          const who = document.createElement("div");
          who.append(Object.assign(document.createElement("div"), { className: "cert-host", textContent: g.name }), Object.assign(document.createElement("small"), { className: "note", textContent: g.from }));
          const acts = Object.assign(document.createElement("div"), { className: "row-actions" });
          if (g.allowed) {
            const l = Object.assign(document.createElement("label"), { className: "share-type", textContent: tr("Darf tippen") });
            const sw = Object.assign(document.createElement("input"), { type: "checkbox", className: "switch", checked: g.typing });
            sw.onchange = () => {
              g.typing = sw.checked;
              permit(g).catch(() => gone(g.id));
            };
            l.append(sw);
            acts.append(l);
          } else {
            const yes = Object.assign(document.createElement("button"), { type: "button", textContent: tr("Zulassen") });
            yes.onclick = () => void admit(g);
            acts.append(yes);
          }
          const x = Object.assign(document.createElement("button"), { type: "button", className: "tool", title: tr(g.allowed ? "Entfernen" : "Ablehnen") });
          x.setAttribute("aria-label", x.title);
          x.innerHTML = ICON.close;
          x.onclick = () => remove(g);
          acts.append(x);
          row.append(who, acts);
          list.append(row);
        }
      }
      form.querySelector<HTMLButtonElement>("[data-close]")!.onclick = () => dlg.close();
    };
    dlg.addEventListener("close", () => ((paint = () => {}), term.focus()));
    paint();
    dlg.showModal();
  }

  return { btn, feed: (b: Uint8Array) => push(b), stop };
}

// ---------- Mitmachen ----------

const links = new Map<string, { link: string; name: string }>();
let seq = 0;
export const isShareLink = (text: string) => /^\s*sesam:\/\/share\?d=/i.test(text);

/** Aus Link, Schnellverbindung oder Befehlspalette; fragt nach dem eigenen Namen, das ist zugleich die Rückfrage. */
export async function joinShare(link?: string) {
  if (!features().share) return void tell("Gemeinsame Sitzung", "Diese Funktion ist ausgeschaltet (Einstellungen › Funktionen).");
  link ??= (await askText("Gemeinsamer Sitzung beitreten", "Den Link einfügen, den du bekommen hast.", "Weiter")) ?? "";
  if (!link) return;
  let title: string;
  try {
    title = await invoke<string>("share_info", { link });
  } catch (e) {
    return void tell("Nicht beigetreten", String(e));
  }
  const name = await askText(tr("«{}» beitreten?").replace("{}", title), "Unter diesem Namen fragt Sesam bei der anderen Person an. Nur beitreten, wenn du den Link von jemandem hast, den du kennst.", "Beitreten", localStorage.getItem(NAME) ?? "");
  if (name === null) return;
  localStorage.setItem(NAME, name);
  const id = `share:${++seq}`;
  links.set(id, { link, name });
  openTab({ id, name: title, address: tr("Gemeinsame Sitzung"), user: "", group: "", sshPort: null, vncPort: null, rdpPort: null } as unknown as Connection, "shell", true);
}

/** Tab der eingeladenen Person: Grösse und Inhalt bestimmt, wer teilt; die Schrift passt sich dem Fenster an. */
export function guestTab(ctx: TabCtx): TabHandle {
  const { link, name } = links.get(ctx.conn.id) ?? { link: "", name: "" };
  links.delete(ctx.conn.id);
  const status = ctx.status;
  const host = Object.assign(document.createElement("div"), { className: "terminal guest" });
  ctx.pane.prepend(host);
  const term = new Terminal({ scrollback: 10000, allowProposedApi: true, disableStdin: true, macOptionClickForcesSelection: true });
  term.loadAddon(new Unicode11Addon());
  term.unicode.activeVersion = "11";
  const fit = new FitAddon();
  term.loadAddon(fit);
  // Rückfragen des Servers an das Terminal (Typ, Cursor, Farben …) beantwortet nur das Terminal, das teilt: sonst käme
  // jede Antwort doppelt an und stünde als Zeichensalat in der Eingabe.
  for (const id of [{ final: "c" }, { prefix: ">", final: "c" }, { prefix: "=", final: "c" }, { final: "n" }, { prefix: "?", final: "n" }, { intermediates: "$", final: "p" }, { prefix: "?", intermediates: "$", final: "p" }, { final: "t" }, { prefix: ">", final: "q" }]) term.parser.registerCsiHandler(id, () => true);
  term.parser.registerDcsHandler({ intermediates: "$", final: "q" }, () => true);
  for (const n of [4, 10, 11, 12]) term.parser.registerOscHandler(n, (d) => d.includes("?"));
  term.open(host);

  let sid: string | null = null;
  let size: { cols: number; rows: number } | null = null;
  const enc = new TextEncoder();
  /** Schrift so gross, wie Spalten und Zeilen des Teilenden hier Platz haben (höchstens die eigene Grösse). */
  const layout = () => {
    if (!host.clientWidth) return;
    const max = termSettings().fontSize;
    if (!size) return fit.fit();
    let f = max;
    for (; f > 6; f -= 0.5) {
      term.options.fontSize = f;
      const d = fit.proposeDimensions();
      if (!d || (d.cols >= size.cols && d.rows >= size.rows)) break;
    }
    term.options.fontSize = f;
    term.resize(size.cols, size.rows);
  };
  const ro = new ResizeObserver(layout);
  ro.observe(host);
  const applySettings = () => {
    const t = termSettings();
    term.options.theme = resolveTheme(t.theme);
    term.options.fontFamily = t.fontFamily || (themeFont(t.theme) ? `${themeFont(t.theme)}, ${FONT}` : FONT);
    term.options.fontSize = t.fontSize;
    host.style.background = ctx.pane.style.background = term.options.theme?.background ?? "";
    ctx.pane.style.setProperty("--term-fg", term.options.theme?.foreground ?? "");
    layout();
  };
  applySettings();
  void document.fonts.load("13px 'JetBrains Mono Variable'").then(applySettings);
  addEventListener("sesam:terminal-settings", applySettings);
  const scheme = matchMedia("(prefers-color-scheme: dark)");
  scheme.addEventListener("change", applySettings);

  term.onData((d) => {
    if (sid && !term.options.disableStdin && d !== "\x1b[I" && d !== "\x1b[O") void api.shellWrite(sid, enc.encode(d)).catch((e) => (status.textContent = String(e)));
  });
  const copy = () => term.hasSelection() && void api.clipWrite(term.getSelection()).catch(() => {});
  term.attachCustomKeyEventHandler((e) => {
    if (e.type !== "keydown" || !e.ctrlKey || !e.shiftKey || e.key.toLowerCase() !== "c") return true;
    e.preventDefault();
    copy();
    return false;
  });
  const kb = createKeyboard({ pane: ctx.pane, input: term.textarea!, press: (k, m) => term.input(termSequence(k, m, term.modes.applicationCursorKeysMode)) });
  ctx.toolbar.append(
    toolButton(ICON.copy, "Kopieren", copy, { shortcut: "Strg+Umschalt+C" }),
    ...(isTouch() ? [kb.button] : []),
    toolSep(),
    toolButton(ICON.disconnect, "Verlassen", () => ctx.closeSelf(), { text: true }),
  );

  const onEvent = (e: ShellEvent) => {
    if (e.kind === "data") term.write(new Uint8Array(e.data));
    else if (e.kind === "size") {
      size = { cols: e.cols, rows: e.rows };
      layout();
    } else if (e.kind === "typing") {
      if (ctx.pane.dataset.typing === undefined) ctx.setState("connected");
      ctx.pane.dataset.typing = String(e.allowed);
      term.options.disableStdin = !e.allowed;
      term.options.cursorBlink = e.allowed;
      status.textContent = tr(e.allowed ? "Du darfst tippen" : "Du schaust zu");
      ctx.setSub(`${tr("Gemeinsame Sitzung")} · ${tr(e.allowed ? "du darfst tippen" : "du schaust zu")}`);
      if (e.allowed && ctx.isActive()) term.focus();
    } else if (e.kind === "closed") {
      status.textContent = tr(e.reason);
      ctx.setState("closed");
      sid = null;
      term.options.disableStdin = true;
      ctx.setSub(`${tr("Gemeinsame Sitzung")} · ${tr("beendet")}`);
    }
  };
  let closed = false;
  ctx.setSub(tr("Gemeinsame Sitzung"));
  status.textContent = tr("Verbinde …");
  const ch = new Channel<ShellEvent>();
  ch.onmessage = onEvent;
  invoke<string>("share_join", { link, name, onEvent: ch }).then(
    (s) => {
      if (closed) return void api.shellClose(s);
      sid = s;
      if (ctx.pane.dataset.typing === undefined) status.textContent = tr("Warte, bis die andere Person dich zulässt …");
    },
    (e) => {
      status.textContent = String(e);
      ctx.setState("closed");
    },
  );
  return {
    close() {
      closed = true;
      ro.disconnect();
      kb.dispose();
      removeEventListener("sesam:terminal-settings", applySettings);
      scheme.removeEventListener("change", applySettings);
      if (sid) void api.shellClose(sid);
      sid = null;
      term.dispose();
    },
    onHide: () => kb.hide(),
    onShow: () => requestAnimationFrame(() => (layout(), term.focus())),
  };
}
