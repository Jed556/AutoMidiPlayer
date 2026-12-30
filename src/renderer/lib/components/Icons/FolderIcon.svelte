<script module lang="ts">
  import type { IconMetadata } from './iconData';

  // Draw the badge and its clearance in the same Fluent FolderLink28 coordinates.
  const linkScale = `scale(${16 / 28})`;
  const linkStroke = 1.5;
  const linkGap = 2;

  export const metadata: IconMetadata = {
    name: 'Folder',
    description: 'The front cover folds forward to reveal the tab.',
    animationParamId: 'hovered',
    params: [{ type: 'toggle', id: 'hovered', label: 'Open', defaultValue: false }]
  };
</script>

<script lang="ts">
  import { Tween, prefersReducedMotion } from 'svelte/motion';
  import { cubicOut, sineInOut } from 'svelte/easing';
  import { fromAction } from 'svelte/attachments';
  import { animationStore } from '../../state/animationStore.svelte';
  import { iconButton } from './iconButton';
  import { folderBack, folderBackMaskHeight, folderCover, folderLink, folderLinkPulse } from './folderMotion';

  interface Props {
    linked?: boolean;
    filled?: boolean;
    hovered?: boolean;
    size?: number;
    class?: string;
    style?: string;
    title?: string;
    duration?: number;
    trigger?: number | boolean;
  }

  let {
    linked = false, filled = false, hovered, size = 16,
    class: className = '', style = '', title, duration, trigger
  }: Props = $props();

  const id = $props.id();
  let inside = $state(false);
  const disabled = $derived(animationStore.isOff || prefersReducedMotion.current);
  const ms = $derived(disabled ? 0 : (duration ?? animationStore.timing) * 1000);
  const open = new Tween(0, { easing: cubicOut });
  const spread = new Tween(0);
  const link = $derived(folderLink(spread.current));
  const front = $derived(folderCover(open.current));

  function pulseLink() {
    void spread.set(0, { duration: ms, interpolate: folderLinkPulse });
  }

  $effect(() => {
    const active = (hovered ?? inside) && !disabled;
    void open.set(active ? 1 : 0, { duration: ms });
    if (!linked) return;
    if (active) pulseLink();
    else void spread.set(0, { duration: ms, easing: sineInOut });
  });
</script>

<svg
  xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width={size} height={size}
  class="fluent-system-icon {className}" {style}
  {@attach fromAction(iconButton, () => ({ hover: value => inside = value, click: linked ? pulseLink : undefined, trigger }))}
  role="img" aria-hidden={title ? undefined : 'true'}
  stroke="currentColor" stroke-linejoin="round" stroke-linecap="round"
  fill={filled ? 'currentColor' : 'none'}
>
  {#if title}<title>{title}</title>{/if}
  <defs>
    {#if linked}
      <mask id="{id}-badge" maskUnits="userSpaceOnUse" x="0" y="0" width="18" height="16">
        <rect width="18" height="16" fill="white" stroke="none" />
        <!-- Round caps follow the 6-unit diameter of each link, plus stroke and clearance. -->
        <path transform={linkScale} d={link.bar} stroke="black" stroke-width={6 + linkStroke + 2 * linkGap} fill="none" />
      </mask>
    {/if}
    <mask id="{id}-seam" maskUnits="userSpaceOnUse" x="0" y="0" width="16" height="16">
      <rect width="16" height="16" fill="white" stroke="none" />
      <path d={front} stroke="black" fill="black" stroke-width={filled ? 3 : 0} />
      {#if filled}
        <rect width="16" height={folderBackMaskHeight(open.current)} fill="white" stroke="none" />
      {/if}
    </mask>
  </defs>
  <g mask={linked ? `url(#${id}-badge)` : undefined}>
    <path d={folderBack} mask="url(#{id}-seam)" />
    <path d={front} />
  </g>
  {#if linked}
    <path transform={linkScale} stroke-width={linkStroke} fill="none" d={link.badge} />
  {/if}
</svg>

<style>
  .fluent-system-icon {
    display: inline-block;
    vertical-align: middle;
    flex-shrink: 0;
    overflow: visible;
  }
</style>
