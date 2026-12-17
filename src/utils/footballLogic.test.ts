import assert from "node:assert/strict";
import test from "node:test";
import {
  assignJerseys1To25,
  buildCareerRecords,
  buildKnockoutTies,
  fixtureKey,
  FORMATIONS,
} from "./footballLogic.ts";
import { formatMoney, getInitials, posIdToLabel } from "./media.ts";
import { getUpcomingFixtures, parseSpanishDate } from "./managerInsights.ts";

test("posiciones EA 0-27 completas", () => {
  assert.equal(posIdToLabel(4), "DFC");
  assert.equal(posIdToLabel(6), "DFC");
  assert.equal(posIdToLabel(9), "MCD");
  assert.equal(posIdToLabel(11), "MCD");
  assert.equal(posIdToLabel(13), "MC");
  assert.equal(posIdToLabel(15), "MC");
  assert.equal(posIdToLabel(17), "MCO");
  assert.equal(posIdToLabel(19), "MCO");
  assert.equal(posIdToLabel(20), "SD");
  assert.equal(posIdToLabel(22), "SD");
  assert.equal(posIdToLabel(24), "DC");
  assert.equal(posIdToLabel(26), "DC");
});

test("formatMoney con negativos y redondeo a millones", () => {
  assert.equal(formatMoney(-1_500_000), "-1.5 M€");
  assert.equal(formatMoney(999_999), "1.0 M€");
  assert.equal(formatMoney(-500), "-500 €");
  assert.equal(getInitials("   "), "?");
});

test("parseSpanishDate rechaza 31/02 y próximos sin fecha no devuelve pasados", () => {
  assert.equal(parseSpanishDate("31/02/2026"), null);
  assert.notEqual(parseSpanishDate("29/02/2028"), null);
  assert.deepEqual(getUpcomingFixtures([], null), []);
});

test("formaciones tienen 11 slots con portero", () => {
  for (const [name, slots] of Object.entries(FORMATIONS)) {
    assert.equal(slots.length, 11, name);
    assert.equal(slots[0], "POR", name);
  }
});

test("dorsales 1-25 sin duplicados y pool completo", () => {
  const squad = Array.from({ length: 30 }, (_, i) => ({
    playerid: i + 1,
    jersey: i === 0 ? 9 : i === 1 ? 9 : null,
    ovr: 90 - i,
    position_id: i === 2 ? 0 : 14,
  }));
  const map = assignJerseys1To25(squad);
  assert.equal(map.size, 25);
  assert.equal(new Set(map.values()).size, 25);
  assert.equal(map.get(1), 9);
});

test("récords solo de mi club y sin victoria ficticia", () => {
  const records = buildCareerRecords({
    transfers: [
      {
        id: 1, season_label: "2025/26", in_game_date: "1/8/2025", ea_player_id: 1,
        player_name: "Ajeno", from_team_id: 10, from_team_name: "X", to_team_id: 11,
        to_team_name: "Y", fee: 200_000_000, wage: 0, transfer_type: "ai_transfer", notes: "",
      },
      {
        id: 2, season_label: "2025/26", in_game_date: "2/8/2025", ea_player_id: 2,
        player_name: "Mío", from_team_id: 10, from_team_name: "X", to_team_id: 240,
        to_team_name: "Mi Club", fee: 30_000_000, wage: 0, transfer_type: "signing", notes: "",
      },
    ],
    matches: [
      {
        id: 1, season_label: "2025/26", match_date_int: 20250810, match_date: "10/8/2025",
        comp_id: 1, comp_name: "Liga", user_team_name: "Mi Club", home_team_name: "Mi Club",
        away_team_name: "Rival", user_goals: 0, opp_goals: 2, is_home: true,
        source: "manual", players: [],
      },
    ],
    userTeamId: 240,
    userTeamName: "Mi Club",
  });
  assert.equal(records.biggestSigning?.player_name, "Mío");
  assert.equal(records.biggestWin, null);
  assert.equal(records.heaviestDefeat?.opp_goals, 2);
});

test("eliminatorias desde fixtures y clave de partido completa", () => {
  const ties = buildKnockoutTies([], [
    {
      day: 10, month: 1, year: 2026, home_team_id: 240, away_team_id: 243,
      home_name: "Mi Club", away_name: "Rival", comp_name: "Copa del Rey",
      is_home: true, home_goals: 2, away_goals: 1, played: true,
    },
    {
      day: 10, month: 1, year: 2026, home_team_id: 240, away_team_id: 243,
      home_name: "Mi Club", away_name: "Rival", comp_name: "Liga",
      is_home: true, home_goals: 0, away_goals: 0, played: true,
    },
  ]);
  assert.equal(ties.length, 1);
  assert.equal(ties[0].ties[0].winner, "Mi Club");
  assert.notEqual(
    fixtureKey({ day: 1, month: 1, year: 2026, home_name: "A", away_name: "B", comp_name: "Liga" }),
    fixtureKey({ day: 1, month: 1, year: 2026, home_name: "A", away_name: "C", comp_name: "Liga" })
  );
});
