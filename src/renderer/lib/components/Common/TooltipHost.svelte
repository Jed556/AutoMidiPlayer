<script lang="ts">
  import { onMount, onDestroy, tick, untrack } from 'svelte';
  import { portal } from '../../actions/portal';
  import { tooltipManager } from '../../ui/tooltipManager.svelte';
  import { animationStore } from '../../state/animationStore.svelte';
  import { t } from '../../i18n';
  import { createFrameResizeObserver } from '../../utils/frameResizeObserver';
  import { animateTextSweep } from '../../utils/textSweep';
  import PedalIcon from '../Icons/PedalIcon.svelte';

  let { pedals }: {
    pedals?: { enabled: boolean; sustain: boolean; sostenuto: boolean; unaCorda: boolean };
  } = $props();

  let wrapper = $state<HTMLDivElement>();
  let portalRoot: HTMLDivElement;
  let surface = $state<HTMLDivElement>();
  let content = $state<HTMLDivElement>();
  let label = $state<HTMLElement>();
  let animations: Animation[] = [];
  let outgoing: HTMLElement | null = null;

  function cancelMorph() {
    animations.forEach(animation => animation.cancel());
    animations = [];
    if (content) {
      content.style.maskImage = '';
      content.style.webkitMaskImage = '';
    }
    outgoing?.remove();
    outgoing = null;
  }

  onDestroy(() => {
    cancelMorph();
    tooltipManager.hide(true);
  });

  $effect.pre(() => {
    const revision = tooltipManager.contentRevision;
    untrack(() => {
      const before = surface?.getBoundingClientRect();
      const oldLabel = label?.cloneNode(true) as HTMLElement | undefined;
      const oldWidth = label?.offsetWidth;
      const morph = tooltipManager.morphContent && tooltipManager.isVisible;

      void (async () => {
        await tick();
        if (revision !== tooltipManager.contentRevision || !wrapper) return;
        tooltipManager.updatePosition();
        await tick();
        if (revision !== tooltipManager.contentRevision || !wrapper || !surface || !content || !label) return;
        cancelMorph();
        const duration = animationStore.durationMs;
        if (!morph || !before || !duration ||
          document.documentElement.classList.contains('no-animations') ||
          window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;

        const after = surface.getBoundingClientRect();
        if (!after.width || !after.height) return;
        const timing = { duration, easing: 'cubic-bezier(0.16, 1, 0.3, 1)' };
        // Move the shared shell and resize only its surface, keeping text crisp.
        animations.push(wrapper.animate([
          { translate: `${before.left - after.left}px ${before.top - after.top}px` },
          { translate: '0px 0px' }
        ], timing));
        animations.push(surface.animate([
          { transform: `scale(${before.width / after.width}, ${before.height / after.height})` },
          { transform: 'scale(1, 1)' }
        ], timing));
        if (before.width !== after.width) {
          const fadeWidth = 20;
          const p0 = before.width;
          const p1 = after.width;
          const p018 = p0 + (p1 - p0) * 0.18;
          const p082 = p0 + (p1 - p0) * 0.82;

          const k0 = `linear-gradient(to right, rgba(0, 0, 0, 1) 0px, rgba(0, 0, 0, 1) ${Math.max(0, Math.round(p0 - fadeWidth))}px, rgba(0, 0, 0, 1) ${Math.round(p0)}px, rgba(0, 0, 0, 1) 100%)`;
          const k1 = `linear-gradient(to right, rgba(0, 0, 0, 1) 0px, rgba(0, 0, 0, 1) ${Math.max(0, Math.round(p018 - fadeWidth))}px, rgba(0, 0, 0, 0) ${Math.round(p018)}px, rgba(0, 0, 0, 0) 100%)`;
          const k2 = `linear-gradient(to right, rgba(0, 0, 0, 1) 0px, rgba(0, 0, 0, 1) ${Math.max(0, Math.round(p082 - fadeWidth))}px, rgba(0, 0, 0, 0) ${Math.round(p082)}px, rgba(0, 0, 0, 0) 100%)`;
          const k3 = `linear-gradient(to right, rgba(0, 0, 0, 1) 0px, rgba(0, 0, 0, 1) ${Math.max(0, Math.round(p1 - fadeWidth))}px, rgba(0, 0, 0, 1) ${Math.round(p1)}px, rgba(0, 0, 0, 1) 100%)`;

          try {
            content.style.webkitMaskImage = k0;
            content.style.maskImage = k0;

            const maskAnim = content.animate([
              { offset: 0.0, maskImage: k0, webkitMaskImage: k0 },
              { offset: 0.18, maskImage: k1, webkitMaskImage: k1 },
              { offset: 0.82, maskImage: k2, webkitMaskImage: k2 },
              { offset: 1.0, maskImage: k3, webkitMaskImage: k3 }
            ], timing);
            animations.push(maskAnim);

            void maskAnim.finished.then(() => {
              if (content) {
                content.style.maskImage = '';
                content.style.webkitMaskImage = '';
              }
            }).catch(() => {});
          } catch {
            animations.push(content.animate([
              { clipPath: `inset(0px ${Math.max(0, after.width - before.width)}px 0px 0px)` },
              { clipPath: 'inset(0px 0px 0px 0px)' }
            ], timing));
          }
        }

        if (after.height !== before.height) {
          animations.push(content.animate([
            { clipPath: `inset(0px 0px ${after.height - before.height}px 0px)` },
            { clipPath: 'inset(0px 0px 0px 0px)' }
          ], timing));
        }

        if (oldLabel && (oldLabel.textContent !== label.textContent || oldLabel.className !== label.className)) {
          outgoing = oldLabel;
          animations.push(...animateTextSweep(label, oldLabel, content, duration, oldWidth));
          const finished = animations[animations.length - 1];
          void finished.finished.then(() => {
            oldLabel.remove();
            if (outgoing === oldLabel) outgoing = null;
          }).catch(() => {});
        }
      })();
    });
  });

  onMount(() => {
    tooltipManager.initGlobal();
  });

  // A document z-index alone cannot cover an open top-layer menu. Keep
  // the shared tooltip above popovers without taking focus or dismissing them.
  $effect(() => {
    if (!tooltipManager.isRendered) return;
    const root = portalRoot;
    root.showPopover();
    return () => root.hidePopover();
  });

  function registerBox(node: HTMLElement) {
    tooltipManager.registerTooltipElement(node);
    const observer = createFrameResizeObserver(() => tooltipManager.updatePosition());
    observer.observe(node);
    return {
      destroy() {
        observer.disconnect();
        tooltipManager.registerTooltipElement(null);
      }
    };
  }
</script>

<div use:portal bind:this={portalRoot} popover="manual" class="amp-tooltip-portal-root">
  {#if tooltipManager.isRendered}
    <div
      bind:this={wrapper}
      class="amp-tooltip-wrapper pos-{tooltipManager.coords.actualPosition}"
      style="top: {tooltipManager.coords.top}px; left: {tooltipManager.coords.left}px; z-index: 2147483647;"
      role="tooltip"
      aria-hidden={!tooltipManager.isVisible}
      class:interactive={tooltipManager.options.interactive}
    >
      <div
        class="amp-tooltip-anim"
        class:is-visible={tooltipManager.isVisible}
        class:pos-top={tooltipManager.coords.actualPosition === 'top'}
        class:pos-bottom={tooltipManager.coords.actualPosition === 'bottom'}
        class:pos-left={tooltipManager.coords.actualPosition === 'left'}
        class:pos-right={tooltipManager.coords.actualPosition === 'right'}
      >
        <div
          use:registerBox
          class="amp-tooltip-box {tooltipManager.options.variant || 'dark'} {tooltipManager.options.className || ''}"
          class:is-pedals={tooltipManager.options.contentType === 'pedals'}
          style={tooltipManager.options.maxWidth ? `--tooltip-max-width: ${tooltipManager.options.maxWidth};` : ''}
        >
          <div bind:this={surface} class="amp-tooltip-surface"></div>
          <div bind:this={content} class="amp-tooltip-content" class:is-pedals={tooltipManager.options.contentType === 'pedals'}>
            {#if tooltipManager.options.contentType === 'pedals' && pedals}
              <div bind:this={label} class="amp-tooltip-pedal-card">
                <PedalIcon
                  size={60}
                  isSoftActive={pedals.unaCorda}
                  isSostenutoActive={pedals.sostenuto}
                  isSustainActive={pedals.sustain}
                  isActive={pedals.enabled}
                />
                <div class="pedal-status-indicator">
                  <span class="status-dot" class:active={pedals.enabled}></span>
                  <span class="status-text">{tooltipManager.options.text || t('player.pedals') || 'Pedals'}</span>
                </div>
              </div>
            {:else}
              <span bind:this={label} class="amp-tooltip-label">{tooltipManager.options.text}</span>
            {/if}
          </div>

          {#if tooltipManager.options.arrow}
            <div class="amp-tooltip-arrow arrow-{tooltipManager.coords.actualPosition}"></div>
          {/if}
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .amp-tooltip-portal-root {
    position: fixed;
    top: 0;
    left: 0;
    width: 0;
    height: 0;
    margin: 0;
    padding: 0;
    border: none;
    background: transparent;
    color: inherit;
    overflow: visible;
    pointer-events: none;
    z-index: 2147483647;
  }

  .amp-tooltip-wrapper {
    position: fixed;
    width: max-content;
    pointer-events: none;
    user-select: none;
    print-color-adjust: exact;
    z-index: 2147483647;
  }

  .amp-tooltip-wrapper.interactive {
    pointer-events: auto;
  }

  /* Alignment transforms based on active orientation */
  .amp-tooltip-wrapper.pos-top {
    transform: translate(-50%, -100%);
  }

  .amp-tooltip-wrapper.pos-bottom {
    transform: translate(-50%, 0);
  }

  .amp-tooltip-wrapper.pos-left {
    transform: translate(-100%, -50%);
  }

  .amp-tooltip-wrapper.pos-right {
    transform: translate(0, -50%);
  }

  /* Inner animation layer - matching Contract Builder & Herald-MaGT, connected to Settings animation timing */
  .amp-tooltip-anim {
    transition: opacity var(--anim-duration, 0.2s) cubic-bezier(0.16, 1, 0.3, 1),
                transform var(--anim-duration, 0.2s) cubic-bezier(0.16, 1, 0.3, 1);
    transform-origin: center center;
  }

  .amp-tooltip-anim.is-visible {
    opacity: 1;
    transform: scale(1) translate(0, 0);
  }

  .amp-tooltip-anim:not(.is-visible).pos-top {
    opacity: 0;
    transform: scale(0.95) translateY(4px);
  }

  .amp-tooltip-anim:not(.is-visible).pos-bottom {
    opacity: 0;
    transform: scale(0.95) translateY(-4px);
  }

  .amp-tooltip-anim:not(.is-visible).pos-left {
    opacity: 0;
    transform: scale(0.95) translateX(4px);
  }

  .amp-tooltip-anim:not(.is-visible).pos-right {
    opacity: 0;
    transform: scale(0.95) translateX(-4px);
  }

  /* Tooltip box styling */
  .amp-tooltip-box {
    position: relative;
    display: inline-flex;
    box-sizing: border-box;
    max-width: min(var(--tooltip-max-width, 100vw), max(0px, calc(100vw - 16px)));
    max-height: max(0px, calc(100vh - 16px));
    align-items: center;
    padding: 0;
    border-radius: 8px;
    font-size: 11px;
    font-weight: 500;
    line-height: 1.35;
    letter-spacing: -0.01em;
    white-space: nowrap;
  }

  .amp-tooltip-box.is-pedals {
    border-radius: 8px;
    white-space: normal;
  }

  .amp-tooltip-content {
    position: relative;
    min-width: 0;
    max-height: max(0px, calc(100vh - 24px));
    white-space: nowrap;
    overflow: hidden;
  }

  .amp-tooltip-content.is-pedals {
    white-space: normal;
  }

  .amp-tooltip-label {
    display: block;
    max-height: max(0px, calc(100vh - 24px));
    overflow: hidden;
    padding: 4px 10px;
    box-sizing: border-box;
    white-space: pre;
    width: max-content;
  }

  .amp-tooltip-pedal-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 16px 18px 12px 18px;
    min-width: 96px;
    box-sizing: border-box;
    user-select: none;
  }

  .pedal-status-indicator {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    margin-top: 10px;
  }

  .status-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--text-tertiary, rgba(255, 255, 255, 0.35));
    transition: background var(--transition-fast, 0.15s ease), box-shadow var(--transition-fast, 0.15s ease);
  }

  .status-dot.active {
    background: var(--accent, #1DB954);
    box-shadow: 0 0 8px var(--accent-glow, rgba(29, 185, 84, 0.6));
  }

  .status-text {
    font-size: 12px;
    color: inherit;
    opacity: 0.85;
    font-weight: 500;
    line-height: 1;
    letter-spacing: -0.01em;
  }

  .amp-tooltip-surface {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    transform-origin: top left;
    background: rgba(30, 30, 30, 0.95);
    border: none;
    color: #f3f4f6;
    box-shadow: 0 10px 25px -5px rgba(0, 0, 0, 0.5), 0 8px 10px -6px rgba(0, 0, 0, 0.4);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
  }

  /* Danger variant */
  .amp-tooltip-box.danger .amp-tooltip-surface {
    background: rgba(220, 38, 38, 0.95);
    border: none;
  }

  .amp-tooltip-box { color: #f3f4f6; }
  .amp-tooltip-box.danger { color: #ffffff; }

  /* Light theme support */
  :global(html.light) .amp-tooltip-box:not(.danger) .amp-tooltip-surface {
    background: rgba(255, 255, 255, 0.96);
    border: none;
    box-shadow: 0 10px 25px -5px rgba(0, 0, 0, 0.15), 0 8px 10px -6px rgba(0, 0, 0, 0.08);
  }

  :global(html.light) .amp-tooltip-box:not(.danger) { color: #18181b; }

  @media (prefers-reduced-motion: reduce) {
    .amp-tooltip-anim { transition: none; }
  }

  /* Arrow indicators */
  .amp-tooltip-arrow {
    position: absolute;
    width: 0;
    height: 0;
    pointer-events: none;
    border: 4px solid transparent;
  }

  .amp-tooltip-arrow.arrow-top {
    bottom: -4px;
    left: 50%;
    transform: translateX(-50%);
    border-top-color: rgba(30, 30, 30, 0.95);
  }

  :global(html.light) .amp-tooltip-arrow.arrow-top {
    border-top-color: rgba(255, 255, 255, 0.96);
  }

  .amp-tooltip-arrow.arrow-bottom {
    top: -4px;
    left: 50%;
    transform: translateX(-50%);
    border-bottom-color: rgba(30, 30, 30, 0.95);
  }

  :global(html.light) .amp-tooltip-arrow.arrow-bottom {
    border-bottom-color: rgba(255, 255, 255, 0.96);
  }

  .amp-tooltip-arrow.arrow-left {
    right: -4px;
    top: 50%;
    transform: translateY(-50%);
    border-left-color: rgba(30, 30, 30, 0.95);
  }

  :global(html.light) .amp-tooltip-arrow.arrow-left {
    border-left-color: rgba(255, 255, 255, 0.96);
  }

  .amp-tooltip-arrow.arrow-right {
    left: -4px;
    top: 50%;
    transform: translateY(-50%);
    border-right-color: rgba(30, 30, 30, 0.95);
  }

  :global(html.light) .amp-tooltip-arrow.arrow-right {
    border-right-color: rgba(255, 255, 255, 0.96);
  }
</style>
