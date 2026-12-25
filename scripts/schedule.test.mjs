// Zeitpläne und Vorhersage: node --test scripts/schedule.test.mjs
import { test } from "node:test";
import assert from "node:assert/strict";
const { daysUntilFull, fresh, isDue, nextRun } = await import("../src/schedule.ts");

const at = (s) => new Date(s).getTime();
test("täglich, werktags, wöchentlich", () => {
  const t = { name: "x", command: "x", time: "07:30" };
  assert.ok(isDue(t, at("2026-12-20T08:00"), at("2026-12-21T07:31")));
  assert.ok(!isDue(t, at("2026-12-21T07:31"), at("2026-12-21T07:32"))); // schon gelaufen
  assert.ok(!isDue(t, at("2026-12-20T08:00"), at("2026-12-21T09:00"))); // verpasst
  assert.ok(isDue({ ...t, catchUp: "true" }, at("2026-12-20T08:00"), at("2026-12-21T09:00")));
  assert.ok(!isDue({ ...t, off: "true" }, 0, at("2026-12-21T07:31")));
  const wd = { ...t, repeat: "weekdays" };
  assert.ok(!isDue(wd, at("2026-12-25T07:31"), at("2026-12-26T07:31"))); // Samstag
  assert.equal(nextRun(wd, 0, at("2026-12-25T08:00")), at("2026-12-28T07:30"));
  assert.equal(nextRun({ ...t, repeat: "weekly", day: "7" }, 0, at("2026-12-21T08:00")), at("2026-12-27T07:30"));
});
test("alle Minuten, mindestens 5", () => {
  const t = { name: "x", command: "x", repeat: "minutes", minutes: "1" };
  assert.ok(!isDue(t, 0, 4 * 60_000) && isDue(t, 0, 5 * 60_000));
});
test("Platte voll", () => {
  const D = 86_400_000;
  assert.equal(daysUntilFull([[0, 80], [D, 82], [2 * D, 84], [3 * D, 86]]), 7);
  assert.equal(daysUntilFull([[0, 80], [D, 80], [2 * D, 80], [3 * D, 80]]), null);
  assert.equal(daysUntilFull([[0, 80], [1000, 90], [2000, 95], [3000, 99]]), null);
});
test("nur Neues melden", () => {
  assert.deepEqual(fresh(["Platte zu 91 % voll"], ["Platte zu 92 % voll", "Neustart nötig"]), ["Neustart nötig"]);
});
