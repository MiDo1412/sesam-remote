// Versionshinweise und Anleitung der Website aus docs/ erzeugen.
// Quelle ist der Branch, der veröffentlicht ist (Standard origin/release), damit die Website nur
// beschreibt, was man herunterladen kann. Aufruf im Repo-Wurzelordner:
//   node website-tools/pages.mjs            # aus origin/release
//   node website-tools/pages.mjs --ref HEAD # Arbeitsstand ansehen
// Schreibt: website/versionen.html, versionen.xml, anleitung/*.html, anleitung/*.md,
// support.html, datenschutz.html (aus website-tools/*.body.html), llms-full.txt, sitemap.xml,
// und hält in index.html Version, «Neu in dieser Version» und die Fragen im JSON-LD aktuell.
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync, readdirSync, existsSync } from "node:fs";
import { marked } from "marked";

const SITE = "https://sesam-remote.app";
const ref = process.argv.includes("--ref") ? process.argv[process.argv.indexOf("--ref") + 1] : "origin/release";
const git = (path) => execFileSync("git", ["show", `${ref}:${path}`], { encoding: "utf8" });
const OUT = "website";
const tpl = readFileSync("website-tools/page.html", "utf8");

const esc = (s) => String(s).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const plain = (md) => md.replace(/```[\s\S]*?```/g, "").replace(/[*_`#>]/g, "").replace(/\[([^\]]+)\]\([^)]+\)/g, "$1").replace(/\s+/g, " ").trim();
const cut = (s, n = 155) => (s.length <= n ? s : s.slice(0, s.lastIndexOf(" ", n - 1)) + " …");
const MONTHS = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const deDate = (iso) => { const [y, m, d] = iso.split("-").map(Number); return `${d}. ${MONTHS[m - 1]} ${y}`; };
const slug = (s) => s.toLowerCase().replace(/[äöü]/g, (c) => ({ ä: "ae", ö: "oe", ü: "ue" })[c]).replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

// Überschriften bekommen Anker, Codeblöcke einen Kopierknopf (site.js).
const renderer = new marked.Renderer();
renderer.heading = function ({ tokens, depth }) {
  const text = this.parser.parseInline(tokens);
  const id = slug(text.replace(/<[^>]+>/g, ""));
  return `<h${depth} id="${id}">${text}</h${depth}>\n`;
};
renderer.code = ({ text }) => `<div class="code"><pre><code>${esc(text)}</code></pre><button class="copy" type="button">Kopieren</button></div>\n`;
const md2html = (md) => marked.parse(md, { renderer, async: false });

function page({ path, title, desc, body, jsonld, extraHead = "" }) {
  const url = `${SITE}/${path.replace(/index\.html$/, "")}`;
  const here = "/" + path.replace(/index\.html$/, "").replace(/\/.*\.html$/, "/");
  return tpl
    .replace(`<a href="${here}">`, `<a href="${here}" aria-current="page">`)
    .replaceAll("{{title}}", esc(title))
    .replaceAll("{{desc}}", esc(desc))
    .replaceAll("{{url}}", url)
    .replace("{{head}}", extraHead + `<script type="application/ld+json">${JSON.stringify(jsonld)}</script>`)
    .replace("{{body}}", body);
}
// Fragen fürs JSON-LD aus den sichtbaren <details>, damit beides gleich bleibt.
const text = (h) => h.replace(/<[^>]+>/g, " ").replace(/&amp;/g, "&").replace(/\s+/g, " ").trim();
const faq = (html) => [...html.matchAll(/<details[^>]*>\s*<summary>([\s\S]*?)<\/summary>([\s\S]*?)<\/details>/g)]
  .map(([, q, a]) => ({ "@type": "Question", name: text(q), acceptedAnswer: { "@type": "Answer", text: text(a) } }));
const crumbs = (items) => ({ "@type": "BreadcrumbList", itemListElement: items.map(([name, path], i) => ({ "@type": "ListItem", position: i + 1, name, item: `${SITE}/${path}` })) });

// ---------- Versionshinweise ----------
export function parseNotes(md) {
  const parts = md.split(/^## /m).slice(1);
  return parts
    .map((p) => {
      const [head, ...rest] = p.split("\n");
      const m = head.match(/^(\d+\.\d+\.\d+)\s+—\s+(\d{4}-\d{2}-\d{2})/);
      if (!m) return null; // «In Arbeit» und Vorspann
      const body = rest.join("\n").trim();
      const groups = body.split(/^### /m);
      const summary = groups[0].trim().replace(/^Runde \d+:\s*/, ""); // interne Rundennummer weglassen
      const sections = groups.slice(1)
        .map((g) => { const [t, ...l] = g.split("\n"); return { title: t.trim(), md: l.join("\n").trim() }; })
        .filter((s) => s.title !== "Betrieb" && s.md); // Betrieb ist für den Betreiber, nicht für Nutzer
      return { version: m[1], date: m[2], summary, sections };
    })
    .filter(Boolean);
}

const notes = parseNotes(git("docs/release-notes.md"));
const latest = notes[0];
if (!latest || notes.some((n) => !/^\d+\.\d+\.\d+$/.test(n.version) || !/^\d{4}-\d{2}-\d{2}$/.test(n.date))) throw new Error("docs/release-notes.md: keine oder kaputte Versionseinträge");
{
  const list = notes.map((n) => `<article class="ver" id="v${n.version.replaceAll(".", "-")}">
<header><h2><a href="#v${n.version.replaceAll(".", "-")}">${n.version}</a></h2><time datetime="${n.date}">${deDate(n.date)}</time></header>
${n.summary ? `<p class="sum">${esc(n.summary)}</p>` : ""}
${n.sections.map((s) => `<h3 class="g-${slug(s.title)}">${esc(s.title)}</h3>\n${md2html(s.md)}`).join("\n")}
</article>`).join("\n");
  const body = `<div class="doc-head wrap"><nav class="crumbs" aria-label="Pfad"><a href="/">Sesam Remote</a> › Versionshinweise</nav>
<h1>Versionshinweise</h1>
<p class="lead">Was sich in Sesam Remote geändert hat, die neueste Version zuerst. Aktuell ist <strong>${latest.version}</strong> vom ${deDate(latest.date)}. Neue Versionen kommen als Update in die App; als <a href="/versionen.xml">Feed abonnieren</a>.</p></div>
<div class="wrap doc notes-page">
<aside class="toc" aria-label="Versionen"><ol>${notes.map((n) => `<li><a href="#v${n.version.replaceAll(".", "-")}">${n.version}</a> <span>${n.date.slice(8, 10)}.${n.date.slice(5, 7)}.${n.date.slice(2, 4)}</span></li>`).join("")}</ol></aside>
<div class="prose">${list}</div></div>`;
  writeFileSync(`${OUT}/versionen.html`, page({
    path: "versionen.html",
    title: `Versionshinweise – Sesam Remote ${latest.version}`,
    desc: cut(`Neu in Sesam Remote ${latest.version} (${deDate(latest.date)}): ${latest.summary}`),
    body,
    extraHead: `<link rel="alternate" type="application/atom+xml" title="Sesam Remote Versionshinweise" href="/versionen.xml">`,
    jsonld: { "@context": "https://schema.org", "@graph": [
      { "@type": "WebPage", "@id": `${SITE}/versionen.html`, name: "Versionshinweise", inLanguage: "de-CH", dateModified: latest.date, about: { "@id": `${SITE}/#app` } },
      { "@type": "SoftwareApplication", "@id": `${SITE}/#app`, name: "Sesam Remote", softwareVersion: latest.version, datePublished: latest.date, releaseNotes: `${SITE}/versionen.html` },
      crumbs([["Sesam Remote", ""], ["Versionshinweise", "versionen.html"]]),
    ] },
  }));
  const feed = `<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xml:lang="de">
<title>Sesam Remote – Versionshinweise</title>
<id>${SITE}/versionen.html</id>
<link href="${SITE}/versionen.html"/><link rel="self" href="${SITE}/versionen.xml"/>
<updated>${latest.date}T00:00:00Z</updated>
${notes.slice(0, 20).map((n) => `<entry><title>Sesam Remote ${n.version}</title><id>${SITE}/versionen.html#v${n.version.replaceAll(".", "-")}</id><link href="${SITE}/versionen.html#v${n.version.replaceAll(".", "-")}"/><updated>${n.date}T00:00:00Z</updated><author><name>Sesam Remote</name></author><content type="html">${esc((n.summary ? `<p>${esc(n.summary)}</p>` : "") + n.sections.map((s) => `<h3>${esc(s.title)}</h3>` + md2html(s.md)).join(""))}</content></entry>`).join("\n")}
</feed>
`;
  writeFileSync(`${OUT}/versionen.xml`, feed);
}

// ---------- Anleitung (dieselben Texte wie die Hilfe in der App) ----------
const helpTs = git("src/help.ts");
const topics = [...helpTs.matchAll(/\{ id: "([^"]+)", title: "([^"]+)", md: (\w+) \}/g)].map(([, id, title, v]) => {
  const file = helpTs.match(new RegExp(`import ${v} from "\\.\\./docs/hilfe/([^"?]+)\\?raw"`))[1];
  return { id, title, md: git(`docs/hilfe/${file}`) };
});
const groups = [...helpTs.matchAll(/\{ title: "([^"]+)", ids: \[([^\]]+)\] \}/g)].map(([, title, ids]) => ({ title, ids: ids.match(/"([^"]+)"/g).map((s) => s.slice(1, -1)) }));
const byId = Object.fromEntries(topics.map((t) => [t.id, t]));
const intro = (md) => cut(plain((md.split(/\n\s*\n/).find((p) => p.trim() && !/^(#|-|\*|```|\||\d+\.)/.test(p.trim())) || "").replace(/\n/g, " ")));

mkdirSync(`${OUT}/anleitung`, { recursive: true });
for (const f of existsSync(`${OUT}/anleitung`) ? readdirSync(`${OUT}/anleitung`) : []) if (!topics.some((t) => f.startsWith(t.id + ".")) && f !== "index.html") console.warn(`Veraltet, bitte löschen: ${OUT}/anleitung/${f}`);

const side = (cur) => `<aside class="toc" aria-label="Anleitung">${groups.map((g) => `<p>${esc(g.title)}</p><ul>${g.ids.filter((id) => byId[id]).map((id) => `<li><a href="/anleitung/${id}.html"${id === cur ? ' aria-current="page"' : ""}>${esc(byId[id].title)}</a></li>`).join("")}</ul>`).join("")}</aside>`;

for (const t of topics) {
  const h1 = (t.md.match(/^# (.+)$/m) || [, t.title])[1];
  const body = `<div class="doc-head wrap"><nav class="crumbs" aria-label="Pfad"><a href="/">Sesam Remote</a> › <a href="/anleitung/">Anleitung</a> › ${esc(t.title)}</nav></div>
<div class="wrap doc">${side(t.id)}<article class="prose">${md2html(t.md)}<p class="src">Dieselbe Anleitung steht in der App unter <em>Hilfe</em>. Als <a href="/anleitung/${t.id}.md">Markdown</a>.</p></article></div>`;
  writeFileSync(`${OUT}/anleitung/${t.id}.html`, page({
    path: `anleitung/${t.id}.html`,
    title: `${h1} – Anleitung für Sesam Remote`,
    desc: intro(t.md),
    body,
    extraHead: `<link rel="alternate" type="text/markdown" href="/anleitung/${t.id}.md">`,
    jsonld: { "@context": "https://schema.org", "@graph": [
      { "@type": "TechArticle", headline: h1, inLanguage: "de-CH", url: `${SITE}/anleitung/${t.id}.html`, dateModified: latest.date, about: { "@id": `${SITE}/#app` }, proficiencyLevel: "Beginner", publisher: { "@type": "Organization", name: "Sesam Remote", url: SITE } },
      crumbs([["Sesam Remote", ""], ["Anleitung", "anleitung/"], [t.title, `anleitung/${t.id}.html`]]),
    ] },
  }));
  writeFileSync(`${OUT}/anleitung/${t.id}.md`, t.md);
}
{
  const body = `<div class="doc-head wrap"><nav class="crumbs" aria-label="Pfad"><a href="/">Sesam Remote</a> › Anleitung</nav>
<h1>Anleitung</h1>
<p class="lead">Rechner für Sesam vorbereiten, verbinden und die Funktionen kennenlernen. Dieselben Texte stehen in der App unter <em>Hilfe</em>.</p>
<label class="find"><span>Anleitung durchsuchen</span><input type="search" id="find" autocomplete="off"></label></div>
<div class="wrap guide">${groups.map((g) => `<section><h2>${esc(g.title)}</h2><ul class="tiles">${g.ids.filter((id) => byId[id]).map((id) => `<li data-text="${esc((byId[id].title + " " + plain(byId[id].md)).toLowerCase())}"><a href="/anleitung/${id}.html"><b>${esc(byId[id].title)}</b><span>${esc(intro(byId[id].md))}</span></a></li>`).join("")}</ul></section>`).join("")}
<p class="none" id="none" hidden>Nichts gefunden. Der <a href="/support.html">Support</a> hilft weiter.</p></div>`;
  writeFileSync(`${OUT}/anleitung/index.html`, page({
    path: "anleitung/index.html",
    title: "Anleitung – Sesam Remote einrichten und verbinden",
    desc: "Anleitung für Sesam Remote: Windows, Ubuntu mit GNOME, xrdp, macOS und Raspberry Pi für RDP, VNC und SSH vorbereiten, Zugangsdaten und Komfortfunktionen.",
    body,
    jsonld: { "@context": "https://schema.org", "@graph": [
      { "@type": "CollectionPage", name: "Anleitung", url: `${SITE}/anleitung/`, inLanguage: "de-CH", hasPart: topics.map((t) => ({ "@type": "TechArticle", headline: t.title, url: `${SITE}/anleitung/${t.id}.html` })) },
      crumbs([["Sesam Remote", ""], ["Anleitung", "anleitung/"]]),
    ] },
  }));
}

// ---------- Support und Datenschutz ----------
for (const [name, jsonld] of [
  ["support", (b) => ({ "@context": "https://schema.org", "@graph": [
    { "@type": "FAQPage", "@id": `${SITE}/support.html#faq`, mainEntity: faq(b) },
    { "@type": "Organization", "@id": `${SITE}/#org`, name: "Sesam Remote", url: `${SITE}/`, logo: `${SITE}/img/icon-512.png`, contactPoint: { "@type": "ContactPoint", contactType: "customer support", email: "support@sesam-remote.app", availableLanguage: ["de", "en"], url: `${SITE}/support.html` } },
    crumbs([["Sesam Remote", ""], ["Support", "support.html"]]) ] })],
  ["datenschutz", () => ({ "@context": "https://schema.org", "@graph": [
    { "@type": "WebPage", name: "Datenschutz", url: `${SITE}/datenschutz.html`, inLanguage: "de-CH", about: { "@id": `${SITE}/#app` } },
    crumbs([["Sesam Remote", ""], ["Datenschutz", "datenschutz.html"]]) ] })],
]) {
  const src = readFileSync(`website-tools/${name}.body.html`, "utf8");
  const title = src.match(/<!-- title: (.*?) -->/)[1], desc = src.match(/<!-- desc: (.*?) -->/)[1];
  const body = src.replace(/<!--.*?-->\n/g, "");
  writeFileSync(`${OUT}/${name}.html`, page({ path: `${name}.html`, title, desc, body: `<div class="wrap page">\n${body}</div>`, jsonld: jsonld(body) }));
}

writeFileSync(`${OUT}/404.html`, page({ path: "404.html", title: "Seite nicht gefunden – Sesam Remote", desc: "Diese Seite gibt es nicht (mehr).",
  body: `<div class="wrap page"><h1>Diese Tür ist zu</h1><p class="lead-sm">Die Seite gibt es nicht oder nicht mehr. Weiter zur <a href="/">Startseite</a>, zur <a href="/anleitung/">Anleitung</a> oder zu den <a href="/versionen.html">Versionshinweisen</a>.</p></div>`,
  jsonld: { "@context": "https://schema.org", "@type": "WebPage", name: "Seite nicht gefunden" } }).replace('content="index, follow, max-image-preview:large"', 'content="noindex"'));

// ---------- Startseite: Version, Neuigkeiten, Fragen ----------
{
  let html = readFileSync(`${OUT}/index.html`, "utf8");
  // Diese Zeilen stehen auf der Startseite zuerst; ohne Treffer in der neuesten Version die ersten fünf.
  const FIRST = ["Assistent in der Shell", "Gemeinsame Sitzung", "Cloud-Inventar", "Archive im Dateifenster", "Server-Puls"];
  const top = latest.sections.flatMap((s) => [...s.md.matchAll(/^- \*\*(.+?):\*\* (.+)$/gm)].map(([, t, d]) => ({ g: s.title, t, d }))).sort((a, b) => FIRST.includes(b.t) - FIRST.includes(a.t)).slice(0, 5);
  const neu = `<!--neu-->
  <p class="ver-big big">${latest.version}<small>Veröffentlicht am ${deDate(latest.date)}.</small></p>
  <div><h2 class="big">Neu in dieser Version</h2><ul class="notes">${top.map((x) => `<li><span class="tag g-${slug(x.g)}">${esc(x.g)}</span><div><b>${esc(x.t)}</b><p>${esc(plain(x.d))}</p></div></li>`).join("")}</ul><a class="more" href="/versionen.html">Alle Versionshinweise lesen</a></div>
<!--/neu-->`;
  html = html.replace(/<!--neu-->[\s\S]*?<!--\/neu-->/, neu)
    .replace(/<!--v-->.*?<!--\/v-->/, `<!--v-->Version ${latest.version} vom ${deDate(latest.date)}<!--/v-->`)
    .replace(/"softwareVersion": "[^"]*"/, `"softwareVersion": "${latest.version}"`)
    .replace(/"datePublished": "[^"]*"/, `"datePublished": "${latest.date}"`)
    .replace(/\{"@type": "FAQPage", "@id": "https:\/\/sesam-remote\.app\/#faq", "mainEntity": .*\}/, JSON.stringify({ "@type": "FAQPage", "@id": `${SITE}/#faq`, mainEntity: faq(html) }).replace(/^\{"@type":"FAQPage","@id":"[^"]*","mainEntity":/, `{"@type": "FAQPage", "@id": "${SITE}/#faq", "mainEntity": `));
  if (!html.includes(`"softwareVersion": "${latest.version}"`) || !html.includes(`<!--neu-->`)) throw new Error("index.html: Marken für Version oder Neuigkeiten fehlen");
  writeFileSync(`${OUT}/index.html`, html);
}

// ---------- llms-full.txt und Sitemap ----------
{
  // Die Versionszeile in llms.txt hält das Skript aktuell.
  const llms = readFileSync(`${OUT}/llms.txt`, "utf8").replace(/^Aktuelle Version: .*$/m, `Aktuelle Version: ${latest.version} vom ${latest.date}.`);
  writeFileSync(`${OUT}/llms.txt`, llms);
  const full = [
    llms.trim(),
    `\n\n# Anleitung (Stand ${latest.version})\n`,
    ...topics.map((t) => `\n---\nQuelle: ${SITE}/anleitung/${t.id}.html\n\n${t.md.trim()}\n`),
    `\n---\n\n# Versionshinweise\n`,
    ...notes.slice(0, 12).map((n) => `\n## ${n.version} (${n.date})\n\n${n.summary}\n\n${n.sections.map((s) => `### ${s.title}\n\n${s.md}`).join("\n\n")}\n`),
  ].join("");
  writeFileSync(`${OUT}/llms-full.txt`, full);

  const pages = ["", "anleitung/", ...topics.map((t) => `anleitung/${t.id}.html`), "versionen.html", "support.html", "datenschutz.html"];
  writeFileSync(`${OUT}/sitemap.xml`, `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${pages.map((p) => `  <url><loc>${SITE}/${p}</loc><lastmod>${latest.date}</lastmod></url>`).join("\n")}
</urlset>
`);
}
console.log(`${ref}: ${notes.length} Versionen (neueste ${latest.version}), ${topics.length} Anleitungen geschrieben.`);
