<script module lang="ts">
  export type SettingsTabId =
    | "general"
    | "audio"
    | "presets"
    | "mixing"
    | "appearance"
    | "shortcuts"
    | "diagnostics"
    | "updates"
    | "advanced"
    | "about"
    | "dev";
</script>

<script lang="ts">
  const NEWLINE_RE = /\r?\n/;
  import { onMount, tick, type Snippet } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import StudioIcon from "./StudioIcon.svelte";
  import ToggleRow from "./ToggleRow.svelte";
  import DiagnosticsPanel from "./DiagnosticsPanel.svelte";
  import ChangelogView from "./ChangelogView.svelte";
  import BackupsPanel from "./BackupsPanel.svelte";
  import PresetsPanel from "./PresetsPanel.svelte";
  import MixingPanel from "./MixingPanel.svelte";
  import { checkForUpdates, downloadUpdate, installUpdate, simulateUpdate, updateState, type UpdateRelease } from "../updates.svelte";
  import type { ActiveAudioProcess, DuckingConfig, RouterConfig } from "../types";
  import {
    appSettings,
    resetAppSettings,
    updateAppSettings,
    type AppSettings,
  } from "../appSettings.svelte";

  type Theme = "dark" | "light" | "system";
  type HotkeyAction = "muteMic" | "muteAll" | "nextScene" | "chatMixUp" | "chatMixDown";
  type GlobalHotkeys = Record<HotkeyAction, string | null>;

  const EMPTY_HOTKEYS: GlobalHotkeys = {
    muteMic: null,
    muteAll: null,
    nextScene: null,
    chatMixUp: null,
    chatMixDown: null,
  };

  const HOTKEY_ACTIONS: { id: HotkeyAction; label: string; desc: string }[] = [
    { id: "muteMic", label: "Mute Mic", desc: "Toggle microphone mute anywhere" },
    { id: "muteAll", label: "Mute All", desc: "Mute or unmute all channels" },
    { id: "nextScene", label: "Next Scene", desc: "Cycle to the next saved scene" },
    { id: "chatMixUp", label: "ChatMix Up", desc: "Shift ChatMix balance toward Chat" },
    { id: "chatMixDown", label: "ChatMix Down", desc: "Shift ChatMix balance toward Game" },
  ];

  interface Props {
    open: boolean;
    tab: SettingsTabId;
    /** Shows the change log inside the Updates tab. */
    showChangelog?: boolean;
    native: boolean;
    theme: Theme;
    audio: Snippet;
    onSetTheme: (theme: Theme) => void;
    onClose: () => void;
    onNotify: (msg: string) => void;
    /** Reload router state after a backup was restored. */
    onRestored: () => void;
    onRunWizard: () => void;
    ducking: DuckingConfig;
    duckGain: number;
    onChangeDucking: (next: DuckingConfig) => void;
    /** A scene or output profile was applied; `config` is the engine's resulting config. */
    onPresetApplied: (config: RouterConfig) => void;
    processes?: ActiveAudioProcess[];
    processVolumes?: Record<string, number>;
    onChangeProcessVolume?: (exeName: string, volume: number) => void;
  }

  let {
    open,
    tab = $bindable(),
    showChangelog = $bindable(false),
    native,
    theme,
    audio,
    onSetTheme,
    onClose,
    onNotify,
    onRestored,
    onRunWizard,
    ducking,
    duckGain,
    onChangeDucking,
    onPresetApplied,
    processes,
    processVolumes,
    onChangeProcessVolume,
  }: Props = $props();

  const DEVELOPER = "CafeTako";
  const SUPPORT_EMAIL = "support@cafetako.com";
  const DONATION_URL = "https://buymeacoffee.com/cafetako";
  /** Version from package.json (injected at build time); the desktop app replaces it with the native one. */
  const FALLBACK_VERSION = __APP_VERSION__;

  const TABS: { id: SettingsTabId; label: string; icon: string; hint: string }[] = [
    { id: "general", label: "General", icon: "settings", hint: "Startup, window and notification behavior" },
    { id: "audio", label: "Audio", icon: "headphones", hint: "Devices and virtual cables" },
    { id: "presets", label: "Presets", icon: "mix", hint: "Scenes, auto-switching and output profiles" },
    { id: "mixing", label: "Mixing", icon: "volume", hint: "Auto-ducking and per-app volume" },
    { id: "appearance", label: "Appearance", icon: "sun", hint: "Theme, tooltips and motion" },
    { id: "shortcuts", label: "Shortcuts", icon: "keyboard", hint: "Global hotkeys and keyboard reference" },
    { id: "diagnostics", label: "Diagnostics", icon: "wave", hint: "Engine health, devices and logs" },
    { id: "updates", label: "Updates", icon: "download", hint: "Version and update checks" },
    { id: "advanced", label: "Advanced", icon: "wrench", hint: "Backups, setup, data folder and quit" },
    { id: "about", label: "About", icon: "info", hint: "Developer, support and donations" },
    { id: "dev", label: "Dev", icon: "wrench", hint: "Developer tools and update simulation (dev mode only)" },
  ];

  const SHORTCUTS: { keys: string[]; action: string }[] = [
    { keys: ["1", "–", "5"], action: "Select Game, Chat, Media, Aux or Mic channel" },
    { keys: ["M"], action: "Mute / unmute the selected channel" },
    { keys: ["S"], action: "Solo the selected channel" },
    { keys: ["I"], action: "Open audio settings" },
    { keys: [","], action: "Open settings" },
    { keys: ["Alt", "T"], action: "Toggle dark / light theme" },
    { keys: ["Esc"], action: "Close this dialog or any open menu" },
  ];

  let dialogEl = $state<HTMLDivElement>();
  let appVersion = $state(FALLBACK_VERSION);
  let nativeIsDev = $state(false);
  const isDevMode = $derived(import.meta.env.DEV || nativeIsDev);
  const FAKE_RELEASE: UpdateRelease = {
    version: "9.9.9",
    setupName: "Stellars_9.9.9_x64-setup.exe",
    notes: "Simulated update for testing\n- New Mic reverb with presets\n- Updated auto-routing game list\n- Minor stability fixes",
    pageUrl: "https://github.com/giran03/Stellars/releases",
  };
  function simUpdate(kind: "idle" | "checking" | "upToDate" | "available" | "downloading" | "ready" | "installing" | "installFailed" | "failed") {
    switch (kind) {
      case "idle": simulateUpdate({ kind: "idle" }); break;
      case "checking": simulateUpdate({ kind: "checking" }); break;
      case "upToDate": simulateUpdate({ kind: "upToDate" }); break;
      case "available": simulateUpdate({ kind: "available", release: FAKE_RELEASE }, true); break;
      case "downloading": simulateUpdate({ kind: "downloading", version: FAKE_RELEASE.version }); break;
      case "ready": simulateUpdate({ kind: "ready", version: FAKE_RELEASE.version }); break;
      case "installing": simulateUpdate({ kind: "installing", version: FAKE_RELEASE.version }); break;
      case "installFailed": simulateUpdate({ kind: "installFailed", version: FAKE_RELEASE.version, message: "Simulated installer failure (UAC cancelled)." }); break;
      case "failed": simulateUpdate({ kind: "failed", message: "Simulated network timeout." }); break;
    }
    onNotify(`Simulated update state: ${kind}`);
  }
  async function openLogsFolder() {
    if (!native) return;
    try {
      await invoke("open_logs_folder");
    } catch (err) {
      onNotify(`Could not open logs folder: ${String(err)}`);
    }
  }
  const updateStatus = $derived(updateState.status);
  let dataDir = $state<string | null>(null);
  let saveError = $state<string | null>(null);
  let armed = $state<"reset" | "quit" | null>(null);
  let armTimer: ReturnType<typeof setTimeout> | undefined;
  let recordingHotkey = $state<HotkeyAction | null>(null);
  let hotkeySaving = $state(false);
  let hotkeys = $state<GlobalHotkeys>({ ...EMPTY_HOTKEYS });

  $effect(() => {
    if (!open || hotkeySaving) return;
    const saved = (appSettings as AppSettings & { hotkeys?: Partial<GlobalHotkeys> }).hotkeys;
    hotkeys = { ...EMPTY_HOTKEYS, ...(saved ?? {}) };
  });

  $effect(() => {
    if (tab !== "shortcuts" || !open) recordingHotkey = null;
  });

  function formatHotkeyEvent(e: KeyboardEvent): string | null {
    const ignored = new Set(["Control", "Shift", "Alt", "Meta", "OS"]);
    if (ignored.has(e.key)) return null;

    let key = e.key;
    if (e.code.startsWith("Key")) key = e.code.slice(3).toUpperCase();
    else if (e.code.startsWith("Digit")) key = e.code.slice(5);
    else if (key === " ") key = "Space";
    else if (key.startsWith("Arrow")) key = key.slice(5);
    else if (key.length === 1) key = key.toUpperCase();

    const mods: string[] = [];
    if (e.ctrlKey) mods.push("Ctrl");
    if (e.altKey) mods.push("Alt");
    if (e.shiftKey) mods.push("Shift");

    const isFnKey = /^F([1-9]|1[0-2])$/.test(key);
    if (mods.length === 0 && !isFnKey) return null;

    return [...mods, key].join("+");
  }

  async function saveHotkey(action: HotkeyAction, combo: string | null) {
    const previous = { ...hotkeys };
    const next: GlobalHotkeys = { ...hotkeys, [action]: combo };
    hotkeys = next;
    recordingHotkey = null;
    saveError = null;
    hotkeySaving = true;
    try {
      (appSettings as AppSettings & { hotkeys?: GlobalHotkeys }).hotkeys = next;
      if (native) {
        await invoke("set_global_hotkeys", { hotkeys: next });
      }
      const label = HOTKEY_ACTIONS.find((a) => a.id === action)?.label ?? action;
      onNotify(combo ? `${label} bound to ${combo}` : `${label} hotkey cleared`);
    } catch (err) {
      hotkeys = previous;
      (appSettings as AppSettings & { hotkeys?: GlobalHotkeys }).hotkeys = previous;
      saveError = `Could not save hotkey: ${String(err)}`;
    } finally {
      hotkeySaving = false;
    }
  }

  function handleHotkeyKeydown(e: KeyboardEvent, action: HotkeyAction) {
    if (recordingHotkey !== action) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      recordingHotkey = null;
      return;
    }
    if ((e.key === "Backspace" || e.key === "Delete") && !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
      void saveHotkey(action, null);
      return;
    }
    const combo = formatHotkeyEvent(e);
    if (!combo) {
      saveError = "Include Ctrl, Alt, or Shift (or use F1–F12) for global hotkeys.";
      return;
    }
    void saveHotkey(action, combo);
  }


  // Diagnostics is a support tool; Simple mode keeps everyone else's tabs. Dev is dev-mode only.
  const visibleTabs = $derived(
    TABS.filter((t) => {
      if (t.id === "dev") return isDevMode;
      if (t.id === "diagnostics" && appSettings.interfaceMode === "simple") return false;
      return true;
    })
  );
  const activeTab = $derived(visibleTabs.find((t) => t.id === tab) ?? visibleTabs[0]);

  $effect(() => {
    if (!visibleTabs.some((t) => t.id === tab)) tab = "general";
  });

  // The change log is a sub-view of Updates; leaving the tab returns to the normal view.
  $effect(() => {
    if (tab !== "updates") showChangelog = false;
  });

  async function save(patch: Partial<AppSettings>) {
    saveError = null;
    try {
      await updateAppSettings(patch);
    } catch (err) {
      saveError = `Could not save that setting: ${String(err)}`;
    }
  }

  async function openLink(url: string) {
    if (!url) return;
    if (native) {
      try {
        await invoke("open_external", { url });
      } catch (err) {
        onNotify(`Could not open link: ${String(err)}`);
      }
      return;
    }
    if (url.startsWith("mailto:")) window.location.href = url;
    else window.open(url, "_blank", "noopener,noreferrer");
  }

  async function copyEmail() {
    try {
      await navigator.clipboard.writeText(SUPPORT_EMAIL);
      onNotify("Support email copied");
    } catch {
      onNotify(SUPPORT_EMAIL);
    }
  }

  function arm(kind: "reset" | "quit") {
    armed = kind;
    clearTimeout(armTimer);
    armTimer = setTimeout(() => (armed = null), 4000);
  }

  async function confirmReset() {
    if (armed !== "reset") return arm("reset");
    armed = null;
    saveError = null;
    try {
      await resetAppSettings();
      onNotify("App settings restored to defaults");
    } catch (err) {
      saveError = `Could not reset settings: ${String(err)}`;
    }
  }

  async function confirmQuit() {
    if (armed !== "quit") return arm("quit");
    armed = null;
    try {
      await invoke("quit_application");
    } catch (err) {
      saveError = `Could not quit: ${String(err)}`;
    }
  }

  async function openDataFolder() {
    try {
      await invoke("open_data_folder");
    } catch (err) {
      saveError = `Could not open the data folder: ${String(err)}`;
    }
  }

  function formatChecked(iso: string | null): string {
    if (!iso) return "Never";
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? "Never" : d.toLocaleString();
  }

  function focusables(): HTMLElement[] {
    if (!dialogEl) return [];
    return [
      ...dialogEl.querySelectorAll<HTMLElement>(
        'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])'
      ),
    ].filter((el) => el.offsetParent !== null);
  }

  function handleKeydown(e: KeyboardEvent) {
    if (!open) return;
    if (recordingHotkey !== null) {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        recordingHotkey = null;
      }
      return;
    }
    if (e.key === "Escape") {
      // Let an open dropdown close itself first.
      if (document.querySelector(".studio-select-menu")) return;
      e.preventDefault();
      e.stopPropagation();
      onClose();
      return;
    }
    if (e.key === "Tab") {
      const items = focusables();
      if (items.length === 0) return;
      const first = items[0];
      const last = items[items.length - 1];
      const current = document.activeElement;
      if (e.shiftKey && (current === first || !dialogEl?.contains(current))) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && current === last) {
        e.preventDefault();
        first.focus();
      }
    }
  }

  function handleTabListKey(e: KeyboardEvent) {
    const step = e.key === "ArrowDown" || e.key === "ArrowRight" ? 1 : e.key === "ArrowUp" || e.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const idx = visibleTabs.findIndex((t) => t.id === tab);
    const next = visibleTabs[(idx + step + visibleTabs.length) % visibleTabs.length];
    tab = next.id;
    void tick().then(() => dialogEl?.querySelector<HTMLElement>(`#settings-tab-${next.id}`)?.focus());
  }

  function handleBackdrop(e: MouseEvent) {
    if (e.target === e.currentTarget) onClose();
  }

  $effect(() => {
    if (!open) return;
    const previouslyFocused = document.activeElement as HTMLElement | null;
    document.body.classList.add("has-active-modal");
    void tick().then(() => dialogEl?.querySelector<HTMLElement>(`#settings-tab-${tab}`)?.focus());
    return () => {
      document.body.classList.remove("has-active-modal");
      clearTimeout(armTimer);
      armed = null;
      previouslyFocused?.focus?.();
    };
  });

  onMount(() => {
    window.addEventListener("keydown", handleKeydown, true);
    void (async () => {
      if (!native) return;
      try {
        const info = await invoke<{ version: string; dataDir: string; isDev?: boolean }>("get_app_info");
        appVersion = info.version;
        dataDir = info.dataDir;
        nativeIsDev = Boolean(info.isDev);
      } catch {
        /* keep fallback version */
      }
    })();
    return () => window.removeEventListener("keydown", handleKeydown, true);
  });
</script>

{#snippet toggle(key: keyof AppSettings, title: string, desc: string, desktopOnly: boolean = false)}
  {@const disabled = desktopOnly && !native}
  <ToggleRow
    {title}
    {desc}
    checked={appSettings[key] === true}
    {disabled}
    note={disabled ? "Desktop app only" : undefined}
    onchange={(next) => save({ [key]: next } as Partial<AppSettings>)}
  />
{/snippet}

{#snippet segmented(label: string, desc: string, options: { value: string; label: string }[], current: string, onPick: (v: string) => void, desktopOnly: boolean = false)}
  {@const disabled = desktopOnly && !native}
  <div class="setting-row" class:is-disabled={disabled}>
    <div class="setting-copy">
      <strong>{label}</strong>
      <small>{desc}{#if disabled} · Desktop app only{/if}</small>
    </div>
    <div class="seg" role="radiogroup" aria-label={label}>
      {#each options as opt}
        <button
          type="button"
          role="radio"
          aria-checked={current === opt.value}
          class:on={current === opt.value}
          {disabled}
          onclick={() => onPick(opt.value)}
        >{opt.label}</button>
      {/each}
    </div>
  </div>
{/snippet}

{#if open}
  <div class="settings-backdrop" role="presentation" onclick={handleBackdrop}>
    <div
      bind:this={dialogEl}
      class="settings-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="settings-title"
      tabindex="-1"
    >
      <aside class="settings-nav">
        <h2 id="settings-title">Settings</h2>
        <div class="settings-tablist" role="tablist" aria-orientation="vertical" tabindex="-1" onkeydown={handleTabListKey}>
          {#each visibleTabs as t}
            <button
              type="button"
              role="tab"
              id={`settings-tab-${t.id}`}
              aria-selected={tab === t.id}
              aria-controls="settings-panel"
              tabindex={tab === t.id ? 0 : -1}
              class="settings-tab"
              class:active={tab === t.id}
              onclick={() => (tab = t.id)}
            >
              <StudioIcon name={t.icon} size={16} />
              <span>{t.label}</span>
            </button>
          {/each}
        </div>
        <p class="settings-nav-foot">Stellars v{appVersion}</p>
      </aside>

      <section class="settings-content">
        <header class="settings-head">
          <div>
            <h3>{activeTab.label}</h3>
            <p>{activeTab.hint}</p>
          </div>
          <button type="button" class="icon-button settings-close" aria-label="Close settings" onclick={onClose}>
            <StudioIcon name="close" size={16} />
          </button>
        </header>

        <div
          class="settings-body"
          id="settings-panel"
          role="tabpanel"
          aria-labelledby={`settings-tab-${tab}`}
          tabindex="-1"
        >
          {#if saveError}
            <div class="settings-alert" role="alert">{saveError}</div>
          {/if}

          {#if tab === "general"}
            <div class="settings-group">
              <h4>Startup</h4>
              {@render toggle("launchOnStartup", "Launch when Windows starts", "Start Stellars automatically after you sign in so your routing is ready.", true)}
              {@render toggle("startMinimized", "Start minimized to tray", "Open silently in the system tray instead of showing the window.", true)}
            </div>
            <div class="settings-group">
              <h4>Window</h4>
              {@render segmented(
                "When the close button is pressed",
                "Keeping it in the tray leaves the audio engine and your virtual cables running.",
                [{ value: "tray", label: "Keep in tray" }, { value: "quit", label: "Quit Stellars" }],
                appSettings.closeBehavior,
                (v) => save({ closeBehavior: v as AppSettings["closeBehavior"] }),
                true
              )}
              {@render toggle("minimizeToTray", "Minimize to tray", "Hide the window from the taskbar when minimized. Click the tray icon to bring it back.", true)}
              {@render toggle("alwaysOnTop", "Keep window on top", "Float the mixer above other windows, handy while gaming.", true)}
            </div>
            <div class="settings-group">
              <h4>Devices</h4>
              {@render toggle("autoReconnectDevices", "Reconnect devices automatically", "When the headset or microphone Stellars uses is unplugged, move to the Windows default right away, and bind to it again when it returns.", true)}
            </div>
            <div class="settings-group">
              <h4>Performance</h4>
              {@render toggle("saveResourcesInBackground", "Save resources in the background", "Slow the live meters when the window is not focused and stop them while it is minimized or in the tray. Audio is never affected.", true)}
            </div>
            <div class="settings-group">
              <h4>Feedback</h4>
              {@render toggle("showNotifications", "Show notifications", "Brief confirmations such as “Aux muted” or “Faders linked”.")}
              {@render toggle("confirmBeforeReset", "Confirm before resetting routes", "Ask before clearing every saved app-to-channel rule.")}
            </div>

          {:else if tab === "audio"}
            {@render audio()}

          {:else if tab === "presets"}
            <PresetsPanel {native} onApplied={onPresetApplied} {onNotify} />

          {:else if tab === "mixing"}
            <MixingPanel {ducking} {duckGain} onChange={onChangeDucking} {native} {processes} {processVolumes} {onChangeProcessVolume} />

          {:else if tab === "appearance"}
            <div class="settings-group">
              <h4>Interface</h4>
              {@render segmented(
                "Interface mode",
                "Simple shows presets and a few friendly controls. Advanced shows every graph, slider and number. Your sound settings are never changed by switching.",
                [{ value: "simple", label: "Simple" }, { value: "advanced", label: "Advanced" }],
                appSettings.interfaceMode,
                (v) => save({ interfaceMode: v as AppSettings["interfaceMode"], interfaceModeChosen: true })
              )}
            </div>
            <div class="settings-group">
              <h4>Look &amp; feel</h4>
              {@render segmented(
                "Theme",
                "Dark, light, or follow the Windows app theme. Alt+T switches between dark and light anywhere.",
                [{ value: "dark", label: "Dark" }, { value: "light", label: "Light" }, { value: "system", label: "System" }],
                theme,
                (v) => onSetTheme(v as Theme)
              )}
              {@render toggle("showTooltips", "Show tooltips", "Explain controls when you hover or focus them.")}
              {@render toggle("reduceMotion", "Reduce motion", "Minimize animations and transitions across the app.")}
              {@render toggle("compactMode", "Compact layout", "Hide the page heading, status line and footer to fit the mixer on smaller screens.")}
            </div>

          {:else if tab === "shortcuts"}
            <div class="settings-group">
              <h4>Global hotkeys</h4>
              <p class="settings-note hotkey-intro">
                System-wide shortcuts that work even when Stellars is minimized to the tray.{#if !native} · Desktop app only{/if}
              </p>
              <div class="hotkey-list">
                {#each HOTKEY_ACTIONS as act (act.id)}
                  {@const binding = hotkeys[act.id]}
                  {@const isRecording = recordingHotkey === act.id}
                  <div class="setting-row hotkey-row" class:is-disabled={!native}>
                    <div class="setting-copy">
                      <strong>{act.label}</strong>
                      <small>{act.desc}</small>
                    </div>
                    <div class="hotkey-controls">
                      <button
                        type="button"
                        class="hotkey-capture"
                        class:recording={isRecording}
                        aria-pressed={isRecording}
                        aria-label={`Set global hotkey for ${act.label}`}
                        onclick={() => {
                          saveError = null;
                          recordingHotkey = isRecording ? null : act.id;
                        }}
                        onkeydown={(e) => handleHotkeyKeydown(e, act.id)}
                        onblur={() => {
                          if (recordingHotkey === act.id) recordingHotkey = null;
                        }}
                      >
                        {#if isRecording}
                          <span class="recording-label">Press keys…</span>
                        {:else if binding}
                          <span class="keys">
                            {#each binding.split("+") as part}
                              <kbd>{part}</kbd>
                            {/each}
                          </span>
                        {:else}
                          <span class="unbound-label">Click to bind</span>
                        {/if}
                      </button>
                      {#if binding}
                        <button
                          type="button"
                          class="icon-button"
                          aria-label={`Clear ${act.label} hotkey`}
                          data-tooltip="Clear hotkey"
                          disabled={hotkeySaving}
                          onclick={() => saveHotkey(act.id, null)}
                        >
                          <StudioIcon name="close" size={13} />
                        </button>
                      {/if}
                    </div>
                  </div>
                {/each}
              </div>
            </div>
            <div class="settings-group">
              <h4>Keyboard</h4>
              <ul class="shortcut-list">
                {#each SHORTCUTS as s}
                  <li>
                    <span>{s.action}</span>
                    <span class="keys">
                      {#each s.keys as k}
                        {#if k === "–"}<em>to</em>{:else}<kbd>{k}</kbd>{/if}
                      {/each}
                    </span>
                  </li>
                {/each}
              </ul>
              <p class="settings-note">Shortcuts are ignored while you are typing in a field.</p>
            </div>

          {:else if tab === "diagnostics"}
            <DiagnosticsPanel {native} active={open && tab === "diagnostics"} {onNotify} />

          {:else if tab === "updates" && showChangelog}
            <ChangelogView onBack={() => (showChangelog = false)} />

          {:else if tab === "updates"}
            <div class="settings-group">
              <h4>Version</h4>
              <div class="update-card">
                <div>
                  <strong>Stellars {appVersion}</strong>
                  <small>Last checked: {formatChecked(appSettings.lastUpdateCheck)}</small>
                </div>
                <div class="update-actions">
                  <button type="button" class="quiet-button" onclick={() => (showChangelog = true)}>
                    <StudioIcon name="info" size={14} /> Change log
                  </button>
                  <button type="button" class="cable-install-button" disabled={!native || updateStatus.kind === "checking"} onclick={checkForUpdates}>
                    <StudioIcon name="reset" size={14} />
                    {updateStatus.kind === "checking" ? "Checking…" : "Check for updates"}
                  </button>
                </div>
              </div>
              {#if !native}
                <p class="update-status" role="status">Updates are checked by the desktop app.</p>
              {:else if updateStatus.kind === "upToDate"}
                <p class="update-status ok" role="status">You’re up to date.</p>
              {:else if updateStatus.kind === "available"}
                <div class="update-status ok" role="status">
                  <strong>Version {updateStatus.release.version} is available.</strong>
                  {#if updateStatus.release.notes}
                    <div class="update-notes">
                      {#each updateStatus.release.notes.split(NEWLINE_RE) as line}
                        {#if line.startsWith("- ")}<p class="update-note-item">{line.slice(2)}</p>{:else}<p class="update-note-head">{line}</p>{/if}
                      {/each}
                    </div>
                  {/if}
                  <div class="update-actions">
                    <button type="button" class="cable-install-button" onclick={downloadUpdate}>
                      <StudioIcon name="download" size={13} /> Download update
                    </button>
                    <button type="button" class="quiet-button" onclick={() => openLink(updateStatus.kind === "available" ? updateStatus.release.pageUrl : "")}>
                      <StudioIcon name="external" size={13} /> Release notes
                    </button>
                  </div>
                </div>
              {:else if updateStatus.kind === "downloading"}
                <p class="update-status" role="status">Downloading and checking version {updateStatus.version}…</p>
              {:else if updateStatus.kind === "ready"}
                <div class="update-status ok" role="status">
                  <strong>Version {updateStatus.version} is ready to install.</strong>
                  <span>Windows will ask for permission, then Stellars closes and reopens on the new version.</span>
                  <div class="update-actions">
                    <button type="button" class="cable-install-button" onclick={installUpdate}>
                      <StudioIcon name="check" size={13} /> Install and restart
                    </button>
                  </div>
                </div>
              {:else if updateStatus.kind === "installing"}
                <p class="update-status" role="status">Installing version {updateStatus.version}… Stellars will close and reopen.</p>
              {:else if updateStatus.kind === "installFailed"}
                <div class="update-status bad" role="alert">
                  <strong>Couldn’t update to version {updateStatus.version}.</strong>
                  <span>{updateStatus.message}</span>
                  <div class="update-actions">
                    <button type="button" class="quiet-button" onclick={downloadUpdate}>
                      <StudioIcon name="reset" size={13} /> Retry download
                    </button>
                  </div>
                </div>
              {:else if updateStatus.kind === "failed"}
                <p class="update-status bad" role="alert">Couldn’t check for updates: {updateStatus.message}</p>
              {/if}
            </div>
            <div class="settings-group">
              <h4>Preferences</h4>
              {@render segmented(
                "Automatic updates",
                "Notify me tells you when a new version is out. Automatic also installs it once your PC has been idle for ten minutes (Windows still asks for permission). Off stops background checks; Check for updates still works.",
                [{ value: "off", label: "Off" }, { value: "notify", label: "Notify me" }, { value: "automatic", label: "Automatic" }],
                appSettings.updateMode,
                (v) => save({ updateMode: v as AppSettings["updateMode"] }),
                true
              )}
            </div>

          {:else if tab === "advanced"}
            <div class="settings-group">
              <h4>Backup &amp; restore</h4>
              <BackupsPanel {native} {onNotify} {onRestored} />
            </div>
            <div class="settings-group">
              <h4>Setup</h4>
              <div class="setting-row">
                <div class="setting-copy">
                  <strong>Run the setup wizard again</strong>
                  <small>Walk through devices, virtual cables and startup preferences.</small>
                </div>
                <button type="button" class="quiet-button" onclick={onRunWizard}>
                  <StudioIcon name="play" size={13} /> Start wizard
                </button>
              </div>
            </div>
            <div class="settings-group">
              <h4>Data</h4>
              <div class="setting-row" class:is-disabled={!native}>
                <div class="setting-copy">
                  <strong>Configuration folder</strong>
                  <small>{dataDir ?? "Stores your routing, EQ and app settings"}{#if !native} · Desktop app only{/if}</small>
                </div>
                <button type="button" class="quiet-button" disabled={!native} onclick={openDataFolder}>
                  <StudioIcon name="folder" size={14} /> Open folder
                </button>
              </div>
              <div class="setting-row">
                <div class="setting-copy">
                  <strong>Reset app settings</strong>
                  <small>Restores the options in this window to their defaults. Mixer, EQ and routing are not touched.</small>
                </div>
                <button type="button" class="quiet-button" class:danger={armed === "reset"} onclick={confirmReset}>
                  <StudioIcon name="reset" size={14} />
                  {armed === "reset" ? "Click again to confirm" : "Reset settings"}
                </button>
              </div>
            </div>
            <div class="settings-group">
              <h4>Session</h4>
              <div class="setting-row" class:is-disabled={!native}>
                <div class="setting-copy">
                  <strong>Quit Stellars</strong>
                  <small>Stops the audio engine and removes the tray icon. Apps routed through Stellars return to normal playback.{#if !native} · Desktop app only{/if}</small>
                </div>
                <button type="button" class="quiet-button" class:danger={armed === "quit"} disabled={!native} onclick={confirmQuit}>
                  <StudioIcon name="power" size={14} />
                  {armed === "quit" ? "Click again to quit" : "Quit"}
                </button>
              </div>
            </div>

          {:else if tab === "dev" && isDevMode}
            <div class="settings-group">
              <h4>Update simulation</h4>
              <p class="settings-note">Current status: <strong>{updateStatus.kind}</strong> · In-memory only; nothing is downloaded or installed.</p>
              <div class="update-actions" style="flex-wrap: wrap; margin-top: 10px;">
                <button type="button" class="quiet-button" onclick={() => simUpdate("idle")}>Idle</button>
                <button type="button" class="quiet-button" onclick={() => simUpdate("checking")}>Checking…</button>
                <button type="button" class="quiet-button" onclick={() => simUpdate("upToDate")}>Up to date</button>
                <button type="button" class="cable-install-button" onclick={() => simUpdate("available")}>Available (9.9.9)</button>
                <button type="button" class="quiet-button" onclick={() => simUpdate("downloading")}>Downloading…</button>
                <button type="button" class="quiet-button" onclick={() => simUpdate("ready")}>Ready to install</button>
                <button type="button" class="quiet-button" onclick={() => simUpdate("installing")}>Installing…</button>
                <button type="button" class="quiet-button" onclick={() => simUpdate("installFailed")}>Install failed</button>
                <button type="button" class="quiet-button" onclick={() => simUpdate("failed")}>Check failed</button>
              </div>
              <div class="setting-row" style="margin-top: 12px;">
                <div class="setting-copy">
                  <strong>Jump to Updates tab</strong>
                  <small>Preview how the simulated state renders inside Updates.</small>
                </div>
                <button type="button" class="quiet-button" onclick={() => (tab = "updates")}>Open Updates</button>
              </div>
            </div>
            <div class="settings-group">
              <h4>Environment</h4>
              <div class="setting-row">
                <div class="setting-copy">
                  <strong>Runtime mode</strong>
                  <small>{native ? (nativeIsDev ? "Tauri debug build" : "Tauri release + Vite dev") : "Browser preview"} · Stellars v{appVersion}</small>
                </div>
              </div>
              <div class="setting-row" class:is-disabled={!native}>
                <div class="setting-copy">
                  <strong>Data &amp; logs folders</strong>
                  <small>{dataDir ?? "Desktop app only"}</small>
                </div>
                <div class="row-actions">
                  <button type="button" class="quiet-button" disabled={!native} onclick={openDataFolder}>
                    <StudioIcon name="folder" size={14} /> Data
                  </button>
                  <button type="button" class="quiet-button" disabled={!native} onclick={openLogsFolder}>
                    <StudioIcon name="folder" size={14} /> Logs
                  </button>
                </div>
              </div>
            </div>
            <div class="settings-group">
              <h4>UI helpers</h4>
              <div class="setting-row">
                <div class="setting-copy">
                  <strong>Test notification toast</strong>
                  <small>Fires a sample toast through the app notification stack.</small>
                </div>
                <button type="button" class="quiet-button" onclick={() => onNotify("Test notification from Dev tools")}>Send toast</button>
              </div>
              <div class="setting-row">
                <div class="setting-copy">
                  <strong>Open setup wizard</strong>
                  <small>Launch the first-run wizard without clearing saved settings.</small>
                </div>
                <button type="button" class="quiet-button" onclick={onRunWizard}>
                  <StudioIcon name="play" size={13} /> Start wizard
                </button>
              </div>
            </div>

          {:else if tab === "about"}
            <div class="about-hero">
              <svg viewBox="0 0 256 256" width="56" height="56" fill="none" aria-hidden="true"><path fill-rule="evenodd" fill="#b8a1fa" d="M128 20C128 82 174 128 236 128C174 128 128 174 128 236C128 174 82 128 20 128C82 128 128 82 128 20ZM128 86L170 128 128 170 86 128Z"/><polygon points="128,108 148,128 128,148 108,128" fill="#edc990"/><path fill="#87ddcf" d="M174 62A96 96 0 0 1 194 82L185 91A84 84 0 0 0 165 71ZM188 48A116 116 0 0 1 208 68L199 77A104 104 0 0 0 179 57ZM82 194A96 96 0 0 1 62 174L71 165A84 84 0 0 0 91 185ZM68 208A116 116 0 0 1 48 188L57 179A104 104 0 0 0 77 199Z"/><circle cx="70" cy="70" r="7" fill="#9bd6ff"/><circle cx="186" cy="186" r="7" fill="#9bd6ff"/></svg>
              <div>
                <h4 class="about-name">Stellars</h4>
                <p>Multi-bus audio router &amp; DSP mixer · Version {appVersion}</p>
              </div>
            </div>
            <div class="settings-group">
              <h4>Developer</h4>
              <div class="setting-row">
                <div class="setting-copy"><strong>{DEVELOPER}</strong><small>Designed and built by CafeTako Team</small></div>
              </div>
              <div class="setting-row">
                <div class="setting-copy"><strong>Support</strong><small>{SUPPORT_EMAIL}</small></div>
                <div class="row-actions">
                  <button type="button" class="quiet-button" onclick={copyEmail}>Copy</button>
                  <button type="button" class="quiet-button" onclick={() => openLink(`mailto:${SUPPORT_EMAIL}`)}>
                    <StudioIcon name="mail" size={14} /> Email
                  </button>
                </div>
              </div>
            </div>
            <div class="settings-group">
              <h4>Support development</h4>
              <div class="donate-card">
                <div class="setting-copy">
                  <strong>Enjoying Stellars?</strong>
                  <small>It’s built and maintained independently. A coffee keeps the updates coming.</small>
                </div>
                <button type="button" class="donate-button" onclick={() => openLink(DONATION_URL)}>
                  <StudioIcon name="heart" size={14} /> Buy me a coffee
                </button>
              </div>
              <p class="settings-note">{DONATION_URL.replace("https://", "")}</p>
            </div>
            <p class="settings-note about-foot">© {new Date().getFullYear()} {DEVELOPER}. All rights reserved.</p>
          {/if}
        </div>
      </section>
    </div>
  </div>
{/if}

<style>
  .settings-backdrop {
    position: fixed;
    inset: 0;
    z-index: 9998;
    display: grid;
    place-items: center;
    padding: 24px;
    background: rgba(8, 7, 12, 0.7);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    animation: fade 160ms ease-out;
  }
  :global(:root[data-theme="light"]) .settings-backdrop {
    background: rgba(30, 24, 45, 0.42);
  }
  :global(:root[data-motion="reduced"]) .settings-backdrop,
  :global(:root[data-motion="reduced"]) .settings-modal {
    animation: none;
  }

  .settings-modal {
    display: grid;
    grid-template-columns: 208px minmax(0, 1fr);
    width: min(940px, 100%);
    height: min(660px, 100%);
    overflow: hidden;
    border-radius: 18px;
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--line-strong);
    box-shadow: 0 28px 72px rgba(0, 0, 0, 0.55);
    animation: pop 200ms cubic-bezier(0.22, 1, 0.36, 1);
    outline: none;
  }
  @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
  @keyframes pop { from { opacity: 0; transform: scale(0.97) translateY(6px); } to { opacity: 1; transform: none; } }

  /* Sidebar */
  .settings-nav {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 22px 12px 14px;
    background: var(--panel-inset);
    border-right: 1px solid var(--line);
    min-height: 0;
  }
  .settings-nav h2 {
    margin: 0 10px;
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.025em;
  }
  .settings-tablist { display: flex; flex-direction: column; gap: 2px; flex: 1; overflow-y: auto; }
  .settings-tab {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 10px;
    border: 0;
    border-radius: 9px;
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    font-size: 12px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition: background-color 140ms ease, color 140ms ease;
  }
  .settings-tab:hover { background: var(--control); color: var(--text); }
  .settings-tab.active { background: color-mix(in srgb, var(--violet) 18%, transparent); color: var(--text); }
  .settings-tab.active :global(svg) { color: var(--violet); }
  .settings-tab:focus-visible, .seg button:focus-visible, .settings-close:focus-visible, .donate-button:focus-visible {
    outline: 2px solid var(--violet);
    outline-offset: 2px;
  }
  .settings-nav-foot { margin: 0 10px; font-size: 10px; color: var(--text-muted); }

  /* Content */
  .settings-content { display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .settings-head {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    padding: 22px 26px 14px;
    border-bottom: 1px solid var(--line);
  }
  .settings-head h3 { margin: 0; font-size: 18px; font-weight: 600; letter-spacing: -0.03em; }
  .settings-head p { margin: 4px 0 0; font-size: 11px; color: var(--text-muted); }
  .settings-close { flex-shrink: 0; position: static; }
  .settings-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 18px 26px 26px;
    display: flex;
    flex-direction: column;
    gap: 22px;
    outline: none;
  }

  .settings-alert {
    padding: 10px 12px;
    border-radius: 9px;
    font-size: 11px;
    color: #ffc4d7;
    background: #f0a7c61a;
    border: 1px solid #f0a7c633;
  }
  :global(:root[data-theme="light"]) .settings-alert { color: #9c2f58; }

  .settings-group { display: flex; flex-direction: column; gap: 2px; }
  .settings-group h4 {
    margin: 0 0 6px;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--text-muted);
  }
  .soon-badge {
    margin-left: 8px;
    padding: 2px 7px;
    border-radius: 5px;
    font-size: 9px;
    letter-spacing: 0.04em;
    color: #edc990;
    background: #edc99018;
    text-transform: none;
  }
  .placeholder-note { margin: 0 0 8px; }
  .settings-note { margin: 6px 0 0; font-size: 10.5px; color: var(--text-muted); }

  .setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
    padding: 13px 14px;
    border-radius: 11px;
    background: var(--panel-raised);
    border: 1px solid var(--line);
    margin-bottom: 6px;
  }
  .setting-row.is-disabled { opacity: 0.55; }
  .setting-copy { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .setting-copy strong { font-size: 12px; font-weight: 600; }
  .setting-copy small { font-size: 10.5px; line-height: 1.5; color: var(--text-muted); overflow-wrap: anywhere; }
  .row-actions { display: flex; gap: 8px; flex-shrink: 0; }


  /* Segmented control */
  .seg {
    display: inline-flex;
    flex-shrink: 0;
    padding: 3px;
    gap: 2px;
    border-radius: 10px;
    background: var(--panel-inset);
    border: 1px solid var(--line);
  }
  .seg button {
    padding: 6px 12px;
    border: 0;
    border-radius: 7px;
    background: transparent;
    color: var(--text-muted);
    font: inherit;
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color 140ms ease, color 140ms ease;
  }
  .seg button:hover:not(:disabled) { color: var(--text); }
  .seg button.on { background: var(--violet); color: var(--on-violet); font-weight: 600; }
  .seg button:disabled { cursor: not-allowed; }

  /* Shortcuts */
  .shortcut-list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  .shortcut-list li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 11px 14px;
    border-radius: 11px;
    background: var(--panel-raised);
    border: 1px solid var(--line);
    font-size: 12px;
  }
  .keys { display: inline-flex; align-items: center; gap: 5px; }
  .keys em { font-style: normal; font-size: 10px; color: var(--text-muted); }
  kbd {
    min-width: 24px;
    padding: 3px 8px;
    border-radius: 6px;
    background: var(--control);
    border: 1px solid var(--line-strong);
    border-bottom-width: 2px;
    font: inherit;
    font-size: 11px;
    font-weight: 600;
    text-align: center;
    color: var(--text);
  }
  .hotkey-intro { margin: 0 0 8px; }
  .hotkey-list { display: flex; flex-direction: column; }
  .hotkey-controls { display: flex; align-items: center; gap: 6px; flex-shrink: 0; }
  .hotkey-capture {
    min-width: 132px;
    min-height: 34px;
    padding: 5px 11px;
    border-radius: 9px;
    border: 1px solid var(--line-strong);
    background: var(--panel-inset);
    color: var(--text);
    font: inherit;
    font-size: 11px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition: border-color 140ms ease, background-color 140ms ease;
  }
  .hotkey-capture:hover { border-color: var(--violet); }
  .hotkey-capture.recording {
    border-color: var(--teal);
    background: color-mix(in srgb, var(--teal) 12%, var(--panel-inset));
    color: var(--teal);
  }
  .recording-label { font-weight: 600; }
  .unbound-label { color: var(--text-muted); }

  /* Updates */
  .update-card, .donate-card {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 18px;
    padding: 16px;
    border-radius: 12px;
    background: var(--panel-raised);
    border: 1px solid var(--line);
  }
  .update-card > div:first-child { display: flex; flex-direction: column; gap: 4px; }
  .update-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; justify-content: flex-end; }
  .update-card strong { font-size: 14px; letter-spacing: -0.02em; }
  .update-card small { font-size: 10.5px; color: var(--text-muted); }
  .update-status {
    margin: 8px 0 0;
    padding: 11px 14px;
    border-radius: 10px;
    font-size: 11.5px;
    line-height: 1.55;
    color: var(--text-secondary);
    background: var(--panel-inset);
    border: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
  }
  .update-status > * { max-width: 100%; }
  .update-notes { display: flex; flex-direction: column; gap: 4px; width: 100%; max-height: 180px; overflow-y: auto; color: var(--text-secondary); }
  .update-notes p { margin: 0; }
  .update-note-head { font-size: 10px; font-weight: 700; letter-spacing: 0.08em; text-transform: uppercase; color: var(--text-muted); margin-top: 4px !important; }
  .update-note-head:first-child { margin-top: 0 !important; }
  .update-note-item { position: relative; padding-left: 14px; }
  .update-note-item::before { content: ""; position: absolute; left: 3px; top: 0.7em; width: 4px; height: 4px; border-radius: 50%; background: var(--teal); }
  .update-status .update-actions { width: 100%; justify-content: flex-start; margin-top: 4px; }
  .update-status.ok { color: var(--teal); border-color: color-mix(in srgb, var(--teal) 35%, transparent); }
  .update-status.bad { color: #ffc4d7; border-color: #f0a7c633; }
  :global(:root[data-theme="light"]) .update-status.bad { color: #9c2f58; }

  .setting-row :global(.quiet-button.danger) { background: #f08c7f26; color: #ffb4aa; }
  :global(:root[data-theme="light"]) .setting-row :global(.quiet-button.danger) { color: #a3342a; }

  /* About */
  .about-hero { display: flex; align-items: center; gap: 16px; padding: 4px 2px; }
  .about-name { margin: 0; font-size: 22px; font-weight: 600; letter-spacing: -0.04em; text-transform: none; color: var(--text); }
  .about-hero p { margin: 3px 0 0; font-size: 11.5px; color: var(--text-muted); }
  .donate-button {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
    padding: 9px 15px;
    border: 0;
    border-radius: 9px;
    background: #edc990;
    color: #2b2012;
    font: inherit;
    font-size: 11px;
    font-weight: 600;
    cursor: pointer;
    transition: filter 150ms ease, transform 120ms ease;
  }
  .donate-button:hover { filter: brightness(1.08); transform: translateY(-1px); }
  .about-foot { text-align: center; margin-top: auto; }

  /* Audio tab (HardwareSettings) lives inside the modal body */
  .settings-body :global(.hardware-settings) { display: flex; flex-direction: column; gap: 18px; }
  .settings-body :global(.hardware-toolbar) { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; }
  .settings-body :global(.hardware-badges) { display: flex; gap: 8px; flex-wrap: wrap; }
  .settings-body :global(.hardware-actions) { display: flex; flex-wrap: wrap; gap: 8px; }
  .settings-body :global(.hardware-settings label) { display: flex; }
  .settings-body :global(.virtual-routes-grid) { grid-template-columns: 1fr; }

  @media (max-width: 760px) {
    .settings-modal { grid-template-columns: 1fr; grid-template-rows: auto minmax(0, 1fr); }
    .settings-nav { flex-direction: row; align-items: center; padding: 10px; overflow-x: auto; border-right: 0; border-bottom: 1px solid var(--line); }
    .settings-nav h2, .settings-nav-foot { display: none; }
    .settings-tablist { flex-direction: row; }
    .settings-tab span { display: none; }
    .setting-row, .update-card, .donate-card { flex-wrap: wrap; }
  }
</style>
