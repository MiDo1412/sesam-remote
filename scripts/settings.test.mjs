// Jede Einstellung von Sesam lässt sich auch per Datei und Sesam-Verwaltung vorgeben (Regel des Projekts):
// node --test scripts/settings.test.mjs. Neue Einstellung → src-tauri/src/policy.rs KEYS, src/policy.ts CONTROLS,
// manager/src/ui.html SETTINGS und docs/einstellungen.md; reine Bedienzustände in UI_STATE unten.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

globalThis.addEventListener ??= () => {};
const { TERM_THEMES, AUTO_PAIRS } = await import("../src/termthemes.ts");

const read = (p) => readFileSync(new URL(`../${p}`, import.meta.url), "utf8");
const rust = read("src-tauri/src/policy.rs");
const ts = read("src/policy.ts");
const ui = read("manager/src/ui.html");
const doc = read("docs/einstellungen.md");
const html = read("index.html");
const src = readdirSync(new URL("../src", import.meta.url)).filter((f) => f.endsWith(".ts")).map((f) => read(`src/${f}`)).join("\n");

const block = (text, start, end) => text.slice(text.indexOf(start), text.indexOf(end, text.indexOf(start)));
const KEYS = [...block(rust, "pub const KEYS", "\n];").matchAll(/^\s*\("([\w.]+)",\s*Kind::(.*),\s*"([^"]+)"\),$/gm)].map(([, key, kind, store]) => ({ key, kind, store, choices: kind.match(/Choice\(&\[(.*)\]\)/)?.[1].match(/"[^"]*"/g)?.map((c) => c.slice(1, -1)) }));
const CONTROLS = Object.fromEntries([...block(ts, "const CONTROLS", "\n};").matchAll(/^\s*"?([\w.]+)"?:\s*"([^"]*)"/gm)].map(([, k, sel]) => [k, sel]));
const settingsUi = block(ui, "const SETTINGS = [", "\n];");
const MANAGER = [...settingsUi.matchAll(/\{ key: "([\w.]+)"(.*)$/gm)].map(([, key, rest]) => ({ key, rest }));
const DOC = [...doc.matchAll(/^\| `([\w.]+)` \|/gm)].map((m) => m[1]);

/** Gespeichert, aber keine Einstellung (Fenstergrösse, Verlauf, Favoriten, Merker der Richtlinie selbst). */
const UI_STATE = new Set(["sesam.tabs", "sesam.splitRatio", "sesam.settingsSize", "sesam.quick", "sesam.places", "sesam.peek.", "sesam.multiCommand", "sesam.library", "sesam.launcher.later", "sesam.health", "sesam.pulseAt", "sesam.kube", "sesam.taskRuns", "sesam.cloudState", "sesam.shareName",  "sesam.files.local", "sesam.favorites", "sesam.policyDefaults", "sesam.policyReloaded"]);
/** Selbst erstellte Designs der Person; die IT gibt eigene über `terminal.themes` dazu. */
const PERSONAL = new Set(["sesam.customThemes"]);

const sorted = (a) => [...a].sort();

test("Katalog in App, Datei, Verwaltung und Anleitung gleich", () => {
  assert.ok(KEYS.length > 15, "KEYS in policy.rs nicht gefunden");
  const keys = sorted(KEYS.map((k) => k.key));
  assert.deepEqual(sorted(Object.keys(CONTROLS).concat(["updates.auto"])), keys, "src/policy.ts CONTROLS");
  assert.deepEqual(sorted(MANAGER.map((m) => m.key)), keys, "manager/src/ui.html SETTINGS");
  assert.deepEqual(sorted(DOC), keys, "docs/einstellungen.md, Tabelle «Schlüssel»");
});

test("Auswahlwerte in der Verwaltung wie in Sesam", () => {
  for (const k of KEYS.filter((k) => k.choices)) {
    const m = MANAGER.find((m) => m.key === k.key);
    const opts = [...(m.rest.match(/options: \[(.*)\]/)?.[1] ?? "").matchAll(/\["([^"]*)",/g)].map((o) => o[1]);
    assert.deepEqual(sorted(opts), sorted(k.choices), k.key);
  }
  const themes = m("terminal.theme").rest.match(/list: \[(.*?)\]/)[1].match(/"[^"]*"/g).map((t) => t.slice(1, -1));
  for (const t of themes) assert.ok(t === "auto" || TERM_THEMES[t] || AUTO_PAIRS[t], `Design «${t}» gibt es in Sesam nicht`);
  function m(key) {
    return MANAGER.find((x) => x.key === key);
  }
});

test("Bedienelemente der Einstellungen gibt es", () => {
  for (const [k, sel] of Object.entries(CONTROLS))
    for (const part of sel.split(",").map((s) => s.trim()).filter(Boolean)) {
      const id = part.match(/^#([\w-]+)/)?.[1];
      const name = part.match(/^\[name=(\w+)\]$/)?.[1];
      const feature = part.match(/^\[data-feature=(\w+)\]$/)?.[1];
      if (feature) assert.ok(html.includes(`data-feature="${feature}"`), `${k}: data-feature=${feature} fehlt in index.html`);
      assert.ok(id || name || feature, `${k}: Selektor «${part}» unbekannter Form`);
      if (id) assert.ok(html.includes(`id="${id}"`), `${k}: #${id} fehlt in index.html`);
      if (name) assert.ok(html.includes(`name="${name}"`), `${k}: name=${name} fehlt in index.html`);
    }
});

test("Jede gespeicherte Einstellung ist vorgebbar", () => {
  const stores = new Set(KEYS.map((k) => k.store));
  const whole = new Set(KEYS.map((k) => k.store.split("#")[0]));
  for (const [, key] of src.matchAll(/"(sesam\.[\w.]+)"/g))
    assert.ok(whole.has(key) || UI_STATE.has(key) || PERSONAL.has(key), `${key}: in src/ gespeichert, aber weder in policy.rs KEYS noch in UI_STATE (scripts/settings.test.mjs)`);
  // Felder in sesam.app und sesam.terminal
  const app = src.match(/const base = \{ (appearance.*?) \};/)[1].matchAll(/(\w+):/g);
  for (const [, f] of app) assert.ok(stores.has(`sesam.app#${f}`), `sesam.app#${f} fehlt in policy.rs KEYS`);
  const feat = block(src, "export interface Features", "\n}").matchAll(/^\s+(\w+)\??:/gm);
  for (const [, f] of feat) assert.ok(stores.has(`sesam.features#${f}`), `sesam.features#${f} fehlt in policy.rs KEYS`);
  const term = block(src, "export interface TermSettings", "\n}").matchAll(/^\s+(\w+)\??:/gm);
  for (const [, f] of term) assert.ok(stores.has(`sesam.terminal#${f}`), `sesam.terminal#${f} fehlt in policy.rs KEYS`);
});
