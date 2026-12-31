<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { on } from 'svelte/events';
  import { telemetry } from './lib/infrastructure/telemetry';
  import { logger } from './lib/infrastructure/logger';
  import { startRuntime } from './lib/backend/startupGate';
  import { startupProgress, nativeStartupProgress } from './lib/backend/startupProgress';
  import { discoveryPreviewStore } from './lib/state/discoveryPreviewStore.svelte';
  import { libraryStore } from './lib/state/libraryStore.svelte';
  import { midiInputStore } from './lib/state/midiInputStore.svelte';
  import { playbackStore } from './lib/state/playbackStore.svelte';
  import { scheduledPlaybackStore } from './lib/state/scheduledPlaybackStore.svelte';
  import { uiStore } from './lib/state/uiStore.svelte';
  import { themeStore } from './lib/state/themeStore.svelte';
  import { animationStore } from './lib/state/animationStore.svelte';
  import { notificationCenter } from './lib/ui/notificationCenter.svelte';
  import { settingsStore } from './lib/state/settingsStore.svelte';
  import { updateStore } from './lib/state/updateStore.svelte';
  import { t } from './lib/i18n';
  import { api, isTauri } from './lib/backend';
  import { connectMediaControls } from './lib/backend/mediaControls';
  import { createWindowCloseHandler } from './lib/backend/windowClose';

  // Layout components
  import TitleBar from './lib/components/Layout/TitleBar.svelte';
  import StartupScreen from './lib/components/Setup/StartupScreen.svelte';
  import OnboardingScreen from './lib/components/Setup/OnboardingScreen.svelte';
  import NavigationDrawer from './lib/components/Layout/NavigationDrawer.svelte';
  import GameSelectorPopup from './lib/components/Games/GameSelectorPopup.svelte';
  import PlayerControlPanel from './lib/components/Playback/PlayerControlPanel.svelte';
  import ToastContainer from './lib/components/Feedback/ToastContainer.svelte';
  import TooltipHost from './lib/components/Feedback/TooltipHost.svelte';
  import DialogHost from './lib/components/Dialogs/DialogHost.svelte';
  import { handleAppContextMenu } from './lib/utils/contextMenu';
  import { handleInstantWheel } from './lib/utils/instantWheel';
  import type { HotkeyBinding } from '$shared/types/settings';
  import { hotkeyBindingFromEvent } from '$shared/utils/hotkeyBindings';
  import { controlUsesKey, sameHotkey } from './lib/utils/inAppHotkeys';
  import { viewEntrance } from './lib/utils/transitions';
  import { converterStore } from './lib/state/converterStore.svelte';
  import { createDropRouter, filterAudioPaths, filterMidiFilePaths, resolveDropTargetPlaylistId } from './lib/utils/midiImport';
  import { importMidiFilesWithFeedback } from './lib/utils/playlistActions';
  import FluentIcon from './lib/components/Icons/FluentIcon.svelte';

  // Load only the current view; Studio and other tools load when opened.
  import { loadView } from './lib/views/viewLoader';

  let startupStatus = $state('startup.settings');
  let startupReady = $state(false);
  let showStartup = $state(true);
  let showOnboarding = $state(false);
  let onboardingReady = $state(false);
  let finishingSetup = $state(false);
  let startingNativeRuntime = $state(false);
  let clearingAppData = $state(false);
  let splashEntered: (() => void) | undefined;

  // Leave native wheel scrolling on the compositor unless the user opts out.
  $effect(() => {
    if (!settingsStore.settings.smoothScrolling) {
      return on(document, 'wheel', handleInstantWheel, { passive: false });
    }
  });

  async function initializeRuntime() {
    telemetry.init();
    // The update store owns network failures and notifications. A slow release
    // check must not hold the splash open once local startup is finished.
    if (settingsStore.settings.autoCheckUpdates) void updateStore.checkForUpdates(false);
    await playbackStore.initialize(status => {
      startupStatus = status;
      void logger.info(`Startup stage: ${status}`, 'startup');
    }, runInAppHotkey);
    await midiInputStore.init();
    startupStatus = 'startup.view';
    await loadView(currentTab);
    if (updateStore.isCheckingUpdate) startupStatus = 'startup.updates';
    await api.updates.complete().catch(error => console.warn('Could not clear update resume state:', error));
    startupReady = true;
  }

  async function finishSetup(setup: () => Promise<void>) {
    finishingSetup = true;
    startingNativeRuntime = true;
    startupStatus = 'startup.settings';
    startupProgress.beginStartup();
    const entered = new Promise<void>(resolve => { splashEntered = resolve; });
    showStartup = true;
    try {
      await entered;
      await startRuntime(stage => {
        startupProgress.advanceStartup(nativeStartupProgress[stage] ?? 2);
        startupStatus = 'startup.player';
      });
      startingNativeRuntime = false;
      startupStatus = 'startup.settings';
      settingsStore.suspendHotkeys();
      await settingsStore.refreshAutoCorrectLayouts(settingsStore.settings.autoCorrectThreshold);
      await setup();
      await initializeRuntime();
      libraryStore.selectedPlaylistId = 'songs';
      uiStore.activeTab = 'songs';
      uiStore.tabHistory = ['songs'];
      uiStore.tabHistoryIndex = 0;
      showOnboarding = false;
      onboardingReady = false;
      settingsStore.resumeHotkeys();
    } catch (error) {
      showStartup = false;
      throw error;
    } finally {
      finishingSetup = false;
      startingNativeRuntime = false;
      splashEntered = undefined;
    }
  }

  async function clearAppData() {
    if (clearingAppData || updateStore.isApplyingUpdate) return;
    clearingAppData = true;
    startupStatus = 'startup.clearingData';
    startupProgress.beginStartup();
    const entered = new Promise<void>(resolve => { splashEntered = resolve; });
    showStartup = true;
    try {
      await entered;
      // Stop persistence effects and unmount views before draining their writes.
      startupReady = false;
      await tick();
      settingsStore.suspendHotkeys();
      updateStore.configureTimer({ ...settingsStore.settings, autoCheckUpdates: false });
      await scheduledPlaybackStore.cancelAndWait();
      discoveryPreviewStore.stop();
      await converterStore.transport.pause();
      await playbackStore.stop();
      await playbackStore.flushPersistence().catch(error => console.warn('Unable to flush data before clearing:', error));
      await api.settings.clearAppData();
      localStorage.clear();
      sessionStorage.clear();
    } catch (error) {
      // A partial reset still needs fresh stores. Surface the failure after reload.
      sessionStorage.setItem('appDataResetError', String(error));
    } finally {
      window.location.reload();
    }
  }

  // Native media sessions work even when the window is minimized or unfocused.
  // Publish progress once per second instead of on every engine/UI frame.
  const mediaPositionSeconds = $derived(Math.floor(playbackStore.currentTimeSeconds));
  $effect(() => {
    if (!isTauri || !startupReady || showOnboarding || clearingAppData || updateStore.isApplyingUpdate) return;
    const song = playbackStore.activeSong;
    void api.playback.syncMediaControls({
      title: song?.title ?? '',
      artist: song?.artist ?? '',
      album: song?.album ?? '',
      coverUrl: song?.coverArtUrl?.trim() || undefined,
      durationSeconds: song ? playbackStore.durationSeconds : 0,
      positionSeconds: mediaPositionSeconds,
      status: playbackStore.status,
      volume: playbackStore.volume,
    }).catch(error => console.error('Unable to sync system media controls:', error));
  });

  $effect(() => {
    if (!isTauri || !startupReady || showOnboarding || clearingAppData || updateStore.isApplyingUpdate) return;
    return connectMediaControls(api.playback,
      command => playbackStore.handleMediaControl(command),
      error => console.error('Unable to handle system media control:', error));
  });

  $effect(() => {
    if (!isTauri || !startupReady || showStartup || showOnboarding || clearingAppData || updateStore.isApplyingUpdate) return;
    let disposed = false;
    let draining = false;

    const drainPendingDeepLinks = async () => {
      if (disposed || draining) return;
      draining = true;
      try {
        const urls = await api.onlineMidi.takePendingDeepLinks();
        if (disposed || !urls.length) return;
        if (uiStore.activeDialog) uiStore.closeDialog();
        uiStore.gameSelectorOpen = false;
        for (const url of urls) {
          uiStore.requestAddMidiSource(url);
        }
      } catch (error) {
        console.error('Unable to process deep link:', error);
      } finally {
        draining = false;
      }
    };

    const stopListening = api.onlineMidi.onDeepLinkAddSource(() => {
      void drainPendingDeepLinks();
    });
    void drainPendingDeepLinks();

    return () => {
      disposed = true;
      stopListening();
    };
  });

  $effect(() => {
    if (showOnboarding && settingsStore.settings.onboardingCompleted) {
      libraryStore.selectedPlaylistId = 'songs';
      uiStore.activeTab = 'songs';
      uiStore.tabHistory = ['songs'];
      uiStore.tabHistoryIndex = 0;
    }
  });

  $effect(() => {
    if (!startupReady || clearingAppData || updateStore.isApplyingUpdate) return;
    uiStore.persistPreferences(libraryStore.selectedPlaylistId);
  });

  $effect(() => {
    if (!settingsStore.isMacOS || !startupReady || showStartup || showOnboarding || clearingAppData) return;
    return on(window, 'focus', () => void playbackStore.refreshMacosPermissions('focus'));
  });

  $effect(() => {
    if (!startupReady || clearingAppData || updateStore.isApplyingUpdate) return;
    playbackStore.status;
    playbackStore.persistSession(untrack(() => playbackStore.currentTimeSeconds));
  });

  // Windows can expose the client area for a frame while WebView2 catches up.
  // Match the outermost screen on theme and screen changes, never during a drag.
  $effect(() => {
    const player = startupReady && !showStartup && !showOnboarding;
    const root = document.documentElement;
    root.classList.toggle('player-ready', player);
    if (!isTauri || !settingsStore.isWindows) return;
    themeStore.isDark;
    const color = getComputedStyle(root).getPropertyValue('--window-bg').trim();
    if (color) void api.window.setBackgroundColor(color).catch(console.warn);
  });

  $effect(() => {
    const title = playbackStore.windowTitle;
    if (typeof document !== 'undefined') {
      document.title = title;
    }
    if (isTauri) {
      void api.window.setTitle(title).catch(() => {});
    }
  });

  async function flushSession() {
    if (!startupReady || clearingAppData || updateStore.isApplyingUpdate) return;
    uiStore.persistPreferences(libraryStore.selectedPlaylistId);
    await playbackStore.flushPersistence();
  }

  $effect(() => {
    if (startupReady && playbackStore.activeSong) {
      // The same song can switch between a melody keyboard and chord pads.
      void playbackStore.syncPitchSettings().catch(error => console.error('Unable to apply pitch settings:', error));
    }
  });

  $effect(() => {
    if (updateStore.isApplyingUpdate) {
      showStartup = true;
      settingsStore.suspendHotkeys();
      return () => settingsStore.resumeHotkeys();
    }
  });

  onMount(() => {
    let disposed = false;
    let removeCloseListener: (() => void) | undefined;

    if (isTauri) {
      void import('@tauri-apps/api/window').then(async ({ getCurrentWindow }) => {
        const appWindow = getCurrentWindow();
        const unlisten = await appWindow.onCloseRequested(createWindowCloseHandler(
          api.window,
          flushSession,
          error => notificationCenter.error('Unable to save session', String(error)),
        ));
        if (disposed) unlisten();
        else removeCloseListener = unlisten;
      }).catch(error => console.error('Unable to register session close handler:', error));
    }

    // Checkpoint the playhead without writing to SQLite on every animation frame.
    const checkpoint = setInterval(() => {
      if (startupReady && !clearingAppData && !updateStore.isApplyingUpdate) playbackStore.persistSession(playbackStore.currentTimeSeconds);
    }, 5000);
    const saveOnHide = () => {
      if (document.hidden) void flushSession().catch(console.error);
    };
    document.addEventListener('visibilitychange', saveOnHide);

    async function initialize() {
      themeStore.init();
      await Promise.all([animationStore.init(), settingsStore.init()]);
      if (disposed) return;
      const resetError = sessionStorage.getItem('appDataResetError');
      sessionStorage.removeItem('appDataResetError');
      if (resetError) notificationCenter.error(t('dialogs.resetFailed'), resetError);
      showOnboarding = !settingsStore.settings.onboardingCompleted;
      if (showOnboarding) {
        onboardingReady = true;
        return;
      }
      await initializeRuntime();
    }

    // Paint the loading screen before beginning initialization.
    const startupFrame = requestAnimationFrame(() => {
      void initialize().catch((error) => {
        console.error('App initialization failed:', error);
        if (!disposed) {
          startupReady = true;
          notificationCenter.error(t('common.error'), String(error));
        }
      });
    });

    // 3. Listen for focused shortcuts and navigation.
    window.addEventListener('keydown', handleGlobalKeydown);
    window.addEventListener('mouseup', handleGlobalMouseUp);
    window.addEventListener('auxclick', handleGlobalAuxClick);
    window.addEventListener('contextmenu', handleAppContextMenu);

    const handleWindowResize = () => {
      uiStore.updateWindowWidth(window.innerWidth);
    };
    window.addEventListener('resize', handleWindowResize);
    uiStore.updateWindowWidth(window.innerWidth);

    // 4. Listen to Electron window app-command navigation events (WM_APPCOMMAND)
    const unbindBack = window.api?.window?.onNavigateBack?.(() => {
      uiStore.goBack();
    });
    const unbindForward = window.api?.window?.onNavigateForward?.(() => {
      uiStore.goForward();
    });

    return () => {
      disposed = true;
      playbackStore.disposeListeners();
      playbackStore.stopSoundFontMonitoring();
      cancelAnimationFrame(startupFrame);
      clearInterval(checkpoint);
      document.removeEventListener('visibilitychange', saveOnHide);
      removeCloseListener?.();
      window.removeEventListener('keydown', handleGlobalKeydown);
      window.removeEventListener('mouseup', handleGlobalMouseUp);
      window.removeEventListener('auxclick', handleGlobalAuxClick);
      window.removeEventListener('contextmenu', handleAppContextMenu);
      window.removeEventListener('resize', handleWindowResize);
      unbindBack?.();
      unbindForward?.();
    };
  });

  function handleGlobalMouseUp(e: MouseEvent) {
    if (showStartup || showOnboarding) return;
    if (e.button === 3) {
      // Mouse Back button (XButton1)
      e.preventDefault();
      e.stopPropagation();
      uiStore.goBack();
    } else if (e.button === 4) {
      // Mouse Forward button (XButton2)
      e.preventDefault();
      e.stopPropagation();
      uiStore.goForward();
    }
  }

  function handleGlobalAuxClick(e: MouseEvent) {
    if (showStartup || showOnboarding) return;
    if (e.button === 3 || e.button === 4) {
      e.preventDefault();
      e.stopPropagation();
    }
  }

  async function runInAppHotkey(action: HotkeyBinding['action']) {
    const preview = converterStore.mainPreview;
    switch (action) {
      case 'PlayPause':
        if (preview) return preview.togglePlay();
        if (!playbackStore.isPlaying && discoveryPreviewStore.hasPreview) discoveryPreviewStore.stop();
        return playbackStore.togglePlay();
      case 'Next':
      case 'Previous':
        if (uiStore.activeTab === 'converter') {
          preview?.seek(action === 'Next' ? preview.durationSeconds : 0, { immediate: true });
          return;
        }
        return action === 'Next' ? playbackStore.nextTrack() : playbackStore.prevTrack();
      case 'SpeedUp':
      case 'SpeedDown':
        if (uiStore.activeTab === 'converter') return preview?.stepSpeed(action === 'SpeedUp' ? 0.1 : -0.1);
        return action === 'SpeedUp' ? playbackStore.increaseSpeed() : playbackStore.decreaseSpeed();
      case 'Panic':
        discoveryPreviewStore.stop();
        await Promise.all([api.playback.panicStop(), playbackStore.stop(), converterStore.transport.pause()]);
    }
  }

  function handleGlobalKeydown(e: KeyboardEvent) {
    if (updateStore.isApplyingUpdate) {
      if (e.key === 'F5' || (e.ctrlKey && e.key.toLowerCase() === 'r')) e.preventDefault();
      return;
    }
    if (showStartup || showOnboarding || uiStore.activeDialog === 'accessibility' || uiStore.activeDialog === 'accentColor' ||
        settingsStore.hotkeysSuspended || e.defaultPrevented || e.isComposing || !document.hasFocus()) return;

    const settings = settingsStore.settings;
    const pressed = hotkeyBindingFromEvent(e);
    const navigate = e.altKey && !e.ctrlKey && !e.metaKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight');
    const reload = e.key === 'F5' || (e.ctrlKey && (e.key === 'r' || e.key === 'R'));
    if (pressed && !uiStore.activeDialog && !uiStore.gameSelectorOpen && !controlUsesKey(document.activeElement, e.key)) {
      // A native shortcut can also reach the focused WebView. Handle it only once.
      if (settings.hotkeysEnabled && settings.hotkeys.some(binding => sameHotkey(binding, pressed))) {
        e.preventDefault();
        return;
      }
      const local = settings.inAppHotkeysEnabled && settings.inAppHotkeys.find(binding => sameHotkey(binding, pressed));
      if (local) {
        e.preventDefault();
        if (!e.repeat) void runInAppHotkey(local.action).catch(console.error);
        return;
      }
      // A view can rebind a navigation key. Leave it for that view's listener.
      if ((navigate || reload) && settings.inAppHotkeysEnabled) {
        const keys = uiStore.activeTab === 'sheet' ? settings.sheetHotkeys
          : uiStore.activeTab === 'studio' || uiStore.activeTab === 'converter' ? settings.pianoRollHotkeys : undefined;
        if (keys?.some(binding => sameHotkey(binding, pressed))) return;
      }
    }

    if (navigate) {
      e.preventDefault();
      if (e.key === 'ArrowLeft') uiStore.goBack();
      else uiStore.goForward();
    } else if (reload) {
      e.preventDefault();
      void flushSession().then(() => window.location.reload()).catch(error => {
        notificationCenter.error('Unable to save session', String(error));
      });
    }
  }

  let currentTab = $derived((uiStore.activeTab || 'songs').toLowerCase());
  let renderedView = $state<{
    tab: string;
    view?: Awaited<ReturnType<typeof loadView>>;
    error?: string;
  } | null>(null);

  $effect(() => {
    if (!startupReady) return;
    const tab = currentTab;
    let cancelled = false;

    void loadView(tab).then(
      view => { if (!cancelled) renderedView = { tab, view }; },
      error => { if (!cancelled) renderedView = { tab, error: String(error) }; },
    );

    // A slower import must not replace a more recently requested destination.
    return () => { cancelled = true; };
  });

  const routeDrop = createDropRouter();
  let isMidiDragActive = $state(false);
  let isAudioDragActive = $state(false);
  let dragHoveredPlaylistId = $state<string | null>(null);
  let dropTargetPlaylistId = $derived(resolveDropTargetPlaylistId({
    activeTab: currentTab,
    selectedPlaylistId: libraryStore.selectedPlaylistId,
    hoveredPlaylistId: dragHoveredPlaylistId,
  }));
  let dropTargetPlaylist = $derived(
    dropTargetPlaylistId
      ? libraryStore.playlists.find((playlist) => playlist.id === dropTargetPlaylistId) ?? null
      : null
  );

  function findHoveredPlaylistId(position?: { x: number; y: number }): string | null {
    if (!position || typeof document === 'undefined') return null;
    const scale = window.devicePixelRatio || 1;
    const el = document.elementFromPoint(position.x / scale, position.y / scale);
    return el?.closest<HTMLElement>('[data-playlist-id]')?.dataset.playlistId ?? null;
  }

  function handleDroppedPaths(
    origin: 'native' | 'webview',
    paths: readonly string[] | undefined,
    position?: { x: number; y: number },
  ) {
    const hoveredId = findHoveredPlaylistId(position) ?? dragHoveredPlaylistId;
    isMidiDragActive = isAudioDragActive = false;
    dragHoveredPlaylistId = null;
    const { songs, audio } = routeDrop(paths, origin);
    // Opening Converter changes the active tab. Resolve the playlist first.

    const targetPlaylistId = resolveDropTargetPlaylistId({
      activeTab: uiStore.activeTab,
      selectedPlaylistId: libraryStore.selectedPlaylistId,
      hoveredPlaylistId: hoveredId,
    });
    if (songs.length) {
      void importMidiFilesWithFeedback(songs, targetPlaylistId).catch((error) => {
        notificationCenter.error(t('common.error'), String(error));
      });
    }
    if (audio.length) void converterStore.importAudio(audio);
  }

  $effect(() => {
    if (!isTauri || !startupReady || showOnboarding || clearingAppData || updateStore.isApplyingUpdate) {
      isMidiDragActive = isAudioDragActive = false;
      dragHoveredPlaylistId = null;
      return;
    }

    let disposed = false;
    let unlistenDragDrop: (() => void) | undefined;
    let unlistenNativeFileDrop: (() => void) | undefined;

    void Promise.all([
      import('@tauri-apps/api/webview').then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((event) => {
          if (disposed) return;
          const payload = event.payload;
          if (payload.type === 'enter') {
            isAudioDragActive = filterAudioPaths(payload.paths).length > 0;
            const midiPaths = filterMidiFilePaths(payload.paths);
            if (midiPaths.length > 0) {
              isMidiDragActive = true;
              dragHoveredPlaylistId = findHoveredPlaylistId(payload.position);
            } else {
              isMidiDragActive = false;
              dragHoveredPlaylistId = null;
            }
          } else if (payload.type === 'over') {
            if (isMidiDragActive) {
              dragHoveredPlaylistId = findHoveredPlaylistId(payload.position);
            }
          } else if (payload.type === 'leave') {
            isMidiDragActive = isAudioDragActive = false;
            dragHoveredPlaylistId = null;
          } else if (payload.type === 'drop') {
            handleDroppedPaths('webview', payload.paths, payload.position);
          }
        })
      ),
      import('@tauri-apps/api/event').then(({ listen }) =>
        listen<{ paths: string[]; position?: { x: number; y: number } }>('window:file-drop', (event) => {
          if (disposed) return;
          handleDroppedPaths('native', event.payload?.paths, event.payload?.position);
        })
      ),
    ]).then(([stopDragDrop, stopNativeFileDrop]) => {
      if (disposed) {
        stopDragDrop();
        stopNativeFileDrop();
      } else {
        unlistenDragDrop = stopDragDrop;
        unlistenNativeFileDrop = stopNativeFileDrop;
      }
    }).catch((error) => {
      console.error('Unable to register drag-drop handler:', error);
    });

    return () => {
      disposed = true;
      isMidiDragActive = isAudioDragActive = false;
      dragHoveredPlaylistId = null;
      unlistenDragDrop?.();
      unlistenNativeFileDrop?.();
    };
  });

  let isResizing = $state(false);
  let didResize = false;

  function handleResizeStart(e: MouseEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    didResize = false;
    isResizing = true;
    document.body.classList.add('col-resizing');

    const startX = e.clientX;
    const startWidth = uiStore.libraryWidth;
    const maxW = uiStore.isSmallScreen ? 280 : 385;

    function onMouseMove(moveEvent: MouseEvent) {
      const delta = moveEvent.clientX - startX;
      if (!didResize && Math.abs(delta) < 3) return;
      didResize = true;
      let target = startWidth + delta;
      if (target < 150) {
        uiStore.setLibraryWidth(80);
      } else {
        uiStore.setLibraryWidth(Math.min(Math.max(target, 220), maxW));
      }
    }

    function onMouseUp() {
      isResizing = false;
      document.body.classList.remove('col-resizing');
      window.removeEventListener('mousemove', onMouseMove);
      window.removeEventListener('mouseup', onMouseUp);
    }

    window.addEventListener('mousemove', onMouseMove);
    window.addEventListener('mouseup', onMouseUp);
  }

  function handleResizeClick() {
    if (!didResize) uiStore.toggleLibraryExpanded();
  }
</script>

{#if showStartup}
  <StartupScreen
    status={updateStore.isApplyingUpdate ? `startup.${updateStore.progress.phase}Update` : startupStatus}
    progress={updateStore.isApplyingUpdate ? updateStore.progress.progress : startingNativeRuntime ? 0 : undefined}
    entering={updateStore.isApplyingUpdate || finishingSetup || clearingAppData}
    finished={(startupReady || (onboardingReady && !finishingSetup)) && !clearingAppData && !updateStore.isApplyingUpdate}
    onentered={() => { if (finishingSetup || clearingAppData) splashEntered?.(); else updateStore.onSplashEntered(); }}
    onfinished={() => { if (!updateStore.isApplyingUpdate) showStartup = false; }}
  />
{/if}

{#if onboardingReady && showOnboarding && !updateStore.isApplyingUpdate}
  <OnboardingScreen onfinished={finishSetup} />
{/if}

{#if startupReady}
<div class="app-root" inert={showStartup || showOnboarding || uiStore.activeDialog === 'accentColor'}>
  <!-- Frameless Title Bar -->
  <TitleBar />

  <!-- Main Application Body -->
  <div class="app-main" style="--sidebar-width: {uiStore.libraryWidth}px;">
    <!-- Adjustable Left Navigation Drawer -->
    <NavigationDrawer isResizing={isResizing} />

    <!-- Drag Resize Divider Handle with VS Code-style 3 dots -->
    <div
      class={['library-resizer', { 'is-resizing': isResizing }]}
      onmousedown={handleResizeStart}
      onclick={handleResizeClick}
      onkeydown={(event) => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault();
          event.stopPropagation();
          uiStore.toggleLibraryExpanded();
        }
      }}
      title="Drag / click to resize"
      role="button"
      tabindex="0"
      aria-label="Resize sidebar"
      data-tooltip-position="right"
      data-tooltip-follow="false"
    >
      <div class="resizer-line"></div>
      <div class="resizer-dots" aria-hidden="true">
        <span class="resizer-dot"></span>
        <span class="resizer-dot"></span>
        <span class="resizer-dot"></span>
      </div>
    </div>

    <!-- Active Game Selector Popup Flyout -->
    <GameSelectorPopup />

    <!-- Active View Area with Centralized Entrance Transition -->
    <main class={['view-viewport', {
      'split-view': renderedView?.tab === 'studio' || renderedView?.tab === 'converter' || renderedView?.tab === 'discover'
    }]}>
      {#if renderedView}
        {#key renderedView.tab}
          <div class="view-container" in:viewEntrance>
            {#if renderedView.view}
              {const View = $derived(renderedView.view.default)}
              <View />
            {:else if renderedView.error}
              <p role="alert">{t('common.error')}: {renderedView.error}</p>
            {/if}
          </div>
        {/key}
      {/if}
    </main>
  </div>

  <!-- Bottom Player Bar -->
  <PlayerControlPanel />

  {#if isMidiDragActive || isAudioDragActive}
    <div class="midi-drag-overlay" aria-hidden="true">
      <div class="midi-drag-card">
        <div class="midi-drag-icon">
          <FluentIcon name="MusicNote2" size={28} />
        </div>
        <span class="midi-drag-label">
          {#if isMidiDragActive}
            {dropTargetPlaylist
              ? t('songs.dropMidiToPlaylist', { playlist: dropTargetPlaylist.title })
              : t('songs.dropMidiToImport')}
          {/if}
          {#if isAudioDragActive}<span>{t('converter.drop')}</span>{/if}
        </span>
      </div>
    </div>
  {/if}
</div>
{/if}

{#if !showStartup}
  <!-- Setup and the player share the same dialog transitions and tooltip layer. -->
  <DialogHost onreset={clearAppData} />
  <TooltipHost pedals={playbackStore.pedals} />
  <ToastContainer />
{/if}

<style>
  .app-root {
    /* Keep all player layers below the startup screen, including the title bar. */
    isolation: isolate;
    display: flex;
    flex-direction: column;
    height: 100vh;
    width: 100vw;
    overflow: hidden;
    background: var(--bg-app, #000000);
    color: var(--text-primary);
    position: relative;
  }

  .app-main {
    display: flex;
    flex: 1;
    min-height: 0;
    position: relative;
    overflow: hidden;
    background: var(--bg-app, #000000);
    padding: 0 0 0 8px;
    gap: 0;
  }

  .library-resizer {
    width: 8px;
    height: 100%;
    cursor: col-resize;
    position: relative;
    display: flex;
    align-items: center;
    justify-content: center;
    user-select: none;
    z-index: 40;
    flex-shrink: 0;
  }

  .resizer-line {
    position: absolute;
    left: 50%;
    top: 8px;
    bottom: 8px;
    width: 2px;
    background: var(--resizer-line, rgba(255, 255, 255, 0.35));
    border-radius: 1px;
    transform: translateX(-50%) scaleY(0);
    transform-origin: center;
    opacity: 0;
    transition: transform 0.22s cubic-bezier(0.4, 0, 0.2, 1),
                opacity 0.18s ease-in 0.04s;
    pointer-events: none;
  }

  .library-resizer:hover .resizer-line,
  .library-resizer.is-resizing .resizer-line {
    transform: translateX(-50%) scaleY(1);
    opacity: 1;
    background: var(--resizer-line-hover, rgba(255, 255, 255, 0.65));
    transition: transform 0.22s cubic-bezier(0.16, 1, 0.3, 1),
                opacity 0.12s ease-out;
  }

  /* VS Code-style 3 dots centered on resize divider */
  .resizer-dots {
    position: absolute;
    top: 50%;
    left: 50%;
    transform: translate(-50%, -50%);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    pointer-events: none;
    padding: 4px 2px;
    border-radius: 4px;
    background: var(--bg-app, #000000);
    z-index: 2;
  }

  .resizer-dot {
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: var(--text-tertiary, rgba(255, 255, 255, 0.4));
    transition: background 0.15s ease, transform 0.15s ease;
  }

  .library-resizer:hover .resizer-dot {
    background: var(--text-primary, #ffffff);
    transform: scale(1.2);
  }

  .library-resizer.is-resizing .resizer-dot {
    background: var(--accent, #1DB954);
    transform: scale(1.3);
  }

  .view-viewport {
    flex: 1;
    min-width: 0;
    height: 100%;
    position: relative;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    border-radius: 8px 0 0 8px;
    background: var(--surface-color, #121212);
  }

  .view-viewport.split-view {
    background: transparent;
    border-radius: 0;
  }

  .view-container {
    width: 100%;
    height: 100%;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    flex: 1;
  }

  .midi-drag-overlay {
    position: fixed;
    inset: 0;
    z-index: 9000;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(0, 0, 0, 0.42);
    backdrop-filter: blur(4px);
    -webkit-backdrop-filter: blur(4px);
    pointer-events: none;
  }

  .midi-drag-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 24px 32px;
    border-radius: 12px;
    background: var(--bg-secondary, rgba(32, 32, 32, 0.94));
    border: 1px dashed var(--accent, #1DB954);
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.45);
    color: var(--text-primary, #ffffff);
    pointer-events: none;
  }

  .midi-drag-icon {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 52px;
    height: 52px;
    border-radius: 50%;
    background: rgba(29, 185, 84, 0.16);
    color: var(--accent, #1DB954);
    pointer-events: none;
  }

  .midi-drag-label {
    font-size: 14px;
    font-weight: 600;
    text-align: center;
    pointer-events: none;
  }
</style>
