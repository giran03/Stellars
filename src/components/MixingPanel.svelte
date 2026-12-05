<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import ToggleRow from "./ToggleRow.svelte";
  import AppIcon from "./AppIcon.svelte";
  import StudioIcon from "./StudioIcon.svelte";
  import {
    BUS_COLORS,
    type ActiveAudioProcess,
    type BusId,
    type DuckingConfig,
    type FullRouterStatePayload,
  } from "../types";

  interface Props {
    ducking: DuckingConfig;
    /** Current ducking gain from the engine (1 = not ducking). */
    duckGain: number;
    onChange: (next: DuckingConfig) => void;
    native?: boolean;
    processes?: ActiveAudioProcess[];
    processVolumes?: Record<string, number>;
    onChangeProcessVolume?: (exeName: string, volume: number) => void;
  }

  let {
    ducking,
    duckGain,
    onChange,
    native = false,
    processes,
    processVolumes,
    onChangeProcessVolume,
  }: Props = $props();

  let fetchedProcesses = $state<ActiveAudioProcess[]>([]);
  let localVolumes = $state<Record<string, number>>({});
  let appSearch = $state("");

  onMount(() => {
    if (!native || processes !== undefined) return;
    void invoke<FullRouterStatePayload>("get_router_state")
      .then((state) => {
        fetchedProcesses = state.processes ?? [];
        localVolumes = { ...(state.config.processVolumes ?? {}) };
      })
      .catch(() => {});
  });

  const activeProcesses = $derived(processes ?? fetchedProcesses);
  const volumeMap = $derived(processVolumes ?? localVolumes);

  interface AppVolumeEntry {
    key: string;
    exeName: string;
    displayName: string;
    bus: BusId;
    proc: ActiveAudioProcess | null;
    volume: number;
  }

  const appEntries = $derived.by<AppVolumeEntry[]>(() => {
    const byKey = new Map<string, AppVolumeEntry>();
    for (const proc of activeProcesses) {
      if (proc.pid === 0 || !proc.exeName) continue;
      const key = proc.exeName.toLowerCase();
      if (byKey.has(key)) continue;
      byKey.set(key, {
        key,
        exeName: proc.exeName,
        displayName: proc.displayName || proc.exeName,
        bus: proc.assignedBus ?? "Aux",
        proc,
        volume: volumeMap[key] ?? 1,
      });
    }
    for (const [key, vol] of Object.entries(volumeMap)) {
      if (!byKey.has(key)) {
        byKey.set(key, {
          key,
          exeName: key,
          displayName: key,
          bus: "Aux",
          proc: null,
          volume: vol,
        });
      }
    }
    const q = appSearch.trim().toLowerCase();
    const list = [...byKey.values()];
    if (!q) return list;
    return list.filter(
      (entry) =>
        entry.displayName.toLowerCase().includes(q) ||
        entry.exeName.toLowerCase().includes(q)
    );
  });

  const hasCustomVolumes = $derived(Object.keys(volumeMap).length > 0);

  function formatVolume(vol: number): string {
    return `${Math.round(vol * 100)}%`;
  }

  function setAppVolume(exeName: string, rawVolume: number) {
    const clamped = Math.max(0, Math.min(1.5, rawVolume));
    const volume = Math.abs(clamped - 1) < 0.01 ? 1 : clamped;
    if (onChangeProcessVolume) {
      onChangeProcessVolume(exeName, volume);
      return;
    }
    const key = exeName.toLowerCase();
    const next = { ...localVolumes };
    if (volume === 1) delete next[key];
    else next[key] = volume;
    localVolumes = next;
    if (native) {
      void invoke("set_process_volume", { exeName, volume }).catch(() => {});
    }
  }

  function resetAllAppVolumes() {
    for (const key of Object.keys(volumeMap)) {
      setAppVolume(key, 1);
    }
  }

  const TRIGGER_BUSES: BusId[] = ["Game", "Chat", "Media", "Aux", "Mic"];
  const TARGET_BUSES: BusId[] = ["Game", "Chat", "Media", "Aux"];

  const SLIDERS = [
    { key: "amountDb", label: "Reduce by", min: -30, max: 0, step: 1, unit: "dB", hint: "How far the target channels are lowered." },
    { key: "thresholdDb", label: "Trigger level", min: -70, max: -10, step: 1, unit: "dB", hint: "How loud a trigger channel must be to start ducking." },
    { key: "attackMs", label: "Attack", min: 5, max: 500, step: 5, unit: "ms", hint: "How quickly the targets lower." },
    { key: "releaseMs", label: "Release", min: 50, max: 3000, step: 50, unit: "ms", hint: "How slowly they come back." },
  ] as const;

  const reductionDb = $derived(duckGain > 0.001 ? 20 * Math.log10(duckGain) : -60);
  const isDucking = $derived(ducking.enabled && duckGain < 0.97);

  function toggleBus(list: "triggers" | "targets", bus: BusId) {
    const current = ducking[list];
    const next = current.includes(bus) ? current.filter((b) => b !== bus) : [...current, bus];
    const patch: DuckingConfig = { ...ducking, [list]: next };
    // A channel can't both trigger and be ducked.
    if (list === "triggers" && next.includes(bus)) patch.targets = patch.targets.filter((b) => b !== bus);
    if (list === "targets" && next.includes(bus)) patch.triggers = patch.triggers.filter((b) => b !== bus);
    onChange(patch);
  }
</script>

<div class="mixing">
  <ToggleRow
    title="Auto-ducking"
    desc="Lower game and music automatically while someone is talking, then bring them back."
    checked={ducking.enabled}
    onchange={(enabled) => onChange({ ...ducking, enabled })}
  />

  <div class="status" class:active={isDucking} role="status" aria-live="polite">
    <span class="dot"></span>
    {#if !ducking.enabled}
      Ducking is off.
    {:else if isDucking}
      Ducking now: {reductionDb.toFixed(1)} dB
    {:else}
      Waiting for a trigger channel to get loud.
    {/if}
  </div>

  <div class="bus-pickers" class:is-off={!ducking.enabled}>
    <fieldset>
      <legend>When these are active…</legend>
      <div class="chips">
        {#each TRIGGER_BUSES as bus}
          <button
            type="button"
            class="chip"
            aria-pressed={ducking.triggers.includes(bus)}
            style={`--chip-color:${BUS_COLORS[bus]}`}
            onclick={() => toggleBus("triggers", bus)}
          >{bus}</button>
        {/each}
      </div>
    </fieldset>
    <fieldset>
      <legend>…lower these</legend>
      <div class="chips">
        {#each TARGET_BUSES as bus}
          <button
            type="button"
            class="chip"
            aria-pressed={ducking.targets.includes(bus)}
            style={`--chip-color:${BUS_COLORS[bus]}`}
            onclick={() => toggleBus("targets", bus)}
          >{bus}</button>
        {/each}
      </div>
    </fieldset>
  </div>

  <div class="sliders" class:is-off={!ducking.enabled}>
    {#each SLIDERS as s}
      <label class="slider">
        <span class="slider-head"><strong>{s.label}</strong><output>{ducking[s.key]} {s.unit}</output></span>
        <input
          type="range"
          class="horizontal-range"
          min={s.min}
          max={s.max}
          step={s.step}
          value={ducking[s.key]}
          disabled={!ducking.enabled}
          aria-label={s.label}
          oninput={(e) => onChange({ ...ducking, [s.key]: Number(e.currentTarget.value) })}
        />
        <small>{s.hint}</small>
      </label>
    {/each}
  </div>

  <section class="per-app" aria-label="Per-app volume">
    <div class="per-app-head">
      <div>
        <h4>Per-app volume</h4>
        <p>Fine-tune individual apps relative to their channel fader. Double-click a slider to reset to 100%.</p>
      </div>
      {#if hasCustomVolumes}
        <button type="button" class="quiet-button" onclick={resetAllAppVolumes}>
          <StudioIcon name="reset" size={12} /> Reset all
        </button>
      {/if}
    </div>

    {#if activeProcesses.length > 4 || appSearch}
      <label class="app-search">
        <StudioIcon name="search" size={13} />
        <input type="search" placeholder="Filter apps…" aria-label="Filter apps" bind:value={appSearch} />
      </label>
    {/if}

    {#if appEntries.length === 0}
      <p class="per-app-empty">
        {appSearch ? "No matching apps." : "No active audio apps detected right now."}
      </p>
    {:else}
      <ul class="app-vol-list">
        {#each appEntries as entry (entry.key)}
          <li class="app-vol-row">
            {#if entry.proc}
              <AppIcon proc={entry.proc} size={26} color={BUS_COLORS[entry.bus]} />
            {:else}
              <span class="app-vol-fallback" style={`color:${BUS_COLORS[entry.bus]}`}>
                <StudioIcon name="volume" size={14} />
              </span>
            {/if}
            <div class="app-vol-meta">
              <strong title={entry.displayName}>{entry.displayName}</strong>
              <small title={entry.exeName}>{entry.exeName} · {entry.bus}</small>
            </div>
            <div class="app-vol-control">
              <input
                type="range"
                class="horizontal-range"
                min="0"
                max="1.5"
                step="0.01"
                value={entry.volume}
                aria-label={`${entry.displayName} volume`}
                aria-valuetext={formatVolume(entry.volume)}
                data-tooltip={`App volume: ${formatVolume(entry.volume)}. Double-click to reset.`}
                oninput={(e) => setAppVolume(entry.exeName, Number(e.currentTarget.value))}
                ondblclick={() => setAppVolume(entry.exeName, 1)}
              />
              <output>{formatVolume(entry.volume)}</output>
              <button
                type="button"
                class="icon-button"
                aria-label={`Reset ${entry.displayName} volume`}
                disabled={Math.abs(entry.volume - 1) < 0.01}
                onclick={() => setAppVolume(entry.exeName, 1)}
              >
                <StudioIcon name="reset" size={12} />
              </button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>

<style>
  .mixing { display: flex; flex-direction: column; gap: 14px; }
  .status { display: flex; align-items: center; gap: 9px; padding: 10px 14px; border-radius: 10px; font-size: 11.5px; color: var(--text-muted); background: var(--panel-inset); border: 1px solid var(--line); }
  .status .dot { width: 7px; height: 7px; border-radius: 50%; background: var(--text-muted); }
  .status.active { color: var(--teal); border-color: color-mix(in srgb, var(--teal) 35%, transparent); }
  .status.active .dot { background: var(--teal); }

  .bus-pickers { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .bus-pickers fieldset { margin: 0; padding: 12px 14px; border-radius: 11px; border: 1px solid var(--line); background: var(--panel-raised); min-width: 0; }
  .bus-pickers legend { padding: 0 6px; font-size: 10px; font-weight: 600; letter-spacing: 0.06em; text-transform: uppercase; color: var(--text-muted); }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { padding: 6px 12px; border-radius: 999px; border: 1px solid var(--line-strong); background: transparent; color: var(--text-muted); font: inherit; font-size: 11px; font-weight: 500; cursor: pointer; transition: background-color 140ms ease, color 140ms ease, border-color 140ms ease; }
  .chip:hover { color: var(--text); }
  .chip[aria-pressed="true"] { color: var(--chip-color); border-color: var(--chip-color); background: color-mix(in srgb, var(--chip-color) 16%, transparent); }
  .chip:focus-visible { outline: 2px solid var(--violet); outline-offset: 2px; }

  .sliders { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .slider { display: flex; flex-direction: column; gap: 6px; padding: 12px 14px; border-radius: 11px; border: 1px solid var(--line); background: var(--panel-raised); }
  .slider-head { display: flex; justify-content: space-between; align-items: baseline; font-size: 12px; }
  .slider-head output { font-variant-numeric: tabular-nums; color: var(--text-secondary); font-size: 11px; }
  .slider small { font-size: 10px; color: var(--text-muted); line-height: 1.4; }
  .is-off { opacity: 0.55; }

  .per-app { display: flex; flex-direction: column; gap: 10px; margin-top: 6px; padding-top: 14px; border-top: 1px solid var(--line); }
  .per-app-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; }
  .per-app-head h4 { margin: 0 0 3px; font-size: 10px; font-weight: 600; letter-spacing: 0.08em; text-transform: uppercase; color: var(--text-muted); }
  .per-app-head p { margin: 0; font-size: 10.5px; color: var(--text-muted); line-height: 1.45; }
  .app-search { display: flex; align-items: center; gap: 8px; padding: 7px 11px; border-radius: 9px; background: var(--panel-inset); border: 1px solid var(--line); color: var(--text-muted); }
  .app-search input { width: 100%; border: 0; outline: 0; background: transparent; color: var(--text); font: inherit; font-size: 11.5px; }
  .per-app-empty { margin: 0; padding: 12px 14px; border-radius: 10px; font-size: 11px; color: var(--text-muted); background: var(--panel-raised); border: 1px solid var(--line); }

  .app-vol-list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  .app-vol-row { display: grid; grid-template-columns: auto minmax(0, 1fr) minmax(170px, 230px); align-items: center; gap: 11px; padding: 9px 12px; border-radius: 11px; background: var(--panel-raised); border: 1px solid var(--line); }
  .app-vol-fallback { width: 26px; height: 26px; display: grid; place-items: center; border-radius: 8px; background: var(--control); }
  .app-vol-meta { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .app-vol-meta strong { font-size: 12px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .app-vol-meta small { font-size: 10px; color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .app-vol-control { display: flex; align-items: center; gap: 8px; }
  .app-vol-control .horizontal-range { margin: 0; flex: 1; min-width: 80px; }
  .app-vol-control output { min-width: 36px; text-align: right; font-size: 11px; font-variant-numeric: tabular-nums; color: var(--text-secondary); }
  .app-vol-control .icon-button { width: 26px; height: 26px; }

  @media (max-width: 760px) {
    .bus-pickers, .sliders { grid-template-columns: 1fr; }
    .app-vol-row { grid-template-columns: auto minmax(0, 1fr); }
    .app-vol-control { grid-column: 1 / -1; }
  }
</style>
