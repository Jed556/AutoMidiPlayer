<script lang="ts">
  import FluentIcon from '../Icons/FluentIcon.svelte';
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
    <button onclick={openSongs}>{t('tracks.songsLink')}</button>
  {:else if part === '{discover}'}
    <button onclick={() => uiStore.activeTab = 'discover'}>{t('nav.discover')}</button>
  {:else if part === '{sources}'}
    <button onclick={() => uiStore.openMidiSourceSettings()}>{t('settings.midiSources')}</button>
  {:else}
    {part}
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
  button { background: none; border: 0; padding: 0; font: inherit; color: var(--text-secondary); text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
  button:hover, button:focus-visible { color: var(--accent-color); }
</style>
