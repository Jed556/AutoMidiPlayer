<script lang="ts">
  let { paused }: { paused: boolean } = $props();

  // Stagger the streams so a note is always entering as a block leaves.
  const notes = [
    { phase: .08, lane: 4, tilt: -16, pair: false },
    { phase: .25, lane: -26, tilt: -9, pair: true },
    { phase: .42, lane: 26, tilt: 14, pair: false },
    { phase: .58, lane: -2, tilt: 8, pair: false },
    { phase: .76, lane: 31, tilt: -12, pair: true },
    { phase: .92, lane: -32, tilt: 12, pair: false },
  ];
  const blocks = [
    { phase: .04, lane: 20, width: 18 },
    { phase: .19, lane: -10, width: 24 },
    { phase: .35, lane: 10, width: 30 },
    { phase: .45, lane: -30, width: 18 },
    { phase: .59, lane: -10, width: 26 },
    { phase: .66, lane: 30, width: 20 },
    { phase: .78, lane: 0, width: 18 },
    { phase: .87, lane: -20, width: 30 },
    { phase: .97, lane: 10, width: 19 },
  ];
</script>

{#snippet housingHalf()}
  <path d="M118 -34 L148 -7 H152 V7 H148 L118 34Z" stroke="currentColor"
    stroke-width="4" stroke-linejoin="round"/>
  <path d="M196 -33 H168 Q160 -33 160 -25 V25 Q160 33 168 33 H196"
    fill="none" stroke="currentColor" stroke-width="3.5" stroke-linecap="round"/>
{/snippet}

{#snippet gear(teeth: number, reverse: boolean)}
  <g class={['gear', { reverse }]} style:--teeth={teeth} stroke="currentColor">
    <circle r="11.5" fill="none" stroke-width="8"/>
    {#each Array(teeth) as _, i}
      <path transform="rotate({360 * i / teeth})" d="M-3.4 -14 -1.8 -20.5 H1.8 L3.4 -14Z"
        stroke-width="2" stroke-linejoin="round"/>
    {/each}
    <circle r="2.8" stroke="none"/>
  </g>
{/snippet}

<svg class={['audio-mark', { paused }]} viewBox="0 0 400 112" aria-hidden="true" focusable="false">
  <g transform="translate(0 56)">
    <g class="song">
      {#each notes as note}
        <g class="note" style:--phase={note.phase} style:--lane={note.lane + 'px'} style:--tilt={note.tilt + 'deg'}>
          {#if note.pair}
            <path d="M-6 7V-7L7 -10V4M-6 -5 7 -8" fill="none" stroke="currentColor"
              stroke-width="2.5" stroke-linejoin="round"/>
            <ellipse cx="-9" cy="7" rx="4.4" ry="3.4" transform="rotate(-20 -9 7)"/>
            <ellipse cx="4" cy="4" rx="4.4" ry="3.4" transform="rotate(-20 4 4)"/>
          {:else}
            <path d="M1 7V-10Q2 -6 7 -4Q10 -2 8 2" fill="none" stroke="currentColor"
              stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>
            <ellipse cx="-2.5" cy="7" rx="5" ry="3.7" transform="rotate(-20 -2.5 7)"/>
          {/if}
        </g>
      {/each}
      {@render housingHalf()}
    </g>

    <g transform="translate(188 5) rotate(26)">
      {@render gear(10, false)}
    </g>
    <g transform="translate(218 -11) rotate(10.5) scale(.7)">
      {@render gear(7, true)}
    </g>

    <g class="midi">
      <g transform="translate(278 0)">
        {#each blocks as bar}
          <g class="block" style:--phase={bar.phase} style:--lane={bar.lane + 'px'}>
            <rect x={-bar.width / 2} y="-3.5" width={bar.width} height="7" rx="1.8"/>
          </g>
        {/each}
      </g>
      <g transform="translate(400) scale(-1 1)">{@render housingHalf()}</g>
    </g>
  </g>
</svg>

<style>
  .audio-mark {
    --cycle: clamp(2.5s, calc(16 * var(--anim-duration)), 6s);
    width: min(100%, 380px);
    height: auto;
    min-height: 0;
    margin-bottom: 8px;
    color: var(--text-primary);
    fill: currentColor;
    mask-image: linear-gradient(to right, transparent, #000 6% 94%, transparent);
    pointer-events: none;
  }
  @media (max-height: 610px) {
    .audio-mark { width: min(100%, 270px); margin-bottom: 2px; }
  }
  .song { color: color-mix(in srgb, #73a9f8 82%, var(--text-primary)); }
  .midi { color: var(--accent-color); }

  .note, .block, .block rect {
    animation: intake var(--cycle) linear infinite;
    animation-delay: calc(-1 * var(--phase) * var(--cycle));
  }
  .note {
    animation-name: intake, note-tilt;
    animation-timing-function: linear, ease-in-out;
  }
  /* Chromium can drop a live SVG translation when the same element also
     animates transform. Glide the group and settle the rectangle inside it. */
  .block { animation-name: eject, block-opacity; }
  .block rect {
    /* Keep the trailing edge on the glide so the center eases into place as the block grows. */
    transform-box: fill-box;
    transform-origin: left center;
    animation-name: settle;
  }
  @keyframes intake {
    0%   { translate: 0 calc(var(--lane) + 6px); scale: .6; opacity: 0; }
    20%  { opacity: 1; }
    38%  { translate: 35px calc(var(--lane) - 3px); scale: 1; }
    65%  { translate: 64px calc(.9 * var(--lane)); scale: 1; }
    83%  { translate: 88px calc(.65 * var(--lane)); scale: .95; opacity: 1; }
    95%  { translate: 111px calc(.18 * var(--lane)); scale: .65 .45; opacity: .9; }
    100% { translate: 122px 0; scale: .24 .08; opacity: 0; }
  }
  /* Ease through one gentle tilt, then turn into the funnel without pausing at the squeeze. */
  @keyframes note-tilt {
    0%   { rotate: 0deg; }
    50%  { rotate: var(--tilt); }
    83%  { rotate: 0deg; animation-timing-function: cubic-bezier(.62, 0, .94, 1); }
    100% { rotate: 54deg; }
  }
  /* Keep the glide linear through the fade. Only the intro placement eases. */
  @keyframes eject {
    from { transform: translateX(0); }
    to   { transform: translateX(122px); }
  }
  @keyframes block-opacity {
    0%, 100% { opacity: 0; }
    9%       { opacity: .9; }
    25%, 76% { opacity: 1; }
  }
  /* Settle both axes independently of the continuous rightward glide. */
  @keyframes settle {
    0% { transform: translateY(0) scale(.2, .1); animation-timing-function: cubic-bezier(.25, .7, .5, 1); }
    40%, 100% { transform: translateY(var(--lane)) scale(1); }
  }
  /* Advance both gears by three teeth per pass, in opposite directions. */
  .gear { animation: turn calc(var(--teeth) * var(--cycle) / 3) linear infinite; opacity: .78; }
  .reverse { animation-direction: reverse; opacity: .55; }
  @keyframes turn { to { transform: rotate(1turn); } }

  .paused :is(.note, .block, .block rect, .gear) { animation-play-state: paused; }
  @media (prefers-reduced-motion: reduce) {
    .note, .block, .block rect, .gear { animation-play-state: paused; }
  }
  /* Keep the staggered initial frame when global durations are set to zero. */
  :global(.no-animations) :is(.note, .block, .block rect) {
    animation-duration: var(--cycle) !important;
    animation-play-state: paused;
  }
  :global(.no-animations) .gear { animation: none; }
</style>
