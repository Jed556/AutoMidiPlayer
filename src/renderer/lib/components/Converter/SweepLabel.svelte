<script lang="ts">
  import { onMount } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import GradientSweep from '../Common/GradientSweep.svelte';

  let { visible, text, gap = 6, anchor = 'right' }: {
    visible: boolean; text: string; gap?: number; anchor?: 'left' | 'right';
  } = $props();

  // The roll's clientWidth binding runs at mount. Start at its measured size
  // so only subsequent changes animate the label.
  let mounted = $state(false);
  onMount(() => { mounted = true; });
</script>

<span class="label">
  {#if mounted}
    <GradientSweep {visible} {anchor} reducedMotion={prefersReducedMotion.current}>
      <span class="text" style:padding-left={gap + 'px'}>{text}</span>
    </GradientSweep>
  {/if}
</span>

<style>
  .label { display: inline-flex; min-width: 0; overflow: hidden; }
  /* Let the sweep measure its natural width, then truncate long names in the available space. */
  .label :global(.unmasked), .label :global(.unmasked > .gradient-sweep-inner) { max-width: 100%; }
  /* Leave room for glyph overhangs and descenders at fractional display scales. */
  .text { padding-block: 1px; padding-inline-end: 1px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
</style>
