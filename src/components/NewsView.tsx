import { useMemo, useState } from "react";
import type { NewsItem } from "../types/career";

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

export function NewsArt({ item, large = false }: { item: NewsItem; large?: boolean }) {
  const img = newsImageUrl(item);
  if (img) {
    return <img src={img} alt="" className={`news-art${large ? " is-large" : ""}`} />;
  }
  const kind = newsArtKind(item);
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
  onSelect: (item: NewsItem) => void;
  onMarkAllRead: () => void;
  onNavigate: (item: NewsItem) => void;
}

export function newsNavTarget(item: NewsItem): string | null {
  try {
    const payload = JSON.parse(item.payload_json || "{}") as { nav?: string };
    return payload.nav ?? null;
  } catch {
    return null;
  }
}

export function NewsView({ items, onSelect, onMarkAllRead, onNavigate }: Props) {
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
              <>
                <span className={`inbox-cat-pill cat-news-${selected.category}`}>
                  {NEWS_CATEGORY_LABELS[selected.category] ?? selected.category}
                </span>
                <NewsArt item={selected} large />
                <h3>{selected.headline}</h3>
                <p className="news-detail-date">
                  {selected.in_game_date} · Temporada {selected.season_label}
                  {selected.importance >= 2 ? " · Noticia importante" : ""}
                </p>
                <p className="news-detail-body">{selected.body}</p>
                {newsNavTarget(selected) && (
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
                )}
              </>
            ) : (
              <div className="news-empty">Selecciona una noticia.</div>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
