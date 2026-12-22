import { invoke } from "@tauri-apps/api/core";

/**
 * Preferencias de UI de la carrera persistidas en la BD SQLite de la
 * carrera (tabla `meta` vía comandos get/set_career_pref), no en
 * localStorage: la BD es la fuente única y las preferencias viajan con
 * el .db de la carrera.
 *
 * Caché de sesión por carrera: las lecturas repetidas de una misma clave
 * (p. ej. formación/orden del once en cada render) se resuelven en memoria
 * hasta que se guarda o se cambia de carrera.
 *
 * Migración: si la BD aún no tiene la clave pero localStorage sí (versiones
 * anteriores), se lee de ahí una vez, se guarda en BD y se borra la copia
 * local. Si no hay carrera abierta o el comando falla, se devuelve el
 * valor local como último recurso sin romper la UI.
 */
const prefCache = new Map<string, string | null>();
const prefInFlight = new Map<string, Promise<string | null>>();
let prefsGeneration = 0;

export async function loadCareerPref(key: string): Promise<string | null> {
  if (prefCache.has(key)) return prefCache.get(key) ?? null;
  const pending = prefInFlight.get(key);
  if (pending) return pending;

  const myGeneration = prefsGeneration;
  const request = (async (): Promise<string | null> => {
    let fromDb: unknown = null;
    try {
      fromDb = await invoke("get_career_pref", { key });
    } catch {
      fromDb = null;
    }
    if (typeof fromDb === "string" && fromDb.length > 0) {
      if (myGeneration === prefsGeneration) prefCache.set(key, fromDb);
      return fromDb;
    }

    let legacy: string | null = null;
    try {
      legacy = localStorage.getItem(key);
    } catch {
      legacy = null;
    }
    if (legacy) {
      // Migrar a BD y retirar la copia local solo si la BD aceptó el valor.
      const saved = await saveCareerPref(key, legacy);
      if (saved) {
        try {
          localStorage.removeItem(key);
        } catch {
          // La copia local residual se ignora: la BD manda.
        }
      }
      if (myGeneration === prefsGeneration) prefCache.set(key, legacy);
      return legacy;
    }
    if (myGeneration === prefsGeneration) prefCache.set(key, null);
    return null;
  })();

  prefInFlight.set(key, request);
  try {
    return await request;
  } finally {
    if (prefInFlight.get(key) === request) prefInFlight.delete(key);
  }
}

export async function saveCareerPref(key: string, value: string): Promise<boolean> {
  try {
    await invoke("set_career_pref", { key, value });
    prefCache.set(key, value);
    return true;
  } catch {
    prefCache.delete(key);
    return false;
  }
}

export function clearCareerPrefCache(): void {
  prefsGeneration += 1;
  prefCache.clear();
  prefInFlight.clear();
}
