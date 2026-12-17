<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import { cubicOut } from 'svelte/easing';
  import type { TransitionConfig } from 'svelte/transition';
  import type { DiscoverySource, SourceConnectionCheck } from '$shared/types/onlineMidi';
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import { animationStore } from '../../state/animationStore.svelte';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import Button from '../Common/Button.svelte';
  import OverflowText from '../Common/OverflowText.svelte';
  import Dropdown from '../Common/Dropdown.svelte';
  import GradientSweep from '../Common/GradientSweep.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import DiscoverySourceIcon from '../Common/DiscoverySourceIcon.svelte';
  import SourceConnection from './SourceConnection.svelte';
  import { tooltip } from '../../actions/tooltip';
  import { notificationCenter } from '../../ui/notificationCenter.svelte';
  import { createHealthReader } from '../../utils/sourceHealth';

  let directory = $state<DiscoverySource[]>([]);
  let connections = $state<Record<string, SourceConnectionCheck>>({});
  let healthErrors = $state<Record<string, number | null>>({});
  const readHealth = createHealthReader((id, interactive) => api.onlineMidi.health(id, interactive), (id, code) => {
    healthErrors[id] = code;
  });

  function checked(id: string, result: SourceConnectionCheck, online: boolean) {
    connections[id] = result;
    // Disconnected sources only make a health request when the user asks.
    if (online && result.hasHealth) void readHealth(id).catch(() => {});
  }

  let manifest = $state('');
  let selectedPreset = $state('');
  let busy = $state(false);
  let directoryLoaded = $state(false);
  let directoryFailed = $state(false);
  let copiedSourceId = $state<string | null>(null);
  let highlightedSourceId = $state<string | null>(null);
  let copyResetTimer: ReturnType<typeof setTimeout> | null = null;
  let highlightResetTimer: ReturnType<typeof setTimeout> | null = null;
  const installed = $derived(settingsStore.settings.midiSources);
  const canReorder = $derived(installed.length >= 2);
  let drag = $state<{ from: number; to: number; start: number; offset: number; heights: number[]; pointer: number } | null>(null);

  function reorder(from: number, to: number) {
    if (to < 0 || to >= installed.length || from === to || busy) return;
    const next = [...installed];
    next.splice(to, 0, ...next.splice(from, 1));
    void change(() => settingsStore.saveMidiSources(next));
  }

  function startDrag(event: PointerEvent & { currentTarget: HTMLButtonElement }, index: number) {
    if (event.button !== 0 || !canReorder || busy || drag) return;
    const list = event.currentTarget.closest('ul')!;
    event.currentTarget.setPointerCapture(event.pointerId);
    drag = { from: index, to: index, start: event.clientY, offset: 0, pointer: event.pointerId,
      heights: Array.from(list.children, row => row.getBoundingClientRect().height) };
  }

  function moveDrag(event: PointerEvent) {
    if (!drag || drag.pointer !== event.pointerId) return;
    const { heights, from, start } = drag;
    const top = heights.slice(0, from).reduce((sum, height) => sum + height, 0);
    const bottom = heights.slice(from + 1).reduce((sum, height) => sum + height, 0);
    drag.offset = Math.min(bottom, Math.max(-top, event.clientY - start));
    const direction = Math.sign(drag.offset);
    let remaining = Math.abs(drag.offset), to = from;
    while (direction && remaining > heights[to + direction] / 2) {
      to += direction;
      remaining -= heights[to];
    }
    drag.to = to;
  }

  function rank(index: number) {
    if (!drag) return index;
    const { from, to } = drag;
    if (index === from) return to;
    if (index > from && index <= to) return index - 1;
    if (index < from && index >= to) return index + 1;
    return index;
  }

  function endDrag(event: PointerEvent) {
    if (!drag || event.pointerId !== drag.pointer) return;
    const { from, to } = drag;
    drag = null;
    reorder(from, to);
  }
  const availablePresets = $derived(
    directory.filter((s) => !installed.some((entry) => entry.id === s.id))
  );
  const manifestUrl = (source: DiscoverySource) => new URL('/manifest.json', source.origin).href;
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

  async function loadDirectory() {
    busy = true;
    directoryFailed = false;
    try {
      directory = await api.onlineMidi.directory();
    } catch (e) {
      directoryFailed = true;
      notificationCenter.show({
        type: 'error',
        title: t('settings.midiSources'),
        message: formatError(e),
        action: {
          label: t('discover.retry'),
          onClick: () => { void loadDirectory(); },
        },
      });
    } finally {
      busy = false;
      directoryLoaded = true;
    }
  }
  onMount(() => { void loadDirectory(); });
  onDestroy(() => {
    if (copyResetTimer) {
      clearTimeout(copyResetTimer);
      copyResetTimer = null;
    }
    if (highlightResetTimer) {
      clearTimeout(highlightResetTimer);
      highlightResetTimer = null;
    }
  });

  async function openSourceUrl(url: string) {
    try {
      await api.settings.openUrl(url);
    } catch (e) {
      notificationCenter.error(t('settings.midiSources'), formatError(e));
    }
  }

  async function copySourceUrl(sourceId: string, url: string) {
    try {
      await navigator.clipboard.writeText(url);
      copiedSourceId = sourceId;
      if (copyResetTimer) clearTimeout(copyResetTimer);
      copyResetTimer = setTimeout(() => {
        copiedSourceId = null;
        copyResetTimer = null;
      }, 1800);
    } catch (e) {
      notificationCenter.error(t('settings.midiSources'), formatError(e));
    }
  }

  async function change(action: () => Promise<void>) {
    if (busy) return;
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
      const items = document.querySelectorAll<HTMLElement>('[data-source-id]');
      for (const el of items) {
        if (el.dataset.sourceId === id) {
          const scrollContainer = el.closest<HTMLElement>('.scroll-content');
          const section = el.closest<HTMLElement>('#section-midi-sources');
          const behavior: ScrollBehavior = isMotionReduced() ? 'auto' : 'smooth';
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
    const preset = source.custom ? undefined : directory.find(s => s.id === source.id);
    const existing = installed.find(entry => entry.id === source.id);
    const name = source.custom?.manifest.name ?? preset?.name ?? existing?.custom?.manifest.name ?? source.id;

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
    if (!directoryLoaded || busy || uiStore.pendingMidiSourceUrls.length === 0) return;
    const nextUrl = uiStore.shiftPendingMidiSource();
    if (!nextUrl) return;
    void change(() => installFromDeepLink(nextUrl));
  });

  const ROW_SWEEP_MASK =
    'linear-gradient(to bottom, #000 0%, #000 42%, transparent 62%, transparent 100%)';

  function isMotionReduced(): boolean {
    return (
      animationStore.isOff ||
      animationStore.durationMs <= 0 ||
      (typeof document !== 'undefined' && document.documentElement.classList.contains('no-animations')) ||
      (typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches)
    );
  }

  function revealFromLeft(node: Element): TransitionConfig {
    if (isMotionReduced()) return { duration: 0 };
    const width = node.getBoundingClientRect().width;
    return {
      duration: animationStore.durationMs,
      easing: cubicOut,
      css: (t, u) =>
        `overflow: hidden; width: ${width * t}px; opacity: ${t}; transform: translateX(${-8 * u}px);` +
        `mask-image: linear-gradient(90deg, #000 40%, transparent 65%); mask-size: 250% 100%; mask-position: ${100 * u}% 0;`,
    };
  }

  function sourceRowReveal(node: Element): TransitionConfig {
    if (isMotionReduced()) {
      return { duration: 0 };
    }
    const height = node.getBoundingClientRect().height;
    const duration = Math.round(animationStore.durationMs * 1.35);
    return {
      duration,
      easing: cubicOut,
      css: (t, u) => {
        const h = (t * height).toFixed(2);
        const y = (-u * 12).toFixed(2);
        const pos = (u * 100).toFixed(2);
        const opacity = Math.min(1, t * 1.4).toFixed(3);
        return (
          `overflow: hidden; height: ${h}px; opacity: ${opacity}; transform: translateY(${y}px);` +
          ` -webkit-mask-image: ${ROW_SWEEP_MASK}; mask-image: ${ROW_SWEEP_MASK};` +
          ` -webkit-mask-size: 100% 260%; mask-size: 100% 260%;` +
          ` -webkit-mask-repeat: no-repeat; mask-repeat: no-repeat;` +
          ` -webkit-mask-position: 0% ${pos}%; mask-position: 0% ${pos}%;`
        );
      },
    };
  }
</script>

<svelte:window onblur={() => drag = null} onkeydown={e => { if (e.key === 'Escape') drag = null; }} />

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
        {@const preset = opt.source as DiscoverySource}
        <div class="preset-option">
          <DiscoverySourceIcon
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
  {#if !installed.length && !directoryFailed}
    <p transition:sourceRowReveal>{t('settings.noInstalledMidiSources')}</p>
  {/if}
  <ul aria-label={t('settings.midiSources')}>
  {#each installed as entry, index (entry.id)}
    {@const position = rank(index)}
    {@const preset = entry.custom ? undefined : directory.find(s => s.id === entry.id)}
    {@const name = entry.custom?.manifest.name ?? preset?.name ?? entry.id}
    {@const auth = entry.custom?.manifest.auth ?? preset?.auth}
    {@const available = !!(entry.custom || preset)}
    {@const warning = connections[entry.id]?.warning}
    {@const serverError = healthErrors[entry.id] ?? connections[entry.id]?.serverError}
    {@const sourceUrl = displayUrl(entry.custom?.manifestUrl ?? preset?.origin)}
    {@const isCopied = copiedSourceId === entry.id}
    <li
      class="source-item"
      class:dragging={drag?.from === index}
      style:transform={drag ? `translateY(${drag.from === index ? drag.offset : (position - index) * drag.heights[drag.from]}px)` : undefined}
      class:highlighted={highlightedSourceId === entry.id}
      data-source-id={entry.id}
      transition:sourceRowReveal
    >
      <div class="source-row">
        {#if canReorder}
          <div class="handle-slot" transition:revealFromLeft>
            <button type="button" class="drag-handle" disabled={busy}
              aria-label={t('settings.reorderMidiSource', { name })}
              onpointerdown={e => startDrag(e, index)} onpointermove={moveDrag} onpointerup={endDrag}
              onlostpointercapture={() => drag = null}
              onkeydown={e => {
                if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
                  e.preventDefault();
                  reorder(index, index + (e.key === 'ArrowUp' ? -1 : 1));
                }
              }}>
              <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <circle cx="5" cy="9" r="1.4" /><circle cx="12" cy="9" r="1.4" /><circle cx="19" cy="9" r="1.4" />
                <circle cx="5" cy="15" r="1.4" /><circle cx="12" cy="15" r="1.4" /><circle cx="19" cy="15" r="1.4" />
              </svg>
              <span>{String(position + 1).padStart(2, '0')}</span>
            </button>
          </div>
        {/if}
        <DiscoverySourceIcon
          sourceId={entry.id}
          icon={entry.custom?.manifest.icon ?? preset?.icon}
          size={56}
          radius={10}
          fallback="GlobeSearch"
          framed
        />
        <div class="identity">
          <strong>{name}</strong>
          {#if sourceUrl}
            <div class="source-link-row">
              <button
                type="button"
                class="source-link"
                onclick={() => void openSourceUrl(sourceUrl)}
                use:tooltip={t('settings.openSourceUrl')}
              >
                <OverflowText text={sourceUrl} hoverBehavior="bounce" hoverTarget=".source-link" showTooltip={false} />
              </button>
              <Button variant="ghost" size="icon" class="copy-link-btn" colorMode={isCopied ? 'accent' : 'default'}
                icon={isCopied ? 'Checkmark' : 'Copy'} iconSize={13}
                title={t(isCopied ? 'settings.copiedSourceUrl' : 'settings.copySourceUrl')}
                onclick={() => void copySourceUrl(entry.id, sourceUrl)} />
            </div>
          {:else}
            <small>{t('settings.unavailableMidiSource')}</small>
          {/if}
          {#if preset || entry.custom}
            <div class="source-tags">
              <small class="trust" use:tooltip={t(preset ? 'settings.officialSource' : 'discover.customSource')}>
                <FluentIcon name={preset ? 'ShieldTask16' : 'AddSquare24'} size={13} />
                <span class="tag-label">{t(preset ? 'settings.sourceOfficial' : 'settings.sourceCustom')}</span>
              </small>
              {#if warning}
                <small class="trust compatibility" use:tooltip={t('settings.' + warning + 'Hint')}>
                  <FluentIcon name="Warning" size={13} />
                  <span class="tag-label">{t('settings.' + warning)}</span>
                </small>
              {/if}
              {#if serverError}
                <small class="trust server-error" role="status" transition:revealFromLeft
                  use:tooltip={t('sourceHealth.serverError', { name, code: serverError })}>
                  <FluentIcon name="ErrorCircle" size={13} />
                  <span class="tag-label">HTTP {serverError}</span>
                </small>
              {/if}
            </div>
          {/if}
        </div>
        <div class="source-actions">
          <Button variant="ghost" size="icon" icon="HeartPulse" iconSize={16} disabled={!available}
            title={t('sourceHealth.check', { name })}
            onclick={() => uiStore.openDialog('sourceHealth', {
              id: entry.id, name, origin: sourceUrl && new URL(sourceUrl).origin,
              load: (interactive = false) => readHealth(entry.id, interactive)
            })} />
          <SourceConnection {name} sourceId={entry.id} url={entry.custom?.manifestUrl ?? (preset ? manifestUrl(preset) : '')}
            enabled={entry.enabled && available} disabled={busy || !available}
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
        </div>
      </div>
    </li>
  {/each}
  </ul>
</div>

<style>
  form { display: flex; align-items: center; gap: 0; }
  .add-source-slot { display: inline-flex; flex-shrink: 0; margin-left: 8px; }
  .sources-body { display: flex; flex-direction: column; }
  ul { display: flex; flex-direction: column; gap: 0; padding: 0; margin: 0 -10px; list-style: none; }
  .source-item { list-style: none; position: relative; transition: transform var(--transition-normal); }
  .source-item.dragging { z-index: 3; transition: none; }
  .dragging .source-row { background: var(--bg-tertiary); box-shadow: inset 0 0 0 1px var(--accent-color), var(--card-shadow); }
  .handle-slot { flex: none; }
  .drag-handle {
    width: max-content; margin-inline-end: 12px;
    display: flex; align-items: center; gap: 8px; color: var(--text-secondary); background: transparent;
    border: 0; padding: 8px 0; touch-action: none; font: inherit; border-radius: 4px;
  }
  .drag-handle:enabled { cursor: grab; }
  .drag-handle > * { pointer-events: none; }
  .drag-handle span { font-size: 16px; font-weight: 700; font-variant-numeric: tabular-nums; opacity: .55; }
  .drag-handle:disabled { cursor: default; }
  .drag-handle:enabled:hover { color: var(--text-primary); }
  .drag-handle:focus-visible { outline: 2px solid var(--accent-color); }
  .dragging .drag-handle:enabled { cursor: grabbing; }
  .source-item::before {
    content: '';
    display: block;
    height: 1px;
    margin: 0 10px;
    background: var(--border-subtle);
    transition: opacity var(--transition-normal);
  }
  .source-item.highlighted::before,
  .source-item.highlighted + .source-item::before {
    opacity: 0;
  }
  .source-tags { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; margin-top: 4px; color: var(--text-secondary); }
  small.compatibility { color: var(--warning-color, #e6a23b); }
  small.server-error {
    color: color-mix(in srgb, var(--danger-color) 78%, var(--text-primary));
    white-space: nowrap;
    flex: none;
  }
  .server-error > * { flex-shrink: 0; }
  .trust { display: inline-flex; width: fit-content; align-items: center; gap: 4px; line-height: 1; }
  .tag-label { line-height: 1; }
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
  .source-row {
    display: flex;
    align-items: center;
    padding: 10px;
    border-radius: var(--radius-md, 8px);
    transition: background var(--transition-normal);
  }
  .source-item.highlighted .source-row {
    background: color-mix(in srgb, var(--accent, var(--accent-color)) 14%, transparent);
  }
  .source-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }
  .identity { flex: 1; min-width: 0; margin-inline: 12px; overflow-wrap: anywhere; }
  .source-link-row {
    display: flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    min-height: 20px;
  }
  .source-link {
    background: transparent;
    border: none;
    padding: 0;
    margin: 0;
    font: inherit;
    font-size: 12px;
    line-height: 18px;
    color: var(--text-secondary);
    text-align: left;
    min-width: 0;
    white-space: nowrap;
    cursor: pointer;
    border-radius: 4px;
    transition: color var(--transition-fast);
  }
  .source-link:hover,
  .source-link:focus-visible {
    color: var(--text-primary);
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .source-link:focus-visible {
    outline: none;
    box-shadow: 0 0 0 2px var(--accent-glow, rgba(29, 185, 84, 0.35));
  }
  .source-link-row :global(.copy-link-btn) {
    width: 20px;
    height: 20px;
    flex: none;
  }
  strong, small { display: block; }
  strong { font-size: 13px; font-weight: 600; line-height: 20px; }
  small, p { font-size: 12px; color: var(--text-secondary); margin: 0; overflow-wrap: anywhere; }
  @media (prefers-reduced-motion: reduce) {
    .source-item,
    input,
    .source-item::before,
    .source-row,
    .source-link { transition: none; }
  }
  :global(.no-animations) input,
  :global(.no-animations) .source-item,
  :global(.no-animations) .source-item::before,
  :global(.no-animations) .source-row,
  :global(.no-animations) .source-link { transition: none; }
</style>
