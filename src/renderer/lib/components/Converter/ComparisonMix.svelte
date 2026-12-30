<script lang="ts">
  import { prefersReducedMotion } from 'svelte/motion';
  import { t } from '../../i18n';
  import { converterStore } from '../../state/converterStore.svelte';
  import Button from '../Common/Button.svelte';
  import GradientSweep from '../Common/GradientSweep.svelte';
  import Slider from '../Common/Slider.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  let { compact }: { compact: boolean } = $props();
  const player = converterStore.transport;
  const canMix = $derived(player.originalAvailable && !!player.versionId);
  // Reflect a single available source without overwriting the user's blend.
  const mix = $derived(player.versionId ? player.effectiveMidiPercent : player.originalAvailable ? 0 : player.midiPercent);

  function formatMix(midiPercent: number) {
    return `${100 - midiPercent}% / ${midiPercent}%`;
  }
</script>

{#snippet endpoint(song: boolean)}
  {const value = $derived(song ? 0 : 100)}
  {const pressed = $derived(player.available && mix === value)}
  {const label = $derived(t(song ? 'converter.audio' : 'converter.midi'))}
  <Button variant="ghost" size="sm" class={song ? 'source' : 'synth'} disabled={!canMix}
    {pressed} ariaLabel={label}
    title={t(song ? 'converter.listenOriginal' : 'converter.listenMidi')} onclick={() => player.setMix(value)}>
    <GradientSweep visible={compact} reducedMotion={prefersReducedMotion.current} gradientLength="10px">
      {#if song}
        <FluentIcon name="MusicNote2" size={18} filled={pressed} />
      {:else}
        <svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true"
          stroke="currentColor" stroke-width="1" fill={pressed ? 'currentColor' : 'none'}>
          <rect x="9.5" y="2.5" width="5" height="2" rx="0.25" />
          <rect x="2.5" y="8" width="13" height="2" rx="0.25" />
          <rect x="3.5" y="13.5" width="5" height="2" rx="0.25" />
        </svg>
      {/if}
    </GradientSweep>
    <GradientSweep visible={!compact} anchor="right" reducedMotion={prefersReducedMotion.current}>
      {label}
    </GradientSweep>
  </Button>
{/snippet}

<div class="mix">
  {@render endpoint(true)}
  <Slider ariaLabel={t('converter.mix')} value={mix}
    min={0} max={100} step={1} snap easeOnDrag={false} snapPoints={[50]} snapRadius={3} enableWheel wheelStep={5}
    disabled={!canMix} formatTooltip={formatMix} formatValue={formatMix}
    oninput={value => player.setMix(value)} />
  {@render endpoint(false)}
</div>

<style>
  .mix { display: grid; align-items: center; grid-template-columns: auto minmax(0, 1fr) auto;
    width: clamp(146px, 20cqi - 20px, 248px); }
  .mix :global(.fluent-btn) { height: 32px; min-width: 26px; padding: 0 4px; gap: 0; }
  .mix :global(.source) { --accent-color: color-mix(in srgb, #73a9f8 82%, var(--text-primary)); }
  .mix :global(.fluent-btn svg) { color: var(--accent-color); }

  /* Snap the middle block's half-pixel edges so its 1px opening stays clear. */
  @media (resolution: 1dppx) {
    rect { shape-rendering: crispEdges; }
  }
</style>
