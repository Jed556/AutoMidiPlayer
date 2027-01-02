<script lang="ts">
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import SettingsPathText from '../Text/SettingsPathText.svelte';
  import InlineLink from './InlineLink.svelte';
  import { t } from '../../i18n';
  import { ALL_SONGS_PLAYLIST_ID, libraryStore } from '../../state/libraryStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';

  let { icon, title, description }: { icon: string; title: string; description: string } = $props();

  function openSongs() {
    libraryStore.selectedPlaylistId = ALL_SONGS_PLAYLIST_ID;
    uiStore.activeTab = 'songs';
  }
</script>

{#snippet hintPart(part: string)}
  {#if part === '{songs}'}
    <InlineLink onclick={openSongs}>{t('tracks.songsLink')}</InlineLink>
  {:else if part === '{discover}'}
    <InlineLink onclick={() => uiStore.activeTab = 'discover'}>{t('nav.discover')}</InlineLink>
  {:else if part === '{sources}'}
    <InlineLink onclick={() => uiStore.openMidiSourceSettings()}>{t('settings.midiSources')}</InlineLink>
  {:else}
    <SettingsPathText text={part} />
  {/if}
{/snippet}

<div class="view-empty-state">
  <FluentIcon name={icon} size={48} class="state-icon" />
  <h3>{title}</h3>
  <p>{#each description.split(/(\{songs\}|\{discover\}|\{sources\})/) as part}{@render hintPart(part)}{/each}</p>
</div>

<style>
  .view-empty-state { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; padding: 16px; color: var(--text-tertiary); text-align: center; }
  .view-empty-state :global(.state-icon) { opacity: .3; }
  h3 { margin: 0; font-size: 16px; font-weight: 600; }
  p { margin: 0; font-size: 13px; }
</style>
