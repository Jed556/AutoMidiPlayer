<script lang="ts">
  import { fly } from 'svelte/transition';
  import { cubicOut, cubicIn } from 'svelte/easing';

  interface Props {
    value: number;
    minDigits?: number;
    duration?: number;
    accent?: boolean;
    class?: string;
  }

  let { value, minDigits = 1, duration = 220, accent = false, class: className = '' }: Props = $props();

  const digits = $derived(String(value).padStart(minDigits, '0').split(''));
  let prevValue: number | null = null;
  let dir = $state(1);

  $effect.pre(() => {
    if (prevValue !== null && value !== prevValue) {
      dir = value > prevValue ? 1 : -1;
    }
    prevValue = value;
  });
</script>

<div class={['rolling-counter', className, { accent }]}>
  <!-- Key by place from the right, so adding a hundreds digit keeps the tens and units. -->
  {#each digits as digit, i (digits.length - i)}
    <span class="place">
      {#key digit}
        <span
          class="counter-digit"
          in:fly={{ y: dir * 14, duration, easing: cubicOut }}
          out:fly={{ y: -dir * 14, duration: duration * 9 / 11, easing: cubicIn }}
        >{digit}</span>
      {/key}
    </span>
  {/each}
</div>

<style>
  .rolling-counter {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 24px;
    min-width: 28px;
    overflow: hidden;
    /* Vertical gradient alpha fade mask at top and bottom edges */
    mask-image: linear-gradient(
      to bottom,
      transparent 0%,
      rgba(0, 0, 0, 0.4) 18%,
      black 35%,
      black 65%,
      rgba(0, 0, 0, 0.4) 82%,
      transparent 100%
    );
    -webkit-mask-image: linear-gradient(
      to bottom,
      transparent 0%,
      rgba(0, 0, 0, 0.4) 18%,
      black 35%,
      black 65%,
      rgba(0, 0, 0, 0.4) 82%,
      transparent 100%
    );
    color: var(--text-primary);
    opacity: 0.6;
    font-variant-numeric: tabular-nums;
    font-size: 12px;
    font-weight: 500;
    user-select: none;
    -webkit-user-select: none;
  }

  .rolling-counter.accent {
    color: var(--accent, #1DB954);
    opacity: 1;
    font-weight: 600;
  }

  .place { display: grid; place-items: center; }
  .counter-digit { grid-area: 1 / 1; }
</style>
