<script lang="ts">
  import { prefersReducedMotion } from 'svelte/motion';
  import GradientSweep from '../Common/GradientSweep.svelte';

  let { visible, text, gap = 6, anchor = 'right' }: {
    visible: boolean; text: string; gap?: number; anchor?: 'left' | 'right';
  } = $props();
</script>

<span class="label">
  <GradientSweep {visible} {anchor} reducedMotion={prefersReducedMotion.current}>
    <span class="text" style:padding-left={gap + 'px'}>{text}</span>
  </GradientSweep>
</span>

<style>
  .label { display: inline-flex; min-width: 0; overflow: hidden; }
  /* Let the sweep measure its natural width, then truncate long names in the available space. */
  .label :global(.unmasked), .label :global(.unmasked > .gradient-sweep-inner) { max-width: 100%; }
  .text { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
</style>
