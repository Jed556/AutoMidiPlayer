<script lang="ts">
  let { color, selected, label, title = label, role, onclick }: {
    color: string;
    selected: boolean;
    label: string;
    title?: string;
    role?: 'radio';
    onclick: () => void;
  } = $props();

  const id = $props.id();
</script>

<button type="button" class={{ selected }} {role} {title} {onclick} aria-label={label}
  aria-checked={role === 'radio' ? selected : undefined}
  aria-pressed={role === 'radio' ? undefined : selected}>
  <!-- Each swatch keeps its own path so outgoing and incoming strokes can overlap. -->
  <svg class="mask-defs" width="0" height="0" aria-hidden="true">
    <defs>
      <mask id="{id}-check" maskContentUnits="objectBoundingBox" x="0" y="0" width="1" height="1">
        <rect width="1" height="1" fill="white" />
        <path d="M.305 .5 Q.35 .525 .405 .6 Q.435 .642 .466 .59 Q.565 .43 .695 .365"
          fill="none" stroke="black" stroke-width=".105" stroke-linecap="round"
          stroke-linejoin="round" pathLength="1" stroke-dasharray="1 1.1" />
      </mask>
    </defs>
  </svg>
  <span class="fill" style:--swatch={color} style:mask="url(#{id}-check)"></span>
</button>

<style>
  button {
    position: relative;
    width: var(--swatch-size, 100%);
    min-width: 0;
    aspect-ratio: 1;
    padding: 0;
    border: none;
    border-radius: 50%;
    background: transparent;
    box-shadow: var(--shadow-sm);
    cursor: pointer;
    transition: transform var(--transition-fast);
  }
  button:focus-visible { outline: 2px solid var(--text-primary); outline-offset: 3px; }
  button:hover { transform: scale(1.1); }
  button:active { transform: scale(0.95); }
  .fill {
    position: absolute;
    inset: 0;
    background: var(--swatch) border-box no-repeat;
    border-radius: inherit;
    box-shadow: inset 0 0 0 2px transparent;
    transition: box-shadow var(--transition-fast);
    pointer-events: none;
  }
  .selected .fill {
    box-shadow: inset 0 0 0 2px color-mix(in srgb, var(--text-primary) 60%, transparent);
  }
  .mask-defs { position: absolute; pointer-events: none; }
  .mask-defs path {
    stroke-dashoffset: 1;
    opacity: 0;
    transform-box: fill-box;
    transform-origin: center;
    transform: scale(0.64) rotate(-12deg);
    transition: stroke-dashoffset var(--anim-fast) ease-in,
                transform var(--anim-fast) ease-in,
                opacity calc(var(--anim-fast) * 0.5) ease-in calc(var(--anim-fast) * 0.5);
  }
  .selected path {
    opacity: 1;
    stroke-dashoffset: 0;
    transform: scale(1) rotate(0);
    transition: stroke-dashoffset var(--transition-normal),
                transform var(--anim-slow) cubic-bezier(0.22, 1.8, 0.42, 1),
                opacity calc(var(--anim-fast) * 0.4);
  }
  @media (prefers-reduced-motion: reduce) {
    .mask-defs path, .fill, button { transition: none; }
  }
</style>
