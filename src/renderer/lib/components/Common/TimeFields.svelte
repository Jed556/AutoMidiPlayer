<script lang="ts">
  import NumberBox from './NumberBox.svelte';
  import { t } from '../../i18n';

  let {
    hour = $bindable(0), minute = $bindable(0), second = $bindable(0),
    duration = false, disabled = false, onchange,
  }: {
    hour?: number; minute?: number; second?: number;
    duration?: boolean; disabled?: boolean; onchange?: (seconds: number) => void;
  } = $props();

  function changed() {
    onchange?.(Math.floor(hour) * 3600 + Math.floor(minute) * 60 + Math.floor(second));
  }
</script>

<div class="time-inputs-group">
  <div class="time-box">
    <NumberBox bind:value={hour} min={0} max={duration ? 99 : 23} step={1}
      {disabled} label={t('converter.hours')} onchange={changed} />
  </div>
  <span class="time-colon">:</span>
  <div class="time-box">
    <NumberBox bind:value={minute} min={0} max={59} step={1}
      {disabled} label={t('converter.minutes')} onchange={changed} />
  </div>
  {#if duration}
    <span class="time-colon">:</span>
    <div class="time-box">
      <NumberBox bind:value={second} min={0} max={59} step={1}
        {disabled} label={t('converter.seconds')} onchange={changed} />
    </div>
  {/if}
</div>

<style>
  .time-inputs-group {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .time-box {
    width: 52px;
  }

  .time-box :global(.number-box) {
    width: 100%;
    padding: 0 2px 0 6px;
    height: 28px;
  }

  .time-box :global(.num-input) {
    width: 24px;
    font-size: 12px;
    font-weight: 600;
    text-align: center;
  }

  .time-colon {
    font-size: 13px;
    font-weight: 700;
    color: var(--text-secondary);
  }
</style>
