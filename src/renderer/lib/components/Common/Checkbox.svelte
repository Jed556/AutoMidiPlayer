<script lang="ts">
  import { prefersReducedMotion } from 'svelte/motion';
  import { animationStore } from '../../state/animationStore.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import WrappingText from '../Text/WrappingText.svelte';

  interface Props {
    checked?: boolean;
    disabled?: boolean;
    label: string;
    description?: string;
    onchange?: (checked: boolean) => void;
  }

  let { checked = $bindable(false), disabled = false, label, description = '', onchange }: Props = $props();
  const id = $props.id();
  // WindowClose spends its first quarter retracting the strokes. Hide that phase
  // behind the closing circle (--anim-fast is 0.75 of the normal duration).
  const closeDuration = $derived(prefersReducedMotion.current ? 0 : animationStore.timing * 3);
</script>

<label class={['checkbox', { 'is-disabled': disabled }]}>
  <input type="checkbox" bind:checked {disabled} onchange={() => onchange?.(checked)} />
  <span class="box" aria-hidden="true">
    <FluentIcon name="WindowClose" class="unchecked-icon" size={12}
      trigger={checked ? undefined : true} duration={closeDuration} />
    <svg viewBox="0 0 18 18" width="18" height="18" fill="none">
      <mask id="{id}-check" maskUnits="userSpaceOnUse" x="0" y="0" width="18" height="18">
        <rect width="18" height="18" rx="4" fill="white" />
        <path d="M4.5 9 7.5 12" pathLength="1" />
        <path d="M7.5 12 13.5 6" pathLength="1" />
      </mask>
      <!-- Keep the cutout fixed as the accent circle expands and contracts. -->
      <g mask="url(#{id}-check)">
        <circle cx="9" cy="9" r="13" />
      </g>
      <rect class="edge" x=".5" y=".5" width="17" height="17" rx="3.5" />
    </svg>
  </span>
  <span class="text">
    <span class="label"><WrappingText text={label} /></span>
    {#if description}<span class="description"><WrappingText text={description} /></span>{/if}
  </span>
</label>

<style>
  .checkbox { position: relative; display: inline-flex; flex-direction: row; align-items: flex-start; gap: 10px; cursor: pointer; user-select: none; min-width: 0; }
  input { position: absolute; width: 1px; height: 1px; opacity: 0; margin: 0; }
  .box {
    display: grid;
    place-items: center;
    flex: 0 0 18px;
    width: 18px;
    height: 18px;
    margin-top: 1px;
    border-radius: 4px;
    background: var(--switch-bg, transparent);
  }
  .box svg, .box :global(.unchecked-icon) { grid-area: 1 / 1; }
  .edge { stroke: var(--switch-border, var(--text-secondary)); }
  .checkbox:hover:not(.is-disabled) .edge { stroke: var(--text-primary); }
  input:focus-visible + .box { outline: 2px solid var(--accent-color, var(--accent)); outline-offset: 3px; }
  circle { fill: var(--accent-color, var(--accent)); transform-origin: center; transform: scale(0); }
  mask path {
    stroke: black;
    /* WindowClose has a 1.5-unit stroke in an 8-unit viewBox rendered at 12px. */
    stroke-width: 2.25;
    stroke-linecap: round;
    stroke-dasharray: 1 2;
    stroke-dashoffset: 1.1;
  }
  .box :global(.unchecked-icon) { color: var(--text-primary); opacity: var(--ghost-dimmed-opacity, 0.25); }
  input:checked + .box { background: transparent; }
  input:checked + .box .edge { stroke: transparent; }
  input:checked + .box circle { transform: scale(1); }
  input:checked + .box path { stroke-dashoffset: 0; }
  input:checked + .box :global(.unchecked-icon) { opacity: 0; }

  @media (prefers-reduced-motion: no-preference) {
    .box { transition: background-color var(--transition-fast); }
    .edge { transition: stroke var(--transition-fast); }
    circle { transition: transform var(--anim-fast) ease-in; }
    /* Reset the strokes and reveal the X only after the circle has closed. */
    path { transition: stroke-dashoffset 0s var(--anim-fast); }
    .box :global(.unchecked-icon) { transition: opacity calc(var(--anim-fast) * 0.6) ease-out var(--anim-fast); }
    input:checked + .box :global(.unchecked-icon) { transition: opacity calc(var(--anim-fast) * 0.25); }
    input:checked + .box circle { transition: transform var(--transition-normal); }
    input:checked + .box path {
      transition: stroke-dashoffset calc(var(--anim-normal) * 0.3) linear calc(var(--anim-normal) * 0.25);
    }
    input:checked + .box path + path {
      transition: stroke-dashoffset calc(var(--anim-normal) * 0.6) ease-out calc(var(--anim-normal) * 0.55);
    }
  }

  .text { display: flex; flex-direction: column; gap: 5px; min-width: 0; }
  .label { color: var(--text-primary); font-size: 13px; line-height: 20px; }
  .description { color: var(--text-secondary); font-size: 11px; line-height: 1.5; }
  .is-disabled { opacity: 0.45; cursor: not-allowed; }
</style>
