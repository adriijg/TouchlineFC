import { useMemo, useState } from "react";
import type {
  AssetsStatus,
  LiveLeagueStanding,
  NewsItem,
  PlayerRow,
  TeamSummary,
} from "../types/career";
import { getCrestUrl, getFaceUrl } from "../utils/media";

// Noticias estilo FM generadas desde hechos reales de la partida (resultados,
// fichajes, lesiones, promesas, hitos...). Sin citas inventadas de medios.

export const NEWS_CATEGORY_LABELS: Record<string, string> = {
  resultado: "Resultado",
  fichaje: "Fichaje",
  lesion: "Lesión",
  sancion: "Sanción",
  hito: "Hito",
  club: "Club",
  competicion: "Competición",
};

const FILTERS: { key: string; label: string }[] = [
  { key: "all", label: "Todas" },
  { key: "resultado", label: "Resultados" },
  { key: "fichaje", label: "Fichajes" },
  { key: "lesion", label: "Lesiones" },
  { key: "club", label: "Club" },
  { key: "competicion", label: "Competición" },
  { key: "important_unread", label: "Importantes sin leer" },
];


// Arte por defecto según tipo de noticia: assets gráficos propios (SVG/CSS,
// sin hotlinks). La estructura admite imagen propia en el futuro vía
// payload_json.image_url; si no hay, se usa este arte por categoría.
export function newsImageUrl(item: NewsItem): string | null {
  try {
    const payload = JSON.parse(item.payload_json || "{}") as { image_url?: string };
    return payload.image_url && payload.image_url.trim() ? payload.image_url : null;
  } catch {
    return null;
  }
}

export function newsArtKind(item: NewsItem): string {
  const h = item.headline.toLowerCase();
  if (/derbi|clásico|clasico|klassiker|madonnina|classique/.test(h)) return "derbi";
  if (/campeón|campeon|título|titulo/.test(h)) return "campeon";
  if (/líder|lider|liderato|manda en|encabeza/.test(h)) return "liderato";
  if (item.category === "resultado") return "resultado";
  if (item.category === "fichaje") return "fichaje";
  if (item.category === "lesion") return "lesion";
  if (item.category === "sancion") return "sancion";
  if (item.category === "hito") return "hito";
  if (item.category === "competicion") return "competicion";
  return "club";
}

const NEWS_ART: Record<string, { label: string; from: string; to: string; glyph: string }> = {
  resultado: { label: "Resultado", from: "#14532d", to: "#052e16", glyph: "⚽" },
  derbi: { label: "Derbi", from: "#7f1d1d", to: "#1e3a8a", glyph: "🔥" },
  fichaje: { label: "Fichaje", from: "#713f12", to: "#422006", glyph: "✍" },
  lesion: { label: "Lesión", from: "#7f1d1d", to: "#450a0a", glyph: "✚" },
  sancion: { label: "Sanción", from: "#9a3412", to: "#431407", glyph: "▮" },
  hito: { label: "Hito", from: "#0c4a6e", to: "#082f49", glyph: "★" },
  competicion: { label: "Competición", from: "#134e4a", to: "#042f2e", glyph: "🏆" },
  liderato: { label: "Liderato", from: "#365314", to: "#1a2e05", glyph: "👑" },
  campeon: { label: "Campeón", from: "#854d0e", to: "#422006", glyph: "🏆" },
  club: { label: "Club", from: "#4c1d95", to: "#2e1065", glyph: "◆" },
};

const NEWS_LOCAL_ART: Record<string, string> = {
  resultado: "/news/match.jpg",
  liderato: "/news/match.jpg",
  derbi: "/news/derby.jpg",
  campeon: "/news/trophy.jpg",
  competicion: "/news/trophy.jpg",
  fichaje: "/news/transfer.jpg",
  lesion: "/news/injury.jpg",
  sancion: "/news/derby.jpg",
  hito: "/news/award.jpg",
  club: "/news/match.jpg",
};

export function NewsArt({ item, large = false }: { item: NewsItem; large?: boolean }) {
  const img = newsImageUrl(item);
  if (img) {
    return <img src={img} alt="" className={`news-art${large ? " is-large" : ""}`} />;
  }
  const kind = newsArtKind(item);
  const localImg = NEWS_LOCAL_ART[kind];
  if (localImg) {
    return <img src={localImg} alt="" className={`news-art${large ? " is-large" : ""}`} />;
  }
  const art = NEWS_ART[kind] ?? NEWS_ART.club;
  return (
    <div
      className={`news-art news-art-svg${large ? " is-large" : ""}`}
      style={{ background: `linear-gradient(135deg, ${art.from}, ${art.to})` }}
      role="img"
      aria-label={`Imagen por defecto: ${art.label}`}
    >
      <svg viewBox="0 0 320 180" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
        <defs>
          <linearGradient id={`na-${kind}`} x1="0" y1="0" x2="1" y2="1">
            <stop offset="0%" stopColor="#ffffff" stopOpacity="0.22" />
            <stop offset="55%" stopColor="#ffffff" stopOpacity="0.02" />
            <stop offset="100%" stopColor="#000000" stopOpacity="0.35" />
          </linearGradient>
        </defs>
        <rect width="320" height="180" fill={`url(#na-${kind})`} />
        <circle cx="160" cy="90" r="46" fill="none" stroke="#ffffff" strokeOpacity="0.35" strokeWidth="2" />
        <line x1="160" y1="0" x2="160" y2="180" stroke="#ffffff" strokeOpacity="0.25" strokeWidth="2" />
        <rect x="0" y="45" width="52" height="90" fill="none" stroke="#ffffff" strokeOpacity="0.25" strokeWidth="2" />
        <rect x="268" y="45" width="52" height="90" fill="none" stroke="#ffffff" strokeOpacity="0.25" strokeWidth="2" />
      </svg>
      <span className="news-art-glyph" aria-hidden="true">{art.glyph}</span>
      <span className="news-art-label">{art.label}</span>
    </div>
  );
}

/// Carrusel de últimas noticias para el HUB: una noticia grande con imagen
/// por defecto (o propia en el futuro), flechas y puntos.
export function HubNewsCarousel({
  items,
  onOpen,
}: {
  items: NewsItem[];
  onOpen: () => void;
}) {
  const [idx, setIdx] = useState(0);
  const list = items.slice(0, 6);
  if (list.length === 0) return null;
  const safe = ((idx % list.length) + list.length) % list.length;
  const item = list[safe];
  return (
    <div className="hub-news-carousel">
      <button type="button" className="hub-news-slide" onClick={onOpen}>
        <NewsArt item={item} large />
        <span className="hub-news-slide-body">
          <span className={`inbox-cat-pill cat-news-${item.category}`}>
            {NEWS_CATEGORY_LABELS[item.category] ?? item.category}
          </span>
          <strong>{item.headline}</strong>
          <small className="muted">
            {item.in_game_date} · {item.body.slice(0, 140)}{item.body.length > 140 ? "…" : ""}
          </small>
        </span>
      </button>
      {list.length > 1 && (
        <div className="hub-news-controls">
          <button type="button" className="btn-secondary" aria-label="Noticia anterior" onClick={() => setIdx(safe - 1)}>‹</button>
          <span className="hub-news-dots">
            {list.map((n, i) => (
              <button
                key={n.id}
                type="button"
                aria-label={`Noticia ${i + 1}`}
                className={i === safe ? "is-active" : ""}
                onClick={() => setIdx(i)}
              />
            ))}
          </span>
          <button type="button" className="btn-secondary" aria-label="Noticia siguiente" onClick={() => setIdx(safe + 1)}>›</button>
        </div>
      )}
    </div>
  );
}

interface Props {
  items: NewsItem[];
  teams?: TeamSummary[];
  players?: PlayerRow[];
  standings?: LiveLeagueStanding[];
  assets?: AssetsStatus | null;
  onSelect: (item: NewsItem) => void;
  onMarkAllRead: () => void;
  onNavigate: (item: NewsItem) => void;
  onOpenClub?: (eaTeamId: number, name: string, leagueName?: string) => void;
  onOpenPlayer?: (eaPlayerId: number, name?: string) => void;
}

export function newsNavTarget(item: NewsItem): string | null {
  try {
    const payload = JSON.parse(item.payload_json || "{}") as { nav?: string };
    return payload.nav ?? null;
  } catch {
    return null;
  }
}

export function NewsView({
  items,
  teams = [],
  players = [],
  standings = [],
  assets = null,
  onSelect,
  onMarkAllRead,
  onNavigate,
  onOpenClub,
  onOpenPlayer,
}: Props) {
  const [filter, setFilter] = useState("all");
  const [selectedId, setSelectedId] = useState<number | null>(null);

  const visible = useMemo(() => {
    if (filter === "all") return items;
    if (filter === "important_unread") {
      return items.filter((n) => n.importance >= 2 && !n.is_read);
    }
    if (filter === "club") {
      return items.filter((n) => ["club", "hito", "sancion"].includes(n.category));
    }
    return items.filter((n) => n.category === filter);
  }, [items, filter]);

  const selected =
    visible.find((n) => n.id === selectedId) ?? visible[0] ?? null;
  const unreadImportant = items.filter((n) => n.importance >= 2 && !n.is_read).length;

  const selectedContext = useMemo(() => {
    if (!selected) return null;
    const textLow = `${selected.headline} ${selected.body}`.toLowerCase();
    const matchedTeams: TeamSummary[] = [];
    const seenTids = new Set<number>();
    const sortedTeams = [...teams].sort((a, b) => b.name.length - a.name.length);
    for (const t of sortedTeams) {
      if (t.ea_team_id != null && t.name.length >= 4 && textLow.includes(t.name.toLowerCase()) && seenTids.add(t.ea_team_id)) {
        matchedTeams.push(t);
        if (matchedTeams.length >= 4) break;
      }
    }
    const matchedPlayers: PlayerRow[] = [];
    const seenPids = new Set<number>();
    const sortedPlayers = [...players].sort((a, b) => b.ovr - a.ovr);
    for (const p of sortedPlayers) {
      const pname = p.full_name.trim();
      if (
        p.ea_player_id != null &&
        pname.length >= 5 &&
        textLow.includes(pname.toLowerCase()) &&
        seenPids.add(p.ea_player_id)
      ) {
        matchedPlayers.push(p);
        if (matchedPlayers.length >= 4) break;
      }
    }
    const matchedLeague =
      standings.find((lg) => lg.league_name.length >= 3 && textLow.includes(lg.league_name.toLowerCase())) ??
      (matchedTeams[0]?.ea_team_id
        ? standings.find((lg) => lg.teams.some((t) => t.team_id === matchedTeams[0].ea_team_id))
        : undefined) ??
      null;
    return { matchedTeams, matchedPlayers, matchedLeague };
  }, [selected, teams, players, standings]);

  return (
    <div className="news-view">
      <div className="news-toolbar">
        <div className="news-pills" role="tablist" aria-label="Filtrar noticias">
          {FILTERS.map((f) => (
            <button
              key={f.key}
              type="button"
              className={`news-pill${filter === f.key ? " active" : ""}`}
              onClick={() => setFilter(f.key)}
            >
              {f.label}
              {f.key === "important_unread" && unreadImportant > 0
                ? ` (${unreadImportant})`
                : ""}
            </button>
          ))}
        </div>
        <button type="button" className="btn-ghost" onClick={onMarkAllRead}>
          Marcar todas leídas
        </button>
      </div>

      {items.length === 0 ? (
        <div className="news-empty">
          <strong>Todavía no hay noticias.</strong>
          <span>
            Sincroniza la partida o avanza días: se generan desde hechos reales
            (resultados, fichajes, lesiones, promesas e hitos), sin inventar
            declaraciones.
          </span>
        </div>
      ) : (
        <div className="inbox-split news-split">
          <div className="inbox-list-pane news-list">
            {visible.length === 0 && (
              <div className="news-empty">Nada en este filtro todavía.</div>
            )}
            {visible.map((n) => (
              <button
                key={n.id}
                type="button"
                className={`news-row${selected?.id === n.id ? " selected" : ""}${
                  n.is_read ? "" : " unread"
                }`}
                onClick={() => {
                  setSelectedId(n.id);
                  onSelect(n);
                }}
              >
                <span className="news-row-top">
                  <span className={`inbox-cat-pill cat-news-${n.category}`}>
                    {NEWS_CATEGORY_LABELS[n.category] ?? n.category}
                  </span>
                  <span className="news-row-date">{n.in_game_date}</span>
                  {n.importance >= 3 && <span className="news-star">★</span>}
                  {!n.is_read && <span className="news-dot" aria-label="Sin leer" />}
                </span>
                <span className="news-row-main">
                  <NewsArt item={n} />
                  <span className="news-row-headline">{n.headline}</span>
                </span>
              </button>
            ))}
          </div>
          <div className="news-detail">
            {selected ? (
              <div className="form-stack" style={{ gap: 16 }}>
                <div className="news-detail-row">
                  <div className="news-detail-media" style={{ position: "relative" }}>
                    <NewsArt item={selected} large />
                    {selectedContext && (selectedContext.matchedTeams.length > 0 || selectedContext.matchedPlayers.length > 0) && (
                      <div className="news-media-overlay">
                        {selectedContext.matchedTeams.slice(0, 2).map((tm) => {
                          const crest = getCrestUrl(assets, tm.ea_team_id);
                          return crest ? (
                            <img key={`ov-t-${tm.ea_team_id}`} src={crest} alt={tm.name} className="news-overlay-crest" />
                          ) : null;
                        })}
                        {selectedContext.matchedPlayers.slice(0, 2).map((pl) => {
                          const face = pl.ea_player_id ? getFaceUrl(assets, pl.ea_player_id) : null;
                          return face ? (
                            <img key={`ov-p-${pl.ea_player_id}`} src={face} alt={pl.full_name} className="news-overlay-face" />
                          ) : null;
                        })}
                      </div>
                    )}
                  </div>
                  <div className="news-detail-content">
                    <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                      <span className={`inbox-cat-pill cat-news-${selected.category}`}>
                        {NEWS_CATEGORY_LABELS[selected.category] ?? selected.category}
                      </span>
                      <span className="news-detail-date" style={{ margin: 0 }}>
                        {selected.in_game_date} · Temporada {selected.season_label}
                        {selected.importance >= 2 ? " · Noticia importante" : ""}
                      </span>
                    </div>
                    <h3>{selected.headline}</h3>
                    <p className="news-detail-body">{selected.body}</p>
                    {newsNavTarget(selected) && (
                      <div>
                        <button
                          type="button"
                          className="btn-primary"
                          onClick={() => onNavigate(selected)}
                        >
                          {newsNavTarget(selected) === "calendar"
                            ? "Ver en Calendario"
                            : newsNavTarget(selected) === "market"
                              ? "Ver en Fichajes"
                              : newsNavTarget(selected) === "leagues"
                                ? "Ver en Ligas"
                                : "Ver jugador"}
                        </button>
                      </div>
                    )}
                  </div>
                </div>

                {selectedContext && (selectedContext.matchedTeams.length > 0 || selectedContext.matchedPlayers.length > 0) && (
                  <div className="news-entities-bar">
                    {selectedContext.matchedTeams.map((tm) => {
                      const crest = getCrestUrl(assets, tm.ea_team_id);
                      const lgName = standings.find((lg) => lg.teams.some((t) => t.team_id === tm.ea_team_id))?.league_name;
                      return (
                        <button
                          key={`ent-t-${tm.ea_team_id}`}
                          type="button"
                          className="news-entity-chip"
                          onClick={() => tm.ea_team_id && onOpenClub?.(tm.ea_team_id, tm.name, lgName)}
                        >
                          {crest && <img src={crest} alt="" className="club-crest-sm" />}
                          <span>
                            <strong>{tm.name}</strong>
                            <small className="muted" style={{ display: "block" }}>{lgName ? `${lgName} · ` : ""}OVR {tm.ovr}</small>
                          </span>
                        </button>
                      );
                    })}
                    {selectedContext.matchedPlayers.map((pl) => {
                      const face = pl.ea_player_id ? getFaceUrl(assets, pl.ea_player_id) : null;
                      const crest = getCrestUrl(assets, pl.ea_team_id);
                      return (
                        <button
                          key={`ent-p-${pl.ea_player_id}`}
                          type="button"
                          className="news-entity-chip"
                          onClick={() => pl.ea_player_id && onOpenPlayer?.(pl.ea_player_id, pl.full_name)}
                        >
                          {face ? (
                            <img src={face} alt="" className="news-chip-face" />
                          ) : crest ? (
                            <img src={crest} alt="" className="club-crest-sm" />
                          ) : null}
                          <span>
                            <strong>{pl.full_name}</strong>
                            <small className="muted" style={{ display: "block" }}>
                              {pl.position} · {pl.team_name} · OVR {pl.ovr}
                            </small>
                          </span>
                        </button>
                      );
                    })}
                  </div>
                )}

                {selectedContext?.matchedLeague && selectedContext.matchedLeague.teams.length > 0 && (
                  <div className="news-context-box">
                    <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", marginBottom: 8 }}>
                      <strong style={{ fontSize: "0.86rem" }}>
                        Resumen · {selectedContext.matchedLeague.league_name}
                      </strong>
                      {selectedContext.matchedLeague.leaders?.scorers?.[0] && (
                        <small className="muted">
                          Pichichi: <strong>{selectedContext.matchedLeague.leaders.scorers[0].name}</strong> ({Math.round(selectedContext.matchedLeague.leaders.scorers[0].value)} G)
                        </small>
                      )}
                    </div>
                    <div className="table-wrap">
                      <table className="compact-table">
                        <thead>
                          <tr>
                            <th style={{ width: 28 }}>#</th>
                            <th>Club</th>
                            <th className="num">PJ</th>
                            <th className="num">DG</th>
                            <th className="num">PTS</th>
                          </tr>
                        </thead>
                        <tbody>
                          {selectedContext.matchedLeague.teams.slice(0, 5).map((t) => {
                            const c = getCrestUrl(assets, t.team_id);
                            return (
                              <tr key={`nl-${t.team_id}`}>
                                <td className="num muted">{t.pos}</td>
                                <td>
                                  <button
                                    type="button"
                                    className="team-cell entity-link"
                                    onClick={() => onOpenClub?.(t.team_id, t.name, selectedContext.matchedLeague?.league_name)}
                                  >
                                    {c && <img src={c} alt="" className="club-crest-xs" />}
                                    <span>{t.name}</span>
                                  </button>
                                </td>
                                <td className="num">{t.played}</td>
                                <td className="num muted">{t.gd > 0 ? `+${t.gd}` : t.gd}</td>
                                <td className="num"><strong>{t.pts}</strong></td>
                              </tr>
                            );
                          })}
                        </tbody>
                      </table>
                    </div>
                  </div>
                )}
              </div>
            ) : (
              <div className="news-empty">Selecciona una noticia.</div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
