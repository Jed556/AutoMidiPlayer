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
  {@const value = song ? 0 : 100}
  {@const label = t(song ? 'converter.audio' : 'converter.midi')}
  <Button variant="ghost" size="sm" class={song ? 'source' : 'synth'} disabled={!canMix}
    pressed={player.available && mix === value} ariaLabel={label}
    title={t(song ? 'converter.listenOriginal' : 'converter.listenMidi')} onclick={() => player.setMix(value)}>
    <GradientSweep visible={compact} reducedMotion={prefersReducedMotion.current} gradientLength="10px">
      {#if song}
        <svg width="18" height="18" viewBox="0 0 18 18" fill="none" aria-hidden="true">
          <path d="M1.5 7v4m3-7v10m3-12v14m3-10v6m3-8v10m3-7v4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
        </svg>
      {:else}
        <FluentIcon name="MusicNote2" size={18} />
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
</style>
