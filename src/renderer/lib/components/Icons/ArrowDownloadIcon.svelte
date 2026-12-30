<script module lang="ts">
  import type { IconMetadata } from './iconData';

  export const metadata: IconMetadata = {
    name: 'Download',
    description: 'The arrow folds into the tray and redraws from above on hover or keyboard focus.',
    params: [],
  };
</script>

<script lang="ts">
  import { prefersReducedMotion } from 'svelte/motion';
  import { fromAction } from 'svelte/attachments';
  import { animationStore } from '../../state/animationStore.svelte';
  import { downloadMotion } from './downloadMotion';

  let {
    size = 20, filled = false, upward = false, hovered, trigger, duration = 0.86, class: className = '', style = '', title,
  }: {
    size?: number;
    filled?: boolean;
    upward?: boolean;
    hovered?: boolean;
    trigger?: boolean | number;
    duration?: number;
    class?: string;
    style?: string;
    title?: string;
  } = $props();

  const reduced = $derived(animationStore.isOff || prefersReducedMotion.current || duration <= 0);
</script>

<!-- Same paths and stroke timing as the download button on AMP's website. -->
<svg
  {@attach fromAction(downloadMotion, () => ({ hovered, trigger, reduced }))}
  width={size} height={size} viewBox="0 0 24 24"
  class="fluent-system-icon download-icon {className}" {style} style:--drop={duration + 's'}
  fill="none" stroke="currentColor" stroke-width={filled ? 2.5 : 2}
  stroke-linecap="round" stroke-linejoin="round" role="img" aria-hidden={title ? undefined : 'true'}
>
  {#if title}<title>{title}</title>{/if}
  <!-- Reflect just the arrow around y=9 for Export. The tray stays below it. -->
  <g class="download-window" transform={upward ? 'translate(0 18) scale(1 -1)' : undefined}>
    <g class="download-arrow">
      <path class="download-shaft" pathLength="1" d="M12 15V3" />
      <path class="download-wing" pathLength="1" d="M12 15 7 10" />
      <path class="download-wing" pathLength="1" d="M12 15 17 10" />
    </g>
  </g>
  <path d="M4 16v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3" />
</svg>

<style>
  .download-icon { display: inline-block; vertical-align: middle; flex-shrink: 0; }
  .download-window { clip-path: inset(1px 0 4px) view-box; }
  .download-arrow path { stroke-dasharray: 1 2; }
  .download-wing { transform-origin: 12px 15px; --fold: -22deg; }
  .download-wing + .download-wing { --fold: 22deg; }
  svg:global([data-motion]) .download-arrow { animation: download-arrow var(--drop) linear; }
  svg:global([data-motion]) .download-shaft { animation: draw-shaft var(--drop) linear; }
  svg:global([data-motion]) .download-wing { animation: draw-wings var(--drop) linear; }
  @keyframes download-arrow {
    0% { transform: translateY(0); animation-timing-function: ease-in; }
    24% { transform: translateY(2.5px); }
    38% { transform: translateY(10px); animation-timing-function: steps(1, end); }
    42% { transform: translateY(-15px); }
    47% { transform: translateY(-12px); animation-timing-function: cubic-bezier(.32, .48, .32, 1); }
    100% { transform: translateY(0); }
  }
  @keyframes draw-shaft {
    0% { stroke-dashoffset: 0; animation-timing-function: ease-in; }
    24% { stroke-dashoffset: .48; }
    38%, 47% { stroke-dashoffset: 1; animation-timing-function: cubic-bezier(.32, .48, .32, 1); }
    100% { stroke-dashoffset: 0; }
  }
  @keyframes draw-wings {
    0% { stroke-dashoffset: 0; transform: rotate(0deg); animation-timing-function: ease-in; }
    24% { stroke-dashoffset: .26; transform: rotate(var(--fold)); }
    35% { stroke-dashoffset: 1; transform: rotate(var(--fold)); }
    42%, 62% { stroke-dashoffset: 1; transform: rotate(0deg); animation-timing-function: cubic-bezier(.24, .6, .34, 1); }
    96%, 100% { stroke-dashoffset: 0; }
  }
</style>
