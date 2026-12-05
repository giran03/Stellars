import type { AppSettings } from "./appSettings.svelte";
import type { AudioEndpointInfo, RouterConfig } from "./types";

const CACHE_KEY = "stellars-router-cache";

export interface RouterCachePayload {
  config?: RouterConfig;
  endpoints?: AudioEndpointInfo[];
  appSettings?: Partial<AppSettings>;
}

function isValidConfig(value: unknown): value is RouterConfig {
  if (!value || typeof value !== "object") return false;
  const candidate = value as Partial<RouterConfig>;
  return (
    typeof candidate.masterVolume === "number" &&
    typeof candidate.chatMixBalance === "number" &&
    !!candidate.buses &&
    typeof candidate.buses === "object" &&
    !!candidate.stream &&
    typeof candidate.stream === "object"
  );
}

function isValidEndpoints(value: unknown): value is AudioEndpointInfo[] {
  return (
    Array.isArray(value) &&
    value.every(
      (ep) =>
        !!ep &&
        typeof ep === "object" &&
        typeof (ep as AudioEndpointInfo).id === "string" &&
        typeof (ep as AudioEndpointInfo).name === "string"
    )
  );
}

export function readRouterCache(): RouterCachePayload {
  try {
    if (typeof localStorage === "undefined") return {};
    const raw = localStorage.getItem(CACHE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    if (!parsed || typeof parsed !== "object") return {};

    const out: RouterCachePayload = {};
    if (isValidConfig(parsed.config)) out.config = parsed.config;
    if (isValidEndpoints(parsed.endpoints)) out.endpoints = parsed.endpoints;
    if (parsed.appSettings && typeof parsed.appSettings === "object" && !Array.isArray(parsed.appSettings)) {
      out.appSettings = parsed.appSettings as Partial<AppSettings>;
    }
    return out;
  } catch {
    return {};
  }
}

function writeRouterCache(patch: RouterCachePayload): void {
  try {
    if (typeof localStorage === "undefined") return;
    const current = readRouterCache();
    const next: RouterCachePayload = {
      ...current,
      ...patch,
    };
    localStorage.setItem(CACHE_KEY, JSON.stringify(next));
  } catch {
    /* storage unavailable or quota exceeded: ignore */
  }
}

export function getCachedConfig(): RouterConfig | null {
  return readRouterCache().config ?? null;
}

export function getCachedEndpoints(): AudioEndpointInfo[] | null {
  return readRouterCache().endpoints ?? null;
}

export function getCachedAppSettings(): Partial<AppSettings> | null {
  return readRouterCache().appSettings ?? null;
}

export function saveCachedRouterState(config: RouterConfig, endpoints: AudioEndpointInfo[]): void {
  writeRouterCache({ config, endpoints });
}

export function saveCachedAppSettings(settings: AppSettings): void {
  writeRouterCache({ appSettings: { ...settings } });
}
