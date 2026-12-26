// Selectores y estimaciones compartidos (fuente única en el frontend).
// Antes la precedencia caché/vivo de clasificaciones, la normalización de
// moral, valor/salario, ventana de fichajes y xG/minutos estimados estaban
// duplicados inline en App.tsx con constantes distintas. Valor/salario/xG/
// minutos replican EXACTAMENTE src-tauri/src/engine/valuation.rs.
import type {
  CareerDate,
  LiveFixture,
  LiveLeagueStanding,
  LiveSquadPlayer,
} from "../types/career";

/** Clasificaciones a mostrar: caché SQLite si existe; si no, las vivas. */
export function selectStandings(
  cached: LiveLeagueStanding[],
  live: LiveLeagueStanding[] | null | undefined
): LiveLeagueStanding[] {
  return cached.length > 0 ? cached : live ?? [];
}

/** Calendario a mostrar: caché SQLite si existe; si no, el vivo. */
export function selectFixtures(
  cached: LiveFixture[],
  live: LiveFixture[] | null | undefined
): LiveFixture[] {
  return cached.length > 0 ? cached : live ?? [];
}

/**
 * Moral EA a escala 0–100. El bridge puede dar 0–5 o 0–100 según la fuente.
 * Devuelve null si no hay dato (no inventa un 72).
 */
export function normalizeMorale(
  raw: number | null | undefined
): number | null {
  if (typeof raw !== "number" || !Number.isFinite(raw)) return null;
  const score = raw <= 5 ? raw * 20 : raw;
  return Math.max(0, Math.min(100, score));
}

export interface MoraleBadge {
  label: string;
  tone: "happy" | "ok" | "warn" | "unhappy";
}

export function moraleBadge(score: number): MoraleBadge {
  if (score >= 80) return { label: "Muy feliz", tone: "happy" };
  if (score >= 60) return { label: "Contento", tone: "ok" };
  if (score >= 40) return { label: "Neutral", tone: "warn" };
  return { label: "Descontento", tone: "unhappy" };
}

/** Minutos estimados por partido sin minutos reales (constante única). */
export const ESTIMATED_MINUTES_PER_APP = 78;

export function estimateMinutes(apps: number): number {
  return Math.max(0, apps) * ESTIMATED_MINUTES_PER_APP;
}

/** xG estimado desde producción y posición: solo para mostrar con ≈, nunca como real. */
export function estimateXg(
  goals: number,
  assists: number,
  apps: number,
  positionId?: number | null
): number {
  const g = Math.max(0, goals);
  const a = Math.max(0, assists);
  const pj = Math.max(0, apps);
  let basePerApp = 0.05;
  if (positionId === 0) basePerApp = 0.0;
  else if (typeof positionId === "number" && positionId >= 1 && positionId <= 8) basePerApp = 0.02;
  else if (typeof positionId === "number" && positionId >= 9 && positionId <= 19) basePerApp = 0.06;
  else if (typeof positionId === "number" && positionId >= 20 && positionId <= 27) basePerApp = 0.12;
  return g * 0.85 + a * 0.22 + pj * basePerApp;
}

/** Espejo de valuation::estimate_market_value (con POT y edad). */
export function estimateValue(
  ovr: number,
  pot: number,
  age: number | null | undefined,
  isFree = false
): number {
  if (isFree || ovr < 45) return 0;
  const eff = ovr + Math.max(0, pot - ovr) * 0.3;
  const base = 260_000 * Math.pow(1.195, eff - 55);
  const a = age ?? 25;
  const ageFactor = a <= 21 ? 1.2 : a <= 25 ? 1.05 : a <= 28 ? 0.95 : a <= 31 ? 0.68 : 0.38;
  const val = Math.round((base * ageFactor) / 50_000) * 50_000;
  return Math.max(50_000, Math.min(350_000_000, val));
}

/** Espejo de valuation::estimate_weekly_wage. */
export function estimateSalary(ovr: number, isFree = false): number {
  if (isFree || ovr < 45) return 0;
  const w = Math.round((1_200 * Math.pow(1.188, ovr - 55)) / 500) * 500;
  return Math.max(500, Math.min(900_000, w));
}

/** Ventana de fichajes: enero completo y 15/6–31/8. */
export function isTransferWindowOpen(month: number, day = 15): boolean {
  return month === 1 || (month === 6 && day >= 15) || month === 7 || month === 8;
}

export interface NextTransferWindow {
  open: boolean;
  hasDate: boolean;
  label: string;
  effectiveDate: string;
  effectiveDateInt: number;
  agreedDate: string;
}

export function getNextTransferWindow(
  cd?: { day: number; month: number; year: number } | null
): NextTransferWindow {
  if (!cd) {
    return {
      open: false,
      hasDate: false,
      label: "Sincroniza FC 25",
      effectiveDate: "próxima ventana",
      effectiveDateInt: 0,
      agreedDate: "",
    };
  }
  const { day, month, year } = cd;
  const agreedDate = `${day}/${month}/${year}`;
  if (isTransferWindowOpen(month, day)) {
    return {
      open: true,
      hasDate: true,
      label: month === 1 ? `Enero ${year}` : `Verano ${year}`,
      effectiveDate: agreedDate,
      effectiveDateInt: year * 10000 + month * 100 + day,
      agreedDate,
    };
  }
  if ((month >= 2 && month <= 5) || (month === 6 && day < 15)) {
    return {
      open: false,
      hasDate: true,
      label: `Verano (15/6/${year})`,
      effectiveDate: `15/6/${year}`,
      effectiveDateInt: year * 10000 + 615,
      agreedDate,
    };
  }
  return {
    open: false,
    hasDate: true,
    label: `Enero (1/1/${year + 1})`,
    effectiveDate: `1/1/${year + 1}`,
    effectiveDateInt: (year + 1) * 10000 + 101,
    agreedDate,
  };
}

/** Etiqueta de temporada "YYYY/YY" desde la fecha in-game (corte en julio). */
export function seasonLabelFromDate(cd: CareerDate | null | undefined, fallbackYear: number): string {
  const startY = cd ? (cd.month >= 7 ? cd.year : cd.year - 1) : fallbackYear;
  return `${startY}/${String((startY + 1) % 100).padStart(2, "0")}`;
}

export interface TalkMoraleDelta {
  ea_player_id: number;
  morale_delta: number;
  /** Días in-game desde la charla hasta hoy. */
  days_ago: number;
}

/**
 * Moral efectiva Touchline (estimada): moral viva EA + Σ delta de charlas
 * con decaimiento de vida media ~14 días, acotada a ±15. No se escribe al
 * juego; es una capa de Touchline y se etiqueta como estimada en la UI.
 */
export function effectiveMorale(
  player: LiveSquadPlayer,
  talkDeltas: TalkMoraleDelta[]
): { score: number | null; talkBonus: number } {
  const base = normalizeMorale(player.morale?.morale);
  let bonus = 0;
  for (const t of talkDeltas) {
    if (t.ea_player_id !== player.playerid) continue;
    bonus += t.morale_delta * Math.pow(0.5, Math.max(0, t.days_ago) / 14);
  }
  bonus = Math.max(-15, Math.min(15, bonus));
  if (base === null) return { score: null, talkBonus: bonus };
  return { score: Math.max(0, Math.min(100, base + bonus)), talkBonus: bonus };
}
