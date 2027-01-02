<script lang="ts">
  import { randomSkeletonWidth } from '../Text/skeletonWidth';

  let { shape, text, width, randomWidth = true }: {
    shape: 'label' | 'value';
    text?: string;
    width: string;
    randomWidth?: boolean;
  } = $props();
  const fraction = randomSkeletonWidth();
</script>

<!-- Catalog text gives the placeholder its natural width before the request finishes. -->
<span data-shape={shape} aria-hidden="true" style:width={text ? undefined : width}
  style:scale={randomWidth ? `${fraction} 1` : undefined}>{text ?? ''}</span>

<style>
  span {
    display: block; position: relative; overflow: hidden; height: 18px; min-width: 0;
    white-space: nowrap; color: transparent; border-radius: var(--radius-sm);
    background: color-mix(in srgb, var(--text-primary) 9%, transparent);
    transform-origin: left center;
  }
  [data-shape="label"] { flex: none; max-width: 50%; }
  [data-shape="value"] { margin-left: auto; transform-origin: right center; }
  span::after {
    content: ''; position: absolute; inset: 0;
    background: linear-gradient(100deg, transparent, color-mix(in srgb, var(--text-primary) 12%, transparent), transparent);
    animation: shimmer 1.45s ease-in-out infinite;
  }
  @keyframes shimmer { from { transform: translateX(-100%); } to { transform: translateX(100%); } }
  :global(.no-animations) span::after { animation: none; opacity: 0; }
  @media (prefers-reduced-motion: reduce) { span::after { animation: none; opacity: 0; } }
</style>
