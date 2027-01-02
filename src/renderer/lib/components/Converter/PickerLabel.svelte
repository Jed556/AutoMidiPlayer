<script lang="ts">
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import SweepLabel from './SweepLabel.svelte';
  import { COMPACT_FOOTER_WIDTH } from './presentation';

  let { rollWidth, icon, value, prefix, suffix }: {
    rollWidth: number; icon: string; value: string; prefix?: string; suffix?: string;
  } = $props();

  const showDetail = $derived(rollWidth > COMPACT_FOOTER_WIDTH);
</script>

<span class="picker-label">
  <FluentIcon name={icon} size={16} />
  {#if prefix}
    <span class="prefix"><SweepLabel visible={showDetail} gap={7} text={prefix} /></span>
  {/if}
  <span class="value"><SweepLabel visible={rollWidth > 418} gap={7} text={value} /></span>
  {#if suffix}
    <span class="value"><SweepLabel visible={showDetail} gap={3} text={suffix} /></span>
  {/if}
</span>

<style>
  .picker-label, .value, .prefix { display: flex; align-items: center; min-width: 0; }
  .picker-label { white-space: nowrap; font-size: 12px; }
  /* Fit the version name first, truncating it only after the model has collapsed. */
  .picker-label > span:not(:last-child) { flex-shrink: 0; }
  .value:not(:last-child) { max-width: calc(100% - 16px); }
  .prefix { color: var(--text-secondary); }
  .value { color: var(--text-primary); font-weight: 600; }
</style>
