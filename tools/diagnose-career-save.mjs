/**
 * Diagnóstico de solo lectura de un archivo ManagerCareer de EA FC 25.
 *
 * Descubre y parsea las secciones reales del save de FC 25 (layout verificado
 * sobre ManagerCareer20261226142306090; 1 byte de cabecera distinto respecto a eafc-db-kit):
 *   - compavg (50 B/reg): árbol de competiciones/fases/grupos (C53, C13, C19, C31, C16, C10, C308, C223...)
 *   - stagadv (23 B/reg): filas de clasificación (groupId, teamId, home W/D/L/GF/GA, away W/D/L/GF/GA, pts)
 *   - teams   (23 B/reg): partidos/fixtures con fecha, hora, índices de standing, goles y decisión
 *   - stndgs  (72 B/reg): estadísticas de jugadores por competición (si coinciden con marker 01 01)
 *
 * Trabaja SIEMPRE sobre una copia del save. Nunca modifica el original.
 */
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i++) {
    if (argv[i].startsWith("--") && i + 1 < argv.length) {
      args[argv[i].slice(2)] = argv[++i];
    }
  }
  return args;
}

function isSectionName(bytes, start, length) {
  for (let i = 0; i < length; i++) {
    const b = bytes[start + i];
    if (b < 0x61 || b > 0x7a) return false;
  }
  return true;
}

function findCareerSections(bytes) {
  const found = [];
  for (let offset = 0; offset + 8 < bytes.length; offset++) {
    const len = bytes[offset];
    if (len < 4 || len > 16 || bytes[offset + 1] !== 0 || bytes[offset + 2] !== 0 || bytes[offset + 3] !== 0) {
      continue;
    }
    const nameStart = offset + 4;
    if (nameStart + len >= bytes.length) continue;
    if (bytes[nameStart + len] !== 0x01 || !isSectionName(bytes, nameStart, len)) continue;
    found.push({
      name: String.fromCharCode(...bytes.subarray(nameStart, nameStart + len)),
      offset,
    });
    offset = nameStart + len;
  }
  return found.map((s, idx) => ({
    ...s,
    dataStart: s.offset + 4 + s.name.length,
    end: found[idx + 1]?.offset ?? bytes.length,
    byteLength: (found[idx + 1]?.offset ?? bytes.length) - s.offset,
  }));
}

function parseCompAvg(buf, sec) {
  const map = new Map();
  const list = [];
  const stride = 50;
  for (let o = sec.dataStart; o + stride <= sec.end; o += stride) {
    if (buf[o] !== 0x01 || buf[o + 1] !== 0x01 || buf[o + 4] !== 0xff) break;
    const id = buf.readUInt16LE(o + 5);
    const level = buf.readUInt8(o + 7);
    const parentRaw = buf.readUInt16LE(o + 8);
    const parentId = parentRaw === 0xffff ? null : parentRaw;
    const code = buf.subarray(o + 10, o + 17).toString("latin1").replace(/\0.*/, "");
    const nameKey = buf.subarray(o + 17, o + 50).toString("latin1").replace(/\0.*/, "");
    const node = { id, level, parentId, code, nameKey };
    map.set(id, node);
    list.push(node);
  }
  return { list, map };
}

function parseStagAdv(buf, sec) {
  const rows = [];
  const byIndex = new Map();
  const stride = 23;
  for (let o = sec.dataStart; o + stride <= sec.end; o += stride) {
    if (buf[o] !== 0x01 || buf[o + 1] !== 0x01 || buf[o + 4] !== 0xff) break;
    const index = buf.readUInt16LE(o + 2);
    const groupId = buf.readUInt16LE(o + 5);
    const teamRaw = buf.readInt32LE(o + 7);
    const teamId = teamRaw < 0 ? null : teamRaw;
    const slot = buf.readUInt8(o + 11);
    const hw = buf.readUInt8(o + 12);
    const hd = buf.readUInt8(o + 13);
    const hl = buf.readUInt8(o + 14);
    const hgf = buf.readUInt8(o + 15);
    const hga = buf.readUInt8(o + 16);
    const aw = buf.readUInt8(o + 17);
    const ad = buf.readUInt8(o + 18);
    const al = buf.readUInt8(o + 19);
    const agf = buf.readUInt8(o + 20);
    const aga = buf.readUInt8(o + 21);
    const pts = buf.readUInt8(o + 22);
    const row = {
      index,
      groupId,
      teamId,
      slot,
      home: { w: hw, d: hd, l: hl, gf: hgf, ga: hga },
      away: { w: aw, d: ad, l: al, gf: agf, ga: aga },
      played: hw + hd + hl + aw + ad + al,
      won: hw + aw,
      drawn: hd + ad,
      lost: hl + al,
      gf: hgf + agf,
      ga: hga + aga,
      gd: hgf + agf - (hga + aga),
      pts,
    };
    rows.push(row);
    byIndex.set(index, row);
  }
  return { rows, byIndex };
}

function parseTeamsFixtures(buf, sec, standingsByIndex) {
  const decisions = [null, "regularTime", "extraTime", "penalties"];
  const fixtures = [];
  const stride = 23;
  for (let o = sec.dataStart; o + stride <= sec.end; o += stride) {
    if (buf[o] !== 0x01 || buf[o + 1] !== 0x01 || buf[o + 4] !== 0xff) break;
    const index = buf.readUInt16LE(o + 2);
    const compId = buf.readUInt16LE(o + 5);
    const round = buf.readUInt8(o + 7);
    const date = buf.readUInt32LE(o + 8);
    const time = buf.readUInt16LE(o + 12);
    const hIdx = buf.readUInt16LE(o + 14);
    const hgRaw = buf.readUInt8(o + 16);
    const hpRaw = buf.readUInt8(o + 17);
    const aIdx = buf.readUInt16LE(o + 18);
    const agRaw = buf.readUInt8(o + 20);
    const apRaw = buf.readUInt8(o + 21);
    const decCode = buf.readUInt8(o + 22);
    if (date < 20000101 || date > 20991231) continue;
    const played = decCode > 0 && decCode < decisions.length;
    const hRow = standingsByIndex.get(hIdx);
    const aRow = standingsByIndex.get(aIdx);
    fixtures.push({
      index,
      compId,
      groupId: hRow?.groupId ?? aRow?.groupId ?? null,
      round,
      date,
      time,
      played,
      decision: decisions[decCode] ?? null,
      homeTeamId: hRow?.teamId ?? null,
      awayTeamId: aRow?.teamId ?? null,
      homeGoals: played && hgRaw !== 0xff ? hgRaw : null,
      awayGoals: played && agRaw !== 0xff ? agRaw : null,
      homePens: played && hpRaw !== 0xff ? hpRaw : null,
      awayPens: played && apRaw !== 0xff ? apRaw : null,
    });
  }
  return fixtures;
}

function findAncestorCompetition(nodeId, compMap) {
  let cur = compMap.get(nodeId);
  let steps = 0;
  while (cur && steps < 6) {
    if (cur.level === 3) return cur;
    cur = cur.parentId != null ? compMap.get(cur.parentId) : undefined;
    steps++;
  }
  return null;
}

const args = parseArgs(process.argv.slice(2));
if (!args.save) {
  console.error("Uso: node tools/diagnose-career-save.mjs --save <copia_save> [--out <salida.json>]");
  process.exit(1);
}

const savePath = path.resolve(args.save);
const stat = fs.statSync(savePath);
const buf = fs.readFileSync(savePath);
const sha256 = crypto.createHash("sha256").update(buf).digest("hex").toUpperCase();

const t0 = Date.now();
const sections = findCareerSections(buf);
const secMap = new Map(sections.map((s) => [s.name, s]));

const compAvg = parseCompAvg(buf, secMap.get("compavg"));
const stagAdv = parseStagAdv(buf, secMap.get("stagadv"));
const fixtures = parseTeamsFixtures(buf, secMap.get("teams"), stagAdv.byIndex);
const elapsedMs = Date.now() - t0;

// Agrupar filas de clasificación por grupo y competición padre (level 3)
const groups = new Map();
for (const row of stagAdv.rows) {
  if (row.teamId == null) continue;
  if (!groups.has(row.groupId)) groups.set(row.groupId, []);
  groups.get(row.groupId).push(row);
}

const standingsSummary = [];
for (const [groupId, rows] of groups.entries()) {
  const compNode = findAncestorCompetition(groupId, compAvg.map);
  const groupNode = compAvg.map.get(groupId);
  const maxPlayed = rows.reduce((m, r) => Math.max(m, r.played), 0);
  const ranked = [...rows]
    .sort((a, b) => b.pts - a.pts || b.gd - a.gd || b.gf - a.gf || a.teamId - b.teamId)
    .map((r, i) => ({ pos: i + 1, ...r }));
  standingsSummary.push({
    groupId,
    groupCode: groupNode?.code ?? null,
    compObjId: compNode?.id ?? null,
    compCode: compNode?.code ?? null,
    teamCount: rows.length,
    maxPlayed,
    teams: ranked,
  });
}

// Contar fixtures por compId
const fxByComp = new Map();
let totalPlayed = 0;
let totalUnplayed = 0;
for (const fx of fixtures) {
  if (fx.played) totalPlayed++;
  else totalUnplayed++;
  if (!fxByComp.has(fx.compId)) fxByComp.set(fx.compId, { played: 0, unplayed: 0 });
  const c = fxByComp.get(fx.compId);
  if (fx.played) c.played++;
  else c.unplayed++;
}

console.log(`=== DIAGNÓSTICO SAVE EA FC 25 (${elapsedMs} ms) ===`);
console.log(`Save: ${savePath}`);
console.log(`Tamaño: ${stat.size} bytes | Modificado: ${stat.mtime.toISOString()} | SHA-256: ${sha256}`);
console.log(`compavg: ${compAvg.list.length} nodos | stagadv: ${stagAdv.rows.length} filas (${standingsSummary.length} grupos con equipos) | teams/fixtures: ${fixtures.length} (${totalPlayed} jugados, ${totalUnplayed} pendientes)`);

// Mostrar ligas con >= 8 equipos y partidos jugados
const playedLeagues = standingsSummary
  .filter((g) => g.teamCount >= 8 && g.maxPlayed > 0)
  .sort((a, b) => b.teamCount - a.teamCount || b.maxPlayed - a.maxPlayed);
console.log(`\n=== GRUPOS/LIGAS CON >= 8 EQUIPOS Y PJ > 0: ${playedLeagues.length} ===`);
for (const g of playedLeagues.slice(0, 35)) {
  const fxc = fxByComp.get(g.compObjId) ?? { played: 0, unplayed: 0 };
  const top = g.teams[0];
  console.log(
    `  ${String(g.compCode ?? "?").padEnd(6)} compObj=${String(g.compObjId).padStart(4)} grp=${String(g.groupId).padStart(4)} | teams=${String(g.teamCount).padStart(2)} | maxPJ=${String(g.maxPlayed).padStart(2)} | fx=${fxc.played}/${fxc.played + fxc.unplayed} | 1º tid=${top.teamId} (${top.played}PJ, ${top.pts}pts, ${top.gf}:${top.ga})`
  );
}

if (args.out) {
  fs.mkdirSync(path.dirname(path.resolve(args.out)), { recursive: true });
  fs.writeFileSync(
    path.resolve(args.out),
    JSON.stringify({
      meta: {
        save_path: savePath,
        size_bytes: stat.size,
        mtime_iso: stat.mtime.toISOString(),
        sha256,
        elapsed_ms: elapsedMs,
      },
      counts: {
        compavg_nodes: compAvg.list.length,
        stagadv_rows: stagAdv.rows.length,
        standings_groups_with_teams: standingsSummary.length,
        leagues_played_ge8: playedLeagues.length,
        fixtures_total: fixtures.length,
        fixtures_played: totalPlayed,
        fixtures_unplayed: totalUnplayed,
      },
      standings: standingsSummary,
      fixtures,
    }),
    "utf8"
  );
  console.log(`\nJSON guardado en: ${path.resolve(args.out)}`);
}
