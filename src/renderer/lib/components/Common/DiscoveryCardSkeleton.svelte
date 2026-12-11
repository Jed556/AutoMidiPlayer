<script lang="ts">
  let { index = 0, width = '100%', height = '100%', shimmer = true }: {
    index?: number; width?: number | string; height?: number | string; shimmer?: boolean;
  } = $props();
  const gradient = $props.id();
  const titleFraction = $derived((54 + (index * 13) % 30) / 100);
  const creditFraction = $derived((32 + (index * 7) % 19) / 100);
</script>

<svg {width} {height} aria-hidden="true" focusable="false">
  {#if shimmer}
    <defs>
      <linearGradient id={gradient}>
        <stop stop-color="var(--bar)" />
        <stop offset=".5" stop-color="color-mix(in srgb, var(--text-primary) 20%, transparent)" />
        <stop offset="1" stop-color="var(--bar)" />
        <animateTransform attributeName="gradientTransform" type="translate" values="-1 0;1 0" dur="1.45s" repeatCount="indefinite" />
      </linearGradient>
    </defs>
  {/if}
  <rect class="surface" width="100%" height="100%" />
  <g class="bars" style:--paint={shimmer ? `url(#${gradient})` : 'var(--bar)'}>
      <rect data-shape="artwork" x="16" y="14" width="44" height="44" rx="6" />
      <rect data-shape="title" x="71" y="15.5" style:width={`calc((100% - 87px) * ${titleFraction})`} height="21" />
      <rect data-shape="credit" x="71" y="39.5" style:width={`calc((100% - 87px) * ${creditFraction})`} height="17" />
      <svg y="100%" width="100%" overflow="visible" height="1">
        <rect data-shape="source-icon" x="16" y="-38" width="16" height="16" rx="4" />
        <rect data-shape="stat" x="40" y="-38" style:width="calc((100% - 32px) * .23)" height="16" />
        <g transform="translate(-84 -46)">
          <rect data-shape="save" x="100%" width="32" height="32" rx="16" />
        </g>
        <g transform="translate(-48 -46)">
          <rect data-shape="preview" x="100%" width="32" height="32" rx="16" />
        </g>
      </svg>
  </g>
</svg>

<style>
  svg { display: block; --bar: color-mix(in srgb, var(--text-primary) 9%, transparent); }
  .surface { fill: var(--card-bg); rx: var(--radius-lg); stroke: var(--card-stroke); }
  .bars { fill: var(--paint); }
  [data-shape] { transform-box: fill-box; transform-origin: top left; }
  [data-shape]:not([rx]) { rx: var(--radius-sm); }
  :global(.no-animations) .bars { fill: var(--bar); }
  @media (prefers-reduced-motion: reduce) { .bars { fill: var(--bar); } }
</style>
