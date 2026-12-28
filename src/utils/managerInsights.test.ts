import assert from "node:assert/strict";
import test from "node:test";
import {
  buildClubObjectives,
  buildSquadAlerts,
  estimatePlayerCondition,
  getTransferWindowStatus,
  getUpcomingFixtures,
} from "./managerInsights.ts";
import type { LiveFixture, LiveSquadPlayer } from "../types/career.ts";

const fixture = (day: number, month: number, played = false): LiveFixture => ({
  day,
  month,
  year: 2026,
  home_team_id: 1,
  away_team_id: 2,
  home_name: "Local",
  away_name: "Visitante",
  comp_name: "Liga",
  is_home: true,
  played,
});

const player = (patch: Partial<LiveSquadPlayer>): LiveSquadPlayer => ({
  playerid: 10,
  name: "Jugador",
  ovr: 80,
  pot: 85,
  position_id: 14,
  jersey: 9,
  contract_until: 2029,
  nationality_id: 45,
  transfer_listed: false,
  loan_listed: false,
  ...patch,
});

test("ordena próximos partidos y descarta jugados/pasados", () => {
  const result = getUpcomingFixtures(
    [fixture(20, 8), fixture(10, 8), fixture(12, 8, true), fixture(1, 8)],
    { day: 5, month: 8, year: 2026 },
    2
  );
  assert.deepEqual(result.map((item) => item.day), [10, 20]);
});

test("calcula ventanas de mercado", () => {
  assert.equal(getTransferWindowStatus({ day: 31, month: 1, year: 2026 }).isOpen, true);
  assert.match(getTransferWindowStatus({ day: 1, month: 2, year: 2026 }).detail, /abre en/);
  assert.equal(getTransferWindowStatus({ day: 15, month: 6, year: 2026 }).isOpen, true);
});

test("genera alertas de tarjetas, contrato, moral y promesas", () => {
  const alerts = buildSquadAlerts({
    squad: [player({ yellow_cards: 4, contract_until: 2027, morale: { morale: 1 } })],
    injuries: [],
    promises: [{
      id: 1,
      ea_player_id: 10,
      player_name: "Jugador",
      promise_type: "minutes",
      baseline_minutes: 0,
      baseline_matches: 0,
      target_delta_minutes: 180,
      created_date: "1/8/2026",
      deadline_date: "10/8/2026",
      status: "active",
      resolved_date: "",
    }],
    currentDate: { day: 5, month: 8, year: 2026 },
    referenceYear: 2026,
  });
  assert.equal(alerts.length, 4);
  assert.equal(alerts[0].tone, "danger");
});

test("estima forma por lesión y carga reciente", () => {
  assert.equal(estimatePlayerCondition(player({ recent_minutes_14d: 600 })).label, "Muy cargado");
  assert.equal(estimatePlayerCondition(player({ recent_minutes_14d: 180 })).label, "En forma");
});

test("construye objetivos de club con estados", () => {
  const objectives = buildClubObjectives({
    leaguePosition: 2,
    leagueTeams: 20,
    boardMood: 80,
    fansMood: 70,
    squadMood: 40,
    weeklyWages: 1_000_000,
    transferBudget: 20_000_000,
    clubOvr: 80,
    hasEuropeanFootball: true,
  });
  assert.equal(objectives.length, 5);
  assert.equal(objectives[0].status, "cumplido");
  assert.equal(objectives[4].status, "en riesgo");

  const giant = buildClubObjectives({
    leaguePosition: 5,
    leagueTeams: 20,
    boardMood: 55,
    fansMood: 50,
    squadMood: 65,
    weeklyWages: 3_000_000,
    transferBudget: 90_000_000,
    clubOvr: 86,
    hasEuropeanFootball: false,
  });
  assert.equal(giant[0].status, "en riesgo");
  assert.equal(giant[1].status, "en riesgo");
});

test("avisos hablados o con acuerdo se quitan y reaparecen al tocar revisar", () => {
  const base = {
    squad: [player({ contract_until: 2027, morale: { morale: 1 } })],
    injuries: [],
    currentDate: { day: 5, month: 8, year: 2026 },
    referenceYear: 2026,
  };
  // Sin hablar: contrato + moral.
  assert.equal(buildSquadAlerts({ ...base, promises: [] }).length, 2);
  // Hablado hace 3 días: se quitan de momento.
  assert.equal(
    buildSquadAlerts({
      ...base,
      promises: [],
      recentTalks: [{ ea_player_id: 10, days_ago: 3, talk_type: "contract_future" }],
    }).length,
    0
  );
  // Acuerdo de revisar a final de temporada lejos: contrato fuera, moral sigue.
  const agreement = {
    id: 2,
    ea_player_id: 10,
    player_name: "Jugador",
    promise_type: "contract_review",
    baseline_minutes: 0,
    baseline_matches: 0,
    target_delta_minutes: 0,
    created_date: "5/8/2026",
    deadline_date: "30/6/2027",
    status: "active",
    resolved_date: "",
  };
  const withAgreement = buildSquadAlerts({ ...base, promises: [agreement] });
  assert.equal(withAgreement.some((a) => a.id.startsWith("contract-")), false);
  // Cuando se acerca la fecha del acuerdo, el aviso reaparece.
  const dueSoon = buildSquadAlerts({
    ...base,
    promises: [agreement],
    currentDate: { day: 10, month: 6, year: 2027 },
    referenceYear: 2027,
  });
  assert.equal(dueSoon.some((a) => a.title.includes("toca revisar")), true);
});
