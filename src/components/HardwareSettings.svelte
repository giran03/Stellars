<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import StudioIcon from "./StudioIcon.svelte";
  import StudioSelect from "./StudioSelect.svelte";
  import {
    findBestSilentSink,
    isMicCableName,
    isStellarsCableName,
    isStreamMixCableName,
    setLastStreamCableId,
    silentSinkRank,
  } from "../audioRouting";
  import type { AudioEndpointInfo, RouterConfig, VirtualCableStatusPayload } from "../types";

  interface Props {
    config: RouterConfig;
    endpoints: AudioEndpointInfo[];
    cableStatus?: VirtualCableStatusPayload;
    cableInstalling?: boolean;
    cableAutoRouting?: boolean;
    onChangeDevices: (
      masterId: string | null,
      dummyId: string | null,
      micId: string | null,
      virtMicId: string | null,
      streamOutId?: string | null
    ) => void | Promise<void>;
    onInstallOrRepairCables?: (forceRepair?: boolean) => void;
    onAutoRouteCables?: () => void;
    onRefreshDevices?: () => void;
    onNotify: (msg: string) => void;
  }

  let {
    config,
    endpoints,
    cableStatus,
    cableInstalling = false,
    cableAutoRouting = false,
    onChangeDevices,
    onInstallOrRepairCables,
    onAutoRouteCables,
    onRefreshDevices,
    onNotify,
  }: Props = $props();

  const renderEndpoints = () => endpoints.filter((e) => e.flow === "Render");
  const captureEndpoints = () => endpoints.filter((e) => e.flow === "Capture");

  function isNonStellarsSelected(deviceId: string | null | undefined): boolean {
    if (!deviceId) return false;
    const ep = endpoints.find((e) => e.id === deviceId);
    if (!ep) return false;
    return !isStellarsCableName(ep.name);
  }
  const micNotStellars = $derived(isNonStellarsSelected(config.virtualMicOutputDeviceId));
  const streamNotStellars = $derived(isNonStellarsSelected(config.stream.outputDeviceId));
  const stellarsMicCable = $derived(renderEndpoints().find((e) => isMicCableName(e.name)) ?? null);
  const stellarsStreamCable = $derived(renderEndpoints().find((e) => isStreamMixCableName(e.name)) ?? null);

  const inactiveStreamId = $derived(!config.stream.enabled ? config.stream.outputDeviceId : null);
  const sinkExclusions = $derived(
    new Set<string | null | undefined>([
      config.masterOutputDeviceId,
      config.virtualMicOutputDeviceId,
      config.stream.enabled ? config.stream.outputDeviceId : null,
    ])
  );

  const bestSilentSink = $derived(findBestSilentSink(endpoints, sinkExclusions, inactiveStreamId));

  const canAutoPickSink = $derived.by(() => {
    if (!bestSilentSink || bestSilentSink.id === config.dummySinkDeviceId) return false;
    if (!config.dummySinkDeviceId) return true;
    if (cableStatus?.silentSink.status === "conflict" || cableStatus?.silentSink.status === "missing") return true;
    const cur = renderEndpoints().find((e) => e.id === config.dummySinkDeviceId);
    const curRank = cur ? silentSinkRank(cur, sinkExclusions, inactiveStreamId) : null;
    const bestRank = silentSinkRank(bestSilentSink, sinkExclusions, inactiveStreamId);
    return curRank === null || (bestRank !== null && bestRank < curRank);
  });

  const fixableCount = $derived(
    (micNotStellars && stellarsMicCable ? 1 : 0) +
    (streamNotStellars && stellarsStreamCable ? 1 : 0) +
    (canAutoPickSink && bestSilentSink ? 1 : 0)
  );

  function fixAllRouting() {
    const nextMic = micNotStellars && stellarsMicCable ? stellarsMicCable.id : config.virtualMicOutputDeviceId;
    const nextStream = streamNotStellars && stellarsStreamCable ? stellarsStreamCable.id : config.stream.outputDeviceId;
    let nextSink = config.dummySinkDeviceId;
    let finalStream = nextStream;
    const nextExclusions = new Set<string | null | undefined>([
      config.masterOutputDeviceId,
      nextMic,
      nextStream,
    ]);
    const safeBestSink = findBestSilentSink(endpoints, nextExclusions, null);
    if (safeBestSink) {
      nextSink = safeBestSink.id;
    } else if (nextSink && (nextSink === nextMic || nextSink === finalStream)) {
      // Never leave a conflict between Silent Sink and an active virtual cable.
      nextSink = null;
    }
    if (!safeBestSink && !config.stream.enabled && bestSilentSink && bestSilentSink.id === config.stream.outputDeviceId && bestSilentSink.id !== nextMic && bestSilentSink.id !== nextStream) {
      setLastStreamCableId(bestSilentSink.id);
      nextSink = bestSilentSink.id;
      finalStream = null;
    }
    void onChangeDevices(
      config.masterOutputDeviceId,
      nextSink,
      config.physicalMicDeviceId,
      nextMic,
      finalStream
    );
    onNotify("Routing updated to recommended devices");
  }

  // The Windows default devices: what apps use when Stellars does not route them.
  const isCable = (name: string) => /vb-audio|cable (input|output)/i.test(name);
  const defaultOutput = $derived(endpoints.find((e) => e.flow === "Render" && e.isDefault));
  const defaultInput = $derived(endpoints.find((e) => e.flow === "Capture" && e.isDefault));
  // Cables and the silent sink are not offered (picking one would silence apps), but the current
  // default is always listed so the field shows the truth.
  const outputChoices = $derived(
    renderEndpoints().filter((e) => e.isDefault || (!isCable(e.name) && e.id !== config.dummySinkDeviceId))
  );
  const inputChoices = $derived(captureEndpoints().filter((e) => e.isDefault || !isCable(e.name)));
  let settingDefault = $state(false);
  let root = $state<HTMLDivElement>();

  async function setWindowsDefault(deviceId: string) {
    if (!deviceId || settingDefault) return;
    settingDefault = true;
    try {
      await invoke("set_windows_default_device", { deviceId });
      onNotify("Windows default device updated");
    } catch (err) {
      onNotify(`Could not change the Windows default: ${String(err)}`);
    } finally {
      await onRefreshDevices?.();
      settingDefault = false;
    }
  }

  // The default can also change in Windows itself, so re-read it while this panel is on screen.
  onMount(() => {
    const refresh = () => {
      if (!document.hidden && root?.checkVisibility({ visibilityProperty: true })) onRefreshDevices?.();
    };
    refresh();
    const timer = setInterval(refresh, 2500);
    return () => clearInterval(timer);
  });

  // "Free a cable for the Stream Mix": a spare output (e.g. a monitor) becomes the silent sink,
  // Stellars mutes it, and the cable it replaces moves to the Stream Mix.
  const spareOutputs = $derived(cableStatus?.spareOutputs ?? []);
  let spareChoice = $state("");
  const chosenSpare = $derived(
    spareOutputs.some((o) => o.id === spareChoice) ? spareChoice : (spareOutputs[0]?.id ?? "")
  );
  let freeingCable = $state(false);

  async function useSpareOutputAsSilentSink() {
    const freedCableId = config.dummySinkDeviceId;
    const freedCableName = cableStatus?.silentSink.deviceName ?? "The cable";
    const spare = spareOutputs.find((o) => o.id === chosenSpare);
    if (!spare || !freedCableId || freeingCable) return;
    freeingCable = true;
    try {
      await onChangeDevices(
        config.masterOutputDeviceId,
        spare.id,
        config.physicalMicDeviceId,
        config.virtualMicOutputDeviceId,
        freedCableId
      );
      if (config.dummySinkDeviceId === spare.id) {
        onNotify(`${spare.name} is now the muted silent sink. ${freedCableName} carries the Stream Mix.`);
      }
    } finally {
      freeingCable = false;
    }
  }
</script>

<div class="hardware-settings" bind:this={root} aria-label="Hardware and virtual cable configuration">
  <div class="hardware-toolbar">
    <div class="hardware-badges">
      <span class="cable-badge" class:ready={cableStatus?.vbCableInstalled}>
        <span class="badge-dot"></span>
        {cableStatus?.vbCableInstalled ? "VB-CABLE Active" : "VB-CABLE Missing"}
      </span>
      <span class="cable-badge" class:ready={cableStatus?.hifiCableInstalled}>
        <span class="badge-dot"></span>
        {cableStatus?.hifiCableInstalled ? "Hi-Fi Cable Active" : "Hi-Fi Cable Optional"}
      </span>
    </div>
    <div class="hardware-actions">
      <button
        type="button"
        class="cable-install-button"
        disabled={cableInstalling}
        data-tooltip="Downloads and installs or repairs official WHQL-signed VB-CABLE + Hi-Fi Cable drivers (Administrator UAC) and auto-routes Silent Sink, Mic, and Stream."
        onclick={() => onInstallOrRepairCables?.(Boolean(cableStatus?.vbCableInstalled && cableStatus?.hifiCableInstalled))}
      >
        <StudioIcon name="plus" size={14} />
        {cableInstalling
          ? "Installing / Repairing…"
          : cableStatus?.vbCableInstalled && cableStatus?.hifiCableInstalled
            ? "One-click Repair VB-CABLE"
            : "One-click Install / Repair VB-CABLE"}
      </button>
      <button
        type="button"
        class="quiet-button"
        disabled={cableInstalling || cableAutoRouting}
        data-tooltip="Automatically assign non-conflicting virtual cables across Silent Routing Sink, Virtual Mic, and Stream Mix."
        onclick={() => onAutoRouteCables?.()}
      >
        <StudioIcon name="route" size={14} />
        {cableAutoRouting ? "Routing…" : "Auto-route 3 slots"}
      </button>
      {#if fixableCount >= 2}
        <button
          type="button"
          class="cable-install-button"
          data-tooltip="Apply all suggested routing fixes at once"
          onclick={fixAllRouting}
        >
          <StudioIcon name="check" size={14} />
          Fix all routing ({fixableCount})
        </button>
      {/if}
      <button type="button" class="quiet-button" aria-label="Refresh audio devices" onclick={() => onRefreshDevices?.()}>
        <StudioIcon name="reset" size={13} />
        Refresh
      </button>
    </div>
  </div>

  <div class="hardware-physical-grid">
    <label class="io-field">
      <span class="io-field-head">
        <strong>Monitor output</strong>
        <small>Physical headphones / speakers</small>
      </span>
      <StudioSelect
        aria-label="Monitor output"
        value={config.masterOutputDeviceId ?? ""}
        onchange={(e) =>
          onChangeDevices(
            e.currentTarget.value || null,
            config.dummySinkDeviceId,
            config.physicalMicDeviceId,
            config.virtualMicOutputDeviceId,
            config.stream.outputDeviceId
          )}
      >
        <option value="">System default playback</option>
        {#each renderEndpoints() as ep}
          <option value={ep.id}>{ep.name}</option>
        {/each}
      </StudioSelect>
    </label>

    <label class="io-field">
      <span class="io-field-head">
        <strong>Microphone input</strong>
        <small>Physical hardware microphone</small>
      </span>
      <StudioSelect
        aria-label="Microphone input"
        value={config.physicalMicDeviceId ?? ""}
        onchange={(e) =>
          onChangeDevices(
            config.masterOutputDeviceId,
            config.dummySinkDeviceId,
            e.currentTarget.value || null,
            config.virtualMicOutputDeviceId,
            config.stream.outputDeviceId
          )}
      >
        <option value="">System default microphone</option>
        {#each captureEndpoints() as ep}
          <option value={ep.id}>{ep.name}</option>
        {/each}
      </StudioSelect>
    </label>
  </div>

  <div class="hardware-physical-grid" role="group" aria-label="Windows default devices">
    <label class="io-field">
      <span class="io-field-head">
        <strong>Windows default output</strong>
        <small>Used by apps Stellars doesn't route</small>
      </span>
      <StudioSelect
        aria-label="Windows default output"
        disabled={settingDefault}
        value={defaultOutput?.id ?? ""}
        onchange={(e) => setWindowsDefault(e.currentTarget.value)}
      >
        {#if !defaultOutput}<option value="">No default output</option>{/if}
        {#each outputChoices as ep}
          <option value={ep.id}>{ep.name}</option>
        {/each}
      </StudioSelect>
      {#if defaultOutput && isCable(defaultOutput.name)}
        <p class="route-hint conflict">A virtual cable is the default, so unrouted apps may be silent.</p>
      {/if}
    </label>

    <label class="io-field">
      <span class="io-field-head">
        <strong>Windows default input</strong>
        <small>Used by apps that don't pick a mic</small>
      </span>
      <StudioSelect
        aria-label="Windows default input"
        disabled={settingDefault}
        value={defaultInput?.id ?? ""}
        onchange={(e) => setWindowsDefault(e.currentTarget.value)}
      >
        {#if !defaultInput}<option value="">No default input</option>{/if}
        {#each inputChoices as ep}
          <option value={ep.id}>{ep.name}</option>
        {/each}
      </StudioSelect>
    </label>
  </div>

  <div class="virtual-routes-grid" role="group" aria-label="Virtual cable routing slots">
    <div class="route-card">
      <div class="route-card-head">
        <span class="route-dot sink-dot"></span>
        <strong>Silent routing sink</strong>
        <span
          class="route-pill"
          class:ready={cableStatus?.silentSink.status === "ready"}
          class:conflict={cableStatus?.silentSink.status === "conflict" || cableStatus?.silentSink.status === "missing"}
        >
          {cableStatus?.silentSink.status === "ready"
            ? "Active"
            : cableStatus?.silentSink.status === "conflict"
              ? "Conflict"
              : cableStatus?.silentSink.status === "missing"
                ? "Missing"
                : "Unassigned"}
        </span>
      </div>
      <label class="route-card-select">
        <span class="sr-only">Silent routing sink</span>
        <StudioSelect
          aria-label="Silent routing sink"
          value={config.dummySinkDeviceId ?? ""}
          onchange={(e) =>
            onChangeDevices(
              config.masterOutputDeviceId,
              e.currentTarget.value || null,
              config.physicalMicDeviceId,
              config.virtualMicOutputDeviceId,
              config.stream.outputDeviceId
            )}
        >
          <option value="">None · dry audio not muted</option>
          {#each renderEndpoints() as ep}
            <option value={ep.id}>{ep.name}</option>
          {/each}
        </StudioSelect>
      </label>
      <div class="route-warn-row">
        <p
          class="route-hint"
          class:conflict={cableStatus?.silentSink.status === "conflict" || cableStatus?.silentSink.status === "missing"}
        >
          {cableStatus?.silentSink.hint ?? "Silences raw dry app audio for Game, Chat, Media, and Aux."}
        </p>
        {#if canAutoPickSink && bestSilentSink}
          {@const borrowingStream = bestSilentSink.id === config.stream.outputDeviceId}
          <button
            type="button"
            class="quiet-button route-fix-btn"
            title={borrowingStream
              ? `Borrow ${bestSilentSink.name} from the inactive Stream Mix`
              : `Use ${bestSilentSink.name} as the silent routing sink`}
            onclick={() => {
              if (borrowingStream) setLastStreamCableId(bestSilentSink.id);
              void onChangeDevices(
                config.masterOutputDeviceId,
                bestSilentSink.id,
                config.physicalMicDeviceId,
                config.virtualMicOutputDeviceId,
                borrowingStream ? null : config.stream.outputDeviceId
              );
              onNotify(
                borrowingStream
                  ? `Silent routing sink set to ${bestSilentSink.name} (Stream Mix unassigned)`
                  : `Silent routing sink set to ${bestSilentSink.name}`
              );
            }}
          >Auto-pick</button>
        {/if}
      </div>
    </div>

    <div class="route-card">
      <div class="route-card-head">
        <span class="route-dot mic-dot"></span>
        <strong>Mic virtual cable</strong>
        <span
          class="route-pill"
          class:ready={cableStatus?.virtualMic.status === "ready"}
          class:conflict={cableStatus?.virtualMic.status === "conflict" || cableStatus?.virtualMic.status === "missing"}
        >
          {cableStatus?.virtualMic.status === "ready"
            ? "Routed"
            : cableStatus?.virtualMic.status === "conflict"
              ? "Conflict"
              : cableStatus?.virtualMic.status === "missing"
                ? "Missing"
                : "Disabled"}
        </span>
      </div>
      <label class="route-card-select">
        <span class="sr-only">Virtual microphone output</span>
        <StudioSelect
          aria-label="Virtual microphone output"
          value={config.virtualMicOutputDeviceId ?? ""}
          onchange={(e) =>
            onChangeDevices(
              config.masterOutputDeviceId,
              config.dummySinkDeviceId,
              config.physicalMicDeviceId,
              e.currentTarget.value || null,
              config.stream.outputDeviceId
            )}
        >
          <option value="">Disabled</option>
          {#each renderEndpoints() as ep}
            <option value={ep.id}>{ep.name}</option>
          {/each}
        </StudioSelect>
      </label>
      <p
        class="route-hint"
        class:conflict={cableStatus?.virtualMic.status === "conflict" || cableStatus?.virtualMic.status === "missing"}
      >
        {cableStatus?.virtualMic.hint ?? "Feeds processed Mic (Gate + EQ + Comp) into Discord & games."}
      </p>
      {#if micNotStellars}
        <div class="route-warn-row" role="status">
          <p class="route-hint warn">
            Warning: not using the Stellars virtual audio cable. For best results, select <strong>Stellars - Virtual Mic In</strong>.
          </p>
          {#if stellarsMicCable}
            <button
              type="button"
              class="quiet-button route-fix-btn"
              onclick={() => {
                void onChangeDevices(
                  config.masterOutputDeviceId,
                  config.dummySinkDeviceId,
                  config.physicalMicDeviceId,
                  stellarsMicCable.id,
                  config.stream.outputDeviceId
                );
                onNotify(`Mic virtual cable routed to ${stellarsMicCable.name}`);
              }}
            >Auto-route</button>
          {/if}
        </div>
      {/if}
    </div>

    <div class="route-card">
      <div class="route-card-head">
        <span class="route-dot stream-dot"></span>
        <strong>Stream virtual cable</strong>
        <span
          class="route-pill"
          class:ready={cableStatus?.streamMix.status === "ready"}
          class:conflict={cableStatus?.streamMix.status === "conflict" || cableStatus?.streamMix.status === "missing"}
        >
          {cableStatus?.streamMix.status === "ready"
            ? config.stream.enabled
              ? "Sending"
              : "Ready"
            : cableStatus?.streamMix.status === "conflict"
              ? "Conflict"
              : cableStatus?.streamMix.status === "missing"
                ? "Missing"
                : "Unassigned"}
        </span>
      </div>
      <label class="route-card-select">
        <span class="sr-only">Stream virtual cable output</span>
        <StudioSelect
          aria-label="Stream virtual cable output"
          value={config.stream.outputDeviceId ?? ""}
          onchange={(e) =>
            onChangeDevices(
              config.masterOutputDeviceId,
              config.dummySinkDeviceId,
              config.physicalMicDeviceId,
              config.virtualMicOutputDeviceId,
              e.currentTarget.value || null
            )}
        >
          <option value="">Select stream cable…</option>
          {#each renderEndpoints() as ep}
            <option value={ep.id}>{ep.name}</option>
          {/each}
        </StudioSelect>
      </label>
      <p
        class="route-hint"
        class:conflict={cableStatus?.streamMix.status === "conflict" || cableStatus?.streamMix.status === "missing"}
      >
        {cableStatus?.streamMix.hint ?? "Feeds independent Stream recording mix into OBS Studio."}
      </p>
      {#if streamNotStellars}
        <div class="route-warn-row" role="status">
          <p class="route-hint warn">
            Warning: not using the Stellars virtual audio cable. For best results, select <strong>Stellars - Stream Mix In</strong>.
          </p>
          {#if stellarsStreamCable}
            <button
              type="button"
              class="quiet-button route-fix-btn"
              onclick={() => {
                void onChangeDevices(
                  config.masterOutputDeviceId,
                  config.dummySinkDeviceId,
                  config.physicalMicDeviceId,
                  config.virtualMicOutputDeviceId,
                  stellarsStreamCable.id
                );
                onNotify(`Stream virtual cable routed to ${stellarsStreamCable.name}`);
              }}
            >Auto-route</button>
          {/if}
        </div>
      {/if}
      {#if cableStatus?.canFreeCableForStream}
        <div class="free-cable" role="group" aria-label="Free a cable for the Stream Mix">
          <p class="free-cable-text">
            Pick an output you don't listen to, like a monitor. Stellars mutes it and uses it as the silent sink, then moves
            <strong>{cableStatus.silentSink.deviceName ?? "that cable"}</strong> to the Stream Mix.
          </p>
          <div class="free-cable-row">
            <StudioSelect
              aria-label="Spare output to use as the silent sink"
              value={chosenSpare}
              disabled={freeingCable}
              onchange={(e) => (spareChoice = e.currentTarget.value)}
            >
              {#each spareOutputs as out}
                <option value={out.id}>{out.name}</option>
              {/each}
            </StudioSelect>
            <button type="button" class="quiet-button" disabled={freeingCable} onclick={useSpareOutputAsSilentSink}>
              {freeingCable ? "Switching…" : "Use as silent sink"}
            </button>
          </div>
        </div>
      {/if}
    </div>
  </div>
</div>
