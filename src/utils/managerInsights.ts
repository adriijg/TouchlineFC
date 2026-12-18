import { normalizeMorale } from "../data/selectors.ts";
import type {
  CareerDate,
  LiveFixture,
  LiveSquadPlayer,
  PlayerInjury,
  PlayerPromise,
} from "../types/career";

export interface ManagerAlert {
  id: string;
  tone: "danger" | "warning" | "info";
  title: string;
  detail: string;
  playerId?: number;
  /** Tema de conversación sugerido para resolverla hablando. */
  talkTopic?: string;
}

export interface TransferWindowStatus {
  isOpen: boolean;
  label: string;
  detail: string;
  daysRemaining: number;
}

const DAY_MS = 86_400_000;

export function careerDateToUtc(date: CareerDate): number {
  return Date.UTC(date.year, date.month - 1, date.day);
}

export function fixtureDateToUtc(fixture: LiveFixture): number {
  return Date.UTC(fixture.year, fixture.month - 1, fixture.day);
}

export function daysBetween(from: CareerDate, toUtc: number): number {
  return Math.round((toUtc - careerDateToUtc(from)) / DAY_MS);
}

export function getUpcomingFixtures(
  fixtures: LiveFixture[],
  currentDate: CareerDate | null | undefined,
  limit = 5
): LiveFixture[] {
  // Sin fecha actual no se puede saber qué es "próximo": no devolver pasados.
  if (!currentDate) return [];
  const today = careerDateToUtc(currentDate);
  return fixtures
    .filter((fixture) => !fixture.played && fixtureDateToUtc(fixture) >= today)
    .sort((a, b) => fixtureDateToUtc(a) - fixtureDateToUtc(b))
    .slice(0, limit);
}

export function getTransferWindowStatus(
  currentDate: CareerDate | null | undefined
): TransferWindowStatus {
  if (!currentDate) {
    return {
      isOpen: false,
      label: "Mercado sin sincronizar",
      detail: "Sincroniza EA FC 25 para calcular la ventana actual.",
      daysRemaining: 0,
    };
  }

  const { day, month, year } = currentDate;
  const today = careerDateToUtc(currentDate);
  const windows = [
    { start: Date.UTC(year, 0, 1), end: Date.UTC(year, 0, 31), name: "ventana de enero" },
    { start: Date.UTC(year, 5, 15), end: Date.UTC(year, 7, 31), name: "ventana de verano" },
    { start: Date.UTC(year + 1, 0, 1), end: Date.UTC(year + 1, 0, 31), name: "ventana de enero" },
  ];

  for (const window of windows) {
    if (today >= window.start && today <= window.end) {
      const daysRemaining = Math.round((window.end - today) / DAY_MS);
      return {
        isOpen: true,
        label: `Mercado abierto · ${window.name}`,
        detail:
          daysRemaining === 0
            ? "Último día de mercado."
            : `Cierra en ${daysRemaining} día${daysRemaining === 1 ? "" : "s"}.`,
        daysRemaining,
      };
    }
    if (today < window.start) {
      const daysRemaining = Math.round((window.start - today) / DAY_MS);
      return {
        isOpen: false,
        label: "Mercado cerrado",
        detail: `La ${window.name} abre en ${daysRemaining} día${daysRemaining === 1 ? "" : "s"}; puedes cerrar preacuerdos.`,
        daysRemaining,
      };
    }
  }

  // La ventana de enero del año siguiente siempre cubre este caso; se deja
  // un retorno seguro para mantener la función total.
  void day;
  void month;
  return {
    isOpen: false,
    label: "Mercado cerrado",
    detail: "Puedes negociar preacuerdos para la próxima ventana.",
    daysRemaining: 0,
  };
}

export function parseSpanishDate(value: string): number | null {
  const parts = value.trim().split(/[/-]/).map(Number);
  if (parts.length !== 3 || parts.some((part) => !Number.isFinite(part))) return null;
  const [day, month, year] = parts;
  if (day < 1 || day > 31 || month < 1 || month > 12 || year < 2000) return null;
  const utc = Date.UTC(year, month - 1, day);
  const check = new Date(utc);
  if (
    check.getUTCDate() !== day ||
    check.getUTCMonth() !== month - 1 ||
    check.getUTCFullYear() !== year
  ) {
    return null; // fecha imposible (31/02)
  }
  return utc;
}

function moraleScore(player: LiveSquadPlayer): number | null {
  return normalizeMorale(player.morale?.morale);
}

export function buildSquadAlerts(args: {
  squad: LiveSquadPlayer[];
  injuries: PlayerInjury[];
  promises: PlayerPromise[];
  currentDate: CareerDate | null | undefined;
  referenceYear: number;
  /** Charlas recientes (días desde la charla) para no repetir avisos ya hablados. */
  recentTalks?: { ea_player_id: number; days_ago: number; talk_type: string }[];
}): ManagerAlert[] {
  const { squad, injuries, promises, currentDate, referenceYear, recentTalks = [] } = args;
  const alerts: ManagerAlert[] = [];
  // Si ya hablaste con el jugador hace poco, el aviso se quita de momento:
  // reaparece cuando pasa el enfriamiento o llega la fecha del acuerdo.
  const talkedWithin = (playerId: number, days: number) =>
    recentTalks.some((t) => t.ea_player_id === playerId && t.days_ago >= 0 && t.days_ago <= days);
  const activeAgreement = (playerId: number, types: string[]) =>
    promises.find(
      (pr) => pr.ea_player_id === playerId && pr.status === "active" && types.includes(pr.promise_type)
    );
  const agreementDueIn = (deadline: string) => {
    if (!currentDate) return null;
    const utc = parseSpanishDate(deadline);
    return utc === null ? null : daysBetween(currentDate, utc);
  };

  for (const player of squad) {
    const name = player.name ?? `Jugador #${player.playerid}`;
    const yellows = player.yellow_cards ?? 0;
    if (yellows >= 4 && !talkedWithin(player.playerid, 7)) {
      alerts.push({
        id: `cards-${player.playerid}`,
        tone: yellows >= 5 ? "danger" : "warning",
        title: `${name}: apercibido`,
        detail: `${yellows} amarillas acumuladas; revisa el ciclo de sanción de su competición.`,
        playerId: player.playerid,
        talkTopic: "warn",
      });
    }
    if (player.contract_until && player.contract_until <= referenceYear + 1) {
      const agreement = activeAgreement(player.playerid, ["renewal", "contract_review"]);
      const dueIn = agreement ? agreementDueIn(agreement.deadline_date) : null;
      if (agreement && dueIn !== null && dueIn > 30) {
        // Acuerdo registrado (renovar o revisar a final de temporada):
        // el aviso se quita y reaparece cuando se acerque la fecha.
      } else if (agreement) {
        alerts.push({
          id: `contract-${player.playerid}`,
          tone: "warning",
          title: `${name}: toca revisar su contrato`,
          detail:
            agreement.promise_type === "renewal"
              ? `Acordaste renovarle; la fecha límite es ${agreement.deadline_date}.`
              : `Acordaste revisar su contrato el ${agreement.deadline_date}.`,
          playerId: player.playerid,
          talkTopic: "contract_future",
        });
      } else if (!talkedWithin(player.playerid, 14)) {
        alerts.push({
          id: `contract-${player.playerid}`,
          tone: player.contract_until <= referenceYear ? "danger" : "warning",
          title: `${name}: contrato por expirar`,
          detail: `Finaliza en ${player.contract_until}. Habla con él: acordar renovar o revisar a final de temporada.`,
          playerId: player.playerid,
          talkTopic: "contract_future",
        });
      }
    }
    const morale = moraleScore(player);
    if (morale !== null && morale < 40 && !talkedWithin(player.playerid, 14)) {
      alerts.push({
        id: `morale-${player.playerid}`,
        tone: "danger",
        title: `${name}: descontento`,
        detail: `Moral estimada ${Math.round(morale)}%. Hablar con él puede evitar que pida salir.`,
        playerId: player.playerid,
        talkTopic: "motivate",
      });
    }
  }

  for (const injury of injuries.filter((item) => {
    if (talkedWithin(item.ea_player_id, 14)) return false;
    if (item.status !== "active") return false;
    if (!currentDate) return true;
    const ret = parseSpanishDate(item.expected_return_date);
    return ret === null || daysBetween(currentDate, ret) > 0;
  })) {
    alerts.push({
      id: `injury-${injury.id}`,
      tone: injury.severity === "severe" ? "danger" : "warning",
      title: `${injury.player_name}: ${injury.injury_name}`,
      detail: `Alta prevista: ${injury.expected_return_date}.`,
      playerId: injury.ea_player_id,
    });
  }

  for (const promise of promises.filter(
    (item) =>
      item.status === "active" &&
      item.promise_type !== "contract_review" &&
      item.promise_type !== "loan_review" &&
      item.promise_type !== "renewal"
  )) {
    const deadline = parseSpanishDate(promise.deadline_date);
    const remaining = currentDate && deadline !== null ? daysBetween(currentDate, deadline) : null;
    if (remaining !== null && remaining <= 10) {
      alerts.push({
        id: `promise-${promise.id}`,
        tone: remaining < 0 ? "danger" : "warning",
        title: `${promise.player_name}: promesa por vencer`,
        detail:
          remaining < 0
            ? `Venció hace ${Math.abs(remaining)} día${Math.abs(remaining) === 1 ? "" : "s"}.`
            : remaining === 0
              ? "Vence hoy."
              : `Quedan ${remaining} día${remaining === 1 ? "" : "s"} para cumplirla.`,
        playerId: promise.ea_player_id,
        talkTopic: "promise_minutes",
      });
    }
  }

  const toneRank = { danger: 0, warning: 1, info: 2 } as const;
  return alerts.sort((a, b) => toneRank[a.tone] - toneRank[b.tone] || a.title.localeCompare(b.title));
}

export interface ConditionEstimate {
  score: number;
  label: string;
  tone: "good" | "ok" | "warn" | "bad";
  detail: string;
}

export function estimatePlayerCondition(
  player: LiveSquadPlayer,
  activeInjury?: PlayerInjury
): ConditionEstimate {
  if (activeInjury?.is_infiltrated) {
    return { score: 100, label: "Infiltrado", tone: "warn", detail: "Disponible para el partido; recuperación posterior más larga." };
  }
  if (activeInjury) {
    const score = Math.max(5, Math.min(95, activeInjury.fitness_impact || 5));
    return {
      score,
      label: activeInjury.severity === "knock" ? "Tocado" : "Lesionado",
      tone: score >= 55 ? "warn" : "bad",
      detail: `${activeInjury.injury_name}; alta prevista ${activeInjury.expected_return_date}.`,
    };
  }

  const recent = player.recent_minutes_14d;
  if (typeof recent !== "number") {
    return { score: 95, label: "Disponible", tone: "good", detail: "Sin parte médico activo." };
  }
  // Condición continua: óptimo ~180-270' en 14 días; por encima la carga
  // resta de forma gradual (antes había un escalón ≥540' inalcanzable) y
  // por debajo falta ritmo.
  let score: number;
  if (recent <= 270) {
    score = 84 + (recent / 270) * 13; // 84 sin ritmo -> 97 en forma
  } else {
    score = 97 - Math.min(34, (recent - 270) * 0.11);
  }
  score = Math.round(Math.max(55, Math.min(99, score)));
  if (recent >= 420) {
    return { score, label: "Muy cargado", tone: "warn", detail: `${recent}' en 14 días; valora rotación.` };
  }
  if (recent >= 315) {
    return { score, label: "Cargado", tone: "ok", detail: `${recent}' en 14 días.` };
  }
  if (recent >= 90) {
    return { score, label: "En forma", tone: "good", detail: `${recent}' en 14 días.` };
  }
  return { score, label: "Sin ritmo", tone: "ok", detail: `${recent}' en 14 días; le falta continuidad.` };
}

export interface ClubObjective {
  area: "Directiva" | "Afición" | "Vestuario";
  title: string;
  detail: string;
  progress: number;
  status: "cumplido" | "en curso" | "en riesgo";
}

export function buildClubObjectives(args: {
  leaguePosition?: number | null;
  leagueTeams?: number | null;
  boardMood: number;
  fansMood: number;
  squadMood: number;
  weeklyWages: number;
  transferBudget?: number | null;
}): ClubObjective[] {
  const { leaguePosition, leagueTeams, boardMood, fansMood, squadMood, weeklyWages, transferBudget } = args;
  const total = leagueTeams && leagueTeams > 0 ? leagueTeams : 20;
  const target = Math.max(1, Math.ceil(total * 0.35));
  const leagueProgress = leaguePosition
    ? Math.max(5, Math.min(100, Math.round(((total - leaguePosition + 1) / total) * 100)))
    : 35;
  const wagePressure = weeklyWages > 0 && transferBudget != null
    ? Math.min(100, Math.round((weeklyWages * 52 * 100) / Math.max(1, transferBudget + weeklyWages * 52)))
    : 35;

  return [
    {
      area: "Directiva",
      title: leaguePosition ? `Terminar entre los ${target} primeros` : "Competir en la zona alta",
      detail: leaguePosition
        ? `Ahora vas #${leaguePosition} de ${total}. Confianza ${boardMood}%.`
        : `Sincroniza la liga para fijar la meta. Confianza ${boardMood}%.`,
      progress: leagueProgress,
      status: leaguePosition && leaguePosition <= target ? "cumplido" : boardMood < 45 ? "en riesgo" : "en curso",
    },
    {
      area: "Directiva",
      title: "Mantener la economía bajo control",
      detail: weeklyWages > 0
        ? `Masa salarial semanal registrada; presión salarial estimada ${wagePressure}%.`
        : "Sincroniza salarios y presupuesto para evaluar la economía.",
      progress: Math.max(5, 100 - wagePressure),
      status: wagePressure >= 75 ? "en riesgo" : "en curso",
    },
    {
      area: "Afición",
      title: "Mantener a la grada de tu lado",
      detail: `Ánimo actual ${fansMood}%. Los resultados y el juego ofensivo lo mueven.`,
      progress: fansMood,
      status: fansMood >= 65 ? "cumplido" : fansMood < 45 ? "en riesgo" : "en curso",
    },
    {
      area: "Vestuario",
      title: "Vestuario cohesionado",
      detail: `Ánimo de plantilla ${squadMood}%. Cumplir promesas y repartir minutos ayuda.`,
      progress: squadMood,
      status: squadMood >= 65 ? "cumplido" : squadMood < 45 ? "en riesgo" : "en curso",
    },
  ];
}
