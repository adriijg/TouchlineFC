import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { ConversationView } from "../types/career";

export const CONVERSATION_TOPIC_LABELS: Record<string, string> = {
  motivate: "Motivar",
  praise: "Felicitar",
  warn: "Advertir / toque de atención",
  promise_minutes: "Prometer minutos",
  discuss_exit: "Hablar de su salida",
  contract_future: "Acordar su contrato",
  request_exit: "El jugador pide salir",
  clause_discuss: "Hablar de su cláusula",
  loan_discuss: "Hablar de una cesión",
  clause_stay: "Cláusula pagada: convencerle de quedarse",
};

const MOOD_LABELS: Record<string, string> = {
  receptivo: "🟢 Receptivo",
  abierto: "🟢 Abierto",
  neutral: "⚪ Neutral",
  escéptico: "🟠 Escéptico",
  molesto: "🔴 Molesto",
};

interface Props {
  initialView: ConversationView;
  inGameDate: string;
  seasonLabel: string;
  userTeamName: string;
  onClose: () => void;
  onResolved: (view: ConversationView) => void;
}

/// Conversación con decisiones estilo FM: el jugador habla según su
/// situación real y el mánager elige respuesta en 3 decisiones. La sesión
/// vive en Rust/SQLite; cerrar y volver reanuda la misma conversación.
export function PlayerConversation({
  initialView,
  inGameDate,
  seasonLabel,
  userTeamName,
  onClose,
  onResolved,
}: Props) {
  const [view, setView] = useState<ConversationView>(initialView);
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
      const next = await invoke<ConversationView>("reply_player_conversation", {
        sessionId: view.session_id,
        optionId,
        inGameDate,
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
    ? res.stays === true
      ? "✅ Se queda"
      : res.stays === false
        ? "❌ Se va"
        : res.outcome === "positive"
          ? "Reacción positiva"
          : res.outcome === "negative"
            ? "Reacción negativa"
            : "Reacción neutra"
    : null;

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="card modal conversation-modal"
        onClick={(e) => e.stopPropagation()}
        role="dialog"
        aria-label={`Conversación con ${view.player_name}`}
      >
        <div className="conversation-head">
          <div>
            <h3>💬 Conversación con {view.player_name}</h3>
            <small className="muted">
              {CONVERSATION_TOPIC_LABELS[view.topic] ?? view.topic}
              {!res && ` · Decisión ${Math.min(view.turn + 1, view.total_turns)} de ${view.total_turns}`}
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
                {line.speaker === "manager" ? "Tú (mánager)" : view.player_name}
              </small>
              <p>{line.text}</p>
            </div>
          ))}
          {busy && <div className="chat-bubble player typing">…</div>}
        </div>

        {error && <p className="conversation-error">{error}</p>}

        {!res && view.options.length > 0 && (
          <div className="chat-options">
            <small className="muted">¿Qué le respondes?</small>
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
            <p>{res.context_note}</p>
            <small className="muted">
              Moral efectiva Touchline (estimada, no se escribe al juego):{" "}
              {res.morale_delta >= 0 ? "+" : ""}
              {res.morale_delta}, con decaimiento en ~14 días.
              {res.promise_target_minutes
                ? ` Promesa registrada: +${res.promise_target_minutes} minutos en 30 días.`
                : ""}
              {res.stay_score !== null
                ? ` Probabilidad estimada de quedarse: ${res.stay_score}%.`
                : ""}{" "}
              La conversación queda en el Buzón.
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
