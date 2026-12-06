<script lang="ts">
  import { api } from '../../backend';
  import { t } from '../../i18n';
  import { tooltip } from '../../actions/tooltip';
  import FluentIcon from '../Icons/FluentIcon.svelte';

  let { url }: { url: string } = $props();
  let connected = $state<boolean | null>(null);
  $effect(() => {
    let current = true;
    connected = null;
    api.onlineMidi.checkConnection(url).then(
      () => { if (current) connected = true; },
      () => { if (current) connected = false; },
    );
    return () => { current = false; };
  });
</script>

{#if connected !== null}
  {@const label = t(connected ? 'settings.sourceConnected' : 'settings.sourceDisconnected')}
  <span class="connection" use:tooltip={label}>
    <FluentIcon name={connected ? 'PlugConnected24' : 'PlugDisconnected24'} size={13} />
    <span class="tag-label">{t(connected ? 'systemInfo.connected' : 'systemInfo.disconnected')}</span>
  </span>
{/if}

<style>
  .connection { display: inline-flex; align-items: center; gap: 4px; font-size: 12px; line-height: 1; }
  .tag-label { text-box: trim-both cap alphabetic; }
</style>
