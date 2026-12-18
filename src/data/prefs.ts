import { invoke } from "@tauri-apps/api/core";

/**
 * Preferencias de UI de la carrera persistidas en la BD SQLite de la
 * carrera (tabla `meta` vía comandos get/set_career_pref), no en
 * localStorage: la BD es la fuente única y las preferencias viajan con
 * el .db de la carrera.
 *
 * Migración: si la BD aún no tiene la clave pero localStorage sí (versiones
 * anteriores), se lee de ahí una vez, se guarda en BD y se borra la copia
 * local. Si no hay carrera abierta o el comando falla, se devuelve el
 * valor local como último recurso sin romper la UI.
 */
export async function loadCareerPref(key: string): Promise<string | null> {
  let fromDb: unknown = null;
  try {
    fromDb = await invoke("get_career_pref", { key });
  } catch {
    fromDb = null;
  }
  if (typeof fromDb === "string" && fromDb.length > 0) return fromDb;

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
    return legacy;
  }
  return null;
}

export async function saveCareerPref(key: string, value: string): Promise<boolean> {
  try {
    await invoke("set_career_pref", { key, value });
    return true;
  } catch {
    return false;
  }
}
