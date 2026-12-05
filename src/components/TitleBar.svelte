<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import PresetsMenu from "./PresetsMenu.svelte";
  import StudioIcon from "./StudioIcon.svelte";

  interface Props {
    isTauriConnected: boolean;
    masterRunning: boolean;
    vbCableInstalled: boolean;
    theme: "dark" | "light";
    onToggleTheme: () => void;
    onScrollTop: (e?: MouseEvent) => void;
    onPresetApplied: (msg: string) => void;
    onNotify: (msg: string) => void;
    onOpenPresetsSettings: () => void;
    onPromptResetAllRoutes: () => void;
    onClose: () => void | Promise<void>;
  }

  let {
    isTauriConnected,
    masterRunning,
    vbCableInstalled,
    theme,
    onToggleTheme,
    onScrollTop,
    onPresetApplied,
    onNotify,
    onOpenPresetsSettings,
    onPromptResetAllRoutes,
    onClose,
  }: Props = $props();

  let isMaximized = $state(false);

  async function checkMaximized() {
    if (!isTauriConnected) return;
    try {
      isMaximized = await getCurrentWindow().isMaximized();
    } catch {
      try {
        isMaximized = await invoke<boolean>("window_is_maximized");
      } catch {}
    }
  }

  $effect(() => {
    if (!isTauriConnected) return;
    void checkMaximized();
    const win = getCurrentWindow();
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void win
      .onResized(() => {
        void win.isMaximized().then((m) => (isMaximized = m)).catch(() => {});
      })
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  });

  async function handleMinimize() {
    if (!isTauriConnected) {
      onNotify("Window minimize is available in the desktop app");
      return;
    }
    try {
      await getCurrentWindow().minimize();
    } catch {
      try {
        await invoke("window_minimize");
      } catch (err) {
        console.error("Minimize error:", err);
      }
    }
  }

  async function handleToggleMaximize() {
    if (!isTauriConnected) {
      onNotify("Window maximize is available in the desktop app");
      return;
    }
    try {
      await getCurrentWindow().toggleMaximize();
      await checkMaximized();
    } catch {
      try {
        isMaximized = await invoke<boolean>("window_toggle_maximize");
      } catch (err) {
        console.error("Toggle maximize error:", err);
      }
    }
  }

  function handleHeaderPointerDown(e: PointerEvent) {
    if (e.button !== 0 || e.detail > 1) return; // double-click toggles maximize instead
    if ((e.target as HTMLElement)?.closest("button, a, input, select, textarea, label, [role='menu'], [role='switch']")) return;
    if (!isTauriConnected) return;
    // Must be called synchronously inside the press: Windows ignores a drag started after an await.
    try {
      void getCurrentWindow().startDragging().catch(() => {});
    } catch {}
  }

  function handleHeaderDblClick(e: MouseEvent) {
    if ((e.target as HTMLElement)?.closest("button, a, input, select")) return;
    void handleToggleMaximize();
  }
</script>

<header
  id="top"
  class="console-header"
  role="region"
  aria-label="Console header"
  onpointerdown={handleHeaderPointerDown}
  ondblclick={handleHeaderDblClick}
>
  <a href="#top" class="wordmark" data-tauri-drag-region="false" onclick={onScrollTop}>stellars</a>
  <div class="header-center">
    <span class="status-dot" class:standby={!isTauriConnected || !masterRunning}></span>
    {isTauriConnected ? (masterRunning ? "Audio engine connected" : "Engine standby") : "Browser preview"}
    <span class="header-separator"></span>
    <span>48 kHz / Stereo</span>
    <span class="header-separator"></span>
    <span>{vbCableInstalled ? "VB-CABLE ready" : "Virtual cable setup available"}</span>
  </div>
  <div class="header-actions">
    <button
      type="button"
      class="theme-toggle-switch"
      class:is-light={theme === "light"}
      role="switch"
      aria-checked={theme === "light"}
      aria-label={theme === "dark" ? "Switch to light theme (Alt+T)" : "Switch to dark theme (Alt+T)"}
      data-tooltip={theme === "dark" ? "Switch to light theme (Alt+T)" : "Switch to dark theme (Alt+T)"}
      onclick={onToggleTheme}
    >
      <span class="theme-switch-track">
        <span class="theme-switch-icon sun" aria-hidden="true">
          <StudioIcon name="sun" size={12} />
        </span>
        <span class="theme-switch-icon moon" aria-hidden="true">
          <StudioIcon name="moon" size={12} />
        </span>
        <span class="theme-switch-thumb" aria-hidden="true">
          <span class="thumb-icon sun-icon">
            <StudioIcon name="sun" size={12} />
          </span>
          <span class="thumb-icon moon-icon">
            <StudioIcon name="moon" size={12} />
          </span>
        </span>
      </span>
    </button>
    <PresetsMenu
      native={isTauriConnected}
      onApplied={onPresetApplied}
      onNotify={onNotify}
      onManage={onOpenPresetsSettings}
    />
    <button
      class="header-reset-button"
      aria-label="Reset routes"
      data-tooltip="Reset all routed apps to system playback and clear saved routing rules."
      onclick={onPromptResetAllRoutes}
    >
      <StudioIcon name="reset" size={15} />
    </button>
    <div class="window-controls" role="group" aria-label="Window controls">
      <button
        type="button"
        class="win-btn win-minimize"
        aria-label="Minimize"
        data-tooltip="Minimize"
        onclick={handleMinimize}
      >
        <svg width="10" height="2" viewBox="0 0 10 2" fill="currentColor" aria-hidden="true">
          <rect width="10" height="1.5" rx="0.75" />
        </svg>
      </button>
      <button
        type="button"
        class="win-btn win-maximize"
        aria-label={isMaximized ? "Restore" : "Maximize"}
        data-tooltip={isMaximized ? "Restore" : "Maximize"}
        onclick={handleToggleMaximize}
      >
        {#if isMaximized}
          <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.1" aria-hidden="true">
            <path d="M3 4.5V2h5v5H5.5m-3 0v4h5v-4z" />
          </svg>
        {:else}
          <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.1" aria-hidden="true">
            <rect x="1" y="1" width="8" height="8" rx="1" />
          </svg>
        {/if}
      </button>
      <button
        type="button"
        class="win-btn win-close"
        aria-label="Close"
        data-tooltip="Close"
        onclick={() => void onClose()}
      >
        <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" aria-hidden="true">
          <path d="M1.5 1.5l7 7M8.5 1.5l-7 7" />
        </svg>
      </button>
    </div>
  </div>
</header>
