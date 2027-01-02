<script lang="ts">
  import { onMount, onDestroy, tick, untrack } from 'svelte';
  import { fromAction } from 'svelte/attachments';
  import { portal } from '../../actions/portal';
  import { tooltipManager } from '../../ui/tooltipManager.svelte';
  import { animationStore } from '../../state/animationStore.svelte';
  import { t } from '../../i18n';
  import { createFrameResizeObserver } from '../../utils/frameResizeObserver';
  import { animateTextSweep, tooltipRevealFrames } from '../../utils/textSweep';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import PedalIcon from '../Icons/PedalIcon.svelte';
  import SettingsPathText from '../Text/SettingsPathText.svelte';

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

  const wipParts = $derived.by(() => {
    const text = tooltipManager.options.text ?? '';
    const [, wipSuffix] = t('converter.sendToEditor').split('\n');
    const newline = text.indexOf('\n');
    if (!wipSuffix || newline <= 0) return null;
    const heading = text.slice(0, newline);
    const status = text.slice(newline + 1);
    return status === wipSuffix ? { heading, status } : null;
  });

  function cancelMorph() {
    animations.forEach(animation => animation.cancel());
    animations = [];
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
        const reveal = tooltipRevealFrames(before, after);
        if (reveal.length) animations.push(content.animate(reveal, timing));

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

<div {@attach portal} bind:this={portalRoot} popover="manual" class="amp-tooltip-portal-root">
  {#if tooltipManager.isRendered}
    <div
      bind:this={wrapper}
      class={['amp-tooltip-wrapper', `pos-${tooltipManager.coords.actualPosition}`, {
        interactive: tooltipManager.options.interactive
      }]}
      style="top: {tooltipManager.coords.top}px; left: {tooltipManager.coords.left}px; z-index: 2147483647;"
      role="tooltip"
      aria-hidden={!tooltipManager.isVisible}
    >
      <div
        class={['amp-tooltip-anim', {
          'is-visible': tooltipManager.isVisible,
          'pos-top': tooltipManager.coords.actualPosition === 'top',
          'pos-bottom': tooltipManager.coords.actualPosition === 'bottom',
          'pos-left': tooltipManager.coords.actualPosition === 'left',
          'pos-right': tooltipManager.coords.actualPosition === 'right'
        }]}
      >
        <div
          {@attach fromAction(registerBox)}
          class={[
            'amp-tooltip-box', tooltipManager.options.variant || 'dark', tooltipManager.options.className || '',
            {
              'is-pedals': tooltipManager.options.contentType === 'pedals'
            }
          ]}
          style={tooltipManager.options.maxWidth ? `--tooltip-max-width: ${tooltipManager.options.maxWidth};` : ''}
        >
          <div bind:this={surface} class="amp-tooltip-surface"></div>
          <div bind:this={content} class={['amp-tooltip-content', {
            'is-pedals': tooltipManager.options.contentType === 'pedals'
          }]}>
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
                  <span class={['status-dot', { active: pedals.enabled }]}></span>
                  <span class="status-text">{tooltipManager.options.text || t('player.pedals') || 'Pedals'}</span>
                </div>
              </div>
            {:else}
              <span bind:this={label} class={['amp-tooltip-label', { 'is-wip': Boolean(wipParts) }]}>
                {#if wipParts}
                  <span class="amp-tooltip-heading">{wipParts.heading}</span>
                  <span class="amp-tooltip-wip">
                    <FluentIcon name="RoadCone16" size={10} class="amp-tooltip-wip-icon" />
                    <span>{wipParts.status}</span>
                  </span>
                {:else if tooltipManager.options.text === t('accessibility.locked')}
                  <SettingsPathText text={tooltipManager.options.text} />
                {:else}
                  {tooltipManager.options.text}
                {/if}
              </span>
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

  .amp-tooltip-label.is-wip {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 5px 10px;
    white-space: nowrap;
    text-align: center;
  }

  .amp-tooltip-heading {
    line-height: 1.3;
  }

  .amp-tooltip-wip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 3.5px;
    font-size: 10px;
    font-weight: 400;
    line-height: 1;
    color: var(--text-secondary);
  }

  .amp-tooltip-wip :global(.amp-tooltip-wip-icon) {
    width: 1em;
    height: 1em;
    display: block;
    flex-shrink: 0;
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
