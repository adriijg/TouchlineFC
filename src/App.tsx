import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  BridgeCommand,
  BridgeStatus,
  CareerFileInfo,
  CareerOverview,
  CareerStatePayload,
  CommandAckPayload,
  DefaultPaths,
  ImportSummary,
  LeagueSummary,
  LiveEditorInfo,
  PlayerRow,
  TeamSummary,
} from "./types/career";

export function App() {
  const [paths, setPaths] = useState<DefaultPaths | null>(null);
  const [careers, setCareers] = useState<CareerFileInfo[]>([]);
  const [overview, setOverview] = useState<CareerOverview | null>(null);

  const [newCareerName, setNewCareerName] = useState("Mi Carrera Realista");
  const [customSeedDir, setCustomSeedDir] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const [leagues, setLeagues] = useState<LeagueSummary[]>([]);
  const [teams, setTeams] = useState<TeamSummary[]>([]);
  const [players, setPlayers] = useState<PlayerRow[]>([]);
  const [selectedLeague, setSelectedLeague] = useState<number | null>(null);
  const [selectedTeam, setSelectedTeam] = useState<number | null>(null);
  const [search, setSearch] = useState("");

  const [bridgeStatus, setBridgeStatus] = useState<BridgeStatus | null>(null);
  const [liveState, setLiveState] = useState<CareerStatePayload | null>(null);
  const [leInfo, setLeInfo] = useState<LiveEditorInfo | null>(null);
  const [bridgeFeedback, setBridgeFeedback] = useState<string | null>(null);
  const [leInstallDir, setLeInstallDir] = useState("");

  async function refreshLauncher() {
    try {
      const [p, c] = await Promise.all([
        invoke<DefaultPaths>("get_default_paths"),
        invoke<CareerFileInfo[]>("list_careers"),
      ]);
      setPaths(p);
      setCustomSeedDir(p.seed_dir);
      setCareers(c);
    } catch (err) {
      setError(String(err));
    }
  }

  useEffect(() => {
    refreshLauncher();
    invoke<BridgeStatus>("get_bridge_status")
      .then((st) => {
        setBridgeStatus(st);
        if (st.last_state) setLiveState(st.last_state);
      })
      .catch(() => {});

    invoke<LiveEditorInfo>("detect_live_editor")
      .then((info) => {
        setLeInfo(info);
        if (info.le_install_dir) setLeInstallDir(info.le_install_dir);
      })
      .catch(() => {});

    const unlistenState = listen<CareerStatePayload>("bridge:career_state", (ev) => {
      setLiveState(ev.payload);
      setBridgeFeedback(
        ev.payload.in_cm
          ? `Sincronizado (${ev.payload.trigger_event ?? "auto"}): ${ev.payload.user_team_name ?? "Modo Carrera"}`
          : "EA FC 25 fuera de Modo Carrera"
      );
    });

    const unlistenAck = listen<CommandAckPayload>("bridge:command_ack", (ev) => {
      setBridgeFeedback(
        `${ev.payload.ok ? "OK" : "Error"} (${ev.payload.action}): ${ev.payload.message ?? ""}`
      );
    });

    return () => {
      unlistenState.then((fn) => fn());
      unlistenAck.then((fn) => fn());
    };
  }, []);

  async function handleSyncNow() {
    setBridgeFeedback(null);
    try {
      const cmd = await invoke<BridgeCommand>("send_bridge_command", {
        action: "sync_state",
        payload: {},
      });
      setBridgeFeedback(
        `Orden '${cmd.action}' en cola. Haz clic o navega en EA FC 25 para ejecutarla.`
      );
    } catch (err) {
      setBridgeFeedback(String(err));
    }
  }

  async function handleInstallBridge(e: React.FormEvent) {
    e.preventDefault();
    setBridgeFeedback(null);
    try {
      const msg = await invoke<string>("install_lua_bridge", {
        leInstallDir,
      });
      setBridgeFeedback(msg);
      const info = await invoke<LiveEditorInfo>("detect_live_editor");
      setLeInfo(info);
    } catch (err) {
      setBridgeFeedback(String(err));
    }
  }

  async function handleLaunchGame() {
    setBridgeFeedback(null);
    try {
      const msg = await invoke<string>("launch_live_editor", {
        leInstallDir: leInstallDir || null,
      });
      setBridgeFeedback(msg);
    } catch (err) {
      setBridgeFeedback(String(err));
    }
  }

  async function loadCareerData() {
    const [ov, lg, tm, pl] = await Promise.all([
      invoke<CareerOverview>("get_career_overview"),
      invoke<LeagueSummary[]>("list_leagues"),
      invoke<TeamSummary[]>("list_teams", { leagueId: null }),
      invoke<PlayerRow[]>("list_players", { filter: { limit: 150 } }),
    ]);
    setOverview(ov);
    setLeagues(lg);
    setTeams(tm);
    setPlayers(pl);
  }

  async function handleCreateCareer(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await invoke<ImportSummary>("create_career", {
        careerName: newCareerName,
        seedDir: customSeedDir || null,
      });
      await loadCareerData();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleOpenCareer(dbPath: string) {
    setBusy(true);
    setError(null);
    try {
      await invoke<CareerOverview>("open_career", { dbPath });
      await loadCareerData();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    if (!overview) return;
    let active = true;
    invoke<TeamSummary[]>("list_teams", { leagueId: selectedLeague })
      .then((res) => {
        if (active) setTeams(res);
      })
      .catch((err) => setError(String(err)));
    return () => {
      active = false;
    };
  }, [overview, selectedLeague]);

  useEffect(() => {
    if (!overview) return;
    const timer = setTimeout(() => {
      invoke<PlayerRow[]>("list_players", {
        filter: {
          search: search || null,
          league_id: selectedLeague,
          team_id: selectedTeam,
          limit: 150,
        },
      })
        .then(setPlayers)
        .catch((err) => setError(String(err)));
    }, 150);
    return () => clearTimeout(timer);
  }, [overview, search, selectedLeague, selectedTeam]);

  if (!overview) {
    return (
      <main className="launcher">
        <header className="launcher-header">
          <span className="badge">v0.1.0-alpha · Fase 1</span>
          <h1>Touchline FC</h1>
          <p>Simulador y HUB de Modo Carrera realista para EA FC 25</p>
        </header>

        {error && <div className="alert-error">{error}</div>}

        <div className="launcher-grid">
          <section className="card">
            <h2>Nueva Carrera</h2>
            <form onSubmit={handleCreateCareer} className="form-stack">
              <label>
                Nombre de la partida
                <input
                  type="text"
                  value={newCareerName}
                  onChange={(e) => setNewCareerName(e.target.value)}
                  placeholder="Ej. Real Madrid Realista"
                  required
                />
              </label>

              <label>
                Carpeta de CSVs semilla
                <input
                  type="text"
                  value={customSeedDir}
                  onChange={(e) => setCustomSeedDir(e.target.value)}
                />
              </label>

              <div className="seed-status">
                {paths?.seed_ready ? (
                  <span className="ok">CSVs semilla detectados y listos</span>
                ) : (
                  <span className="warn">
                    No se detectó players.csv en esa ruta (ejecuta touchline_export_seed.lua)
                  </span>
                )}
              </div>

              <button type="submit" disabled={busy}>
                {busy ? "Importando base de datos..." : "Crear carrera e importar CSVs"}
              </button>
            </form>
          </section>

          <section className="card">
            <h2>Cargar Carrera Existente</h2>
            {careers.length === 0 ? (
              <p className="muted">
                Aún no hay partidas guardadas en <code>{paths?.careers_dir}</code>.
              </p>
            ) : (
              <ul className="career-list">
                {careers.map((c) => (
                  <li key={c.path}>
                    <div>
                      <strong>{c.name}</strong>
                      <small>{(c.size_bytes / (1024 * 1024)).toFixed(2)} MB</small>
                    </div>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => handleOpenCareer(c.path)}
                    >
                      Abrir
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </div>
      </main>
    );
  }

  return (
    <div className="hub-layout">
      <aside className="sidebar">
        <div className="brand">
          <h2>Touchline FC</h2>
          <span className="badge">{overview.season_label}</span>
        </div>

        <div className="career-meta">
          <p className="career-title">{overview.career_name}</p>
          <ul>
            <li>Ligas: <strong>{overview.leagues_count}</strong></li>
            <li>Equipos: <strong>{overview.teams_count}</strong></li>
            <li>Jugadores: <strong>{overview.players_count.toLocaleString("es-ES")}</strong></li>
          </ul>
        </div>

        <div className="bridge-box">
          <div className="bridge-head">
            <span>Puente EA FC 25</span>
            <span className={liveState?.in_cm ? "dot online" : "dot"} />
          </div>
          {liveState?.in_cm ? (
            <div className="bridge-info">
              <strong>{liveState.user_team_name ?? `Equipo #${liveState.user_team_id}`}</strong>
              {liveState.career_date && (
                <small>
                  Fecha juego: {liveState.career_date.day}/{liveState.career_date.month}/
                  {liveState.career_date.year}
                </small>
              )}
              {liveState.transfer_budget !== null && (
                <small>
                  Presupuesto: {liveState.transfer_budget.toLocaleString("es-ES")} €
                </small>
              )}
              <small>Plantilla en vivo: {liveState.squad.length} jugadores</small>
            </div>
          ) : (
            <small className="muted">
              {bridgeStatus?.watching
                ? "Escuchando eventos de Modo Carrera..."
                : "Watcher inactivo"}
            </small>
          )}

          <button type="button" onClick={handleSyncNow}>
            Sincronizar desde FC 25
          </button>

          <button
            type="button"
            className="btn-secondary"
            onClick={handleLaunchGame}
            disabled={leInfo ? !leInfo.launcher_exists && !leInstallDir : false}
          >
            Lanzar FC 25 + Live Editor
          </button>

          <form onSubmit={handleInstallBridge} className="bridge-install">
            <input
              type="text"
              placeholder="Ruta Live Editor (ej. C:\FC 25 Live Editor)"
              value={leInstallDir}
              onChange={(e) => setLeInstallDir(e.target.value)}
            />
            <button type="submit" className="btn-secondary">
              {leInfo?.autorun_installed ? "Actualizar Autorun Lua" : "Instalar Autorun Lua"}
            </button>
          </form>

          {bridgeFeedback && <small className="bridge-feedback">{bridgeFeedback}</small>}
        </div>

        <button
          type="button"
          className="btn-secondary"
          onClick={() => {
            setOverview(null);
            setSelectedLeague(null);
            setSelectedTeam(null);
            setSearch("");
            refreshLauncher();
          }}
        >
          Cambiar de partida
        </button>
      </aside>

      <main className="hub-main">
        <header className="toolbar">
          <input
            type="search"
            placeholder="Buscar jugador por nombre..."
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />

          <select
            value={selectedLeague ?? ""}
            onChange={(e) => {
              const val = e.target.value ? Number(e.target.value) : null;
              setSelectedLeague(val);
              setSelectedTeam(null);
            }}
          >
            <option value="">Todas las ligas</option>
            {leagues.map((l) => (
              <option key={l.id} value={l.id}>
                {l.name} ({l.teams_count})
              </option>
            ))}
          </select>

          <select
            value={selectedTeam ?? ""}
            onChange={(e) =>
              setSelectedTeam(e.target.value ? Number(e.target.value) : null)
            }
          >
            <option value="">Todos los equipos</option>
            {teams.map((t) => (
              <option key={t.id} value={t.id}>
                {t.name} ({t.ovr})
              </option>
            ))}
          </select>
        </header>

        {error && <div className="alert-error">{error}</div>}

        <div className="table-wrap">
          <table>
            <thead>
              <tr>
                <th>Nombre</th>
                <th>Equipo</th>
                <th>Pos</th>
                <th>OVR</th>
                <th>POT</th>
                <th>Ritmo</th>
                <th>Nacimiento</th>
                <th>Contrato</th>
              </tr>
            </thead>
            <tbody>
              {players.map((p) => (
                <tr key={p.id}>
                  <td><strong>{p.full_name}</strong></td>
                  <td>{p.team_name}</td>
                  <td><span className="pos-pill">{p.position}</span></td>
                  <td className="num">{p.ovr}</td>
                  <td className="num pot">{p.pot}</td>
                  <td className="num">{p.pace}</td>
                  <td>{p.birth_date || "—"}</td>
                  <td>{p.contract_until}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </main>
    </div>
  );
}

export default App;
