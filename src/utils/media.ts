import { convertFileSrc } from "@tauri-apps/api/core";
import type { AssetsStatus } from "../types/career";

const POS_LABELS: Record<number, string> = {
  0: "POR",
  2: "CAD",
  3: "LD",
  5: "DFC",
  7: "LI",
  8: "CAI",
  10: "MCD",
  12: "MD",
  14: "MC",
  16: "MI",
  18: "MCO",
  21: "SD",
  23: "ED",
  25: "DC",
  27: "EI",
};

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
  if (!name) return "?";
  const parts = name.trim().split(/\s+/);
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
  return (parts[0][0] + parts[parts.length - 1][0]).toUpperCase();
}

export function formatMoney(val: number): string {
  if (val >= 1_000_000) {
    return `${(val / 1_000_000).toFixed(1)} M€`;
  }
  if (val >= 1_000) {
    return `${Math.round(val / 1_000)} K€`;
  }
  return `${val} €`;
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
