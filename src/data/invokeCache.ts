import { invoke, type InvokeArgs } from "@tauri-apps/api/core";

type CacheEntry = { value: unknown; expiresAt: number };

const STORAGE_PREFIX = "touchline:invoke-cache:v1:";
const memoryCache = new Map<string, CacheEntry>();
const inFlight = new Map<string, { promise: Promise<unknown>; generation: number }>();
let generation = 0;

function normalizeValue(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(normalizeValue);
  if (value && typeof value === "object") {
    const source = value as Record<string, unknown>;
    const out: Record<string, unknown> = {};
    for (const key of Object.keys(source).sort()) {
      const v = source[key];
      if (v !== undefined) out[key] = normalizeValue(v);
    }
    return out;
  }
  return value;
}

export function invokeCacheKey(command: string, args?: unknown): string {
  return `${command}:${JSON.stringify(normalizeValue(args ?? null))}`;
}

function readPersisted(key: string): CacheEntry | null {
  try {
    const raw = localStorage.getItem(STORAGE_PREFIX + key);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as CacheEntry;
    if (!parsed || typeof parsed.expiresAt !== "number") return null;
    if (parsed.expiresAt <= Date.now()) {
      localStorage.removeItem(STORAGE_PREFIX + key);
      return null;
    }
    return parsed;
  } catch {
    return null;
  }
}

function writePersisted(key: string, entry: CacheEntry): void {
  try {
    localStorage.setItem(STORAGE_PREFIX + key, JSON.stringify(entry));
  } catch {
    // Sin persistencia local: la caché en memoria sigue funcionando.
  }
}

function clearPersisted(prefix?: string): void {
  try {
    const keys: string[] = [];
    for (let i = 0; i < localStorage.length; i += 1) {
      const key = localStorage.key(i);
      if (!key || !key.startsWith(STORAGE_PREFIX)) continue;
      if (!prefix || key.startsWith(STORAGE_PREFIX + prefix)) keys.push(key);
    }
    for (const key of keys) localStorage.removeItem(key);
  } catch {
    // ignore
  }
}

export interface InvokeCacheOptions {
  /** 0 = solo deduplicar peticiones en curso, sin guardar resultado. */
  ttlMs?: number;
  force?: boolean;
  persist?: boolean;
}

export async function invokeCached<T>(
  command: string,
  args?: InvokeArgs,
  options: InvokeCacheOptions = {}
): Promise<T> {
  const { ttlMs = 30_000, force = false, persist = false } = options;
  const key = invokeCacheKey(command, args);

  if (!force && ttlMs > 0) {
    const hit = memoryCache.get(key);
    if (hit) {
      if (hit.expiresAt > Date.now()) return hit.value as T;
      memoryCache.delete(key);
    }
    if (persist) {
      const stored = readPersisted(key);
      if (stored) {
        memoryCache.set(key, stored);
        return stored.value as T;
      }
    }
  }

  if (!force) {
    const pending = inFlight.get(key);
    if (pending) return pending.promise as Promise<T>;
  }

  const myGeneration = generation;
  let promise: Promise<T>;
  promise = invoke<T>(command, args)
    .then((value) => {
      if (myGeneration === generation && ttlMs > 0) {
        const entry: CacheEntry = { value, expiresAt: Date.now() + ttlMs };
        memoryCache.set(key, entry);
        if (persist) writePersisted(key, entry);
      }
      return value;
    })
    .finally(() => {
      if (inFlight.get(key)?.promise === promise) inFlight.delete(key);
    });

  if (!force) inFlight.set(key, { promise, generation: myGeneration });
  return promise;
}

export function invalidateInvokeCache(prefix?: string): void {
  generation += 1;
  if (!prefix) {
    memoryCache.clear();
    inFlight.clear();
    clearPersisted();
    return;
  }
  for (const key of [...memoryCache.keys()]) {
    if (key.startsWith(prefix)) memoryCache.delete(key);
  }
  for (const key of [...inFlight.keys()]) {
    if (key.startsWith(prefix)) inFlight.delete(key);
  }
  clearPersisted(prefix);
}
