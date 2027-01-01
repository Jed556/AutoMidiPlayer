<script lang="ts">
  import { tick } from 'svelte';
  import { invalidateDiscoveryImage, peekDiscoveryImage, resolveDiscoveryImage } from '../../../utils/discoveryImage';
  import FluentIcon from '../../Icons/FluentIcon.svelte';

  let {
    sourceId,
    icon,
    embedded,
    size = 16,
    radius = 4,
    fallback = 'GlobeSearch',
    framed = false,
  }: {
    sourceId: string;
    icon?: string;
    /** Catalog images are already local. Never send them to the Discovery image resolver. */
    embedded?: string;
    size?: number;
    radius?: number;
    fallback?: string;
    framed?: boolean;
  } = $props();

  let src = $state<string | null>(null);
  let broken = $state<string>();
  const inline = $derived(embedded && embedded !== broken && /^data:image\/(?:png|jpeg|webp);base64,/.test(embedded)
    ? embedded : null);
  const image = $derived(embedded !== undefined ? inline : src);
  let loaded = $state(false);
  let instant = $state(false);
  let imgEl = $state<HTMLImageElement>();
  let loadToken = 0;
  let rafId: number | undefined;

  $effect(() => {
    const token = ++loadToken;
    if (rafId !== undefined) {
      cancelAnimationFrame(rafId);
      rafId = undefined;
    }
    const target = embedded === undefined ? icon : undefined;
    const cached = target ? peekDiscoveryImage(sourceId, target) : null;
    if (cached) {
      if (src === cached && loaded) return () => { loadToken++; };
      src = cached;
      instant = true;
      loaded = false;
      void tick().then(() => {
        if (token !== loadToken) return;
        if (imgEl?.complete && imgEl.naturalWidth > 0) loaded = true;
        else instant = false;
      });
    } else {
      src = null;
      loaded = false;
      instant = false;
      if (target) {
        void resolveDiscoveryImage(sourceId, target, { priority: 'high' }).then((resolved) => {
          if (token !== loadToken) return;
          src = resolved;
          if (resolved) {
            void tick().then(() => {
              if (token === loadToken && imgEl?.complete && imgEl.naturalWidth > 0) handleLoad();
            });
          }
        });
      }
    }
    return () => {
      loadToken++;
      if (rafId !== undefined) {
        cancelAnimationFrame(rafId);
        rafId = undefined;
      }
    };
  });

  function handleLoad() {
    if (loaded || rafId !== undefined) return;
    if (instant) {
      loaded = true;
      return;
    }
    const token = loadToken;
    rafId = requestAnimationFrame(() => {
      rafId = requestAnimationFrame(() => {
        rafId = undefined;
        if (token === loadToken) loaded = true;
      });
    });
  }

  function handleError() {
    if (embedded !== undefined) {
      broken = embedded;
      return;
    }
    invalidateDiscoveryImage(sourceId, icon);
    src = null;
    loaded = false;
    instant = false;
  }
</script>

<span
  class={{ 'icon-frame': framed, 'icon-wrap': !framed, instant: !!inline || instant }}
  style:width={`${size}px`}
  style:height={`${size}px`}
  style:border-radius={`${radius}px`}
  aria-hidden="true"
>
  <span class={['placeholder', { hidden: !!inline || loaded }]}>
    <FluentIcon name={fallback} size={framed ? Math.round(size * 0.56) : size} />
  </span>
  {#if image}
    <img
      bind:this={imgEl}
      class={{ 'inline-icon': !framed, loaded: !!inline || loaded }}
      src={image}
      alt=""
      width={size}
      height={size}
      decoding="async"
      draggable="false"
      onload={inline ? undefined : handleLoad}
      onerror={handleError}
    />
  {/if}
</span>

<style>
  .icon-frame,
  .icon-wrap {
    position: relative;
    display: inline-grid;
    place-items: center;
    flex: none;
    overflow: hidden;
  }
  .icon-frame {
    background: var(--control-fill);
    color: var(--text-secondary);
  }
  .placeholder {
    display: grid;
    place-items: center;
    opacity: 1;
    transition: opacity var(--transition-normal, 0.25s ease);
  }
  .placeholder.hidden {
    opacity: 0;
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: block;
    object-fit: cover;
    opacity: 0;
    transition: opacity var(--transition-normal, 0.25s ease);
  }
  img.loaded {
    opacity: 1;
  }
  .instant .placeholder,
  .instant img {
    transition: none;
  }
  @media (prefers-reduced-motion: reduce) {
    .placeholder, img { transition: none; }
  }
  :global(.no-animations) .placeholder,
  :global(.no-animations) img {
    transition: none;
  }
</style>
