<script lang="ts">
  import { onMount } from "svelte";
  import { BUS_COLORS, type ActiveAudioProcess, type PlaybackBusId } from "../types";
  import AppIcon from "./AppIcon.svelte";
  import EditableValue from "./EditableValue.svelte";
  import StudioIcon from "./StudioIcon.svelte";

  const BUS_FILTERS: ("All" | PlaybackBusId)[] = ["All", "Game", "Chat", "Media", "Aux"];

  interface Props {
    open: boolean;
    processes: ActiveAudioProcess[];
    processVolumes?: Record<string, number>;
    onClose: () => void;
    onChangeVolume: (exeName: string, volume: number) => void;
  }

  let {
    open,
    processes,
    processVolumes = {},
    onClose,
    onChangeVolume,
  }: Props = $props();

  let busFilter = $state<"All" | PlaybackBusId>("All");
  let search = $state("");
  let savedVolumes: Record<string, number> = {};
  let stripsEl = $state<HTMLDivElement>();
  let modalEl = $state<HTMLDivElement>();
  let isDragScrolling = $state(false);
  let canScrollX = $state(false);
  let backdropDown = false;

  function updateCanScroll() {
    canScrollX = !!stripsEl && stripsEl.scrollWidth > stripsEl.clientWidth + 1;
  }

  $effect(() => {
    void open;
    void filteredApps.length;
    if (!open || !stripsEl) {
      canScrollX = false;
      return;
    }
    const el = stripsEl;
    updateCanScroll();
    const ro = new ResizeObserver(updateCanScroll);
    ro.observe(el);

    let pressed = false;
    let dragging = false;
    let startX = 0;
    let startScroll = 0;

    const onMouseDown = (e: MouseEvent) => {
      if (e.button !== 0 || !el) return;
      updateCanScroll();
      if (!canScrollX) return;
      // Ignore drags starting on the native horizontal scrollbar itself.
      const rect = el.getBoundingClientRect();
      if (e.clientY >= rect.top + el.clientHeight) return;
      const target = e.target as HTMLElement | null;
      if (target?.closest("input, button, .precise-value")) return;
      pressed = true;
      dragging = false;
      startX = e.clientX;
      startScroll = el.scrollLeft;
    };

    const onMouseMove = (e: MouseEvent) => {
      if (!pressed) return;
      if (e.buttons !== 1) {
        pressed = false;
        dragging = false;
        isDragScrolling = false;
        return;
      }
      const dx = e.clientX - startX;
      if (!dragging) {
        if (Math.abs(dx) < 3) return;
        dragging = true;
        isDragScrolling = true;
        window.getSelection()?.removeAllRanges();
      }
      e.preventDefault();
      el.scrollTo({ left: startScroll - dx, behavior: "instant" });
    };

    const onMouseUp = () => {
      if (!pressed && !dragging) return;
      if (dragging) {
        const swallow = (ev: Event) => ev.stopPropagation();
        window.addEventListener("click", swallow, { capture: true, once: true });
        setTimeout(() => window.removeEventListener("click", swallow, true), 0);
      }
      pressed = false;
      dragging = false;
      isDragScrolling = false;
    };

    const onWheel = (e: WheelEvent) => {
      updateCanScroll();
      if (!canScrollX) return;
      const target = e.target as HTMLElement | null;
      // Keep vertical wheel adjusting volume when directly over a fader slider.
      if (target?.closest('input[type="range"]')) return;
      const delta = Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
      if (delta !== 0) {
        e.preventDefault();
        el.scrollTo({ left: el.scrollLeft + delta, behavior: "instant" });
      }
    };

    const wheelHost = modalEl ?? el;
    el.addEventListener("mousedown", onMouseDown);
    window.addEventListener("mousemove", onMouseMove, true);
    window.addEventListener("mouseup", onMouseUp, true);
    window.addEventListener("blur", onMouseUp);
    wheelHost.addEventListener("wheel", onWheel, { passive: false });

    return () => {
      ro.disconnect();
      el.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("mousemove", onMouseMove, true);
      window.removeEventListener("mouseup", onMouseUp, true);
      window.removeEventListener("blur", onMouseUp);
      wheelHost.removeEventListener("wheel", onWheel);
      isDragScrolling = false;
    };
  });

  $effect(() => {
    void busFilter;
    if (stripsEl) stripsEl.scrollLeft = 0;
  });

  function getVolume(exeName: string): number {
    return processVolumes[exeName.toLowerCase()] ?? 1;
  }

  function formatVolume(vol: number): string {
    return vol <= 0.001 ? "Muted" : `${Math.round(vol * 100)}%`;
  }

  function toggleMute(exeName: string) {
    const key = exeName.toLowerCase();
    const cur = getVolume(exeName);
    if (cur <= 0.001) {
      onChangeVolume(exeName, savedVolumes[key] ?? 1);
    } else {
      savedVolumes[key] = cur;
      onChangeVolume(exeName, 0);
    }
  }

  function resetAll() {
    for (const app of uniqueApps) {
      if (Math.abs(getVolume(app.exeName) - 1) > 0.005) {
        onChangeVolume(app.exeName, 1);
      }
    }
  }

  function handleFaderWheel(e: WheelEvent, exeName: string) {
    e.preventDefault();
    e.stopPropagation();
    const step = e.shiftKey ? 0.01 : 0.05;
    const delta = e.deltaY < 0 ? step : -step;
    const next = Math.max(0, Math.min(1.5, Math.round((getVolume(exeName) + delta) * 100) / 100));
    onChangeVolume(exeName, next);
  }

  // Deduplicate by executable name since per-app volumes apply per exe.
  const uniqueApps = $derived.by(() => {
    const seen = new Set<string>();
    const list: { proc: ActiveAudioProcess; exeName: string; bus: PlaybackBusId }[] = [];
    for (const proc of processes) {
      if (proc.pid === 0) continue;
      const key = proc.exeName.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      const bus = (proc.assignedBus && proc.assignedBus !== "Mic" ? proc.assignedBus : "Aux") as PlaybackBusId;
      list.push({ proc, exeName: proc.exeName, bus });
    }
    return list;
  });

  const filteredApps = $derived.by(() => {
    const q = search.trim().toLowerCase();
    return uniqueApps.filter(({ proc, exeName, bus }) => {
      if (busFilter !== "All" && bus !== busFilter) return false;
      if (!q) return true;
      return proc.displayName.toLowerCase().includes(q) || exeName.toLowerCase().includes(q);
    });
  });

  const anyChanged = $derived(uniqueApps.some(({ exeName }) => Math.abs(getVolume(exeName) - 1) > 0.005));

  function handleKeydown(e: KeyboardEvent) {
    if (!open) return;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose();
    }
  }

  function handleBackdropPointerDown(e: PointerEvent) {
    backdropDown = e.target === e.currentTarget;
  }

  function handleBackdropClick(e: MouseEvent) {
    const shouldClose = backdropDown && e.target === e.currentTarget;
    backdropDown = false;
    if (shouldClose) {
      e.preventDefault();
      e.stopPropagation();
      onClose();
    }
  }

  $effect(() => {
    if (!open) return;
    const prevOverflow = document.body.style.overflow;
    document.body.classList.add("has-active-modal");
    document.body.style.overflow = "hidden";
    return () => {
      document.body.classList.remove("has-active-modal");
      document.body.style.overflow = prevOverflow;
    };
  });

  onMount(() => {
    window.addEventListener("keydown", handleKeydown, true);
    return () => {
      window.removeEventListener("keydown", handleKeydown, true);
      document.body.classList.remove("has-active-modal");
    };
  });
</script>

{#if open}
  <div
    class="modal-backdrop mixer-backdrop"
    role="presentation"
    onpointerdown={handleBackdropPointerDown}
    onclick={handleBackdropClick}
  >
    <div
      bind:this={modalEl}
      class="mixer-modal"
      data-no-dragscroll
      role="dialog"
      aria-modal="true"
      aria-labelledby="app-mixer-title"
    >
      <header class="mixer-head">
        <div class="mixer-title-wrap">
          <span class="mixer-icon"><StudioIcon name="volume" size={17} /></span>
          <div>
            <h2 id="app-mixer-title">App volume mixer</h2>
            <p>{uniqueApps.length} active {uniqueApps.length === 1 ? "app" : "apps"} · Scroll wheel or drag faders · Double-click to reset</p>
          </div>
        </div>
        <div class="mixer-head-actions">
          {#if anyChanged}
            <button type="button" class="quiet-button mixer-reset-all" onclick={resetAll}>
              <StudioIcon name="reset" size={13} /> Reset all
            </button>
          {/if}
          <button type="button" class="icon-button" aria-label="Close app volume mixer" onclick={onClose}>
            <StudioIcon name="close" size={16} />
          </button>
        </div>
      </header>

      <div class="mixer-toolbar">
        <div class="mixer-filters" role="group" aria-label="Filter apps by bus">
          {#each BUS_FILTERS as f}
            <button
              type="button"
              class="mixer-filter-pill"
              class:active={busFilter === f}
              aria-pressed={busFilter === f}
              style={f !== "All" ? `--pill-color: ${BUS_COLORS[f]}` : undefined}
              onclick={() => (busFilter = f)}
            >{f}</button>
          {/each}
        </div>
        <label class="mixer-search">
          <StudioIcon name="search" size={14} />
          <input type="search" bind:value={search} placeholder="Filter apps…" aria-label="Filter apps in volume mixer" />
        </label>
      </div>

      <div
        bind:this={stripsEl}
        class="mixer-strips"
        class:can-scroll={canScrollX}
        class:is-dragging={isDragScrolling}
        role="region"
        aria-label="Per-app volume faders"
      >
        {#each filteredApps as { proc, exeName, bus } (exeName.toLowerCase())}
          {@const vol = getVolume(exeName)}
          {@const muted = vol <= 0.001}
          {@const color = BUS_COLORS[bus]}
          <div class="app-strip" class:is-muted={muted} style={`--strip-color: ${color}`}>
            <div class="strip-top">
              <AppIcon {proc} size={28} {color} />
              <strong class="strip-name" title={proc.displayName}>{proc.displayName}</strong>
              <span class="strip-bus">{bus}</span>
            </div>

            <div class="strip-value" data-tooltip="Double-click to type an exact percentage">
              <EditableValue
                value={Math.round(vol * 100)}
                min={0}
                max={150}
                step={1}
                unit="%"
                label={`${proc.displayName} volume`}
                display={formatVolume(vol)}
                allowSilence
                oncommit={(v) => onChangeVolume(exeName, v / 100)}
                onsilence={() => onChangeVolume(exeName, 0)}
              />
            </div>

            <div class="strip-fader-area">
              <div class="strip-ticks" aria-hidden="true">
                <span>150</span>
                <span>100</span>
                <span>50</span>
                <span>0</span>
              </div>
              <div class="strip-track">
                <div class="strip-unity" aria-hidden="true"></div>
                <div class="strip-fill" style={`height: ${muted ? 0 : (vol / 1.5) * 100}%`}></div>
                <input
                  type="range"
                  min="0"
                  max="1.5"
                  step="0.01"
                  value={vol}
                  aria-label={`${proc.displayName} volume`}
                  aria-valuetext={formatVolume(vol)}
                  data-tooltip={`${proc.displayName}: ${formatVolume(vol)} · Double-click to reset to 100%`}
                  oninput={(e) => onChangeVolume(exeName, Number(e.currentTarget.value))}
                  ondblclick={() => onChangeVolume(exeName, 1)}
                  onwheel={(e) => handleFaderWheel(e, exeName)}
                />
              </div>
            </div>

            <button
              type="button"
              class="strip-mute-btn"
              class:muted
              aria-pressed={muted}
              aria-label={muted ? `Unmute ${proc.displayName}` : `Mute ${proc.displayName}`}
              onclick={() => toggleMute(exeName)}
            >
              <StudioIcon name={muted ? "mute" : "volume"} size={14} />
              <span>{muted ? "Muted" : "Mute"}</span>
            </button>
          </div>
        {:else}
          <div class="mixer-empty">
            <StudioIcon name="volume" size={26} />
            <strong>{uniqueApps.length === 0 ? "No active audio apps" : "No matching apps"}</strong>
            <p>{uniqueApps.length === 0 ? "Start playing audio in an app to adjust its level here." : "Try clearing your search or selecting All buses."}</p>
          </div>
        {/each}
      </div>
    </div>
  </div>
{/if}

<style>
  .mixer-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1200;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    background: rgba(8, 7, 12, 0.72);
    backdrop-filter: blur(8px);
  }

  .mixer-modal {
    width: fit-content;
    min-width: min(460px, 100%);
    max-width: min(774px, 100%);
    max-height: min(640px, 88vh);
    display: flex;
    flex-direction: column;
    border-radius: 18px;
    background: var(--panel, #19181e);
    border: 1px solid rgba(255, 255, 255, 0.09);
    box-shadow: 0 28px 80px rgba(0, 0, 0, 0.55);
    overflow: hidden;
  }

  .mixer-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 18px 20px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.06);
  }

  .mixer-title-wrap {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .mixer-icon {
    width: 34px;
    height: 34px;
    border-radius: 10px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    background: rgba(184, 161, 250, 0.14);
    color: #b8a1fa;
    flex-shrink: 0;
  }

  .mixer-head h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--text, #f4f3f7);
  }

  .mixer-head p {
    margin: 2px 0 0;
    font-size: 11px;
    color: var(--text-muted, #a2a1ac);
  }

  .mixer-head-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .mixer-reset-all {
    font-size: 11px;
    padding: 6px 10px;
  }

  .mixer-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    padding: 12px 20px;
    border-bottom: 1px solid rgba(255, 255, 255, 0.05);
    background: rgba(255, 255, 255, 0.015);
  }

  .mixer-filters {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }

  .mixer-filter-pill {
    padding: 5px 11px;
    font-size: 11px;
    font-weight: 500;
    border-radius: 999px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: rgba(255, 255, 255, 0.03);
    color: var(--text-secondary, #c7c5ce);
    cursor: pointer;
    transition: background-color 0.15s, border-color 0.15s, color 0.15s;
  }

  .mixer-filter-pill:hover {
    background: rgba(255, 255, 255, 0.08);
  }

  .mixer-filter-pill.active {
    background: color-mix(in srgb, var(--pill-color, #b8a1fa) 18%, transparent);
    border-color: color-mix(in srgb, var(--pill-color, #b8a1fa) 55%, transparent);
    color: var(--pill-color, #dfd4ff);
  }

  .mixer-search {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 10px;
    border-radius: 8px;
    background: rgba(0, 0, 0, 0.28);
    border: 1px solid rgba(255, 255, 255, 0.07);
    color: var(--text-muted, #a2a1ac);
  }

  .mixer-search input {
    border: 0;
    background: transparent;
    color: var(--text, #f4f3f7);
    font-size: 11.5px;
    width: 170px;
    outline: none;
  }

  .mixer-strips {
    flex: 1;
    display: flex;
    align-items: stretch;
    gap: 12px;
    padding: 20px 20px 14px;
    overflow-x: auto;
    overflow-y: hidden;
    user-select: none;
    scrollbar-width: thin;
    scrollbar-color: rgba(184, 161, 250, 0.35) transparent;
  }

  .mixer-strips.can-scroll {
    cursor: grab;
  }

  .mixer-strips.is-dragging {
    cursor: grabbing;
  }

  .mixer-strips::-webkit-scrollbar {
    height: 7px;
  }

  .mixer-strips::-webkit-scrollbar-track {
    background: transparent;
    margin: 0 20px;
  }

  .mixer-strips::-webkit-scrollbar-thumb {
    background: rgba(184, 161, 250, 0.28);
    border-radius: 999px;
  }

  .mixer-strips::-webkit-scrollbar-thumb:hover {
    background: rgba(184, 161, 250, 0.48);
  }

  .app-strip {
    width: 112px;
    flex: 0 0 112px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 14px 10px 12px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid rgba(255, 255, 255, 0.07);
    transition: border-color 0.15s, opacity 0.15s;
  }

  .app-strip:hover {
    border-color: color-mix(in srgb, var(--strip-color) 42%, rgba(255, 255, 255, 0.12));
  }

  .app-strip.is-muted {
    opacity: 0.72;
  }

  .strip-top {
    width: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
  }

  .strip-name {
    width: 100%;
    text-align: center;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--text, #f4f3f7);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .strip-bus {
    font-size: 9.5px;
    font-weight: 600;
    letter-spacing: 0.03em;
    padding: 2px 7px;
    border-radius: 999px;
    color: var(--strip-color);
    background: color-mix(in srgb, var(--strip-color) 14%, transparent);
  }

  .strip-value {
    font-size: 16px;
    font-weight: 500;
    letter-spacing: -0.02em;
    font-variant-numeric: tabular-nums;
    color: var(--text, #f4f3f7);
    min-height: 24px;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .strip-fader-area {
    flex: 1;
    height: 184px;
    min-height: 184px;
    display: flex;
    align-items: stretch;
    justify-content: center;
    gap: 14px;
    padding: 10px 0;
  }

  .strip-ticks {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    align-items: flex-end;
    font-size: 9px;
    line-height: 1;
    font-variant-numeric: tabular-nums;
    color: var(--text-muted, #8e8b99);
    min-width: 20px;
  }

  .strip-track {
    position: relative;
    width: 7px;
    height: 100%;
    border-radius: 8px;
    background: #0e0d12;
    box-shadow: inset 1px 1px 3px #0008;
  }

  .strip-unity {
    position: absolute;
    top: 33.33%;
    left: -6px;
    right: -6px;
    height: 1px;
    background: rgba(181, 164, 216, 0.35);
    pointer-events: none;
  }

  .strip-fill {
    position: absolute;
    bottom: 0;
    left: 2px;
    width: 3px;
    max-height: 100%;
    border-radius: 3px;
    background: var(--strip-color);
    opacity: 0.72;
    pointer-events: none;
  }

  .strip-track input[type="range"] {
    position: absolute;
    writing-mode: vertical-lr;
    direction: rtl;
    top: 0;
    left: 50%;
    transform: translateX(-50%);
    width: 32px;
    height: 100%;
    margin: 0;
    padding: 0;
    -webkit-appearance: none;
    appearance: none;
    background: transparent;
    cursor: ns-resize;
    z-index: 2;
  }

  .strip-track input[type="range"]::-webkit-slider-runnable-track {
    background: transparent;
  }

  .strip-track input[type="range"]::-webkit-slider-thumb {
    -webkit-appearance: none;
    appearance: none;
    width: 30px;
    height: 16px;
    border: 0;
    border-radius: 4px;
    background: linear-gradient(to bottom, #aaa7b0, #e5e2e9 38%, #55515c 43%, #55515c 53%, #d1ced8 59%, #a29da9);
    box-shadow: 0 3px 5px #0008;
    cursor: ns-resize;
  }

  .strip-track input[type="range"]::-webkit-slider-thumb:hover {
    filter: brightness(1.08);
  }

  .strip-track input[type="range"]::-moz-range-thumb {
    width: 30px;
    height: 16px;
    border: 0;
    border-radius: 4px;
    background: #d3cedb;
  }

  .strip-mute-btn {
    width: 100%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    padding: 6px 8px;
    border-radius: 8px;
    border: 1px solid rgba(255, 255, 255, 0.08);
    background: rgba(255, 255, 255, 0.04);
    color: var(--text-secondary, #c7c5ce);
    font-size: 10.5px;
    font-weight: 500;
    cursor: pointer;
    transition: background-color 0.15s, border-color 0.15s, color 0.15s;
  }

  .strip-mute-btn:hover {
    background: rgba(255, 255, 255, 0.1);
  }

  .strip-mute-btn.muted {
    background: rgba(240, 140, 127, 0.16);
    border-color: rgba(240, 140, 127, 0.45);
    color: #f4a499;
  }

  .mixer-empty {
    flex: 1;
    min-height: 260px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    text-align: center;
    color: var(--text-muted, #a2a1ac);
  }

  .mixer-empty strong {
    font-size: 13px;
    color: var(--text, #f4f3f7);
  }

  .mixer-empty p {
    margin: 0;
    font-size: 11.5px;
  }

  :global(:root[data-theme="light"]) .mixer-modal {
    background: #f7f6fb;
    border-color: rgba(25, 23, 36, 0.12);
    box-shadow: 0 24px 64px rgba(25, 23, 36, 0.22);
  }
  :global(:root[data-theme="light"]) .mixer-head,
  :global(:root[data-theme="light"]) .mixer-toolbar {
    border-color: rgba(25, 23, 36, 0.08);
  }
  :global(:root[data-theme="light"]) .app-strip {
    background: #ffffff;
    border-color: rgba(25, 23, 36, 0.1);
  }
  :global(:root[data-theme="light"]) .mixer-search {
    background: #ffffff;
    border-color: rgba(25, 23, 36, 0.12);
  }
  :global(:root[data-theme="light"]) .strip-track {
    background: rgba(25, 23, 36, 0.12);
    box-shadow: inset 1px 1px 2px rgba(25, 23, 36, 0.14);
  }
  :global(:root[data-theme="light"]) .strip-unity {
    background: rgba(25, 23, 36, 0.28);
  }
  :global(:root[data-theme="light"]) .strip-track input[type="range"]::-webkit-slider-thumb {
    background: #232030;
    border-color: rgba(255, 255, 255, 0.6);
  }
  :global(:root[data-theme="light"]) .strip-mute-btn {
    background: #efecf7;
    border-color: rgba(25, 23, 36, 0.1);
    color: #3a3548;
  }
</style>
