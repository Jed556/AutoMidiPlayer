<script lang="ts">
  import type { DiscoveryTrack } from '$shared/types/onlineMidi';
  import { sineInOut } from 'svelte/easing';
  import { prefersReducedMotion, Tween } from 'svelte/motion';
  import { fade } from 'svelte/transition';
  import { t, i18n } from '../../i18n';
  import { animationStore } from '../../state/animationStore.svelte';
  import { trackCounterValue } from '../../utils/discoveryReveal';
  import InlineLink from '../Common/InlineLink.svelte';
  import OverflowText from '../Text/OverflowText.svelte';
  import RollingIndex from '../Text/RollingIndex.svelte';
  import DiscoveryBar from './DiscoveryBar.svelte';

  let { tracks, instruments, pending, failed, onretry }: {
    tracks: DiscoveryTrack[] | null;
    instruments: string[];
    pending: boolean;
    failed: boolean;
    onretry: () => void;
  } = $props();

  const instrumentsOnly = $derived(!pending && !tracks?.length && instruments.length > 0);
  const numbers = $derived(new Intl.NumberFormat(i18n.currentLocale));
  // Catalog instruments are a layout hint only. Multiple tracks may use the same instrument.
  const rows = $derived(pending ? Array<null>(Math.min(instruments.length || 5, 16)).fill(null) : tracks ?? []);
  const duration = $derived(prefersReducedMotion.current ? 0 : animationStore.durationMs);
  const progress = new Tween(1, { easing: sineInOut });

  // Reset while the placeholders are visible so the final digits never flash first.
  $effect.pre(() => {
    if (pending) {
      void progress.set(0, { duration: 0 });
      return;
    }
    void progress.set(1, { duration: tracks?.length ? duration * 6 : 0 });
    return () => { void progress.set(1, { duration: 0 }); };
  });

  function trackHint(track: DiscoveryTrack) {
    const channel = t('discover.channel', { number: track.channel + 1 });
    return track.programId == null ? channel : channel + ' · ' + t('discover.program', { number: track.programId });
  }
</script>

<section aria-busy={pending}>
  <header>
    <h3>{t(instrumentsOnly ? 'discover.instruments' : 'nav.tracks')}</h3>
    {#if rows.length}
      {#if !pending}<span class="count">{numbers.format(rows.length)}</span>{/if}
      <span class="notes">{t('tracks.notes')}</span>
    {/if}
  </header>
  <div class="track-body">
    <ol aria-hidden={pending || !rows.length}>
      {#each rows as track, i}
        {const number = $derived(track ? track.index + 1 : 0)}
        <li class="track-row" value={number} data-tooltip-follow="true" data-tooltip={track ? trackHint(track) : undefined}
          out:fade={{ duration: track ? 0 : duration }}>
          <div class="number" aria-hidden="true">
            <RollingIndex value={trackCounterValue(number, progress.current)} minDigits={2}
              duration={progress.current === 1 ? duration : duration * 0.45} />
          </div>
          {#if track}
            {const instrument = $derived(track.instrumentName.trim())}
            {const name = $derived(track.name.trim())}
            {const title = $derived(instrument || name || t('tracks.trackNum', { num: number }))}
            <div class="identity">
              <OverflowText text={title} hoverTarget=".track-row" showTooltip={false} />
              {#if name && name !== title && name !== `Track ${number}`}
                <div class="track-name"><OverflowText text={name} hoverTarget=".track-row" showTooltip={false} /></div>
              {/if}
            </div>
            <span class="notes">{numbers.format(track.noteCount)}</span>
          {:else}
            <div class="bars" aria-hidden="true" out:fade={{ duration }}>
              <DiscoveryBar shape="label" text={instruments[i]} width="48%" />
              <DiscoveryBar shape="value" width="4ch" />
            </div>
          {/if}
        </li>
      {/each}
    </ol>
    {#if !rows.length}
      <div class="fallback" in:fade={{ duration }}>
        {#if instrumentsOnly}
          <p>{instruments.join(i18n.currentLocale === 'zh-CN' ? '、' : ', ')}</p>
        {:else if !failed}
          <p>{t(tracks ? 'discover.noTracks' : 'discover.tracksUnavailable')}</p>
        {/if}
        {#if failed}
          <p role="status">{t('discover.trackError')} <InlineLink onclick={onretry}>{t('discover.retry')}</InlineLink></p>
        {/if}
      </div>
    {/if}
  </div>
</section>

<style>
  section { flex: none; margin-top: 16px; padding-top: 16px; border-top: 1px solid var(--border-subtle); }
  header { display: flex; align-items: flex-end; gap: 6px; margin: 4px 0 14px; }
  header > * { text-box: trim-both cap alphabetic; }
  h3 { font-size: 14px; }
  .count, header .notes { font-size: 12px; }
  .count, .notes { color: var(--text-secondary); font-variant-numeric: tabular-nums; }
  .notes { margin-left: auto; }
  .track-body { display: grid; }
  ol, .fallback { grid-area: 1 / 1; min-width: 0; }
  ol { list-style: none; }
  .track-row {
    display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: start; column-gap: 8px; padding: 6px 0;
    font-size: 13px; line-height: 18px;
  }
  .bars { grid-area: 1 / 2 / 2 / -1; display: flex; pointer-events: none; }
  .track-row .notes { grid-area: 1 / 3; }
  .number {
    grid-area: 1 / 1; width: 2ch; display: flex; justify-content: flex-end;
    font-weight: 700; font-variant-numeric: tabular-nums; opacity: 0.3;
  }
  .number :global(.rolling-counter) { min-width: max-content; height: 18px; font: inherit; opacity: 1; mask-image: none; }
  .identity { grid-area: 1 / 2; min-width: 0; }
  /* Pin the second line to the growing box's bottom so the text and following rows move together. */
  .track-name {
    display: flex; flex-direction: column; justify-content: flex-end; overflow: clip;
    font-size: 12px; line-height: 16px; height: 16px; color: var(--text-secondary);
  }
  .track-name :global(.overflow-text) { flex: none; }
  @media (prefers-reduced-motion: no-preference) {
    .track-row .identity, .track-row .notes { animation: reveal var(--anim-duration, 0.2s) ease-out; }
    .track-name {
      mask-image: linear-gradient(to bottom, var(--gradient-sweep-mask), #000 10px);
      animation: expand var(--anim-slow, 0.25s) cubic-bezier(0.4, 0, 0.2, 1) var(--anim-duration, 0.2s) backwards;
    }
  }
  @keyframes reveal { from { opacity: 0; } }
  @keyframes expand {
    from { height: 0; --gradient-sweep-mask: transparent; }
    to { height: 16px; --gradient-sweep-mask: #000; }
  }
  p { font-size: 13px; color: var(--text-secondary); line-height: 1.5; overflow-wrap: anywhere; }
  p + p { margin-top: 8px; }
</style>
