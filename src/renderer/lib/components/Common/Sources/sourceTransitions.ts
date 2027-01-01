import { cubicOut } from 'svelte/easing';
import type { TransitionConfig } from 'svelte/transition';
import { animationStore } from '../../../state/animationStore.svelte';

const ROW_SWEEP_MASK =
  'linear-gradient(to bottom, #000 0%, #000 42%, transparent 62%, transparent 100%)';

export function isMotionReduced(): boolean {
  return (
    animationStore.isOff ||
    animationStore.durationMs <= 0 ||
    (typeof document !== 'undefined' && document.documentElement.classList.contains('no-animations')) ||
    (typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches)
  );
}

export function revealFromLeft(node: Element): TransitionConfig {
  if (isMotionReduced()) return { duration: 0 };
  const width = node.getBoundingClientRect().width;
  return {
    duration: animationStore.durationMs,
    easing: cubicOut,
    css: (t, u) =>
      `overflow: hidden; width: ${width * t}px; opacity: ${t}; transform: translateX(${-8 * u}px);` +
      `mask-image: linear-gradient(90deg, #000 40%, transparent 65%); mask-size: 250% 100%; mask-position: ${100 * u}% 0;`,
  };
}

export function sourceRowReveal(node: Element): TransitionConfig {
  if (isMotionReduced()) {
    return { duration: 0 };
  }
  const height = node.getBoundingClientRect().height;
  const duration = Math.round(animationStore.durationMs * 1.35);
  return {
    duration,
    easing: cubicOut,
    css: (t, u) => {
      const h = (t * height).toFixed(2);
      const y = (-u * 12).toFixed(2);
      const pos = (u * 100).toFixed(2);
      const opacity = Math.min(1, t * 1.4).toFixed(3);
      return (
        `overflow: hidden; height: ${h}px; opacity: ${opacity}; transform: translateY(${y}px);` +
        ` -webkit-mask-image: ${ROW_SWEEP_MASK}; mask-image: ${ROW_SWEEP_MASK};` +
        ` -webkit-mask-size: 100% 260%; mask-size: 100% 260%;` +
        ` -webkit-mask-repeat: no-repeat; mask-repeat: no-repeat;` +
        ` -webkit-mask-position: 0% ${pos}%; mask-position: 0% ${pos}%;`
      );
    },
  };
}
