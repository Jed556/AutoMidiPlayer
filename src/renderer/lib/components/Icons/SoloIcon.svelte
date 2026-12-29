<script module lang="ts">
  import type { IconMetadata } from './iconData';

  export const hasFilledVariant = true;
  export const metadata: IconMetadata = {
    name: 'Solo',
    description: 'The fill follows the bends of the S from the upper right to the lower left.',
    params: [],
  };
</script>

<script lang="ts">
  let { size = 12, filled = false, duration }: { size?: number; filled?: boolean; duration?: number } = $props();
  const id = $props.id();
</script>

<svg class="solo-icon" viewBox="0 0 29 36" width={size} height={size} style:--duration={duration === undefined ? undefined : duration + 's'}
  fill="currentColor" aria-hidden="true" focusable="false">
  <!-- Slide the cutout along the centerline, leaving solid ink behind it. -->
  <defs>
    <mask id="{id}-solo" maskUnits="userSpaceOnUse" x="-1" y="-1" width="31" height="38">
      <rect x="-1" y="-1" width="31" height="38" fill="white"/>
      <path class="cutout" d="M22.5 4 H11 A7 7 0 0 0 11 18 H18 A7 7 0 0 1 18 32 H3.5"
        fill="none" stroke="black" stroke-width="3" pathLength="1"
        stroke-dasharray="1 1" stroke-dashoffset={filled ? -1 : 0}/>
    </mask>
  </defs>
  <path mask="url(#{id}-solo)" d="M26 0 A8 8 0 0 1 18 8 H11 A3 3 0 0 0 11 14 H18
    A11 11 0 0 1 18 36 H8 A8 8 0 0 1 0 28 H18
    A3 3 0 0 0 18 22 H11 A11 11 0 0 1 11 0Z"/>
</svg>

<style>
  .cutout { transition: stroke-dashoffset var(--duration, var(--anim-slow)) ease-in-out; }
  @media (prefers-reduced-motion: reduce) {
    .cutout { transition: none; }
  }
</style>
