<script lang="ts">
  import { prefersReducedMotion } from 'svelte/motion';
  import { tooltip } from '../../actions/tooltip';
  import { t } from '../../i18n';
  import { converterStore } from '../../state/converterStore.svelte';
  import GradientSweep from '../Common/GradientSweep.svelte';

  const current = $derived(converterStore.transcriptionStatus);
  // Keep the last label and ring in the mask while the button slides out.
  let previous = $state.raw<typeof current>(null);
  $effect.pre(() => {
    if (current) previous = current;
  });
  const status = $derived(current ?? previous);
  const progress = $derived(Math.min(1, Math.max(0, status?.fraction ?? 0)) * 100);
  const elapsed = $derived.by(() => {
    if (status?.elapsedMs === undefined) return '';
    const total = Math.floor(status.elapsedMs / 1000);
    const hours = Math.floor(total / 3600);
    const minutes = Math.floor(total / 60) % 60;
    const seconds = String(total % 60).padStart(2, '0');
    if (hours) return t('converter.elapsedHours', { hours, minutes, seconds });
    if (minutes) return t('converter.elapsedMinutes', { minutes, seconds });
    return t('converter.elapsedSeconds', { seconds: total });
  });
  const detail = $derived([
    status?.label, status?.fraction === undefined ? '' : Math.floor(progress) + '%', elapsed,
  ].filter(Boolean).join(' • '));
</script>

<GradientSweep visible={!!current} anchor="right" reducedMotion={prefersReducedMotion.current}>
  {#if status}
    <button
      type="button"
      class={['transcription-status theme-ghost-button', { 'color-danger': status.interrupted }]}
      disabled={!current}
      {@attach tooltip(() => current ? { text: detail, position: 'bottom', followCursor: false } : null)}
      aria-label={t('converter.convert') + ' · ' + detail}
      onclick={() => converterStore.openTranscription()}
    >
      <span class={['status-content', { working: current?.working }]}>
        <svg width="15" height="15" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2.2" aria-hidden="true">
          <circle cx="8" cy="8" r="6" opacity="0.28" />
          <circle class="arc" cx="8" cy="8" r="6" pathLength="100" transform="rotate(-90 8 8)"
            stroke-dasharray="100" stroke-dashoffset={100 - progress} stroke-linecap="round" opacity={progress ? 1 : 0} />
        </svg>
        <span>{status.label}</span>
      </span>
    </button>
  {/if}
</GradientSweep>

<style>
  .transcription-status {
    --_ghost-idle: var(--ghost-active-opacity);
    --_ghost-hover: 0.92;
    -webkit-app-region: no-drag;
    display: inline-flex;
    align-items: center;
    height: 28px;
    padding: 0 8px;
    border-radius: 5px;
    font: inherit;
    letter-spacing: inherit;
  }

  .status-content {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  /* One continuous highlight across the ring and label, clear of the focus outline. */
  @media (prefers-reduced-motion: no-preference) {
    :global(html:not(.no-animations)) .working {
      mask-image: linear-gradient(105deg, #000a 38%, #000 50%, #000a 62%);
      mask-size: 300% 100%;
      animation: shimmer clamp(1.4s, calc(var(--anim-normal, 0.2s) * 8), 3.2s) linear infinite;
    }
  }

  @keyframes shimmer {
    from { mask-position: 100% 50%; }
    84%, to { mask-position: 0% 50%; }
  }

  .arc {
    transition: stroke-dashoffset var(--transition-normal);
  }

  @media (prefers-reduced-motion: reduce) {
    .arc { transition: none; }
  }
</style>
