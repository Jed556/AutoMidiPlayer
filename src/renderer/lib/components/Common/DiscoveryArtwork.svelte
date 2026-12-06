<script lang="ts">
  import { tick } from 'svelte';
  import {
    invalidateDiscoveryImage,
    peekDiscoveryImage,
    resolveDiscoveryImage,
    type DiscoveryImagePriority,
  } from '../../utils/discoveryImage';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  let {
    sourceId,
    artwork,
    size = 44,
    iconSize = 18,
    radius = 6,
    dataShape,
    priority = 'normal',
  }: {
    sourceId: string;
    artwork?: string;
    size?: number;
    iconSize?: number;
    radius?: number;
    dataShape?: string;
    priority?: DiscoveryImagePriority;
  } = $props();

  let src = $state<string | null>(null);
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
    const target = artwork;
    const cached = peekDiscoveryImage(sourceId, target);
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
        void resolveDiscoveryImage(sourceId, target, { priority }).then((resolved) => {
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
    invalidateDiscoveryImage(sourceId, artwork);
    src = null;
    loaded = false;
    instant = false;
  }
</script>

<div
  class="artwork"
  class:instant
  data-shape={dataShape}
  style:width={`${size}px`}
  style:height={`${size}px`}
  style:border-radius={`${radius}px`}
  aria-hidden="true"
>
  <span class="placeholder" class:hidden={loaded}>
    <FluentIcon name="MusicNote2" size={iconSize} />
  </span>
  {#if src}
    <img
      bind:this={imgEl}
      {src}
      alt=""
      decoding="async"
      draggable="false"
      class:loaded
      onload={handleLoad}
      onerror={handleError}
    />
  {/if}
</div>

<style>
  .artwork {
    position: relative;
    flex: none;
    background: var(--control-fill);
    display: grid;
    place-items: center;
    overflow: hidden;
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
  .placeholder :global(svg) {
    opacity: 0.35;
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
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
