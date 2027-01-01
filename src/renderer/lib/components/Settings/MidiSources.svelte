<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import OrderedSources from '../Common/Sources/OrderedSources.svelte';
  import { isMotionReduced, sourceRowReveal } from '../Common/Sources/sourceTransitions';
  import type { DiscoverySource, SourceConnectionCheck } from '$shared/types/onlineMidi';
  import { MIDI_SOURCE_PRESETS, midiSourceDetails } from '$shared/defaults/midiSources';
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import Button from '../Common/Button.svelte';
  import SourceLink from '../Common/Sources/SourceLink.svelte';
  import WrappingText from '../Text/WrappingText.svelte';
  import Dropdown from '../Common/Dropdown.svelte';
  import GradientSweep from '../Common/GradientSweep.svelte';
  import SourceIcon from '../Common/Sources/SourceIcon.svelte';
  import SourceRow from '../Common/Sources/SourceRow.svelte';
  import SourceTag from '../Common/Sources/SourceTag.svelte';
  import SourceConnection from './SourceConnection.svelte';
  import { notificationCenter } from '../../ui/notificationCenter.svelte';
  import { connectionChecks, healthErrors, localFallbacks, pendingVerification, readHealth } from '../../state/sourceHealthStore';

  function checked(id: string, result: SourceConnectionCheck, online: boolean) {
    connectionChecks.set(id, result);
    // Disconnected sources only make a health request when the user asks.
    if (online && result.hasHealth) void readHealth(id).catch(() => {});
  }

  let manifest = $state('');
  let selectedPreset = $state('');
  let busy = $state(false);
  let highlightedSourceId = $state<string | null>(null);
  let highlightResetTimer: ReturnType<typeof setTimeout> | null = null;
  let dragging = $state(false);
  const installed = $derived(settingsStore.settings.midiSources);
  const availablePresets = $derived(
    MIDI_SOURCE_PRESETS.filter((s) => !installed.some((entry) => entry.id === s.id))
  );
  function displayUrl(url?: string) {
    if (!url) return;
    try {
      const site = new URL(url);
      if (site.protocol === 'https:' && !site.username && !site.password) return url.replace(/\/manifest\.json$/i, '');
    } catch { /* An unavailable installation can still be removed. */ }
  }

  function formatError(e: unknown): string {
    return e instanceof Error ? e.message : String(e);
  }

  $effect(() => {
    const sources = settingsStore.settings.midiSources;
    for (const id of connectionChecks.keys()) {
      if (!sources.some(source => source.id === id)) connectionChecks.delete(id);
    }
  });

  onDestroy(() => {
    if (highlightResetTimer) {
      clearTimeout(highlightResetTimer);
      highlightResetTimer = null;
    }
  });

  async function change(action: () => Promise<void>, reordering = false) {
    if (busy || (dragging && !reordering)) return;
    busy = true;
    try {
      await action();
    } catch (e) {
      notificationCenter.error(t('settings.midiSources'), formatError(e));
    } finally {
      busy = false;
    }
  }

  async function install() {
    const url = manifest.trim();
    if (!url) return;
    const source = await api.onlineMidi.resolveSource(url);
    if (installed.some(entry => entry.id === source.id)) throw new Error(t('settings.duplicateMidiSource'));
    await settingsStore.saveMidiSources([...installed, source]);
    manifest = '';
  }

  async function installPreset(preset: DiscoverySource) {
    if (installed.some((entry) => entry.id === preset.id)) {
      throw new Error(t('settings.duplicateMidiSource'));
    }
    await settingsStore.saveMidiSources([...installed, { id: preset.id, enabled: true }]);
  }

  function highlightSource(id: string) {
    highlightedSourceId = id;
    if (highlightResetTimer) clearTimeout(highlightResetTimer);
    highlightResetTimer = setTimeout(() => {
      highlightedSourceId = null;
      highlightResetTimer = null;
    }, 2600);
    void tick().then(() => {
      if (typeof document === 'undefined') return;
      const items = document.querySelectorAll<HTMLElement>('#section-midi-sources [data-source-id]');
      for (const el of items) {
        if (el.dataset.sourceId === id) {
          const scrollContainer = el.closest<HTMLElement>('.scroll-content');
          const section = el.closest<HTMLElement>('#section-midi-sources');
          const behavior: ScrollBehavior = settingsStore.settings.smoothScrolling && !isMotionReduced() ? 'smooth' : 'instant';
          if (scrollContainer && section) {
            const containerRect = scrollContainer.getBoundingClientRect();
            const sectionRect = section.getBoundingClientRect();
            const elRect = el.getBoundingClientRect();
            const elBottomWhenSectionAtTop = (elRect.bottom - sectionRect.top) + 16;
            const toastSafeHeight = Math.max(120, scrollContainer.clientHeight - 96);
            const anchorRect = elBottomWhenSectionAtTop <= toastSafeHeight ? sectionRect : elRect;
            const targetTop = Math.max(0, scrollContainer.scrollTop + (anchorRect.top - containerRect.top) - 16);
            scrollContainer.scrollTo({ top: targetTop, behavior });
          } else {
            el.scrollIntoView({ block: 'start', behavior });
          }
          break;
        }
      }
    });
  }

  async function installFromDeepLink(url: string) {
    manifest = url;
    const source = await api.onlineMidi.resolveSource(url);
    const existing = installed.find(entry => entry.id === source.id);
    const { name } = midiSourceDetails(source.custom ? source : existing ?? source);

    if (!existing) {
      await settingsStore.saveMidiSources([...installed, source]);
      manifest = '';
      highlightSource(source.id);
      notificationCenter.success(t('settings.midiSources'), t('settings.midiSourceAdded', { name }));
      return;
    }

    if (!existing.enabled) {
      await settingsStore.saveMidiSources(
        installed.map(s => s.id === existing.id ? { ...s, enabled: true } : s),
      );
      manifest = '';
      highlightSource(existing.id);
      notificationCenter.success(t('settings.midiSources'), t('settings.midiSourceEnabled', { name }));
      return;
    }

    manifest = '';
    highlightSource(existing.id);
    notificationCenter.info(t('settings.midiSources'), t('settings.midiSourceAlreadyInstalled', { name }));
  }

  $effect(() => {
    const link = uiStore.pendingDeepLink;
    if (busy || dragging || uiStore.activeDialog || link?.kind !== 'addSource') return;
    void uiStore.handleDeepLink(link, () => change(() => installFromDeepLink(link.url)));
  });

</script>

<form novalidate onsubmit={event => { event.preventDefault(); if (manifest.trim()) void change(install); }}>
  <input type="url" bind:value={manifest} aria-label={t('settings.sourceManifest')}
    placeholder={t('settings.sourceManifest')} disabled={busy} required />
  <GradientSweep
    visible={availablePresets.length > 0}
    direction="horizontal"
    anchor="right"
    collapseMargin="left"
    marginAmount="8px"
    overflowVisibleOnComplete={true}
    reducedMotion={isMotionReduced()}
  >
    <Dropdown
      class="preset-dropdown"
      variant="standard"
      width="auto"
      align="right"
      scaleAnchor="corner"
      portalMenu={true}
      disabled={busy || availablePresets.length === 0}
      bind:value={selectedPreset}
      placeholder={t('settings.defaultSources')}
      ariaLabel={t('settings.defaultSources')}
      title={t('settings.defaultSources')}
      options={availablePresets.map((source) => ({
        value: source.id,
        label: source.name,
        description: source.origin,
        source,
      }))}
      onchange={(presetId) => {
        const preset = availablePresets.find((s) => s.id === presetId);
        selectedPreset = '';
        if (preset) void change(() => installPreset(preset));
      }}
    >
      {#snippet itemSnippet(opt)}
        {const preset = $derived(opt.source as DiscoverySource)}
        <div class="preset-option">
          <SourceIcon
            sourceId={preset.id}
            icon={preset.icon}
            size={30}
            radius={7}
            fallback="GlobeSearch"
            framed
          />
          <div class="preset-option-text">
            <span class="preset-option-name">{preset.name}</span>
            <span class="preset-option-origin">{preset.origin}</span>
          </div>
        </div>
      {/snippet}
    </Dropdown>
  </GradientSweep>
  <span class="add-source-slot">
    <Button variant="ghost" size="icon" icon="Add" disabled={busy || !manifest.trim()}
      title={t('settings.addMidiSource')} ariaLabel={t('settings.addMidiSource')}
      onclick={() => change(install)} />
  </span>
</form>
<div class="sources-body">
  {#if !installed.length}
    <p transition:sourceRowReveal><WrappingText text={t('settings.noInstalledMidiSources')} /></p>
  {/if}
  <OrderedSources items={installed} label={t('settings.midiSources')} keyOf={entry => entry.id}
    handleLabel={entry => t('settings.reorderMidiSource', { name: midiSourceDetails(entry).name })}
    {busy} highlighted={highlightedSourceId} bind:dragging
    onreorder={next => change(() => settingsStore.saveMidiSources(next), true)}>
    {#snippet children(entry)}
      {const { name, icon, auth, available, official, manifestUrl } = $derived(midiSourceDetails(entry))}
      {const connection = $derived(connectionChecks.get(entry.id))}
      {const warning = $derived(connection?.warning)}
      {const serverError = $derived(healthErrors.get(entry.id) ?? connection?.serverError)}
      {const sourceUrl = $derived(displayUrl(manifestUrl))}
      {const healthTitle = $derived(t('sourceHealth.check', { name }))}
      {const openHealth = () => uiStore.openDialog('sourceHealth', {
        id: entry.id, name, origin: sourceUrl && new URL(sourceUrl).origin,
        load: (interactive = false) => readHealth(entry.id, interactive)
      })}
      <SourceRow sourceId={entry.id} {name} {icon} {official} {available} fallback="GlobeSearch">
        {#snippet details()}
          {#if sourceUrl}
            <SourceLink url={sourceUrl} section={t('settings.midiSources')} />
          {:else}
            <small><WrappingText text={t('settings.unavailableMidiSource')} /></small>
          {/if}
        {/snippet}
        {#snippet tags()}
          {#if official && entry.enabled && localFallbacks.has(entry.id)}
            <SourceTag icon="DesktopSignal20" label={t('settings.sourceLocal')} title={t('sourceHealth.localFallback')} />
          {/if}
          {#if entry.enabled && pendingVerification.has(entry.id)}
            <SourceTag tone="verification" label={t('sourceHealth.verificationRequired')} title={healthTitle}
              actionLabel="{t('sourceHealth.verificationRequired')} · {healthTitle}" onopen={openHealth}>
              <img src="./icons/Cloudflare.svg" alt="" width="20" height="10" />
            </SourceTag>
          {/if}
          {#if warning}
            <SourceTag icon="Warning" tone="warning" label={t('settings.' + warning)} title={t('settings.' + warning + 'Hint')} />
          {/if}
          {#if serverError}
            <SourceTag icon="ErrorCircle" tone="error" status label="HTTP {serverError}"
              title={t('sourceHealth.serverError', { name, code: serverError })}
              actionLabel="HTTP {serverError} · {healthTitle}" onopen={openHealth} />
          {/if}
        {/snippet}
        {#snippet actions()}
          <Button variant="ghost" size="icon" icon="HeartPulse" iconSize={16} disabled={!available}
            title={healthTitle} onclick={openHealth} />
          <SourceConnection {name} sourceId={entry.id} url={manifestUrl}
            enabled={entry.enabled && available} disabled={busy || !available} hasCheck={!!connection}
            oncheck={(result, online) => checked(entry.id, result, online)}
            ontoggle={() => change(() => settingsStore.saveMidiSources(installed.map(s =>
              s.id === entry.id ? { ...s, enabled: !entry.enabled } : s)))} />
          {#if auth && sourceUrl}
            <Button variant="ghost" size="icon" icon="PersonCircle12" disabled={busy || !entry.enabled}
              title={t('sourceAccount.manage', { name })}
              onclick={() => uiStore.openDialog('sourceAccount', { id: entry.id, name, origin: new URL(sourceUrl).origin, auth, needsUpdate: warning === 'outdatedApp' })} />
          {/if}
          <Button variant="ghost" size="icon" colorMode="danger" icon="Delete" disabled={busy} title={t('settings.removeMidiSource', { name })}
            onclick={() => change(() => settingsStore.saveMidiSources(installed.filter(s => s.id !== entry.id)))} />
        {/snippet}
      </SourceRow>
    {/snippet}
  </OrderedSources>
</div>

<style>
  form { display: flex; align-items: center; gap: 0; }
  .add-source-slot { display: inline-flex; flex-shrink: 0; margin-left: 8px; }
  .sources-body { display: flex; flex-direction: column; }
  input {
    flex: 1;
    min-width: 0;
    height: 36px;
    box-sizing: border-box;
    padding: 0 10px;
    font: inherit;
    font-size: 13px;
    color: var(--text-primary);
    background: var(--control-fill);
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    transition: background var(--transition-fast), border-color var(--transition-fast), box-shadow var(--transition-fast);
    outline: none;
  }
  input:hover:not(:disabled) { background: var(--control-fill-hover); }
  input:focus-visible,
  input:focus {
    border-color: var(--accent, var(--accent-color));
    box-shadow: 0 0 0 2px var(--accent-glow, rgba(29, 185, 84, 0.35)), 0 0 8px var(--accent-glow, rgba(29, 185, 84, 0.2));
    outline: none;
  }
  form :global(.preset-dropdown) { flex-shrink: 0; }
  form :global(.preset-dropdown .dropdown-trigger) {
    height: 36px;
    border-radius: var(--radius-md);
  }
  .preset-option {
    display: flex;
    align-items: center;
    justify-content: flex-start;
    gap: 10px;
    min-width: 0;
    width: 100%;
  }
  .preset-option-text {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    text-align: left;
    min-width: 0;
  }
  .preset-option-name {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-primary);
    line-height: 1.25;
  }
  .preset-option-origin {
    font-size: 11px;
    color: var(--text-secondary);
    line-height: 1.25;
    margin-top: 2px;
  }
  small, p { font-size: 12px; color: var(--text-secondary); margin: 0; overflow-wrap: anywhere; }
  @media (prefers-reduced-motion: reduce) {
    input { transition: none; }
  }
  :global(.no-animations) input { transition: none; }
</style>
