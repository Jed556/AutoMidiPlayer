<script lang="ts">
  import type { ConversionPart } from '$shared/types/converter';
  import { t } from '../../i18n';
  import { converterStore as converter } from '../../state/converterStore.svelte';
  import type { RollTrack } from '../../utils/noteIndex';
  import Button from '../Common/Button.svelte';
  import Slider from '../Common/Slider.svelte';
  import SoloIcon from '../Icons/SoloIcon.svelte';
  import VolumeIcon from '../Icons/VolumeIcon.svelte';
  import { instrumentName, versionName } from './presentation';

  let { track, part, highlight = $bindable(null) }: {
    track: RollTrack;
    part: Pick<ConversionPart, 'id' | 'name' | 'source'>;
    highlight?: number | null;
  } = $props();

  const i = $derived(track.index);
  const name = $derived(instrumentName(part.name));
  const source = $derived(part.source == null ? '' : versionName(
    converter.draft?.versions.find(v => v.number === part.source) ?? { number: part.source }, t));
  const review = converter.review;
  const preview = converter.transport;
  const state = $derived(converter.mixControls[i]);
  const busy = $derived(review.saving || converter.combining);
  const complete = $derived(!converter.stream && converter.version?.status === 'complete');

  function setLevel(percent: number, dragging = false) {
    converter.updatePart(i, { volume: percent / 100, muted: percent === 0 }, dragging);
  }

  function toggleMute() {
    if (state.volume === 0) setLevel(100);
    else converter.updatePart(i, { muted: !state.muted });
  }
</script>

{#if state}
  {const volume = $derived(converter.mixLevels[i])}
  {const silencedBySolo = $derived(converter.hasSolo && !state.solo)}
  {const muted = $derived(state.muted || state.volume === 0)}
  {const percent = $derived(Math.round(volume * 100))}
  {const muteLabel = $derived(t(muted ? 'converter.unmute' : 'converter.mute', { name }))}
  <div class={['track', {
    selected: highlight === i,
    quiet: !volume,
    playing: volume > 0 && preview.activeTrackIds.has(i)
  }]}
    style:--part-color={track.color}>
    <div class="actions">
      <button class="part theme-ghost-button" aria-pressed={highlight === i}
        onclick={() => highlight = i === highlight ? null : i}>
        <span class="swatch"></span>
        <span class="label">
          <strong>{name}</strong>
          <span class="notes">
            {#if source}<span class="source" title={source}>{source}</span><span>·</span>{/if}
            {t('converter.notes', { count: track.notes.length })}
          </span>
        </span>
      </button>
      <Button variant="ghost" size="icon" pressed={muted} colorMode={volume === 0 ? 'danger' : 'default'} disabled={busy}
        ariaLabel={muteLabel} title={muteLabel} onclick={toggleMute}>
        <VolumeIcon {volume} size={13} />
      </Button>
      <Button variant="ghost" size="icon" pressed={state.solo} disabled={busy}
        ariaLabel={t('converter.solo', { name })} title={t('converter.solo', { name })}
        onclick={() => converter.updatePart(i, { solo: !state.solo })}>
        <SoloIcon filled={state.solo} />
      </Button>
      <Button variant="ghost" size="icon" icon="Save" iconFilled={complete && state.save} iconSize={16} class="save-part"
        pressed={complete && state.save} colorMode={complete && state.save ? 'accent' : 'default'} disabled={!complete || busy}
        ariaLabel={t('converter.savePart', { name })} title={t(!complete ? 'converter.saveAfter' : state.save ? 'converter.exclude' : 'converter.include', { name })}
        onclick={() => converter.updatePart(i, { save: !state.save })} />
    </div>
    <div class="fader">
      <Slider ariaLabel={t('converter.level', { name })} value={percent}
        min={0} max={100} step={1} snap easeOnDrag={false} enableWheel wheelStep={5} disabled={busy || silencedBySolo}
        formatTooltip={value => value + '%'}
        oninput={value => setLevel(value, true)}
        onchange={value => setLevel(value)} />
      <span>{percent}%</span>
    </div>
  </div>
{/if}

<style>
  .actions, .part { display: flex; align-items: center; }
  .track { flex: none; margin-bottom: 6px; padding: 8px 8px 3px 10px; border-radius: var(--radius-md, 8px);
    --track-bg: var(--bg-tertiary, var(--control-fill));
    background: var(--track-bg);
    transition: background var(--transition-fast), box-shadow var(--transition-fast); }
  .track.selected { background: color-mix(in srgb, var(--part-color) 14%, var(--track-bg)); }
  .track.playing {
    --track-bg: var(--card-highlight, #2A2A2A);
    box-shadow: inset 0 0 0 1.5px var(--part-color);
  }
  .actions :global(.fluent-btn) { width: 27px; height: 28px; padding: 0; flex-shrink: 0; }
  .actions :global(.save-part) {
    --accent-color: var(--status-success);
    --save-outline: var(--text-primary);
    --save-filled: var(--status-success);
  }
  .part { flex: 1; min-width: 0; text-align: left; padding: 0; gap: 9px; font: inherit;
    --ghost-opacity: 1; border-radius: 4px; }
  .swatch { width: 4px; flex-shrink: 0; height: 29px; border-radius: 2px; background: var(--part-color); }
  .label { min-width: 0; display: grid; gap: 2px; margin-right: 4px; }
  .label strong { font-weight: 600; font-size: 12.5px; text-overflow: ellipsis; white-space: nowrap; overflow: hidden; }
  .label span, .fader span { font-size: 11px; color: var(--text-secondary); font-variant-numeric: tabular-nums; }
  .notes { display: flex; gap: 3px; white-space: nowrap; min-width: 0; }
  .source { overflow: hidden; text-overflow: ellipsis; }
  .quiet .label, .quiet .swatch { opacity: .56; }
  .fader { display: grid; grid-template-columns: minmax(0, 1fr) 36px; gap: 7px; align-items: center;
    margin: 0 2px 0 10px; --accent-color: var(--part-color); }
  .fader span { text-align: right; }
</style>
