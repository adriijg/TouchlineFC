import type {
  ClubTransferHistoryRow,
  LiveFixture,
  LiveLeagueFixture,
  LiveLeagueStanding,
  PlayedMatchRow,
} from "../types/career.ts";

/** Formaciones seleccionables sobre la pizarra (slots por posición). */
export const FORMATIONS: Record<string, string[]> = {
  "4-3-3": ["POR", "LD", "DFC", "DFC", "LI", "MCD", "MC", "MC", "ED", "DC", "EI"],
  "4-4-2": ["POR", "LD", "DFC", "DFC", "LI", "MD", "MC", "MC", "MI", "DC", "DC"],
  "4-2-3-1": ["POR", "LD", "DFC", "DFC", "LI", "MCD", "MCD", "ED", "MCO", "EI", "DC"],
  "4-5-1": ["POR", "LD", "DFC", "DFC", "LI", "MD", "MC", "MCO", "MC", "MI", "DC"],
  "3-5-2": ["POR", "DFC", "DFC", "DFC", "CAD", "MCD", "MC", "MCO", "CAI", "DC", "DC"],
  "5-3-2": ["POR", "CAD", "DFC", "DFC", "DFC", "CAI", "MC", "MC", "MC", "DC", "DC"],
  "3-4-3": ["POR", "DFC", "DFC", "DFC", "MD", "MC", "MC", "MI", "ED", "DC", "EI"],
  "4-1-4-1": ["POR", "LD", "DFC", "DFC", "LI", "MCD", "MD", "MC", "MC", "MI", "DC"],
  "3-4-2-1": ["POR", "DFC", "DFC", "DFC", "CAD", "MC", "MC", "CAI", "MCO", "MCO", "DC"],
  "4-3-1-2": ["POR", "LD", "DFC", "DFC", "LI", "MC", "MCD", "MC", "MCO", "DC", "DC"],
};

export function isValidFormation(key: string): boolean {
  return Object.prototype.hasOwnProperty.call(FORMATIONS, key);
}

/** Clave única de partido: fecha + equipos + competición (no solo fecha). */
export function fixtureKey(f: {
  day: number;
  month: number;
  year: number;
  home_team_id?: number;
  away_team_id?: number;
  home_name: string;
  away_name: string;
  comp_name: string;
}): string {
  const date = f.year * 10000 + f.month * 100 + f.day;
  const home = f.home_team_id && f.home_team_id > 0 ? `#${f.home_team_id}` : f.home_name;
  const away = f.away_team_id && f.away_team_id > 0 ? `#${f.away_team_id}` : f.away_name;
  return `${date}|${home}|${away}|${f.comp_name}`;
}

export interface KnockoutTie {
  round: string;
  homeName: string;
  awayName: string;
  homeGoals: number | null;
  awayGoals: number | null;
  played: boolean;
  dateLabel: string;
  winner: string | null;
}

const KNOCKOUT_HINTS = [
  "copa",
  "cup",
  "champions",
  "europa",
  "conference",
  "supercopa",
  "super cup",
  "playoff",
  "play-off",
  "eliminatoria",
];

export function isKnockoutCompetition(compName: string): boolean {
  const low = compName.toLowerCase();
  return KNOCKOUT_HINTS.some((h) => low.includes(h));
}

/**
 * Construye el cuadro de eliminatorias desde los fixtures sincronizados.
 * Agrupa por ronda usando matchday cuando existe; si el bridge no expone
 * la ronda, se etiqueta por fecha. Sin datos inventados.
 */
export function buildKnockoutTies(
  standings: LiveLeagueStanding[],
  userFixtures: LiveFixture[]
): { compName: string; ties: KnockoutTie[] }[] {
  const byComp = new Map<string, KnockoutTie[]>();
  const seen = new Set<string>();

  const push = (compName: string, tie: KnockoutTie, key: string) => {
    if (seen.has(key)) return;
    seen.add(key);
    const list = byComp.get(compName) ?? [];
    list.push(tie);
    byComp.set(compName, list);
  };

  for (const lg of standings) {
    if (!isKnockoutCompetition(lg.league_name)) continue;
    for (const fx of lg.fixtures as LiveLeagueFixture[]) {
      push(
        lg.league_name,
        {
          round: fx.matchday > 0 ? `Ronda/Jornada ${fx.matchday}` : "Eliminatoria",
          homeName: fx.home_name,
          awayName: fx.away_name,
          homeGoals: fx.played ? fx.home_goals ?? null : null,
          awayGoals: fx.played ? fx.away_goals ?? null : null,
          played: fx.played,
          dateLabel: `${fx.day}/${fx.month}/${fx.year}`,
          winner:
            fx.played && fx.home_goals != null && fx.away_goals != null
              ? fx.home_goals > fx.away_goals
                ? fx.home_name
                : fx.away_goals > fx.home_goals
                  ? fx.away_name
                  : null
              : null,
        },
        `${lg.league_name}|${fixtureKey({ ...fx, comp_name: lg.league_name })}`
      );
    }
  }
  for (const fx of userFixtures) {
    if (!isKnockoutCompetition(fx.comp_name)) continue;
    push(
      fx.comp_name,
      {
        round: "Eliminatoria",
        homeName: fx.home_name,
        awayName: fx.away_name,
        homeGoals: fx.played ? fx.home_goals ?? null : null,
        awayGoals: fx.played ? fx.away_goals ?? null : null,
        played: fx.played,
        dateLabel: `${fx.day}/${fx.month}/${fx.year}`,
        winner:
          fx.played && fx.home_goals != null && fx.away_goals != null
            ? fx.home_goals > fx.away_goals
              ? fx.home_name
              : fx.away_goals > fx.home_goals
                ? fx.away_name
                : null
            : null,
      },
      `${fx.comp_name}|${fixtureKey(fx)}`
    );
  }

  return [...byComp.entries()]
    .map(([compName, ties]) => ({
      compName,
      ties: ties.sort((a, b) => a.round.localeCompare(b.round) || a.dateLabel.localeCompare(b.dateLabel)),
    }))
    .sort((a, b) => a.compName.localeCompare(b.compName));
}

export interface CareerRecords {
  biggestSigning: ClubTransferHistoryRow | null;
  biggestSale: ClubTransferHistoryRow | null;
  biggestWin: PlayedMatchRow | null;
  heaviestDefeat: PlayedMatchRow | null;
  longestUnbeaten: number;
  totalSpent: number;
  totalEarned: number;
}

/**
 * Récords de carrera solo con operaciones de TU club (antes se contaminaban
 * con operaciones entre clubes de la IA) y sin "mayor victoria" si todo
 * fueron derrotas/empates.
 */
export function buildCareerRecords(args: {
  transfers: ClubTransferHistoryRow[];
  matches: PlayedMatchRow[];
  userTeamId: number | null;
  userTeamName: string;
}): CareerRecords {
  const { transfers, matches, userTeamId, userTeamName } = args;
  const isMine = (t: ClubTransferHistoryRow) =>
    (userTeamId != null && (t.from_team_id === userTeamId || t.to_team_id === userTeamId)) ||
    t.from_team_name === userTeamName ||
    t.to_team_name === userTeamName;
  const mine = transfers.filter(isMine);
  const signings = mine.filter(
    (t) => t.transfer_type === "signing" || (userTeamId != null && t.to_team_id === userTeamId)
  );
  const sales = mine.filter(
    (t) => t.transfer_type === "sale" || (userTeamId != null && t.from_team_id === userTeamId)
  );
  const byFeeDesc = (a: ClubTransferHistoryRow, b: ClubTransferHistoryRow) => b.fee - a.fee;

  const played = matches
    .filter((m) => m.user_goals != null && m.opp_goals != null)
    .sort((a, b) => a.match_date_int - b.match_date_int);
  let biggestWin: PlayedMatchRow | null = null;
  let heaviestDefeat: PlayedMatchRow | null = null;
  let unbeaten = 0;
  let longestUnbeaten = 0;
  for (const m of played) {
    const diff = (m.user_goals ?? 0) - (m.opp_goals ?? 0);
    if (diff > 0) {
      if (!biggestWin || diff > (biggestWin.user_goals ?? 0) - (biggestWin.opp_goals ?? 0)) {
        biggestWin = m;
      }
      unbeaten += 1;
    } else if (diff === 0) {
      unbeaten += 1;
    } else {
      if (
        !heaviestDefeat ||
        diff < (heaviestDefeat.user_goals ?? 0) - (heaviestDefeat.opp_goals ?? 0)
      ) {
        heaviestDefeat = m;
      }
      unbeaten = 0;
    }
    longestUnbeaten = Math.max(longestUnbeaten, unbeaten);
  }

  return {
    biggestSigning: [...signings].sort(byFeeDesc)[0] ?? null,
    biggestSale: [...sales].sort(byFeeDesc)[0] ?? null,
    biggestWin,
    heaviestDefeat,
    longestUnbeaten,
    totalSpent: signings.reduce((acc, t) => acc + Math.max(0, t.fee), 0),
    totalEarned: sales.reduce((acc, t) => acc + Math.max(0, t.fee), 0),
  };
}

/** Dorsales 1-25: pool completo, sin duplicados ni jugadores sin dorsal si caben. */
export function assignJerseys1To25<T extends { playerid: number; jersey?: number | null; ovr?: number | null; position_id?: number | null }>(
  squad: T[]
): Map<number, number> {
  const result = new Map<number, number>();
  const used = new Set<number>();
  // Primero respeta dorsales válidos 1-25 ya asignados (sin duplicar)
  for (const p of squad) {
    const j = p.jersey ?? 0;
    if (j >= 1 && j <= 25 && !used.has(j) && result.size < 25) {
      result.set(p.playerid, j);
      used.add(j);
    }
  }
  // Resto por OVR (porteros primero para el 1 si está libre)
  const rest = squad
    .filter((p) => !result.has(p.playerid))
    .sort((a, b) => {
      const gkA = a.position_id === 0 ? 1 : 0;
      const gkB = b.position_id === 0 ? 1 : 0;
      return gkB - gkA || (b.ovr ?? 0) - (a.ovr ?? 0);
    });
  for (const p of rest) {
    if (result.size >= 25) break;
    for (let n = 1; n <= 25; n += 1) {
      if (!used.has(n)) {
        result.set(p.playerid, n);
        used.add(n);
        break;
      }
    }
  }
  return result;
}
