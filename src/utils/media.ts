import { convertFileSrc } from "@tauri-apps/api/core";
import type { AssetsStatus } from "../types/career";

// Mapa completo de IDs de posición EA (0-27), incluidos los laterales
// (4/6 DFC, 9/11 MCD, 13/15 MC, 17/19 MCO, 20/22 SD, 24/26 DC).
export const POS_LABELS: Record<number, string> = {
  0: "POR",
  1: "DFC",
  2: "CAD",
  3: "LD",
  4: "DFC",
  5: "DFC",
  6: "DFC",
  7: "LI",
  8: "CAI",
  9: "MCD",
  10: "MCD",
  11: "MCD",
  12: "MD",
  13: "MC",
  14: "MC",
  15: "MC",
  16: "MI",
  17: "MCO",
  18: "MCO",
  19: "MCO",
  20: "SD",
  21: "SD",
  22: "SD",
  23: "ED",
  24: "DC",
  25: "DC",
  26: "DC",
  27: "EI",
};

export const POSITION_OPTIONS: { id: number; label: string }[] = [
  { id: 0, label: "POR" },
  { id: 3, label: "LD" },
  { id: 5, label: "DFC" },
  { id: 7, label: "LI" },
  { id: 2, label: "CAD" },
  { id: 8, label: "CAI" },
  { id: 10, label: "MCD" },
  { id: 14, label: "MC" },
  { id: 18, label: "MCO" },
  { id: 12, label: "MD" },
  { id: 16, label: "MI" },
  { id: 23, label: "ED" },
  { id: 27, label: "EI" },
  { id: 21, label: "SD" },
  { id: 25, label: "DC" },
];

export function posIdToLabel(posId: number | null): string {
  if (posId === null || posId === undefined) return "MED";
  return POS_LABELS[posId] ?? "MED";
}

export type PosLine = "gk" | "def" | "mid" | "att";

export function getPosLine(label: string): PosLine {
  switch (label) {
    case "POR":
      return "gk";
    case "DFC":
    case "LD":
    case "LI":
    case "CAD":
    case "CAI":
      return "def";
    case "DC":
    case "SD":
    case "ED":
    case "EI":
      return "att";
    default:
      return "mid";
  }
}

export function getCrestUrl(
  assets: AssetsStatus | null,
  eaTeamId: number | null | undefined
): string | null {
  if (!assets || !eaTeamId || assets.crests_count === 0) return null;
  return convertFileSrc(`${assets.assets_dir}\\crest\\l${eaTeamId}.png`);
}

export function getFlagUrl(
  assets: AssetsStatus | null,
  nationId: number | null | undefined
): string | null {
  if (!assets || !nationId || assets.flags_count === 0) return null;
  return convertFileSrc(`${assets.assets_dir}\\flags\\f_${nationId}.png`);
}

export function getFaceUrl(
  assets: AssetsStatus | null,
  eaPlayerId: number | null | undefined
): string | null {
  if (!assets || !eaPlayerId || assets.renders_count === 0) return null;
  return convertFileSrc(`${assets.renders_dir}\\p${eaPlayerId}.PNG`);
}

export function getInitials(name: string | null | undefined): string {
  if (!name || !name.trim()) return "?";
  const parts = name.trim().split(/\s+/);
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return (parts[0][0] + parts[parts.length - 1][0]).toUpperCase();
}

export function formatMoney(val: number): string {
  if (!Number.isFinite(val)) return "—";
  const sign = val < 0 ? "-" : "";
  const abs = Math.abs(val);
  if (abs >= 999_950) {
    return `${sign}${(abs / 1_000_000).toFixed(1)} M€`;
  }
  if (abs >= 1_000) {
    return `${sign}${Math.round(abs / 1_000)} K€`;
  }
  return `${sign}${Math.round(abs)} €`;
}

export interface AttrGroup {
  title: string;
  items: { key: string; label: string }[];
}

export const ATTRIBUTE_GROUPS: AttrGroup[] = [
  {
    title: "Ataque",
    items: [
      { key: "crossing", label: "Centros" },
      { key: "finishing", label: "Definición" },
      { key: "headingaccuracy", label: "Prec. Cabeza" },
      { key: "shortpassing", label: "Pase corto" },
      { key: "volleys", label: "Voleas" },
    ],
  },
  {
    title: "Defensa",
    items: [
      { key: "defensiveawareness", label: "Cap. defens." },
      { key: "standingtackle", label: "Robo" },
      { key: "slidingtackle", label: "Entrada" },
    ],
  },
  {
    title: "Habilidad",
    items: [
      { key: "dribbling", label: "Regate" },
      { key: "curve", label: "Efecto" },
      { key: "freekickaccuracy", label: "Faltas" },
      { key: "longpassing", label: "Pase largo" },
      { key: "ballcontrol", label: "Control balón" },
    ],
  },
  {
    title: "Potencia",
    items: [
      { key: "shotpower", label: "Potencia tiro" },
      { key: "jumping", label: "Salto" },
      { key: "stamina", label: "Resistencia" },
      { key: "strength", label: "Fuerza" },
      { key: "longshots", label: "Tiros lejanos" },
    ],
  },
  {
    title: "Movimiento",
    items: [
      { key: "acceleration", label: "Aceleración" },
      { key: "sprintspeed", label: "Velocidad" },
      { key: "agility", label: "Agilidad" },
      { key: "reactions", label: "Reacciones" },
      { key: "balance", label: "Equilibrio" },
    ],
  },
  {
    title: "Mentalidad",
    items: [
      { key: "aggression", label: "Agresividad" },
      { key: "composure", label: "Compostura" },
      { key: "interceptions", label: "Intercepciones" },
      { key: "positioning", label: "Pos. ataque" },
      { key: "vision", label: "Visión" },
      { key: "penalties", label: "Penaltis" },
    ],
  },
  {
    title: "Portero",
    items: [
      { key: "gkdiving", label: "Estirada" },
      { key: "gkhandling", label: "Paradas" },
      { key: "gkkicking", label: "Saque" },
      { key: "gkpositioning", label: "Colocación" },
      { key: "gkreflexes", label: "Reflejos" },
    ],
  },
];
