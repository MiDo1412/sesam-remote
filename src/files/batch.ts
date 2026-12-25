// «Umbenennen» mit mehreren Elementen: Suchen und ersetzen (auch regulärer Ausdruck), Muster mit Nummer,
// Gross-/Kleinschreibung. Vorschau alt → neu; Doppelte und belegte Namen werden markiert und nicht ausgeführt.
import { enhanceSelect } from "../menu";
import { el } from "./format";

type Mode = "replace" | "pattern" | "case";

/** Neue Namen für `names`; `taken` = andere Namen im Ordner. Antwort: Paare [alt, neu] ohne unveränderte. */
export async function askBatchRename(names: string[], taken: Set<string>): Promise<[string, string][] | null> {
  const dlg = document.createElement("dialog");
  dlg.className = "batch-dlg";
  dlg.setAttribute("aria-labelledby", "batch-title");
  dlg.innerHTML = `<form class="sheet" method="dialog">
      <h2 id="batch-title"></h2>
      <div class="segmented batch-mode span" role="radiogroup" aria-label="Art">
        <label><input type="radio" name="mode" value="replace" checked />Ersetzen</label>
        <label><input type="radio" name="mode" value="pattern" />Muster mit Nummer</label>
        <label><input type="radio" name="mode" value="case" />Gross/klein</label>
      </div>
      <label class="m-replace">Suchen<input name="find" autocomplete="off" spellcheck="false" /></label>
      <label class="m-replace">Ersetzen durch<input name="repl" autocomplete="off" spellcheck="false" /></label>
      <label class="m-replace check span"><input type="checkbox" name="regex" />Regulärer Ausdruck ($1, $2 … für Gruppen)</label>
      <label class="m-pattern span">Muster<input name="pattern" autocomplete="off" spellcheck="false" value="{name} {n}" /></label>
      <p class="note m-pattern span">{name} = bisheriger Name, {n} = Nummer, {date} = Änderungsdatum heute (JJJJ-MM-TT). Die Endung bleibt.</p>
      <label class="m-pattern">Beginnt bei<input name="start" type="number" min="0" value="1" /></label>
      <label class="m-pattern">Stellen<select name="digits"><option value="1">1, 2, 3</option><option value="2">01, 02, 03</option><option value="3">001, 002</option></select></label>
      <label class="m-case span">Schreibweise<select name="case"><option value="lower">kleinbuchstaben</option><option value="upper">GROSSBUCHSTABEN</option><option value="title">Wie Ein Titel</option><option value="dash">leerzeichen-zu-bindestrichen</option></select></label>
      <label class="check span"><input type="checkbox" name="ext" />Endung mit umbenennen</label>
      <div class="batch-preview span" role="table" aria-label="Vorschau"></div>
      <p class="note batch-note span" aria-live="polite"></p>
      <div class="row actions"><span></span><button type="button" class="batch-cancel">Abbrechen</button><button type="submit" class="primary batch-go">Umbenennen</button></div>
    </form>`;
  document.body.append(dlg);
  dlg.querySelector("h2")!.textContent = `${names.length} Elemente umbenennen`;
  const f = dlg.querySelector("form")!;
  const v = (n: string) => f.elements.namedItem(n) as HTMLInputElement;
  const preview = dlg.querySelector<HTMLElement>(".batch-preview")!;
  const note = dlg.querySelector<HTMLElement>(".batch-note")!;
  const go = dlg.querySelector<HTMLButtonElement>(".batch-go")!;
  const today = new Date().toISOString().slice(0, 10);
  let result: [string, string][] = [];
  const split = (n: string) => {
    const i = n.lastIndexOf(".");
    return v("ext").checked || i <= 0 ? [n, ""] : [n.slice(0, i), n.slice(i)];
  };
  const compute = (): { pairs: [string, string][]; error: string } => {
    const mode = (f.querySelector<HTMLInputElement>("input[name=mode]:checked")!.value) as Mode;
    for (const e of dlg.querySelectorAll<HTMLElement>(".m-replace, .m-pattern, .m-case")) e.hidden = !e.classList.contains(`m-${mode}`);
    let re: RegExp | null = null;
    if (mode === "replace" && v("regex").checked && v("find").value) {
      try {
        re = new RegExp(v("find").value, "g");
      } catch (e) {
        return { pairs: [], error: `Ungültiger Ausdruck: ${(e as Error).message}` };
      }
    }
    const start = Math.max(0, Number(v("start").value) || 0);
    const digits = Number(v("digits").value) || 1;
    return {
      pairs: names.map((n, i) => {
        const [stem, ext] = split(n);
        let out = stem;
        if (mode === "replace") out = re ? stem.replace(re, v("repl").value) : v("find").value ? stem.split(v("find").value).join(v("repl").value) : stem;
        else if (mode === "pattern")
          out = v("pattern").value.split("{name}").join(stem).split("{n}").join(String(start + i).padStart(digits, "0")).split("{date}").join(today);
        else {
          const c = v("case").value;
          out = c === "lower" ? stem.toLowerCase() : c === "upper" ? stem.toUpperCase() : c === "dash" ? stem.trim().replace(/\s+/g, "-").toLowerCase() : stem.toLowerCase().replace(/(^|[\s_-])(\p{L})/gu, (_, a, b) => a + b.toUpperCase());
        }
        return [n, out + ext] as [string, string];
      }),
      error: "",
    };
  };
  const draw = () => {
    const { pairs, error } = compute();
    const seen = new Map<string, number>();
    for (const [, n] of pairs) seen.set(n, (seen.get(n) ?? 0) + 1);
    let bad = 0;
    result = [];
    preview.replaceChildren(
      ...pairs.slice(0, 300).map(([a, b]) => {
        const invalid = !b || /[/\\]/.test(b) || b === "." || b === "..";
        const clash = (seen.get(b) ?? 0) > 1 || (b !== a && taken.has(b) && !names.includes(b));
        const r = el("div", `batch-row${a === b ? " same" : ""}${invalid || clash ? " bad" : ""}`);
        r.setAttribute("role", "row");
        r.append(el("span", "mono", a), el("span", "batch-arrow", "→"), el("span", "mono", b));
        r.title = invalid ? "Ungültiger Name" : clash ? "Name doppelt oder schon vorhanden" : "";
        return r;
      }),
    );
    for (const [a, b] of pairs) {
      const invalid = !b || /[/\\]/.test(b) || b === "." || b === "..";
      const clash = (seen.get(b) ?? 0) > 1 || (b !== a && taken.has(b) && !names.includes(b));
      if (invalid || clash) bad++;
      else if (a !== b) result.push([a, b]);
    }
    note.textContent = error || (bad ? `${bad} Name(n) doppelt, belegt oder ungültig – die werden nicht umbenannt.` : result.length ? "" : "Nichts ändert sich.");
    go.disabled = !result.length;
    go.textContent = result.length ? `${result.length} umbenennen` : "Umbenennen";
  };
  for (const n of ["digits", "case"]) enhanceSelect(f.elements.namedItem(n) as HTMLSelectElement);
  f.oninput = draw;
  f.onchange = draw;
  draw();
  const ok = await new Promise<boolean>((resolve) => {
    dlg.querySelector<HTMLButtonElement>(".batch-cancel")!.onclick = () => dlg.close();
    f.onsubmit = (ev) => (ev.preventDefault(), resolve(true), dlg.close());
    dlg.onclose = () => resolve(false);
    dlg.showModal();
    v("find").focus();
  });
  dlg.remove();
  // Tausch (a→b, b→a) braucht Zwischennamen: die Aufrufer benennen der Reihe nach; Ketten löst die Reihenfolge.
  return ok ? orderChain(result) : null;
}

/** Reihenfolge so, dass kein Ziel noch von einem späteren Quellnamen belegt ist; Ringe über einen Zwischennamen. */
export function orderChain(pairs: [string, string][]): [string, string][] {
  const out: [string, string][] = [];
  const left = [...pairs];
  while (left.length) {
    const sources = new Set(left.map(([a]) => a));
    const i = left.findIndex(([, b]) => !sources.has(b));
    if (i >= 0) {
      out.push(left.splice(i, 1)[0]);
      continue;
    }
    // Ring: das erste über einen freien Zwischennamen lösen.
    const [a, b] = left.shift()!;
    const tmp = `${a}.sesam-umbenennen`;
    out.push([a, tmp]);
    left.push([tmp, b]);
  }
  return out;
}
