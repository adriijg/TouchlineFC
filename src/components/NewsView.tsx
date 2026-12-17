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
                <span className="news-row-headline">{n.headline}</span>
              </button>
            ))}
          </div>
          <div className="news-detail">
            {selected ? (
              <>
                <span className={`inbox-cat-pill cat-news-${selected.category}`}>
                  {NEWS_CATEGORY_LABELS[selected.category] ?? selected.category}
                </span>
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
