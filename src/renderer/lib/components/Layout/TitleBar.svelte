<script lang="ts">
  import { themeStore } from '../../state/themeStore.svelte';
  import { settingsStore } from '../../state/settingsStore.svelte';
  import { uiStore } from '../../state/uiStore.svelte';
  import { libraryStore } from '../../state/libraryStore.svelte';
  import WindowControls from './WindowControls.svelte';
  import { t } from '../../i18n';
  import { revealThemeFrom } from '../../utils/themeTransition';
  import FluentIcon from '../Icons/FluentIcon.svelte';
  import TranscriptionStatus from './TranscriptionStatus.svelte';

  function toggleTheme(event: MouseEvent) {
    void revealThemeFrom(event.currentTarget as HTMLButtonElement, () => {
      settingsStore.update('theme', themeStore.isDark ? 'Light' : 'Dark');
    });
  }

  function openAbout() {
    uiStore.activeTab = 'about';
  }

  function openUpdate() {
    uiStore.openDialog('update');
  }
</script>

<header class="titlebar" data-tauri-drag-region>
  <div class="titlebar-drag" data-tauri-drag-region>
    <!-- App Brand -->
    <div class="brand" data-tauri-drag-region>
      <img src="./logo-fill.svg" alt="Logo" class="app-icon" data-tauri-drag-region />
      <span class="app-name" data-tauri-drag-region>{t('titleBar.appName')}</span>
    </div>
    <TranscriptionStatus />
  </div>

  <!-- Non-draggable Controls Area -->
  <div class="titlebar-actions">
    <!-- Update Download Icon Button -->
    {#if settingsStore.updateAvailable}
      <button
        class="action-btn icon-btn update-btn theme-ghost-button color-accent"
        onclick={openUpdate}
        title={t('titleBar.updateTooltip', { version: settingsStore.latestVersion })}
        aria-label={t('titleBar.updateAvailable')}
      >
        <FluentIcon name="ArrowDownload" filled size={15} />
      </button>
    {/if}

    {#if libraryStore.hasFileIssues}
      <button
        type="button"
        class="action-btn icon-btn file-issues-btn theme-ghost-button color-warning"
        onclick={() => uiStore.openDialog('fileIssues')}
        title={t('fileIssues.warningTooltip', { count: libraryStore.fileIssues.length })}
        aria-label={t('fileIssues.warningTooltip', { count: libraryStore.fileIssues.length })}
      >
        <FluentIcon name="Warning" filled size={14} />
      </button>
    {/if}

    <!-- Theme Toggle -->
    <button
      class="action-btn icon-btn theme-ghost-button"
      onclick={toggleTheme}
      title={themeStore.isDark ? t('titleBar.toggleLightMode') : t('titleBar.toggleDarkMode')}
      aria-label={themeStore.isDark ? t('titleBar.toggleLightMode') : t('titleBar.toggleDarkMode')}
    >
      <FluentIcon name="Moon" filled isDark={themeStore.isDark} size={14} />
    </button>

    <!-- About -->
    <button
      class="action-btn icon-btn theme-ghost-button"
      onclick={openAbout}
      title={t('titleBar.aboutAndLicenses')}
    >
      <FluentIcon name="Info" filled size={14} />
    </button>

    <WindowControls />
  </div>
</header>

<style>
  .titlebar {
    height: var(--titlebar-height);
    background: var(--bg-app, #000000);
    display: flex;
    align-items: center;
    justify-content: space-between;
    user-select: none;
    z-index: 1000;
    position: relative;
  }

  .titlebar-drag {
    flex: 1;
    height: 100%;
    display: flex;
    align-items: center;
    padding-left: 14px;
    gap: 32px;
    -webkit-app-region: drag;
    min-width: 0;
    font-size: 12.5px;
    font-weight: 600;
    letter-spacing: -0.01em;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .app-icon {
    width: 18px;
    height: 18px;
    object-fit: contain;
  }

  .app-name {
    color: var(--text-primary);
  }

  .titlebar-actions {
    display: flex;
    align-items: center;
    height: 100%;
    -webkit-app-region: no-drag;
  }

  .action-btn {
    height: 100%;
    padding: 0 10px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 12px;
  }

  .action-btn.icon-btn {
    width: 44px;
    flex-shrink: 0;
    padding: 0;
  }
</style>
