<script module lang="ts">
  import type { IconMetadata } from './iconData';

  export const metadata: IconMetadata = {
    name: 'Autoplay',
    description: 'Open infinity figure-8 with rounded caps and dynamic stroke-length sweep',
    params: [
      {
        type: 'toggle',
        id: 'activeState',
        label: 'Active State',
        defaultValue: false,
        onProps: { active: true },
        offProps: { active: false }
      }
    ]
  };
</script>

<script lang="ts">
  import { onDestroy, onMount, untrack } from 'svelte';
  import { animationStore } from '../../state/animationStore.svelte';

  interface Props {
    active?: boolean;
    size?: number;
    class?: string;
    style?: string;
    title?: string;
    duration?: number;
    trigger?: number | boolean;
  }

  let {
    active = false,
    size = 16,
    class: customClass = '',
    style = '',
    title,
    duration = 0.5,
    trigger
  }: Props = $props();

  // Two identical laps in one path allow any shifted stroke window [tail, tail + span]
  // to wrap smoothly through (8, 8) as a single unbroken dash with two rounded caps.
  const LOOP_RADIUS = 2.9;
  const DEFAULT_LAP_LEN = (4 + 3 * Math.PI) * LOOP_RADIUS;
  const GAP_HALF = 2.65;
  const LAP_PATH =
    'L 5.9494 5.9494 A 2.9 2.9 0 1 0 5.9494 10.0506 L 10.0506 5.9494 A 2.9 2.9 0 1 1 10.0506 10.0506 L 8 8';
  const TWO_LAP_PATH = `M 8 8 ${LAP_PATH} ${LAP_PATH}`;

  let pathEl: SVGPathElement | null = $state(null);
  let lapLen = DEFAULT_LAP_LEN;
  let isMounted = false;
  let previousActive: boolean | undefined = undefined;
  let previousTrigger: number | boolean | undefined = undefined;

  type AnimState = 'IDLE' | 'CONTRACTING' | 'STOPPING' | 'EXTENDING';
  let animState: AnimState = 'IDLE';
  let tail = GAP_HALF;
  let head = DEFAULT_LAP_LEN - GAP_HALF;

  let animFrame: number | null = null;
  let lastTime = 0;
  let stateStartTime = 0;
  let startInitialSpan = DEFAULT_LAP_LEN - 2 * GAP_HALF;

  let stopDistRem = 0;
  let stopTargetTail = 0;
  let stopBrakeDist = 0;
  let inTailBrake = false;
  let tailBrakeStartTime = 0;
  let tailBrakeStartPos = 0;
  let extStartHead = 0;
  let extDuration = 0;
  let extDist = 0;

  function getIdleSpan(): number {
    return Math.max(1, lapLen - 2 * GAP_HALF);
  }

  function render() {
    if (!pathEl) return;
    const idleSpan = getIdleSpan();
    const tailMod = ((tail % lapLen) + lapLen) % lapLen;
    const span = Math.min(idleSpan, Math.max(0.5, head - tail));
    const gapLen = lapLen * 2 + 20;
    pathEl.style.strokeDasharray = `${span.toFixed(2)}px ${gapLen.toFixed(2)}px`;
    pathEl.style.strokeDashoffset = `${(-tailMod).toFixed(2)}px`;
  }

  function resetToIdle() {
    if (animFrame !== null) {
      cancelAnimationFrame(animFrame);
      animFrame = null;
    }
    animState = 'IDLE';
    tail = GAP_HALF;
    head = lapLen - GAP_HALF;
    render();
  }

  function tick(now: number) {
    if (!pathEl) {
      animFrame = null;
      animState = 'IDLE';
      return;
    }

    const dt = Math.min((now - lastTime) / 1000, 0.1);
    lastTime = now;

    const baseDuration = duration > 0 ? duration : 0.5;
    const v = lapLen / baseDuration;
    const idleSpan = getIdleSpan();

    if (animState === 'CONTRACTING') {
      const elapsed = now - stateStartTime;
      const contractMs = 150 * (baseDuration / 0.5);
      const p = Math.min(1, elapsed / contractMs);

      head += v * dt;

      const minSpan = lapLen * 0.34;
      const ease = p * p * (3 - 2 * p);
      const span = startInitialSpan - (startInitialSpan - minSpan) * ease;
      tail = head - span;

      if (p >= 1) {
        const curTailMod = ((tail % lapLen) + lapLen) % lapLen;
        let rem = GAP_HALF - curTailMod;
        if (rem <= 0) rem += lapLen;
        if (rem < 0.08 * lapLen) rem += lapLen;
        stopDistRem = rem;
        stopTargetTail = tail + rem;
        stopBrakeDist = Math.min(0.18 * lapLen, rem);
        inTailBrake = false;
        animState = 'STOPPING';
      }
    } else if (animState === 'STOPPING') {
      const sTail = stopBrakeDist;
      const tTailMs = Math.max(1, (2000 * sTail) / v);

      if (!inTailBrake) {
        const distToBrake = Math.max(0, stopDistRem - sTail);
        const step = Math.min(v * dt, distToBrake);
        tail += step;
        head += step;
        stopDistRem -= step;

        if (stopDistRem <= sTail + 0.001) {
          inTailBrake = true;
          tailBrakeStartTime = now;
          tailBrakeStartPos = tail;
        }
      } else {
        const elapsed = now - tailBrakeStartTime;
        const u = Math.min(1, elapsed / tTailMs);
        tail = tailBrakeStartPos + sTail * (1 - Math.pow(1 - u, 2));
        head += v * dt;

        if (u >= 1) {
          tail = stopTargetTail;
          extStartHead = head;
          const targetHead = stopTargetTail + idleSpan;
          extDist = Math.max(0, targetHead - extStartHead);

          if (extDist <= 0.2) {
            tail = GAP_HALF;
            head = lapLen - GAP_HALF;
            animState = 'IDLE';
            render();
            animFrame = null;
            return;
          }

          const p0 = 0.3;
          extDuration = Math.max(160, (2000 * extDist) / (v * (1 + p0)));
          animState = 'EXTENDING';
          stateStartTime = now;
        }
      }
    } else if (animState === 'EXTENDING') {
      tail = stopTargetTail;

      const elapsed = now - stateStartTime;
      const p = Math.min(1, elapsed / extDuration);
      const p0 = 0.3;

      let dist: number;
      if (p <= p0) {
        dist = ((2 * extDist) / (1 + p0)) * p;
      } else {
        const u = (p - p0) / (1 - p0);
        dist =
          ((2 * extDist) / (1 + p0)) *
          (p0 + (1 - p0) * (u / 2 + Math.sin(Math.PI * u) / (2 * Math.PI)));
      }
      head = extStartHead + dist;

      if (p >= 1) {
        tail = GAP_HALF;
        head = lapLen - GAP_HALF;
        animState = 'IDLE';
        render();
        animFrame = null;
        return;
      }
    }

    render();
    animFrame = requestAnimationFrame(tick);
  }

  export function triggerAnimation() {
    const isOff =
      animationStore.isOff ||
      (typeof document !== 'undefined' &&
        (document.documentElement.classList.contains('no-animations') ||
          window.matchMedia?.('(prefers-reduced-motion: reduce)').matches));

    if (isOff || !isMounted || !pathEl || lapLen <= 0) {
      resetToIdle();
      return;
    }

    startInitialSpan = Math.max(0.5, head - tail);
    animState = 'CONTRACTING';
    stateStartTime = performance.now();
    lastTime = stateStartTime;
    if (animFrame === null) {
      animFrame = requestAnimationFrame(tick);
    }
  }

  $effect(() => {
    if (pathEl && animState === 'IDLE') {
      render();
    }
  });

  $effect(() => {
    const currentActive = active;
    untrack(() => {
      if (previousActive === undefined) {
        previousActive = currentActive;
        return;
      }
      if (currentActive !== previousActive) {
        previousActive = currentActive;
        triggerAnimation();
      }
    });
  });

  $effect(() => {
    const currentTrig = trigger;
    untrack(() => {
      if (previousTrigger === undefined) {
        previousTrigger = currentTrig;
        return;
      }
      if (currentTrig !== undefined && currentTrig !== previousTrigger) {
        previousTrigger = currentTrig;
        triggerAnimation();
      }
    });
  });

  onMount(() => {
    isMounted = true;
    if (pathEl) {
      const measured = pathEl.getTotalLength() / 2;
      if (measured > 0) lapLen = measured;
    }
    tail = GAP_HALF;
    head = lapLen - GAP_HALF;
    render();
  });

  onDestroy(() => {
    if (animFrame !== null) {
      cancelAnimationFrame(animFrame);
      animFrame = null;
    }
  });
</script>

<svg
  xmlns="http://www.w3.org/2000/svg"
  viewBox="0 0 16 16"
  width={size}
  height={size}
  class="fluent-system-icon autoplay-icon {customClass}"
  class:active
  {style}
  fill="none"
  stroke="currentColor"
  role="img"
  aria-hidden={title ? undefined : 'true'}
>
  {#if title}
    <title>{title}</title>
  {/if}
  <path
    bind:this={pathEl}
    class="autoplay-stroke"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    d={TWO_LAP_PATH}
  />
</svg>

<style>
  .autoplay-icon {
    display: inline-block;
    vertical-align: middle;
    flex-shrink: 0;
    overflow: visible;
  }

  .autoplay-icon.active {
    color: var(--accent-color, #1db954);
  }

  .autoplay-stroke {
    stroke-dasharray: 33.63px 98px;
    stroke-dashoffset: -2.65px;
  }
</style>
