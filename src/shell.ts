import { createAssistant } from "./assistant";
import { features } from "./features";
import { createShare, guestTab } from "./share";
import { openKube } from "./kube";
import { activeForwards, openForward, openPorts } from "./ports";
import { dropFiles } from "./dropfiles";
import { locale } from "./i18n";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { SerializeAddon } from "@xterm/addon-serialize";
import { openUrl } from "@tauri-apps/plugin-opener";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import "@xterm/xterm/css/xterm.css";
import { api, HOSTKEY_UNKNOWN, shellLabel, shellVia } from "./api";
import { invoke } from "@tauri-apps/api/core";
import { ask, askHostKey, askText, tell } from "./ui";
import { fallbackAnchor, openMenu } from "./menu";
import { ICON } from "./icons";
import { handoffDone, toolButton, toolSep, type TabCtx, type TabHandle } from "./tabs";
import { createKeyboard, isTouch, termSequence } from "./osk";
import { resolveTheme, saveTermSettings, termSettings, themeFont } from "./termthemes";
import { schemeGallery } from "./schemegallery";
import { localProfile, profileTheme, setProfileTheme } from "./terminal";
import { localNetworkText } from "./ubuntu";
import { isMobile, keyLabel } from "./titlebar";
import { explain, recorder, remembers, toggleExclude } from "./recall";
import { saveShellPeek } from "./thumbs";
import { tr } from "./i18n";
import { openSettings } from "./settings";
import { castRecorder, containerAction, containerCommand, containerList, duration, fillPlaceholders, highlighter, looksLikePrompt, plainText, teamSnippets, type Container } from "./shellplus";

const FONT = "'JetBrains Mono Variable', 'Cascadia Mono', 'SF Mono', Menlo, Consolas, monospace";

/** SSH-Shell als Tab. */
/** Alle offenen Shells in diesem Fenster (für «An alle Shells senden»). */
/** Windows: Strg+C/Strg+V wie im Windows-Terminal (Linux bleibt bei Strg+Umschalt+C/V wie GNOME-Terminal). */
const winKeys = !isMobile && navigator.userAgent.includes("Windows");
const allShells = new Set<{ send: (d: string) => unknown; name: string; local: boolean }>();

export function shellTab(ctx: TabCtx): TabHandle {
  const c = ctx.conn;
  if (c.id.startsWith("share:")) return guestTab(ctx); // bei jemandem zu Gast
  // Lokales Terminal (Pseudo-Verbindung «local:…») oder SSH.
  const local = localProfile(c);
  const via = local ? null : shellVia(c);
  const ssh = !local && via !== "telnet" && via !== "serial";
  let baseSub = local ? "" : ssh ? `SSH · ${c.user}@${c.address}:${c.sshPort}` : via === "telnet" ? `Telnet · ${c.address}:${c.telnetPort} · ${tr("unverschlüsselt")}` : shellLabel(c);
  ctx.setSub(local ? `Lokal · ${local.name} · ${local.cwd || "Benutzerordner"}` : baseSub);
  if (local && !local.cwd) void api.localHome().then((h) => ctx.setSub(`Lokal · ${local.name} · ${h}`)).catch(() => {});
  const status = ctx.status;
  status.textContent = "Verbinde …";

  const host = Object.assign(document.createElement("div"), { className: "terminal" });
  ctx.pane.prepend(host);
  const s = termSettings();
  const term = new Terminal({
    cursorBlink: true,
    // Verlauf zum Zurückscrollen (Standard wären 1000 Zeilen); gehaltene Shells schreiben dank tmux-Einstellung auch hierhin.
    scrollback: 10000,
    fontFamily: s.fontFamily || FONT,
    fontSize: s.fontSize,
    theme: resolveTheme(s.theme),
    allowProposedApi: true,
    // Wenn ein Programm die Maus übernimmt (tmux, vim): mit gedrückter ⌥ bzw. Umschalttaste trotzdem normal markieren.
    macOptionClickForcesSelection: true,
  });
  // OSC 52: Programme (tmux mit set-clipboard, vim, ssh-Kopierhilfen) legen Text in die Zwischenablage dieses Rechners.
  // Nur mit «Gemeinsame Zwischenablage» der Verbindung und nur, solange Sesam vorne ist: sonst könnte der Server
  // unbemerkt einen Befehl in die Zwischenablage legen, der später lokal eingefügt wird (security-review-2026-11-11, S-10).
  term.parser.registerOscHandler(52, (data) => {
    const text = osc52Text(data);
    if (text != null && ctx.conn.sharedClipboard !== false && document.hasFocus() && ctx.isActive()) api.clipWrite(text).catch(() => {});
    return true;
  });
  const fit = new FitAddon();
  const search = new SearchAddon();
  term.loadAddon(fit);
  term.loadAddon(search);
  // Emoji und breite Zeichen richtig breit (Unicode 11), Links mit Strg+Klick im Browser öffnen.
  term.loadAddon(new Unicode11Addon());
  term.unicode.activeVersion = "11";
  // Adressen auf dem Server selbst (localhost:3000 …) öffnet der Türöffner über SSH, alles andere der Browser.
  term.loadAddon(new WebLinksAddon((ev, uri) => (ev.ctrlKey || ev.metaKey) && (ssh && localAddress(uri) ? void door(uri) : /^https?:\/\//.test(uri) && void openUrl(uri))));
  const serialize = new SerializeAddon();
  term.loadAddon(serialize);
  term.open(host);
  // GPU-Zeichnung (schneller bei viel Ausgabe); ohne WebGL oder nach Verlust des Kontexts zurück zum Standard.
  // Nur in Chromium (WebView2 unter Windows): in WebKit (macOS, iPad, Linux) sprang die Schrift beim Markieren
  // und der Cursor am «$» war verzerrt (Glyphen aus dem Canvas anders gross als gemessen).
  const chromium = /Chrome\/|Edg\//.test(navigator.userAgent);
  if (chromium) try {
    const gl = new WebglAddon();
    gl.onContextLoss(() => gl.dispose());
    term.loadAddon(gl);
  } catch {}
  if (isTouch()) touchScroll(host);
  const hl = highlighter(term);
  const cast = castRecorder(c, term);
  term.onResize(({ cols, rows }) => cast.resize(cols, rows));
  // Rollbalken nur zeigen, wenn es Verlauf gibt (sonst stand er als volle Leiste rechts).
  const scrollbarState = () => host.classList.toggle("no-scroll", term.buffer.active.baseY === 0);
  term.onWriteParsed(scrollbarState);
  term.onResize(scrollbarState);
  scrollbarState();

  let sid: string | null = null;
  const enc = new TextEncoder();
  // Eingabe vor «verbunden» (Tippen während «Verbinde …», Antworten auf Terminal-Abfragen der ersten Ausgabe) nicht
  // wegwerfen, sondern wie ein echtes Terminal puffern und nach dem Verbinden senden: sonst fehlte oft der erste
  // Buchstabe («sudo» kam als «udo» an).
  let early = ctx.extra?.typed ?? ""; // auch was vor dem Öffnen des Tabs getippt wurde (terminal.ts)
  const rec = recorder(c);
  const send = (text: string) => {
    if (!sid) return void (early = (early + text).slice(-4096));
    return api.shellWrite(sid, enc.encode(text)).catch((e) => (status.textContent = String(e)));
  };
  const flushEarly = () => {
    const t = early;
    early = "";
    if (t) void send(t);
  };
  const refit = () => {
    if (!host.clientWidth) return; // versteckter Tab
    fit.fit();
    if (sid) api.shellResize(sid, term.cols, term.rows).catch(() => {});
  };
  const ro = new ResizeObserver(refit);
  ro.observe(host);
  // «An alle Shells senden»: Eingabe geht zusätzlich an alle anderen offenen Shells (wie Broadcast im Windows Terminal).
  // Lokale Terminals bleiben aussen vor: ein Befehl für die Server soll nie auf diesem Rechner laufen.
  const me = { send, name: c.name, local: !!local };
  allShells.add(me);
  const targets = () => [...allShells].filter((s) => s !== me && !s.local);
  term.onData((d) => {
    if (d.includes("\r")) enterAt ||= Date.now();
    send(d);
    if (broadcast) for (const s of targets()) s.send(d);
  });

  // Einstellungen wirken sofort auf offene Shells.
  const applySettings = () => {
    const t = termSettings();
    const theme = local ? profileTheme(local, t.theme) : t.theme; // lokal: Design je Profil (Standard: Systemvorbild)
    term.options.theme = resolveTheme(theme);
    term.options.fontSize = t.fontSize;
    term.options.fontFamily = local?.font || t.fontFamily || (themeFont(theme) ? `${themeFont(theme)}, ${FONT}` : FONT);
    // Ganze Fläche (Rand, Statuszeile, Bildlaufleiste) in der Farbe des Schemas, kein Schwarz.
    const bg = term.options.theme?.background ?? "";
    host.style.background = ctx.pane.style.background = bg;
    ctx.pane.style.setProperty("--term-fg", term.options.theme?.foreground ?? "");
    refit();
  };
  applySettings();
  // Gebündelte Monospace-Schrift lädt erst bei Bedarf: danach Zeichengrösse neu messen. Gleiche fontFamily setzen misst
  // nicht neu (xterm reagiert nur auf Änderungen); mit der Breite der Ersatzschrift waren Zeilen zu viele und die
  // untersten verschwanden hinter dem Rand, bis man die Fenstergrösse änderte.
  const remeasure = () => {
    const f = term.options.fontFamily ?? FONT;
    term.options.fontFamily = "monospace";
    term.options.fontFamily = f;
    refit();
  };
  void document.fonts.load("13px 'JetBrains Mono Variable'").then(() => (applySettings(), remeasure()));
  document.fonts.addEventListener("loadingdone", remeasure);
  addEventListener("sesam:terminal-settings", applySettings);
  const scheme = matchMedia("(prefers-color-scheme: dark)");
  scheme.addEventListener("change", applySettings);

  // Ordner/Dateien aus Explorer/Finder aufs Terminal ziehen: Pfad einfügen (wie Windows Terminal).
  const quote = (p: string) => (/[\s'"&()]/.test(p) ? (local?.command.toLowerCase().includes("cmd") ? `"${p}"` : `'${p.replace(/'/g, "'\\''")}'`) : p);
  // Fern-Shell: Dateien kommen in den aktuellen Ordner der Shell (OSC 7) bzw. nach Rückfrage, dann der Pfad in die Zeile.
  let cwd = "";
  term.parser.registerOscHandler(7, (data) => {
    try {
      const u = new URL(data);
      if (u.protocol === "file:") {
        cwd = decodeURIComponent(u.pathname);
        dispatchEvent(new CustomEvent("sesam:shell-cwd", { detail: { conn: c.id, path: cwd } }));
      }
    } catch {}
    return true;
  });
  const unlistenDrop = getCurrentWebview().onDragDropEvent(async (ev) => {
    if (ev.payload.type !== "drop" || !ctx.isActive() || !sid) return;
    await dropPaths(ev.payload.paths);
  });
  // iPad: aus «Dateien» auf die Shell ziehen
  dropFiles(ctx.pane, () => ctx.isActive() && !!sid && ssh, (paths) => dropPaths(paths));
  async function dropPaths(paths: string[]) {
    if (!sid) return;
    if (local) {
      send(paths.map(quote).join(" "));
      return term.focus();
    }
    if (!ssh) return void tell("Nicht hochgeladen", "Über Telnet und die serielle Schnittstelle gibt es keine Dateiübertragung.");
    const s = sid;
    const dir = cwd || (await askText("Wohin hochladen?", `Den aktuellen Ordner der Shell kennt Sesam nicht (die Shell meldet ihn nicht). Ordner auf ${c.name}; leer = Home.`, "Hochladen", ""));
    if (dir === null) return;
    status.textContent = `Lade ${paths.length} Element(e) hoch …`;
    try {
      const done = await api.shellUpload(s, paths, dir);
      status.textContent = `Hochgeladen nach ${dir || "Home"}`;
      send(done.map(quote).join(" "));
    } catch (e) {
      status.textContent = `Nicht hochgeladen: ${e}`;
    }
    term.focus();
  }

  // ---------- Türöffner: lokale Dienste des Servers über SSH im Browser ----------
  const hint = navigator.userAgent.includes("Mac") ? "⌘-Klick" : "Strg+Klick";
  if (ssh)
    term.registerLinkProvider({
      provideLinks(y, done) {
        // shortcut: Spalten = Zeichen, bei breiten Zeichen davor stimmt der Bereich nicht ganz; umgebrochene Zeilen nicht erkannt.
        const line = term.buffer.active.getLine(y - 1)?.translateToString(true) ?? "";
        const links = [...line.matchAll(LOCAL_RE)].map((m) => ({
          range: { start: { x: m.index! + 1, y }, end: { x: m.index! + m[0].length, y } },
          text: m[0],
          decorations: { underline: true, pointerCursor: true },
          activate: (ev: MouseEvent, text: string) => void ((ev.metaKey || ev.ctrlKey) && door(text)),
          hover: () => (status.textContent = `${hint} öffnet ${m[0]} von ${c.name} über SSH im Browser`),
          leave: () => (status.textContent = ""),
        }));
        done(links.length ? links : undefined);
      },
    });
  let lastDoor = 0;
  async function door(text: string) {
    const a = localAddress(text);
    if (!a || !sid || Date.now() - lastDoor < 600) return; // beide Link-Erkenner melden denselben Klick
    lastDoor = Date.now();
    try {
      const port = await openForward(sid, a.v6 ? "::1" : "127.0.0.1", a.port);
      const url = `${a.https ? "https" : "http"}://127.0.0.1:${port}${a.path}`;
      status.textContent = `Tür offen: ${text} auf ${c.name} → ${url}`;
      await openUrl(url);
      void refreshDoors();
    } catch (e) {
      status.textContent = `Tür nicht geöffnet: ${e}`;
    }
  }
  const doorsBtn: HTMLButtonElement = toolButton(ICON.tunnel, "Ports und Tunnel", () => void (sid ? openPorts(sid, c, () => void refreshDoors()) : tell("Nicht verbunden", "Die Liste kommt vom Server; bitte zuerst verbinden.")), { secondary: true });
  async function refreshDoors() {
    const n = sid ? (await activeForwards(sid).catch(() => [])).length : 0;
    doorsBtn.classList.toggle("on", n > 0);
    doorsBtn.title = n ? tr("Ports und Tunnel ({} offen)").replace("{}", String(n)) : tr("Ports und Tunnel");
  }

  // ---------- Wecker: melden, wenn eine Shell im Hintergrund klingelt oder ein langer Befehl fertig ist ----------
  let enterAt = 0; // erste Eingabe mit Enter seit der letzten Eingabeaufforderung
  let quietTimer = 0;
  let watch: { done?: boolean; text?: string } | null = null;
  let tail = "";
  const outDec = new TextDecoder();
  const away = () => !ctx.isActive() || !document.hasFocus();
  const ring = (text: string) => {
    status.textContent = `${c.name}: ${text}`;
    ctx.attention(text);
    bellBtn.classList.toggle("on", !!watch);
  };
  term.onBell(() => termSettings().notify !== false && away() && ring(tr("Die Shell hat sich gemeldet.")));
  const checkDone = () => {
    const b = term.buffer.active;
    if (!enterAt || b.type !== "normal" || !looksLikePrompt(b.getLine(b.baseY + b.cursorY)?.translateToString(true) ?? "")) return;
    const took = Date.now() - enterAt;
    enterAt = 0;
    if (watch?.done) {
      watch = null;
      ring(tr("Fertig nach {}").replace("{}", duration(took)));
    } else if (termSettings().notify !== false && took > 15_000 && away()) ring(tr("Fertig nach {}").replace("{}", duration(took)));
  };
  function onOutput(bytes: Uint8Array) {
    if (watch?.text) {
      tail = (tail + plainText(outDec.decode(bytes, { stream: true }))).slice(-4000);
      if (tail.toLowerCase().includes(watch.text.toLowerCase())) {
        const t = watch.text;
        watch = null;
        tail = "";
        ring(tr("«{}» ist erschienen").replace("{}", t));
      }
    }
    clearTimeout(quietTimer);
    quietTimer = window.setTimeout(checkDone, 1200);
  }
  const bellMenu = async () => {
    const v = await openMenu(bellBtn, [
      { value: "done", label: "Melden, wenn der Befehl fertig ist", checked: !!watch?.done, section: "Wecker" },
      { value: "text", label: watch?.text ? `Melden bei «${watch.text}»` : "Melden, wenn ein Text erscheint …", checked: !!watch?.text },
      ...(watch ? [{ value: "off", label: "Nicht mehr melden", icon: ICON.close, separator: true }] : []),
    ]);
    if (v === "done") watch = watch?.done ? null : { done: true };
    else if (v === "text") {
      const t = await askText("Melden, wenn ein Text erscheint", "Sesam meldet sich, sobald dieser Text in der Ausgabe steht, auch wenn du in einem anderen Tab oder Programm bist. Gross-/Kleinschreibung egal.", "Melden", watch?.text ?? "");
      if (t?.trim()) [watch, tail] = [{ text: t.trim() }, ""];
    } else if (v === "off") watch = null;
    if (watch?.done && !enterAt) enterAt = Date.now(); // schon laufender Befehl
    bellBtn.classList.toggle("on", !!watch);
    bellBtn.setAttribute("aria-pressed", String(!!watch));
    if (v) status.textContent = watch?.done ? "Sesam meldet sich, wenn der Befehl fertig ist." : watch?.text ? `Sesam meldet sich bei «${watch.text}».` : "";
    term.focus();
  };
  const bellBtn: HTMLButtonElement = toolButton(ICON.bell, "Wecker", () => void bellMenu(), { secondary: true });

  // ---------- Container-Türen (Docker, Podman) ----------
  const containers = async () => {
    // Steht der Knopf im Menü «…», hängt das Menü dort; die Vorgabe gilt nur während des Klicks, darum gleich merken.
    const anchor = contBtn.getClientRects().length ? contBtn : (fallbackAnchor ?? contBtn);
    if (!sid) return tell("Nicht verbunden", "Die Liste kommt vom Server; bitte zuerst verbinden.");
    status.textContent = tr("Suche Container …");
    const l = await containerList(sid).catch((e) => (tell("Container nicht gelesen", String(e)), null));
    status.textContent = "";
    if (!l) return;
    if (!l.containers.length)
      return tell(
        "Keine Container",
        l.none
          ? tr("Auf {} gibt es weder Docker noch Podman.").replace("{}", c.name)
          : l.denied.length
            ? tr("{} ist da, lässt diesen Benutzer aber nicht zu. Den Benutzer in die Gruppe «docker» aufnehmen oder sudo ohne Passwort erlauben.").replace("{}", l.denied.join(", "))
            : tr("Auf {} gibt es keine Container.").replace("{}", c.name),
      );
    const up = l.containers.filter((x) => x.running);
    const down = l.containers.filter((x) => !x.running);
    const item = (x: Container, i: number, section: string) => ({ value: x.name, label: x.name, shortcut: x.image.length > 28 ? `${x.image.slice(0, 27)}…` : x.image, icon: ICON.container, section: i ? undefined : section });
    const pick = await openMenu(anchor, [...up.map((x, i) => item(x, i, tr("Laufen"))), ...down.map((x, i) => item(x, i, tr("Gestoppt")))]);
    const x = l.containers.find((y) => y.name === pick);
    if (!x) return term.focus();
    const v = await openMenu(anchor, [
      { value: "shell", label: "Shell im Container", icon: ICON.shell, disabled: !x.running, section: `${x.name} · ${x.status}` },
      { value: "logs", label: "Protokoll verfolgen", icon: ICON.viewList },
      { value: "restart", label: "Neu starten", icon: ICON.refresh, disabled: !x.running, separator: true },
      x.running ? { value: "stop", label: "Stoppen", icon: ICON.close } : { value: "start", label: "Starten", icon: ICON.refresh },
    ]);
    if (v === "shell" || v === "logs") ctx.openTab("shell", true, { command: containerCommand(x, v) });
    else if (v === "restart" || v === "stop" || v === "start") {
      if (v !== "start" && !(await ask(`${x.name} ${v === "stop" ? tr("stoppen") : tr("neu starten")}?`, tr("Der Container auf {} unterbricht dabei kurz seinen Dienst.").replace("{}", c.name), v === "stop" ? "Stoppen" : "Neu starten"))) return term.focus();
      status.textContent = `${x.name}: ${v} …`;
      await containerAction(sid, x, v).then(() => (status.textContent = `${x.name}: ${tr("erledigt")}`)).catch((e) => (status.textContent = `${x.name}: ${e}`));
    }
    term.focus();
  };
  const contBtn: HTMLButtonElement = toolButton(ICON.container, "Container", () => void containers(), { secondary: true, shortcut: "Docker, Podman" });

  const kubeBtn = toolButton(ICON.kube, "Kubernetes", () => {
    if (!local && !sid) return void tell("Nicht verbunden", "Die Liste kommt vom Server; bitte zuerst verbinden.");
    void openKube(local ? "" : sid!, c, (command) => ctx.openTab("shell", true, { command }), (t) => (status.textContent = t));
  }, { secondary: true });

  // ---------- Werkzeugleiste ----------
  const copy = () => {
    const sel = term.getSelection();
    if (sel) api.clipWrite(sel);
    term.focus();
  };
  const paste = async () => {
    const t = await api.clipRead().catch(() => "");
    if (t) term.paste(t);
    term.focus();
  };
  const font = (d: number) => {
    const t = termSettings();
    saveTermSettings({ ...t, fontSize: Math.max(8, Math.min(32, t.fontSize + d)) });
  };
  // Suchleiste über dem Terminal (bleibt offen): Enter sucht nach oben, Umschalt+Enter nach unten, Esc schliesst.
  const findBar = Object.assign(document.createElement("div"), { className: "term-find", hidden: true });
  const findInput = Object.assign(document.createElement("input"), { type: "search", placeholder: "Im Verlauf suchen", spellcheck: false });
  findInput.setAttribute("aria-label", "Im Verlauf suchen");
  const findCount = Object.assign(document.createElement("span"), { className: "note" });
  const findOpts = { caseSensitive: false, decorations: { matchOverviewRuler: "#888", activeMatchColorOverviewRuler: "#f80", activeMatchBorder: "#f80" } };
  const findGo = (up: boolean) => findInput.value && (up ? search.findPrevious(findInput.value, findOpts) : search.findNext(findInput.value, findOpts));
  search.onDidChangeResults(({ resultIndex, resultCount }) => (findCount.textContent = !findInput.value ? "" : resultCount ? `${resultIndex + 1} von ${resultCount}` : "Nicht gefunden"));
  const closeFind = () => {
    findBar.hidden = true;
    search.clearDecorations();
    findCount.textContent = "";
    term.focus();
  };
  findInput.oninput = () => (findInput.value ? findGo(true) : (search.clearDecorations(), (findCount.textContent = "")));
  findInput.onkeydown = (e) => {
    if (e.key === "Enter") (e.preventDefault(), findGo(!e.shiftKey));
    else if (e.key === "Escape") (e.preventDefault(), e.stopPropagation(), closeFind());
  };
  findBar.append(
    findInput,
    findCount,
    toolButton(ICON.up, "Weiter oben", () => findGo(true), { compact: true }),
    toolButton(ICON.down, "Weiter unten", () => findGo(false), { compact: true }),
    toolButton(ICON.close, "Suche schliessen", closeFind, { compact: true }),
  );
  host.before(findBar);
  const find = () => {
    findBar.hidden = false;
    findInput.focus();
    findInput.select();
  };
  let broadcast = false;
  const broadcastBtn: HTMLButtonElement = toolButton(ICON.span, "An alle Shells senden", () => {
    broadcast = !broadcast;
    broadcastBtn.classList.toggle("on", broadcast);
    broadcastBtn.setAttribute("aria-pressed", String(broadcast));
    ctx.pane.classList.toggle("broadcasting", broadcast);
    broadcastBanner.hidden = !broadcast;
    broadcastBanner.textContent = `Achtung: Was du tippst, geht auch an ${targets().length} weitere SSH-Shell(s) (lokale Terminals nicht).`;
    status.textContent = broadcast ? "Eingabe geht an alle SSH-Shells." : "";
    term.focus();
  }, { secondary: true });
  const broadcastBanner = Object.assign(document.createElement("div"), { className: "broadcast-banner", hidden: true });
  broadcastBanner.setAttribute("role", "alert");
  host.before(broadcastBanner);
  // Im lokalen Terminal gibt es nichts zu verteilen.
  broadcastBtn.hidden = !!local;
  // Textbausteine je Verbindung (lokal gespeichert, keine Passwörter hinein).
  const snipKey = `sesam.snippets.${c.id.startsWith("local:") ? "local" : c.id}`;
  const snippets = async () => {
    let list: string[] = [];
    try {
      list = JSON.parse(localStorage.getItem(snipKey) ?? "[]");
    } catch {}
    // Bausteine für alle Verbindungen (Einstellungen › Shell, auch von der IT), danach die eigenen dieser Verbindung.
    const team = local ? [] : teamSnippets(c);
    const short = (t: string) => (t.length > 60 ? `${t.slice(0, 57)}…` : t);
    const v = await openMenu(snipBtn, [
      ...team.map((t, i) => ({ value: `t${i}`, label: t.name || short(t.text), shortcut: t.name ? short(t.text.split("\n")[0]).slice(0, 30) : undefined, section: i ? undefined : tr("Für alle Verbindungen") })),
      ...list.map((t, i) => ({ value: String(i), label: short(t), section: i || !team.length ? undefined : c.name, separator: i === 0 && team.length > 0 })),
      { value: "new", label: "Neuer Textbaustein …", separator: list.length + team.length > 0 },
      ...(list.length ? [{ value: "clear", label: "Eigene dieser Verbindung löschen" }] : []),
      { value: "manage", label: "Bausteine für alle verwalten …", icon: ICON.settings },
    ]);
    const run = async (text: string) => {
      const filled = await fillPlaceholders(text, c);
      // «\n» am Ende (eigene) oder echter Zeilenumbruch (für alle) führt aus.
      if (filled !== null) send(filled.replace(/\\n$/, "\r").replace(/\r?\n/g, "\r"));
    };
    if (v === "new") {
      const t = await askText("Neuer Textbaustein", "Text oder Befehl, der mit einem Klick in die Shell geht. «\\n» am Ende führt ihn aus, {{Name}} fragt beim Einfügen nach einem Wert. Keine Passwörter speichern.", "Sichern");
      if (t) localStorage.setItem(snipKey, JSON.stringify([...list, t]));
    } else if (v === "clear") localStorage.removeItem(snipKey);
    else if (v === "manage") void openSettings("shell");
    else if (v?.startsWith("t")) await run(team[Number(v.slice(1))].text);
    else if (v !== null) await run(list[Number(v)]);
    term.focus();
  };

  // «Darstellung»: Galerie als Aufklappfeld; Darüberfahren zeigt das Schema sofort in dieser Shell.
  let pop: HTMLElement | null = null;
  const closePop = () => {
    if (!pop) return;
    pop.remove();
    pop = null;
    applySettings(); // Vorschau zurücknehmen
    removeEventListener("pointerdown", outside, true);
    term.focus();
  };
  const outside = (e: Event) => {
    if (pop && !pop.contains(e.target as Node) && !schemeBtn.contains(e.target as Node)) closePop();
  };
  const schemeBtn: HTMLButtonElement = toolButton(ICON.font, "Darstellung", () => {
    if (pop) return closePop();
    pop = document.createElement("div");
    pop.className = "scheme-pop";
    pop.setAttribute("role", "dialog");
    pop.setAttribute("aria-label", "Darstellung der Shell");
    const head = document.createElement("div");
    head.className = "scheme-pop-head";
    const title = document.createElement("h3");
    title.textContent = "Farbschema";
    const smaller = Object.assign(document.createElement("button"), { type: "button", textContent: "A−", title: "Schrift kleiner (Strg+-)" });
    const bigger = Object.assign(document.createElement("button"), { type: "button", textContent: "A+", title: "Schrift grösser (Strg++)" });
    smaller.onclick = () => font(-1);
    bigger.onclick = () => font(1);
    head.append(title, smaller, bigger);
    const gallery = schemeGallery(
      local ? profileTheme(local, termSettings().theme) : termSettings().theme,
      (id) => {
        // Lokal: Design dieses Profils; SSH: Design aus den Einstellungen.
        if (local) setProfileTheme(local.id, id);
        else saveTermSettings({ ...termSettings(), theme: id });
        closePop();
      },
      (id) => {
        if (!id) return applySettings();
        term.options.theme = resolveTheme(id);
        host.style.background = ctx.pane.style.background = term.options.theme.background ?? "";
      },
    );
    pop.append(head, gallery);
    // Mit Klammern: ein on…-Handler, der `false` liefert, bricht die Taste ab (die Suche bekam darum keine Buchstaben).
    pop.onkeydown = (e) => {
      if (e.key === "Escape") (e.stopPropagation(), closePop());
    };
    document.body.append(pop);
    // Steht «Darstellung» im Menü «…», hängt das Fenster an «…».
    const r = (schemeBtn.offsetParent ? schemeBtn : (ctx.toolbar.querySelector('[data-tool="Weitere Aktionen"]') ?? schemeBtn)).getBoundingClientRect();
    pop.style.top = `${r.bottom + 6}px`;
    pop.style.right = `${Math.max(8, innerWidth - r.right)}px`;
    addEventListener("pointerdown", outside, true);
    gallery.querySelector<HTMLElement>("[aria-checked=true]")?.focus();
  }, { secondary: true });
  // Bildschirmtastatur: xterm-Eingabefeld plus Zusatztasten (Esc, Strg, Pfeile, F-Tasten).
  const snipBtn = toolButton(ICON.typeClipboard, "Textbausteine", () => void snippets(), { secondary: true });
  const kb = createKeyboard({ pane: ctx.pane, input: term.textarea!, press: (k, m) => term.input(termSequence(k, m, term.modes.applicationCursorKeysMode)) });
  const assistant = features().assistant ? createAssistant({ host, term, conn: c, local: !!local, send }) : null;
  const share = features().share ? createShare({ ctx, conn: c, local: !!local, term, sid: () => sid, snapshot: () => bufferText() }) : null;
  ctx.toolbar.append(
    toolButton(ICON.plus, "Neue Shell", () => ctx.openTab("shell", true), { shortcut: "Strg+Umschalt+T", secondary: true }),
    toolSep(),
    toolButton(ICON.copy, "Kopieren", copy, { shortcut: winKeys ? "Strg+C" : "Strg+Umschalt+C" }),
    toolButton(ICON.typeClipboard, "Einfügen", paste, { shortcut: winKeys ? "Strg+V" : "Strg+Umschalt+V", secondary: true }),
    toolButton(ICON.search, "Suchen", find, { shortcut: "Strg+Umschalt+F" }),
    broadcastBtn,
    snipBtn,
    bellBtn,
    ...(assistant ? [toolButton(ICON.assistant, "Assistent", () => assistant.toggle(), { secondary: true, shortcut: "Strg+Umschalt+J" })] : []),
    ...(share ? [share.btn] : []),
    ...(!ssh ? [] : [...(features().ports ? [doorsBtn] : []), ...(features().containers ? [contBtn] : [])]),
    ...(features().kubernetes && (local || ssh) ? [kubeBtn] : []),
    ...(local || ssh ? [] : [toolButton(ICON.disconnect, "Unterbrechung senden", () => sid && void invoke("line_break", { sid }).catch((e) => (status.textContent = String(e))), { secondary: true, shortcut: "BREAK" })]),
    ...(!ssh ? [] : [toolButton(ICON.shell, "Gehaltene Sitzungen", () => void heldSessions(), { secondary: true, shortcut: "tmux auf dem Server" })]),
    toolButton(ICON.eye, "Gedächtnis für diese Verbindung ein/aus", () => {
      status.textContent = !toggleExclude(c) ? "Von der IT vorgegeben" : remembers(c) ? "Ausgaben dieser Verbindung kommen ins Gedächtnis." : termSettings().memory ? "Ausgaben dieser Verbindung werden nicht gemerkt." : "Das Gedächtnis ist in den Einstellungen ausgeschaltet.";
    }, { secondary: true }),
    schemeBtn,
    ...(isTouch() ? [kb.button] : []),
    toolSep(),
    local ? toolButton(ICON.close, "Schliessen", () => ctx.closeSelf(), { text: true }) : toolButton(ICON.disconnect, "Trennen", () => ctx.closeSelf(), { text: true }),
  );
  // Rechtsklick: Sesams eigenes Menü statt des Menüs der Webansicht («Schreibrichtung», «Weitere Tools») und statt des
  // Menüs von Programmen, die die Maus übernehmen (z. B. tmux mit «Split», «Kill»).
  const stopRight = (e: MouseEvent) => e.button === 2 && e.stopPropagation();
  host.addEventListener("mousedown", stopRight, true);
  host.addEventListener("mouseup", stopRight, true);
  host.addEventListener("contextmenu", async (e) => {
    e.preventDefault();
    e.stopPropagation();
    const sel = term.hasSelection();
    // Einstellung «Rechtsklick kopiert die Markierung» (wie PuTTY): sofort kopieren statt Menü.
    if (sel && termSettings().rightClickCopy) return void (copy(), term.clearSelection());
    const v = await openMenu(host, [
      { value: "copy", label: "Kopieren", icon: ICON.copy, shortcut: keyLabel(winKeys ? "Strg+C" : "Strg+Umschalt+C"), disabled: !sel },
      { value: "paste", label: "Einfügen", icon: ICON.typeClipboard, shortcut: keyLabel(winKeys ? "Strg+V" : "Strg+Umschalt+V") },
      { value: "all", label: "Alles auswählen" },
      { value: "find", label: "Suchen …", icon: ICON.search, shortcut: keyLabel("Strg+Umschalt+F"), separator: true },
      { value: "clear", label: "Verlauf leeren" },
      { value: "explain", label: "Erklären …", icon: ICON.question, disabled: !sel, separator: true },
    ]);
    if (v === "explain") {
      const cmd = await explain(term.getSelection(), local ? navigator.platform : c.os ?? "");
      if (cmd) send(cmd); // ohne Enter: erst prüfen, dann selbst abschicken
    }
    if (v === "copy") copy();
    else if (v === "paste") void paste();
    else if (v === "all") term.selectAll();
    else if (v === "find") void find();
    else if (v === "clear") term.clear();
    term.focus();
  });
  // Tastenkürzel wie in Terminal-Apps (Strg+C ohne Umschalt bleibt beim Server). Windows wie Windows-Terminal:
  // Strg+C kopiert, wenn etwas markiert ist (sonst Abbruch wie gewohnt), Strg+V fügt ein (statt ^V zu senden).
  term.attachCustomKeyEventHandler((e) => {
    if (e.type !== "keydown" || !e.ctrlKey || e.altKey) return true; // Strg+Alt = AltGr (@, {, [ …)
    const k = e.key.toLowerCase();
    // Selbst erledigte Kürzel: ohne preventDefault fügt die Webansicht danach ein zweites Mal ein.
    const done = (f: () => unknown) => (e.preventDefault(), void f(), false);
    if (e.shiftKey && k === "c") return done(copy);
    if (e.shiftKey && k === "v") return done(paste);
    if (winKeys && !e.shiftKey && k === "c" && term.hasSelection()) return done(() => (copy(), term.clearSelection()));
    if (winKeys && !e.shiftKey && k === "v") return done(paste);
    if (e.shiftKey && k === "f") return void find(), false;
    if (e.shiftKey && k === "j" && assistant) return void assistant.toggle(), false;
    if (e.shiftKey && k === "t") return ctx.openTab("shell", true), false;
    if (!e.shiftKey && (k === "+" || k === "=")) return font(1), false;
    if (!e.shiftKey && k === "-") return font(-1), false;
    return true;
  });

  // ---------- Rechner: Raspberry Pi, Temperatur, Unterspannung ----------
  // Einmal nach dem Verbinden, dann jede Minute, solange der Tab sichtbar ist (vcgencmd nur auf Raspberry Pi OS).
  let hostTimer = 0;
  const watchHost = async () => {
    clearTimeout(hostTimer);
    const s = sid;
    if (!s) return;
    if (ctx.isActive()) {
      const p = await api.shellProbe(s).catch(() => null);
      if (!p || s !== sid) return;
      const pi = p.model.startsWith("Raspberry Pi");
      if (pi || p.osId === "ubuntu") void api.connSetOs(c.id, pi ? "raspberry" : "ubuntu").then((changed) => changed && dispatchEvent(new CustomEvent("sesam:library-changed"))).catch(() => {});
      const parts = [baseSub, pi ? p.model.replace(/ Rev [\d.]+$/, "") : "", p.temp != null ? `${Math.round(p.temp)} °C` : "", p.undervoltNow ? "⚠ Unterspannung" : p.undervoltSinceBoot ? "Unterspannung seit dem Start" : ""];
      ctx.setSub(parts.filter(Boolean).join(" · "));
      if (!pi && p.temp == null) return; // nichts zu beobachten
    }
    hostTimer = window.setTimeout(watchHost, 60_000);
  };

  // ---------- Gehaltene Shell (tmux) ----------
  /** Nach dem ersten Abbruch einer laufenden Shell einmal anbieten, sie künftig auf dem Server zu halten. */
  const offerHold = async () => {
    const key = `sesam.holdAsked.${c.id}`;
    if (!ssh || c.persistShell === "tmux" || c.id.startsWith("quick-") || localStorage.getItem(key)) return;
    localStorage.setItem(key, "1");
    if (!(await ask("Shell auf dem Server halten?", `Die Verbindung zu ${c.name} ist abgebrochen. Mit tmux auf dem Server läuft die Shell dort weiter, und Sesam hängt sie beim Neuverbinden wieder an; laufende Befehle gehen nicht verloren. Sesam installiert dafür nichts; fehlt tmux, läuft die Shell wie bisher.`, "Künftig halten", "Nein danke"))) return;
    await api.connSetPersist(c.id, true).catch(() => {});
    c.persistShell = "tmux";
    dispatchEvent(new CustomEvent("sesam:library-changed"));
  };
  /** Gehaltene Sesam-Sitzungen auf diesem Server auflisten und einzelne beenden. */
  const heldSessions = async () => {
    if (!sid) return tell("Nicht verbunden", "Die Liste kommt vom Server; bitte zuerst verbinden.");
    const list = await api.shellHeldList(sid).catch((e) => (tell("Nicht gelesen", String(e)), null));
    if (!list) return;
    if (!list.length) return tell("Gehaltene Sitzungen", "Auf diesem Server läuft keine von Sesam gehaltene Sitzung (oder tmux fehlt).");
    for (const [name, attached, created] of list) {
      const when = created ? new Date(created * 1000).toLocaleString(locale) : "?";
      if (await ask(name, `Gestartet ${when}${attached ? ", gerade angehängt" : ", nicht angehängt (verwaist)"}. Beenden schliesst die Sitzung samt laufenden Befehlen.`, "Beenden", "Weiter")) {
        await api.shellHeldKill(sid, name).catch((e) => tell("Nicht beendet", String(e)));
      }
    }
  };

  // ---------- Verbinden ----------
  let startedOnce = false;
  const connect = async () => {
    refit();
    if (ctx.isActive()) term.focus(); // schon während «Verbinde …» tippen können
    const onEvent = (e: Parameters<Parameters<typeof api.shellOpen>[4]>[0]) => {
      if (e.kind === "data") {
        const bytes = new Uint8Array(e.data);
        term.write(bytes);
        share?.feed(bytes);
        rec.feed(bytes);
        if (!local) cast.feed(bytes);
        onOutput(bytes);
      }
      else if (e.kind === "note") status.textContent = e.text;
      else if (e.kind === "closed") {
        cast.end();
        share?.stop();
        status.textContent = e.reason;
        ctx.setState("closed");
        void offerHold();
      }
    };
    let trust: string | null = null;
    let mosh = ssh && c.mosh && features().mosh;
    let note = "";
    for (;;) {
      try {
        const at = ctx.extra?.attach;
        if (at) {
          // Laufende Shell aus einem anderen Fenster: bisherigen Text zeigen, dann weiter.
          if (typeof at.state === "string") term.write(at.state);
          await api.shellAttach(at.sid, onEvent);
          sid = at.sid;
          handoffDone(at.token);
          api.shellResize(sid, term.cols, term.rows).catch(() => {});
        } else if (local) sid = await api.termOpen(local, term.cols || 80, term.rows || 24, onEvent);
        else if (!ssh) sid = await api.lineOpen(c.id, via!, term.cols || 80, term.rows || 24, onEvent);
        else if (mosh) sid = await api.moshOpen(c.id, term.cols || 80, term.rows || 24, trust, onEvent);
        else sid = await api.shellOpen(c.id, term.cols || 80, term.rows || 24, trust, onEvent, ctx.slot());
        status.textContent = note;
        if (ssh && !at) ctx.setSub((baseSub = `${mosh ? "Mosh" : "SSH"} · ${c.user}@${c.address}:${c.sshPort}`));
        flushEarly();
        // Vorgegebener Befehl (z. B. Setup-Script): getippt, der Benutzer sieht und bestätigt alles im Terminal.
        if (ctx.extra?.command && !at) setTimeout(() => send(ctx.extra!.command!), 400);
        // «Beim Verbinden ausführen» der Verbindung; gehaltene Shells (tmux) nur beim ersten Verbinden des Tabs, sonst
        // liefe es beim Wiederanhängen in die laufende Sitzung.
        // shortcut: eine gehaltene Sitzung aus einem früheren Tab bekommt die Zeilen trotzdem; erkennen hiesse tmux vorher fragen.
        else if (!at && ssh && c.startupCommand?.trim() && (c.persistShell !== "tmux" || !startedOnce)) {
          const lines = c.startupCommand.split("\n").map((l) => l.trim()).filter(Boolean);
          setTimeout(() => send(lines.join("\r") + "\r"), 400);
        }
        startedOnce = true;
        ctx.setState("connected");
        if (ctx.isActive()) term.focus();
        if (ssh) void (watchHost(), refreshDoors());
      } catch (e) {
        const msg = String(e);
        if (msg.startsWith("MOSH:")) {
          mosh = false;
          note = `Ohne Mosh, über SSH: ${tr(msg.slice(5))}`;
          continue;
        }
        if (trust === null && msg.startsWith(HOSTKEY_UNKNOWN)) {
          trust = await askHostKey(c.address, msg);
          if (trust) continue;
          status.textContent = "Verbindung abgebrochen: Server nicht bestätigt.";
        } else status.textContent = localNetworkText(msg, c.address) ?? `Keine Verbindung: ${msg}`;
        early = ""; // nicht später an eine andere Sitzung schicken
        ctx.setState("closed");
      }
      break;
    }
  };
  void connect();

  let handedOff = false;
  /** Sichtbarer Inhalt samt Verlauf (letzte 2000 Zeilen) für die Übergabe, mit Farben und Attributen. */
  const bufferText = () => serialize.serialize({ scrollback: 2000 });
  return {
    reconnect() {
      share?.stop();
      if (sid) api.shellClose(sid); // schliesst auch die Türen
      sid = null;
      doorsBtn.classList.remove("on");
      term.write("\r\n\x1b[2m— Neu verbinden —\x1b[0m\r\n");
      void connect();
    },
    autoReconnect: !local && via !== "serial",
    handoff: () => (sid ? { sid, state: bufferText() } : null),
    release() {
      handedOff = true;
      this.close();
    },
    close() {
      if (!local && !c.id.startsWith("quick")) {
        const b = term.buffer.active;
        const end = b.baseY + b.cursorY;
        const lines: string[] = [];
        for (let i = Math.max(0, end - 11); i <= end; i++) lines.push(b.getLine(i)?.translateToString(true) ?? "");
        saveShellPeek(c.id, lines);
      }
      share?.stop();
      rec.flush();
      cast.end();
      hl.dispose();
      clearTimeout(quietTimer);
      clearTimeout(hostTimer);
      ro.disconnect();
      kb.dispose();
      closePop();
      allShells.delete(me);
      removeEventListener("sesam:terminal-settings", applySettings);
      unlistenDrop.then((u) => u());
      scheme.removeEventListener("change", applySettings);
      if (sid && !handedOff) api.shellClose(sid);
      sid = null;
      document.fonts.removeEventListener("loadingdone", remeasure);
      term.dispose();
    },
    onHide: () => kb.hide(),
    onShow() {
      requestAnimationFrame(() => {
        refit();
        term.focus();
      });
    },
  };
}

/** Text aus einer OSC-52-Nachricht («c;BASE64», Ziel beliebig); null bei Abfrage («?») oder kaputten Daten. Max. 1 MB. */
export function osc52Text(data: string): string | null {
  const b64 = data.slice(data.indexOf(";") + 1);
  if (!b64 || b64 === "?" || b64.length > 1_400_000) return null;
  try {
    return new TextDecoder().decode(Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)));
  } catch {
    return null;
  }
}

if (import.meta.env?.DEV) {
  console.assert(osc52Text("c;R3LDvGV6aQ==") === "Grüezi" && osc52Text("c;?") === null && osc52Text("c;%%") === null, "osc52Text");
}

/** Adressen, die auf dem Server selbst gemeint sind: localhost, 127.0.0.1, 0.0.0.0, [::1], [::] mit Port, optional mit http(s):// und Pfad. */
export const LOCAL_RE = /(?:https?:\/\/)?(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):\d{1,5}(?:\/[^\s"'<>)\]]*)?/g;

export function localAddress(text: string): { port: number; v6: boolean; https: boolean; path: string } | null {
  const m = /^(https?:\/\/)?(localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\]):(\d{1,5})(\/.*)?$/.exec(text.trim());
  const port = m ? Number(m[3]) : 0;
  if (!m || port < 1 || port > 65535) return null;
  return { port, v6: m[2].startsWith("["), https: m[1] === "https://", path: m[4] ?? "/" };
}

/** Touch: Wischen scrollt mit Schwung wie eine iOS-Liste. Als Mausrad an xterm, das daraus je nach Lage den Verlauf,
 *  Pfeiltasten (less, vim) oder Mausrad für das Programm macht. Kurzes Tippen bleibt Tippen (Tastatur, Markieren). */
function touchScroll(host: HTMLElement) {
  let y = 0, t = 0, v = 0, moved = false, raf = 0;
  const wheel = (dy: number) => host.querySelector(".xterm-screen")?.dispatchEvent(new WheelEvent("wheel", { deltaY: dy, deltaMode: 0, bubbles: true, cancelable: true }));
  host.addEventListener("touchstart", (e) => {
    cancelAnimationFrame(raf);
    if (e.touches.length !== 1) return;
    [y, t, v, moved] = [e.touches[0].clientY, e.timeStamp, 0, false];
  }, { passive: true });
  host.addEventListener("touchmove", (e) => {
    if (e.touches.length !== 1) return;
    const ny = e.touches[0].clientY;
    const dy = y - ny;
    if (!moved && Math.abs(dy) < 8) return;
    moved = true;
    e.preventDefault();
    v = 0.7 * (dy / Math.max(1, e.timeStamp - t)) + 0.3 * v; // px je ms
    [y, t] = [ny, e.timeStamp];
    wheel(dy);
  }, { passive: false });
  host.addEventListener("touchend", () => {
    if (!moved || Math.abs(v) < 0.1) return;
    let last = performance.now();
    const step = (now: number) => {
      const dt = now - last;
      last = now;
      v *= Math.pow(0.95, dt / 16); // Schwung klingt wie bei iOS in gut einer Sekunde aus
      if (Math.abs(v) < 0.02) return;
      wheel(v * dt);
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
  });
}
