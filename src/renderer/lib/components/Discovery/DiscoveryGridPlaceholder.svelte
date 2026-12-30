<script lang="ts">
  import DiscoveryCardSkeleton from './DiscoveryCardSkeleton.svelte';
  let { count, columns, width, cardHeight, gap }: {
    count: number; columns: number; width: number; cardHeight: number; gap: number;
  } = $props();
  const pattern = $props.id();
  const pitch = $derived((width + gap) / columns);
  const fullHeight = $derived(Math.floor(count / columns) * (cardHeight + gap));
</script>

<!-- One repeating tile stays painted while native scrolling outruns the virtual cards. -->
<svg class="grid-placeholder" aria-hidden="true" focusable="false" {width} height="100%">
  <defs>
    <pattern id={pattern} patternUnits="userSpaceOnUse" width={pitch} height={cardHeight + gap}>
      <DiscoveryCardSkeleton width={pitch - gap} height={cardHeight} shimmer={false} />
    </pattern>
  </defs>
  <g fill={`url(#${pattern})`}>
    <rect {width} height={fullHeight} />
    {#if count % columns}
      <rect y={fullHeight} width={(count % columns) * pitch - gap} height={cardHeight} />
    {/if}
  </g>
</svg>

<style>
  .grid-placeholder { position: absolute; top: 0; left: var(--gutter); pointer-events: none; }
</style>
