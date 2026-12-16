import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { PressView } from "../types/career";

const MOOD_LABELS: Record<string, string> = {
  receptivo: "🟢 Receptivo",
  abierto: "🟢 Abierto",
  neutral: "⚪ Neutral",
  escéptico: "🟠 Escéptico",
  molesto: "🔴 Molesto",
};

const KIND_LABELS: Record<string, string> = {
  pre: "Rueda de prensa previa",
  post: "Rueda de prensa post-partido",
};

interface Props {
  initialView: PressView;
  seasonLabel: string;
  userTeamName: string;
  onClose: () => void;
  onResolved: (view: PressView) => void;
}

function signed(delta: number): string {
  return delta >= 0 ? `+${delta}` : `${delta}`;
}

/// Rueda de prensa con decisiones estilo FM: la prensa pregunta según el
/// contexto real del partido y el mánager responde eligiendo tono en 3
/// decisiones. La sesión vive en Rust/SQLite; cerrar y volver reanuda la
/// misma rueda de prensa. Reutiliza las clases de PlayerConversation;
/// clases nuevas mínimas: `press-headline`, `press-deltas`, `press-delta`
/// (con modificadores `press-delta-positive` / `press-delta-negative`).
export function PressConference({
  initialView,
  seasonLabel,
  userTeamName,
  onClose,
  onResolved,
}: Props) {
  const [view, setView] = useState<PressView>(initialView);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const transcriptRef = useRef<HTMLDivElement | null>(null);
  const resolvedNotified = useRef(false);

  useEffect(() => {
    const el = transcriptRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [view.transcript.length, view.resolution]);

  useEffect(() => {
    if (view.resolution && !resolvedNotified.current) {
      resolvedNotified.current = true;
      onResolved(view);
    }
  }, [view, onResolved]);

  async function choose(optionId: string) {
    if (busy || view.resolution) return;
    setBusy(true);
    setError(null);
    try {
      const next = await invoke<PressView>("reply_press_conference", {
        sessionId: view.session_id,
        optionId,
        seasonLabel,
        userTeamName,
      });
      setView(next);
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  const res = view.resolution;
  const outcomeLabel = res
    ? res.outcome === "positive"
      ? "Reacción positiva"
      : res.outcome === "negative"
        ? "Reacción negativa"
        : "Reacción neutra"
    : null;

  const deltaRows = res
    ? [
        { label: "Directiva", delta: res.board_delta },
        { label: "Afición", delta: res.fans_delta },
        { label: "Vestuario", delta: res.squad_delta },
      ]
    : [];

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="card modal conversation-modal"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-label={view.title}
      >
        <div className="conversation-head">
          <div>
            <h3>🎙️ {view.title}</h3>
            <small className="muted">
              {KIND_LABELS[view.kind] ?? view.kind}
              {!res &&
                ` · Pregunta ${Math.min(view.turn + 1, view.total_turns)} de ${view.total_turns}`}
            </small>
          </div>
          <span className={`mood-chip mood-${view.mood}`}>
            {MOOD_LABELS[view.mood] ?? view.mood}
          </span>
        </div>

        <div className="chat-transcript" ref={transcriptRef}>
          {view.transcript.map((line, idx) => (
            <div
              key={idx}
              className={`chat-bubble ${line.speaker === "manager" ? "manager" : "player"}`}
            >
              <small className="chat-speaker">
                {line.speaker === "manager"
                  ? "Tú (mánager)"
                  : line.speaker === "press"
                    ? "Prensa"
                    : line.speaker}
              </small>
              <p>{line.text}</p>
            </div>
          ))}
          {busy && <div className="chat-bubble player typing">…</div>}
        </div>

        {error && <p className="conversation-error">{error}</p>}
        {view.blocked_reason && !res && (
          <p className="conversation-error">{view.blocked_reason}</p>
        )}

        {!res && view.options.length > 0 && (
          <div className="chat-options">
            <small className="muted">¿Qué respondes?</small>
            {view.options.map((option) => (
              <button
                key={option.id}
                type="button"
                className="chat-option"
                disabled={busy}
                onClick={() => choose(option.id)}
              >
                <span className="chat-option-tone">{option.tone}</span>
                <span className="chat-option-label">«{option.label}»</span>
                <small className="muted">{option.hint}</small>
              </button>
            ))}
          </div>
        )}

        {res && (
          <div className={`conversation-resolution outcome-${res.outcome}`}>
            <strong>{outcomeLabel}</strong>
            <p className="press-headline">📰 {res.headline}</p>
            <p>{res.context_note}</p>
            <div className="press-deltas">
              {deltaRows.map((row) => (
                <span
                  key={row.label}
                  className={`press-delta${
                    row.delta > 0
                      ? " press-delta-positive"
                      : row.delta < 0
                        ? " press-delta-negative"
                        : ""
                  }`}
                >
                  {row.label}: {signed(row.delta)}
                </span>
              ))}
            </div>
            <small className="muted">
              Efectos estimados Touchline (no se escriben al juego), con
              decaimiento en el tiempo. La rueda de prensa queda en el Buzón.
            </small>
          </div>
        )}

        <div className="modal-actions">
          <button type="button" className="btn-secondary" onClick={onClose}>
            {res ? "Cerrar" : "Salir (se reanuda al volver)"}
          </button>
        </div>
      </div>
    </div>
  );
}
