// Sesam Remote website: Tor, Türen, Funktionspalette, Kopierknöpfe, Suche in der Anleitung, eigenes System.
{
  const still = matchMedia("(prefers-reduced-motion: reduce)");

  // Das Tor: beim Laden zu, Scrollen öffnet die Flügel
  const gate = document.getElementById("tor");
  const top = document.getElementById("top");
  if (gate) {
    const stage = gate.querySelector(".stage");
    let o = 0, target = 0, raf = 0;
    const ease = (t) => 1 - Math.pow(1 - t, 3);
    const tick = () => {
      raf = 0;
      o += (target - o) * 0.14;
      if (Math.abs(target - o) < 0.001) o = target; else raf = requestAnimationFrame(tick);
      stage.style.setProperty("--o", o.toFixed(4));
      top.classList.toggle("on-door", o < 0.5);
    };
    const read = () => {
      const run = gate.offsetHeight - innerHeight;
      target = ease(Math.min(1, Math.max(0, -gate.getBoundingClientRect().top / (run * 0.7))));
      if (!raf) raf = requestAnimationFrame(tick);
    };
    const start = () => {
      if (still.matches) { stage.style.setProperty("--o", 1); top.classList.remove("on-door"); return; }
      stage.style.setProperty("--o", 0);
      read();
    };
    start();
    still.addEventListener("change", start);
    addEventListener("scroll", () => !still.matches && read(), { passive: true });
    addEventListener("resize", read);
    // Wer per Tastatur oder Link in die Seite springt, findet das Tor offen
    addEventListener("focusin", (e) => { if (!gate.contains(e.target) && !top.contains(e.target) && o < 1 && scrollY < gate.offsetHeight) { target = 1; if (!raf) raf = requestAnimationFrame(tick); } });
  }

  // Türen: Zeiger oder Fokus öffnet sie; Tippen schaltet auf Touchgeräten
  document.querySelectorAll(".door").forEach((d, _, all) => d.addEventListener("click", () => {
    all.forEach((x) => x !== d && x.classList.remove("open"));
    d.classList.toggle("open");
  }));

  // Funktionspalette: Liste steht im HTML (für Suchmaschinen), das Skript filtert nur
  const q = document.getElementById("q");
  if (q) {
    const items = [...document.querySelectorAll("#feat li")];
    const none = document.getElementById("nofeat");
    const filter = () => {
      const words = q.value.toLowerCase().split(/\s+/).filter(Boolean);
      let n = 0;
      for (const li of items) { const hit = words.every((w) => li.textContent.toLowerCase().includes(w)); li.hidden = !hit; n += hit; }
      none.hidden = n > 0;
    };
    q.addEventListener("input", filter);
    q.addEventListener("keydown", (e) => { if (e.key === "Escape") { q.value = ""; filter(); } });
    document.querySelectorAll(".chips button").forEach((b) => b.addEventListener("click", () => { q.value = b.textContent; filter(); q.focus(); }));
  }

  // Kopierknöpfe an Codeblöcken der Anleitung
  document.querySelectorAll(".copy").forEach((b) => b.addEventListener("click", async () => {
    try { await navigator.clipboard.writeText(b.previousElementSibling.textContent); b.textContent = "Kopiert"; }
    catch { b.textContent = "Bitte markieren"; }
    setTimeout(() => (b.textContent = "Kopieren"), 1600);
  }));

  // Suche auf der Übersicht der Anleitung
  const find = document.getElementById("find");
  if (find) {
    const tiles = [...document.querySelectorAll(".tiles li")];
    find.addEventListener("input", () => {
      const words = find.value.toLowerCase().split(/\s+/).filter(Boolean);
      let n = 0;
      for (const li of tiles) { const hit = words.every((w) => li.dataset.text.includes(w)); li.hidden = !hit; n += hit; }
      document.querySelectorAll(".guide section").forEach((s) => (s.hidden = !s.querySelector("li:not([hidden])")));
      document.getElementById("none").hidden = n > 0;
    });
  }

  // Eigenes System: Download-Knopf im Tor, Karte und Segment hervorheben (das iPad meldet sich wie ein Mac, hat aber Touch)
  const ua = navigator.userAgent, touch = navigator.maxTouchPoints > 1;
  const mine = /Windows/.test(ua) ? "Windows" : /iPad|iPhone/.test(ua) || (/Macintosh/.test(ua) && touch) ? "iPad" : /Macintosh/.test(ua) ? "Mac" : /Linux/.test(ua) && !/Android/.test(ua) ? "Linux" : null;
  if (mine) {
    document.querySelector(`.pick a[data-os="${mine}"]`)?.classList.add("on");
    document.querySelector(`.get article[data-os="${mine}"]`)?.classList.add("mine");
    const dl = document.querySelector(".inside .dl");
    const link = document.querySelector(`.pick a[data-os="${mine}"]`);
    if (dl && link) { dl.href = link.href; dl.textContent = mine === "iPad" ? "Im App Store laden" : `Download für ${mine}`; }
  }
}
