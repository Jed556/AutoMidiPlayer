<script module lang="ts">
  import type { IconMetadata } from './iconData';
  import { chamber, defaultLiquidLevel, handle, liquidY, silhouette } from './eyedropperGlyph';

  export const hasFilledVariant = true;
  export const metadata: IconMetadata = {
    name: 'Eyedropper',
    description: 'Adjust the liquid level independently of the handle style.',
    animationParamId: 'percentage',
    params: [{
      type: 'slider', id: 'percentage', label: 'Liquid level', unit: '%',
      min: 0, max: 100, step: 1, defaultValue: defaultLiquidLevel,
      presets: [0, 25, 50, 75, 100].map(value => ({ label: value + '%', value })),
    }],
  };
</script>

<script lang="ts">
  let {
    percentage = defaultLiquidLevel, filled = false, size = 20, class: className = '', style = '', title, duration,
  }: {
    percentage?: number;
    filled?: boolean;
    size?: number;
    class?: string;
    style?: string;
    title?: string;
    duration?: number;
  } = $props();
  const id = $props.id();
</script>

<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" width={size} height={size}
  class="fluent-system-icon {className}" {style} role="img" aria-hidden={title ? undefined : 'true'}
  style:--fill-time={duration !== undefined ? duration + 's' : undefined}>
  {#if title}<title>{title}</title>{/if}
  <defs>
    <mask id="{id}-glass" maskUnits="userSpaceOnUse" x="0" y="0" width="20" height="20">
      <rect width="20" height="20" fill="white" />
      <path d={chamber} fill="black" />
      <rect class="liquid" width="20" height="20" fill="white"
        style:transform="translateY({liquidY(percentage)}px)" />
      <path class="handle" d={handle} fill="black" opacity={filled ? 0 : 1} />
    </mask>
  </defs>
  <path d={silhouette} fill="currentColor" mask="url(#{id}-glass)" />
</svg>

<style>
  svg { display: inline-block; vertical-align: middle; flex-shrink: 0; }
  .handle { transition: opacity var(--transition-fast); }
  .liquid { transition: transform var(--fill-time, var(--anim-duration, 0.2s)) cubic-bezier(.2, .75, .3, 1); }
  @media (prefers-reduced-motion: reduce) {
    .liquid, .handle { transition: none; }
  }
</style>
