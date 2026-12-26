import type { AudioEndpointInfo } from "./types";

export const LAST_STREAM_CABLE_KEY = "stellars.lastStreamCableId";

export function getLastStreamCableId(): string | null {
  try {
    return localStorage.getItem(LAST_STREAM_CABLE_KEY);
  } catch {
    return null;
  }
}

export function setLastStreamCableId(id: string): void {
  try {
    localStorage.setItem(LAST_STREAM_CABLE_KEY, id);
  } catch {
    /* ignore storage errors */
  }
}

export function clearLastStreamCableId(): void {
  try {
    localStorage.removeItem(LAST_STREAM_CABLE_KEY);
  } catch {
    /* ignore storage errors */
  }
}

export function isStellarsCableName(name: string): boolean {
  const l = name.toLowerCase();
  return l.includes("stellars") && l.includes("cable");
}

export function isStreamMixCableName(name: string): boolean {
  const l = name.toLowerCase();
  return isStellarsCableName(name) && (l.includes("stream mix in") || l.includes("hi-fi"));
}

export function isMicCableName(name: string): boolean {
  const l = name.toLowerCase();
  return isStellarsCableName(name) && (l.includes("virtual mic in") || l.includes("virtual audio cable"));
}

/**
 * Ranks a Render endpoint as a candidate for the Silent routing sink (lower is better, null = excluded):
 * 1: unused non-Stellars virtual device
 * 2: spare monitor / digital output (HDMI, DP, S/PDIF, Optical)
 * 3: other spare physical output
 * 4: unused Stellars / VB-Cable (or inactive Stream Mix slot as last resort)
 */
export function silentSinkRank(
  ep: AudioEndpointInfo,
  excludedIds: ReadonlySet<string | null | undefined>,
  inactiveStreamId?: string | null
): number | null {
  if (ep.flow !== "Render" || ep.isDefault) return null;
  if (excludedIds.has(ep.id)) return null;
  const l = ep.name.toLowerCase();
  if (l.includes("broadcast")) return null;
  if (inactiveStreamId && ep.id === inactiveStreamId) return 4;
  const isStellarsOrVb = isStellarsCableName(ep.name) || l.includes("vb-audio") || l.startsWith("cable input");
  if (!isStellarsOrVb && /oculus|steam streaming|voicemeeter|vaio|sonar|virtual/.test(l)) return 1;
  if (!isStellarsOrVb && /hdmi|displayport|display audio|nvidia|amd high definition|digital|s\/pdif|spdif|optical/.test(l)) return 2;
  if (!isStellarsOrVb) return 3;
  return 4;
}

export function findBestSilentSink(
  endpoints: AudioEndpointInfo[],
  excludedIds: ReadonlySet<string | null | undefined>,
  inactiveStreamId?: string | null
): AudioEndpointInfo | null {
  let best: { ep: AudioEndpointInfo; rank: number } | null = null;
  for (const ep of endpoints) {
    const rank = silentSinkRank(ep, excludedIds, inactiveStreamId);
    if (rank !== null && (!best || rank < best.rank)) best = { ep, rank };
  }
  return best?.ep ?? null;
}
