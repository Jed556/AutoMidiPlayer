<script lang="ts">
  import { onMount } from 'svelte';
  import type { SourceHealthResponse } from '$shared/types/onlineMidi';
  import { i18n, t } from '../../i18n';
  import { summarizeHealth } from '../../utils/sourceHealth';
  import Button from '../Common/Button.svelte';
  import SkeletonText from '../Common/SkeletonText.svelte';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import ContentDialog from './ContentDialog.svelte';

  let { source }: { source: {
    name: string;
    origin?: string;
    load: (interactive?: boolean) => Promise<SourceHealthResponse>;
  } } = $props();

  let response = $state.raw<SourceHealthResponse>();
  let loading = $state(true);
  let error = $state('');
  let expanded = $state(false);
  let title: HTMLHeadingElement;
  const summary = $derived(response && summarizeHealth(response));
  const status = $derived(loading ? 'checking' : error ? 'failed' : summary?.status ?? 'unknown');
  const number = $derived(new Intl.NumberFormat(i18n.currentLocale, { maximumFractionDigits: 1 }));
  const text = $derived(response?.device
    ? JSON.stringify({ device: response.device, addon: response.body }, null, 2)
    : typeof response?.body === 'string' ? response.body : JSON.stringify(response?.body, null, 2));

  function uptime(seconds: number) {
    const days = Math.floor(seconds / 86400);
    const clock = [Math.floor(seconds / 3600) % 24, Math.floor(seconds / 60) % 60, Math.floor(seconds) % 60]
      .map(part => String(part).padStart(2, '0')).join(':');
    return days ? t('sourceHealth.days', { count: days }) + ' ' + clock : clock;
  }

  async function refresh(interactive = false) {
    loading = true;
    error = '';
    response = undefined;
    try {
      response = await source.load(interactive);
      if (summary?.status === 'unknown' || response.httpStatus >= 400) expanded = true;
    } catch (reason) {
      error = (reason instanceof Error ? reason.message : String(reason)) || t('sourceHealth.failed');
    } finally {
      loading = false;
    }
  }
  onMount(() => {
    const opener = document.activeElement;
    title.focus({ preventScroll: true });
    void refresh();
    return () => {
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true });
    };
  });
</script>

{#snippet metric(label: string, value: string | null | undefined, width: string)}
  {#if loading || value != null}
    <div>
      <dt>{t('sourceHealth.' + label)}</dt>
      <dd><SkeletonText {loading} {width}>{value}</SkeletonText></dd>
    </div>
  {/if}
{/snippet}

<ContentDialog>
  {#snippet header()}
    <div class="heading">
      <FluentIcon name="HeartPulse" size={22} />
      <div>
        <h2 id="source-health-title" bind:this={title} tabindex="-1">{t('sourceHealth.title', { name: source.name })}</h2>
        {#if source.origin}<span>{source.origin}</span>{/if}
      </div>
    </div>
  {/snippet}
  {#snippet topRight()}
    <Button variant="ghost" size="icon" icon="ArrowClockwise" iconSize={16}
      title={t('sourceHealth.refresh')} disabled={loading} onclick={() => refresh()} />
  {/snippet}

  <div class="report" aria-busy={loading}>
    <div class="status" data-state={status} role="status">
      <span class="dot" aria-hidden="true"></span>
      <strong>{t('sourceHealth.' + (summary?.verificationRequired ? 'verificationRequired' : summary?.upstreamDown ? 'upstreamDown' : status))}</strong>
      {#if response}<span class="code">{t('sourceHealth.endpointStatus', { code: response.httpStatus })}</span>{/if}
    </div>

    {#if summary?.verificationRequired}
      <div class="verify">
        <Button variant="accent" onclick={() => refresh(true)}>{t('sourceHealth.verify')}</Button>
      </div>
    {:else if error || summary?.error}
      <p class="error" role="alert">{error || summary?.error}</p>
    {/if}
    {#if !error}
      <dl>
        {@render metric('responseTime', response && number.format(response.elapsedMs) + ' ms', '6ch')}
        {@render metric(response?.device ? 'device' : 'upstream', summary?.upstreamStatus != null ? 'HTTP ' + summary.upstreamStatus : null, '8ch')}
        {@render metric('latency', summary?.upstreamMs != null ? number.format(summary.upstreamMs) + ' ms' : null, '7ch')}
        {@render metric('uptime', summary?.uptimeSeconds != null ? uptime(summary.uptimeSeconds) : null, '10ch')}
        {@render metric('version', summary?.version, '5ch')}
        {@render metric('requests', summary?.requests != null ? number.format(summary.requests) : null, '7ch')}
      </dl>
      <details bind:open={expanded}>
        <summary>
          <span class="chevron"><FluentIcon name="ChevronRight" size={13} /></span>
          {t('sourceHealth.response')}
        </summary>
        {#if expanded}
          {#if loading}
            <SkeletonText {loading} width="65%">{''}</SkeletonText>
          {:else}
            <pre>{text || t('sourceHealth.empty')}</pre>
          {/if}
        {/if}
      </details>
    {/if}
  </div>
</ContentDialog>

<style>
  .heading { display: flex; align-items: center; gap: 10px; min-width: 0; color: var(--accent); }
  .heading div { min-width: 0; }
  h2, .heading span { margin: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  h2 { color: var(--text-primary); font-size: 14px; line-height: 1.4; font-weight: 600; outline: none; }
  .heading span, dt { display: block; font-size: 12px; line-height: 1.4; color: var(--text-secondary); }
  .report { font-variant-numeric: tabular-nums; font-size: 13px; line-height: 1.4; }
  .status {
    display: flex; gap: 9px; align-items: center; padding: 11px 12px;
    background: var(--control-fill); border-radius: var(--radius-md);
  }
  .status strong { font-weight: 600; flex: 1; }
  .code { color: var(--text-secondary); font-size: 12px; }
  .verify { margin-top: 12px; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--text-secondary); }
  [data-state="operational"] .dot { background: var(--success-color, #22b96b); }
  [data-state="degraded"] .dot { background: var(--warning-color, #e6a23b); }
  [data-state="unavailable"] .dot, [data-state="failed"] .dot { background: var(--danger-color); }
  dl { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 120px), 1fr)); gap: 14px; margin: 16px 4px; }
  dd { margin: 3px 0 0; font-weight: 600; overflow-wrap: anywhere; }
  .error { margin: 12px 4px 0; overflow-wrap: anywhere; color: var(--text-secondary); user-select: text; }
  details { border-top: 1px solid var(--border-subtle); }
  summary { display: flex; gap: 7px; align-items: center; padding: 12px 4px 2px; cursor: pointer; color: var(--text-secondary); }
  summary:hover, summary:focus-visible { color: var(--text-primary); }
  summary::-webkit-details-marker { display: none; }
  .chevron { display: inline-flex; transition: transform var(--transition-normal); }
  details[open] .chevron { transform: rotate(90deg); }
  pre {
    white-space: pre-wrap; overflow-wrap: anywhere; margin: 10px 0 0; padding: 12px;
    border-radius: var(--radius-md); background: var(--control-fill); user-select: text;
    font: 12px/1.55 Consolas, monospace;
  }
  @media (prefers-reduced-motion: reduce) { .chevron { transition: none; } }
</style>
