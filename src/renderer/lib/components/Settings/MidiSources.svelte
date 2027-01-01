<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import { cubicOut } from 'svelte/easing';
  import type { TransitionConfig } from 'svelte/transition';
  import type { DiscoverySource, MidiSourceInstallation, SourceConnectionCheck } from '$shared/types/onlineMidi';
  import { MIDI_SOURCE_PRESETS, midiSourceDetails } from '$shared/defaults/midiSources';
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import { animationStore } from '../../state/animationStore.svelte';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import Button from '../Common/Button.svelte';
  import OverflowText from '../Text/OverflowText.svelte';
  import WrappingText from '../Text/WrappingText.svelte';
  import Dropdown from '../Common/Dropdown.svelte';
  import GradientSweep from '../Common/GradientSweep.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import DiscoverySourceIcon from '../Discovery/DiscoverySourceIcon.svelte';
  import SourceConnection from './SourceConnection.svelte';
  import { tooltip } from '../../actions/tooltip';
  import { portal } from '../../actions/portal';
  import { sourceDisplayIndex, sourceDropIndex, sourceDropSlots } from '../../utils/midiSourceReorder';
  import { notificationCenter } from '../../ui/notificationCenter.svelte';
  import { connectionChecks, healthErrors, localFallbacks, pendingVerification, readHealth } from '../../state/sourceHealthStore';

  const nameWidths = $state<Record<string, number>>({});
  const tagWidths = $state<Record<string, number>>({});

  function checked(id: string, result: SourceConnectionCheck, online: boolean) {
    connectionChecks.set(id, result);
    // Disconnected sources only make a health request when the user asks.
    if (online && result.hasHealth) void readHealth(id).catch(() => {});
  }

  let manifest = $state('');
  let selectedPreset = $state('');
  let busy = $state(false);
  let copiedSourceId = $state<string | null>(null);
  let highlightedSourceId = $state<string | null>(null);
  let copyResetTimer: ReturnType<typeof setTimeout> | null = null;
  let highlightResetTimer: ReturnType<typeof setTimeout> | null = null;
  let pending: { pointer: number; from: number; x: number; y: number } | null = null;
  let drag = $state<{
    order: MidiSourceInstallation[]; from: number; to: number; slots: number[]; height: number;
    row: HTMLElement; width: number; compactWidth?: number; x: number; y: number; grabX: number; grabY: number;
    scroller: HTMLElement | null; dropping: boolean; motion: number;
  } | null>(null);
  let list: HTMLUListElement;
  let scrollFrame = 0;
  // Keep the layout used to calculate the gap until both the drop and save finish.
  const installed = $derived(drag?.order ?? settingsStore.settings.midiSources);
  const canReorder = $derived(installed.length >= 2);

  function reorder(from: number, to: number) {
    if (to < 0 || to >= installed.length || from === to) return;
    const next = [...installed];
    next.splice(to, 0, ...next.splice(from, 1));
    return change(() => settingsStore.saveMidiSources(next));
  }

  function startDrag(event: PointerEvent & { currentTarget: HTMLButtonElement }, index: number) {
    if (event.button !== 0 || !canReorder || busy || pending || drag) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    pending = { pointer: event.pointerId, from: index, x: event.clientX, y: event.clientY };
  }

  function moveDrag(event: PointerEvent) {
    if (!pending || pending.pointer !== event.pointerId) return;
    if (!drag) {
      const { from, x, y } = pending;
      if (Math.hypot(event.clientX - x, event.clientY - y) < 5) return;
      if (busy || list.children.length !== installed.length) return;
      const row = list.children[from].querySelector<HTMLElement>('.source-row')!;
      const rect = row.getBoundingClientRect();
      const heights = Array.from(list.children, item => item.getBoundingClientRect().height);
      drag = {
        order: installed, from, to: from, slots: sourceDropSlots(heights, from), height: heights[from],
        row, width: rect.width, x: rect.left, y: rect.top, grabX: x - rect.left, grabY: y - rect.top,
        scroller: list.closest<HTMLElement>('.scroll-content'), dropping: false,
        motion: isMotionReduced() ? 0 : animationStore.durationMs,
      };
    }
    drag.x = event.clientX - drag.grabX;
    drag.y = event.clientY - drag.grabY;
    updateGap();
  }

  function updateGap() {
    cancelAnimationFrame(scrollFrame);
    if (!drag || drag.dropping) return;
    const bounds = list.getBoundingClientRect();
    drag.to = sourceDropIndex(drag.slots, drag.to, drag.y - bounds.top - drag.row.offsetTop);
    const { scroller } = drag;
    if (!scroller) return;
    const view = scroller.getBoundingClientRect();
    const y = drag.y + drag.grabY;
    const speed = y < view.top + 40 && bounds.top < view.top ? -Math.min(16, view.top + 40 - y)
      : y > view.bottom - 40 && bounds.bottom > view.bottom ? Math.min(16, y - view.bottom + 40) : 0;
    if (speed) {
      const before = scroller.scrollTop;
      scroller.scrollTop += speed;
      if (scroller.scrollTop !== before) scrollFrame = requestAnimationFrame(updateGap);
    }
  }

  async function finishDrag(cancel = false, event?: PointerEvent) {
    if (event && pending?.pointer !== event.pointerId) return;
    pending = null;
    cancelAnimationFrame(scrollFrame);
    if (!drag || drag.dropping) return;
    const current = drag;
    if (cancel) current.to = current.from;
    current.dropping = true;
    const bounds = list.getBoundingClientRect();
    current.x = bounds.left;
    current.y = bounds.top + current.slots[current.to] + current.row.offsetTop;
    await Promise.all([
      reorder(current.from, current.to),
      new Promise<void>(resolve => setTimeout(resolve, current.motion)),
    ]);
    drag = null;
  }

  // Measure the visible content, including the longest line of wrapped badges.
  // The name and unavailable message stretch across the grid, so measure their text.
  function previewWidth(row: HTMLElement, labels: NodeListOf<Element>) {
    const rect = row.getBoundingClientRect();
    const range = document.createRange();
    let right = rect.left;
    for (const label of labels) {
      range.selectNodeContents(label);
      right = Math.max(right, range.getBoundingClientRect().right);
    }
    for (const item of row.querySelectorAll('.source-link, .source-tags > *')) {
      right = Math.max(right, item.getBoundingClientRect().right);
    }
    return Math.min(rect.width, Math.ceil(right - rect.left + parseFloat(getComputedStyle(row).paddingRight)));
  }

  // Keep the snapshot at its original width so shrinking the frame never reflows the content.
  function sourcePreview(node: HTMLElement) {
    const current = drag;
    if (!current) return;
    const copy = current.row.cloneNode(true) as HTMLElement;
    // Measure natural text even if we cloned the row in the middle of a wrap.
    const labels = copy.querySelectorAll('.identity > strong, .identity > small');
    for (const label of labels) label.replaceChildren(label.textContent ?? '');
    const rank = copy.querySelector<HTMLElement>('.rank')!;
    $effect(() => {
      rank.textContent = String(current.to + 1).padStart(2, '0');
    });
    node.appendChild(copy);
    current.compactWidth = previewWidth(copy, labels);
    document.body.classList.add('source-dragging');
    return () => {
      copy.remove();
      document.body.classList.remove('source-dragging');
    };
  }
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
    cancelAnimationFrame(scrollFrame);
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
    if (busy || (drag && !drag.dropping)) return;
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
    if (busy || drag || uiStore.activeDialog || link?.kind !== 'addSource') return;
    void uiStore.handleDeepLink(link, () => change(() => installFromDeepLink(link.url)));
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

<svelte:window onblur={() => finishDrag(true)} onkeydown={e => { if (e.key === 'Escape') void finishDrag(true); }} />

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
  {#if !installed.length}
    <p transition:sourceRowReveal><WrappingText text={t('settings.noInstalledMidiSources')} /></p>
  {/if}
  <ul bind:this={list} aria-label={t('settings.midiSources')} class={{ 'is-dragging': !!drag }}
    style:--source-motion={drag ? `${drag.motion}ms` : undefined}>
  {#each installed as entry, index (entry.id)}
    {const position = $derived(drag ? sourceDisplayIndex(index, drag.from, drag.to) : index)}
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
    {const isCopied = $derived(copiedSourceId === entry.id)}
    <li
      class={['source-item', {
        dragging: drag?.from === index,
        highlighted: highlightedSourceId === entry.id
      }]}
      style:transform={drag && drag.from !== index ? `translateY(${(position - index) * drag.height}px)` : undefined}
      data-source-id={entry.id}
      transition:sourceRowReveal
    >
      <div class="source-row">
        {#if canReorder}
          <div class="handle-slot" transition:revealFromLeft>
            <button type="button" class="drag-handle" disabled={busy}
              aria-label={t('settings.reorderMidiSource', { name })}
              onpointerdown={e => startDrag(e, index)} onpointermove={moveDrag}
              onpointerup={e => finishDrag(false, e)}
              onpointercancel={e => finishDrag(true, e)}
              onlostpointercapture={e => finishDrag(true, e)}
              onkeydown={e => {
                if (!pending && !drag && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
                  e.preventDefault();
                  void reorder(index, index + (e.key === 'ArrowUp' ? -1 : 1));
                }
              }}>
              <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <circle cx="5" cy="9" r="1.4" /><circle cx="12" cy="9" r="1.4" /><circle cx="19" cy="9" r="1.4" />
                <circle cx="5" cy="15" r="1.4" /><circle cx="12" cy="15" r="1.4" /><circle cx="19" cy="15" r="1.4" />
              </svg>
            </button>
            <span class="rank">{String(position + 1).padStart(2, '0')}</span>
          </div>
        {/if}
        <DiscoverySourceIcon
          sourceId={entry.id}
          {icon}
          size={56}
          radius={10}
          fallback="GlobeSearch"
          framed
        />
        <div class="identity">
          <strong bind:clientWidth={nameWidths[entry.id]}><WrappingText text={name} /></strong>
          {#if sourceUrl}
            <div class="source-link-row">
              <button
                type="button"
                class="source-link"
                onclick={() => void openSourceUrl(sourceUrl)}
                {@attach tooltip(() => t('settings.openSourceUrl'))}
              >
                <OverflowText text={sourceUrl} hoverBehavior="bounce" hoverTarget=".source-link" showTooltip={false} />
              </button>
              <Button variant="ghost" size="icon" class="copy-link-btn" colorMode={isCopied ? 'accent' : 'default'}
                icon={isCopied ? 'Checkmark' : 'Copy'} iconSize={13}
                title={t(isCopied ? 'settings.copiedSourceUrl' : 'settings.copySourceUrl')}
                onclick={() => void copySourceUrl(entry.id, sourceUrl)} />
            </div>
          {:else}
            <small><WrappingText text={t('settings.unavailableMidiSource')} /></small>
          {/if}
          {#if available}
            <div class="source-tags" bind:clientWidth={tagWidths[entry.id]}>
              <small class="trust" {@attach tooltip(() => t(official ? 'settings.officialSource' : 'discover.customSource'))}>
                <FluentIcon name={official ? 'ShieldTask16' : 'AddSquare24'} size={13} />
                <span class="tag-label">{t(official ? 'settings.sourceOfficial' : 'settings.sourceCustom')}</span>
              </small>
              {#if official && entry.enabled && localFallbacks.has(entry.id)}
                <small class="trust local" transition:revealFromLeft {@attach tooltip(() => t('sourceHealth.localFallback'))}>
                  <FluentIcon name="DesktopSignal20" size={13} />
                  <span class="tag-label">{t('settings.sourceLocal')}</span>
                </small>
              {/if}
              {#if entry.enabled && pendingVerification.has(entry.id)}
                <button type="button" class="trust verification" transition:revealFromLeft
                  aria-haspopup="dialog" aria-label="{t('sourceHealth.verificationRequired')} · {healthTitle}"
                  {@attach tooltip(() => healthTitle)} onclick={openHealth}>
                  <img src="./icons/Cloudflare.svg" alt="" width="20" height="10" />
                  <span class="tag-label">{t('sourceHealth.verificationRequired')}</span>
                </button>
              {/if}
              {#if warning}
                <small class="trust compatibility" {@attach tooltip(() => t('settings.' + warning + 'Hint'))}>
                  <FluentIcon name="Warning" size={13} />
                  <span class="tag-label">{t('settings.' + warning)}</span>
                </small>
              {/if}
              {#if serverError}
                <button type="button" class="trust server-error" transition:revealFromLeft
                  aria-haspopup="dialog" aria-label="HTTP {serverError} · {healthTitle}"
                  {@attach tooltip(() => t('sourceHealth.serverError', { name, code: serverError }))} onclick={openHealth}>
                  <FluentIcon name="ErrorCircle" size={13} />
                  <span class="tag-label" role="status">HTTP {serverError}</span>
                </button>
              {/if}
            </div>
          {/if}
          <div class={['source-actions', {
            raised: available && tagWidths[entry.id] >= nameWidths[entry.id]
          }]}>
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
          </div>
        </div>
      </div>
    </li>
  {/each}
  </ul>
  {#if drag}
    <div {@attach portal} {@attach sourcePreview} class={['source-preview', {
      dropping: drag.dropping,
      compact: drag.compactWidth !== undefined && !drag.dropping
    }]}
      inert aria-hidden="true" style:--source-motion={`${drag.motion}ms`}
      style:--row-width={`${drag.width}px`} style:--compact-width={`${drag.compactWidth ?? drag.width}px`}
      style:transform={`translate3d(${drag.x}px, ${drag.y}px, 0)`}></div>
  {/if}
</div>

<style>
  form { display: flex; align-items: center; gap: 0; }
  .add-source-slot { display: inline-flex; flex-shrink: 0; margin-left: 8px; }
  .sources-body { display: flex; flex-direction: column; }
  ul { display: flex; flex-direction: column; gap: 0; padding: 0; margin: 0 -10px; list-style: none; }
  .source-item { list-style: none; position: relative; }
  .is-dragging .source-item {
    pointer-events: none;
    transition: transform var(--source-motion) cubic-bezier(.16, 1, .3, 1);
  }
  .source-item.dragging { visibility: hidden; }
  :global(body.source-dragging), :global(body.source-dragging *) {
    cursor: grabbing !important;
    user-select: none !important;
  }
  .source-preview {
    --preview-motion: var(--source-motion) cubic-bezier(.22, 1, .36, 1);
    position: fixed;
    inset: 0 auto auto 0;
    width: var(--row-width);
    overflow: hidden;
    z-index: 9999;
    pointer-events: none;
    border-radius: var(--radius-md);
    background: var(--surface-color);
    box-shadow: 0 12px 32px rgba(0, 0, 0, .6);
    transition: width var(--preview-motion);
  }
  .source-preview::after {
    content: '';
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 0 1px var(--accent-color);
  }
  .source-preview.compact { width: var(--compact-width); }
  .source-preview.dropping { transition-property: width, transform; }
  .source-preview :global(.source-row) { width: var(--row-width); }
  .source-preview :global(strong) { color: var(--accent-color); }
  .source-preview :global(.source-actions),
  .source-preview :global(.copy-link-btn > svg) {
    /* Keep the fade inside the moving edge of the card, including on wide action groups. */
    mask-image: linear-gradient(90deg, #000 calc(50% - 10px), transparent 50%);
    mask-size: calc(200% + 20px) 100%;
    mask-position: 0 0;
    transition: mask-position var(--preview-motion), transform var(--preview-motion), opacity var(--preview-motion);
  }
  .source-preview.compact :global(.source-actions),
  .source-preview.compact :global(.copy-link-btn > svg) {
    mask-position: 100% 0;
    transform: translateX(-6px);
    opacity: 0;
  }
  .source-preview.compact :global(.source-actions) {
    /* Slide through the empty space without crossing the source text. */
    transform: translateX(min(-6px, calc(var(--compact-width) - var(--row-width) + 100%)));
  }
  .handle-slot { flex: none; display: flex; align-items: center; gap: 8px; margin-inline-end: 12px; }
  .drag-handle {
    flex: none; display: grid; place-items: center; color: var(--text-secondary); background: transparent;
    border: 0; padding: 6px 0; touch-action: none; border-radius: 4px;
    transition: color var(--anim-duration) cubic-bezier(.22, 1, .36, 1);
  }
  .drag-handle:enabled { cursor: grab; }
  .drag-handle svg { display: block; pointer-events: none; }
  .rank {
    flex: none; min-width: 24px; line-height: 20px; font-size: 16px; font-weight: 700;
    font-variant-numeric: tabular-nums; color: var(--text-primary); opacity: .3;
  }
  .drag-handle:disabled { cursor: default; opacity: 1; }
  .drag-handle:enabled:hover { color: var(--text-primary); }
  .drag-handle:focus-visible { outline: 2px solid var(--accent-color); outline-offset: 2px; }
  .drag-handle:active { cursor: grabbing; }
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
  .source-tags {
    grid-column: 1 / -1;
    grid-row: 3;
    width: fit-content;
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
    margin-top: 4px;
    color: var(--text-secondary);
  }
  small.compatibility { color: var(--warning-color, #e6a23b); }
  .server-error {
    color: color-mix(in srgb, var(--danger-color) 78%, var(--text-primary));
  }
  /* The width reveal should clip the badge without reflowing its label. */
  .local, .server-error, .verification {
    white-space: nowrap;
    flex: none;
  }
  .local > *, .server-error > *, .verification > * { flex-shrink: 0; }
  .trust { display: inline-flex; width: fit-content; align-items: center; gap: 4px; line-height: 1; }
  .tag-label { line-height: 1; }
  button.trust {
    background: transparent;
    border: 0;
    border-radius: 2px;
    padding: 2px 0;
    margin: -2px 0;
    font-family: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .verification { color: #f6821f; }
  :global(:root[data-theme="light"]) .verification { color: #984400; }
  button.trust:is(:hover, :focus-visible) .tag-label { text-decoration: underline; text-underline-offset: 2px; }
  button.trust:focus-visible { outline: 2px solid currentColor; outline-offset: 1px; }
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
  .identity {
    flex: 1;
    min-width: 0;
    margin-inline-start: 12px;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    column-gap: 12px;
    overflow-wrap: anywhere;
  }
  .source-actions {
    grid-column: 2;
    grid-row: 1 / 4;
    align-self: center;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  /* When tags extend under the buttons, center the actions on just the name and URL. */
  .source-actions.raised { grid-row: 1 / 3; }
  .source-link-row {
    display: flex;
    align-items: center;
    gap: 2px;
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
    min-width: 20px;
    height: 20px;
    flex: none;
  }
  strong, small { display: block; }
  strong { font-size: 13px; font-weight: 600; line-height: 20px; }
  small, p { font-size: 12px; color: var(--text-secondary); margin: 0; overflow-wrap: anywhere; }
  @media (prefers-reduced-motion: reduce) {
    .drag-handle,
    .source-item,
    input,
    .source-item::before,
    .source-row,
    .source-link { transition: none; }
  }
  :global(.no-animations) .drag-handle,
  :global(.no-animations) input,
  :global(.no-animations) .source-item,
  :global(.no-animations) .source-item::before,
  :global(.no-animations) .source-row,
  :global(.no-animations) .source-link { transition: none; }
</style>
