import assert from "node:assert/strict";
import test from "node:test";
import {
  effectiveMorale,
  estimateMinutes,
  estimateSalary,
  estimateValue,
  estimateXg,
  getNextTransferWindow,
  isTransferWindowOpen,
  normalizeMorale,
  seasonLabelFromDate,
  selectStandings,
} from "./selectors.ts";
import type { LiveLeagueStanding, LiveSquadPlayer } from "../types/career.ts";

test("valor/salario espejo de valuation.rs", () => {
  assert.equal(estimateValue(88, 90, 26), 98_250_000);
  assert.equal(estimateValue(80, 80, 25), 23_450_000);
  assert.equal(estimateValue(70, 78, 20), 6_900_000);
  assert.equal(estimateValue(85, 85, 33), 20_700_000);
  assert.equal(estimateValue(60, 60, null, true), 0);
  assert.equal(estimateSalary(80), 89_000);
  assert.equal(estimateSalary(70), 16_000);
  assert.equal(estimateMinutes(10), 780);
  assert.ok(Math.abs(estimateXg(10, 5, 20, 25) - 12.0) < 1e-9);
  assert.ok(Math.abs(estimateXg(0, 0, 20, 0) - 0.0) < 1e-9);
  assert.ok(Math.abs(estimateXg(0, 0, 20, 5) - 0.4) < 1e-9);
});

test("moral normalizada 0-5 y 0-100, sin inventar", () => {
  assert.equal(normalizeMorale(4), 80);
  assert.equal(normalizeMorale(72), 72);
  assert.equal(normalizeMorale(null), null);
  assert.equal(normalizeMorale(undefined), null);
});

test("precedencia caché > vivo en clasificaciones", () => {
  const cached = [{ league_id: 1 }] as LiveLeagueStanding[];
  const live = [{ league_id: 2 }] as LiveLeagueStanding[];
  assert.equal(selectStandings(cached, live), cached);
  assert.equal(selectStandings([], live), live);
  assert.deepEqual(selectStandings([], null), []);
});

test("ventana de fichajes y temporada", () => {
  assert.equal(isTransferWindowOpen(1, 31), true);
  assert.equal(isTransferWindowOpen(6, 14), false);
  assert.equal(isTransferWindowOpen(6, 15), true);
  assert.equal(isTransferWindowOpen(9, 1), false);
  assert.equal(getNextTransferWindow({ day: 10, month: 9, year: 2025 }).effectiveDate, "1/1/2026");
  assert.equal(getNextTransferWindow({ day: 10, month: 3, year: 2026 }).effectiveDate, "15/6/2026");
  assert.equal(seasonLabelFromDate({ day: 16, month: 12, year: 2025 }, 2025), "2025/26");
  assert.equal(seasonLabelFromDate({ day: 10, month: 2, year: 2026 }, 2025), "2025/26");
});

test("moral efectiva con decaimiento y tope ±15", () => {
  const p = { playerid: 7, morale: { morale: 70 } } as LiveSquadPlayer;
  const fresh = effectiveMorale(p, [{ ea_player_id: 7, morale_delta: 8, days_ago: 0 }]);
  assert.equal(fresh.score, 78);
  const old = effectiveMorale(p, [{ ea_player_id: 7, morale_delta: 8, days_ago: 14 }]);
  assert.equal(old.score, 74);
  const capped = effectiveMorale(p, [
    { ea_player_id: 7, morale_delta: 20, days_ago: 0 },
    { ea_player_id: 7, morale_delta: 20, days_ago: 0 },
    { ea_player_id: 9, morale_delta: -20, days_ago: 0 },
  ]);
  assert.equal(capped.talkBonus, 15);
  assert.equal(capped.score, 85);
});
