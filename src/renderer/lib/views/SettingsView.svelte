<script lang="ts">
  import WrappingText from '../components/Text/WrappingText.svelte';
  import { onMount, tick } from 'svelte';
  import { prefersReducedMotion } from 'svelte/motion';
  import { devicePixelRatio } from 'svelte/reactivity/window';
  import { fromAction } from 'svelte/attachments';
  import { themeStore } from '../state/themeStore.svelte';
  import AccentPalette from '../components/Settings/AccentPalette.svelte';
  import { animationStore, ANIMATION_PRESETS } from '../state/animationStore.svelte';
  import { settingsStore } from '../state/settingsStore.svelte';
  import { converterStore } from '../state/converterStore.svelte';
  import { updateStore } from '../state/updateStore.svelte';
  import { uiStore } from '../state/uiStore.svelte';
  import { gameStore } from '../state/gameStore.svelte';
  import { notificationCenter } from '../ui/notificationCenter.svelte';
  import FluentIcon from '../components/Icons/FluentIcon.svelte';
  import Button from '../components/Common/Button.svelte';
  import SearchBox from '../components/Common/SearchBox.svelte';
  import OverflowText from '../components/Text/OverflowText.svelte';
  import ToggleSwitch from '../components/Common/ToggleSwitch.svelte';
  import HoldNotesControl from '../components/Playback/HoldNotesControl.svelte';
  import CustomScrollViewer from '../components/Common/CustomScrollViewer.svelte';
  import Dropdown from '../components/Common/Dropdown.svelte';
  import KeyPicker from '../components/Playback/KeyPicker.svelte';
  import Slider from '../components/Common/Slider.svelte';
  import KeyEditControl from '../components/Settings/KeyEditControl.svelte';
  import SoundFontStack from '../components/Settings/SoundFontStack.svelte';
  import SystemInfo from '../components/Settings/SystemInfo.svelte';
  import SettingsGroup from '../components/Settings/SettingsGroup.svelte';
  import StorageUsageChart from '../components/Settings/StorageUsageChart.svelte';
  import MidiSources from '../components/Settings/MidiSources.svelte';
  import TranscriptionSettings from '../components/Settings/TranscriptionSettings.svelte';
  import TranscriptionModels from '../components/Settings/TranscriptionModels.svelte';
  import { addCustom } from '../components/Converter/modelDialogs';
  import SettingReveal from '../components/Settings/SettingReveal.svelte';
  import ConversionActions from '../components/Settings/ConversionActions.svelte';
  import OverlapBehaviorPicker from '../components/Settings/OverlapBehaviorPicker.svelte';
  import { getUpdateCheckFrequencyOptions } from '../components/Settings/settingsOptions';
  import { findSettings, optionText, readSettings, type SettingEntry } from '../components/Settings/settingsSearch';
  import { PLAYBACK_SPEED_OPTIONS } from '../utils/playbackSpeeds';
  import { DEFAULT_APP_SETTINGS, DEFAULT_UI_PREFERENCES } from '$shared/defaults/settings';
  import RefreshIcon from '../components/Icons/RefreshIcon.svelte';
  import { playbackStore } from '../state/playbackStore.svelte';
  import { api } from '../backend/index';
  import { logger } from '../infrastructure/logger';
  import { telemetry } from '../infrastructure/telemetry';
  import { revealThemeFrom } from '../utils/themeTransition';
  import { t, i18n, AVAILABLE_LOCALES, type LocaleCode } from '../i18n';
  import type { HotkeyBinding, HotkeyGroup, ViewHotkeyBinding, MouseStopClickOption, ThemeMode } from '$shared/types/settings';
  import { hotkeyGroupsOverlap, sameHotkey } from '../utils/inAppHotkeys';
  import type { TransposeMode } from '$shared/types/midi';

  let rightContainerRef = $state<HTMLDivElement>();

  async function resetAllDefaults() {
    try {
      // Drain pending UI changes before resetting their preference fields.
      await playbackStore.flushPersistence();
      if (!await settingsStore.resetAllDefaults()) return;
      animationStore.setTiming(DEFAULT_UI_PREFERENCES.animationTiming, undefined, false);
      i18n.setLocale(DEFAULT_UI_PREFERENCES.locale, false);
      await playbackStore.resetAudioPreferences();
      notificationCenter.info(t('settings.toastTitleReset'), t('settings.toastResetSuccess'));
    } catch (error) {
      notificationCenter.error(t('common.error'), String(error));
    }
  }
  let cardsColumnRef = $state<HTMLDivElement>();
  const restoreInitialScroll = !uiStore.requestedSettingsSection;
  let themeControlRef: HTMLDivElement;
  let activeSectionId = $state('section-player');
  let pageWidth = $state(0);
  let isDrawerExpanded = $derived(uiStore.libraryWidth > 85);
  // Auto-clip TOC out of bounds to the left ONLY if drawer is extended on non-wide displays
  let isTocClipped = $derived(
    isDrawerExpanded && pageWidth > 0 && pageWidth < 880
  );

  // Navigation sections list for TOC
  const showDebug = import.meta.env.DEV;
  const ALL_TOC_ITEMS = [
    { id: 'section-player', icon: 'PlayCircle', labelKey: 'settings.player' },
    { id: 'section-audio', icon: 'Headphones', labelKey: 'settings.audio' },
    { id: 'section-hotkeys', icon: 'Keyboard', labelKey: 'settings.hotkeys' },
    { id: 'section-song-defaults', icon: 'MusicNote2', labelKey: 'settings.newSongDefaults' },
    { id: 'section-midi-sources', icon: 'GlobeSearch', labelKey: 'settings.midiSources' },
    { id: 'section-transcription-models', icon: 'SparkCube', labelKey: 'settings.transcriptionModels' },
    { id: 'section-midi-transcription', icon: 'Transcription', labelKey: 'converter.settings' },
    { id: 'section-style', icon: 'Color', labelKey: 'settings.style' },
    { id: 'section-system', icon: 'Settings', labelKey: 'settings.system' },
    { id: 'section-updates', icon: 'ArrowCircleUp', labelKey: 'settings.updates' },
    { id: 'section-locations', icon: 'Location', labelKey: 'settings.locations' },
    { id: 'section-storage', icon: 'FolderSync', labelKey: 'settings.storage' },
    { id: 'section-crash-reporting', icon: 'ShieldCheckmark', labelKey: 'settings.crashReporting' },
    { id: 'section-alerts', icon: 'Warning', labelKey: 'settings.alerts' }
  ];
  if (showDebug) {
    ALL_TOC_ITEMS.push({
      id: 'section-debug',
      get icon() { return settingsStore.settings.debugModeEnabled ? 'LockOpen' : 'LockClosed'; },
      labelKey: 'settings.debug'
    });
  }

  const TOC_ITEMS = ALL_TOC_ITEMS;
  let query = $state('');
  const searching = $derived(!!query.trim());
  let searchHost: HTMLDivElement;
  let navScroll = $state<HTMLDivElement>();
  let entries = $state.raw<SettingEntry[]>([]);
  let selectedResult = $state<HTMLElement>();
  const results = $derived(findSettings(entries, query));
  let navPosition: number | undefined;

  // Only maintain the index during a search. Locale, device and conditional
  // controls can change while the search field still contains a query.
  $effect(() => {
    const column = cardsColumnRef;
    if (!column || !searching) {
      entries = [];
      return;
    }
    const update = () => { entries = readSettings(column); };
    update();
    const observer = new MutationObserver(changes => {
      if (changes.some(change => !change.target.parentElement?.closest('.summary-text, .lines, svg'))) update();
    });
    observer.observe(column, { childList: true, subtree: true, characterData: true, attributeFilter: ['data-search-options'] });
    return () => observer.disconnect();
  });

  $effect.pre(() => {
    const nav = navScroll;
    if (!nav) return;
    if (searching) navPosition = nav.scrollTop;
    else if (navPosition !== undefined) {
      const restore = navPosition;
      navPosition = undefined;
      void tick().then(() => { nav.scrollTop = restore; });
    }
  });

  $effect(() => {
    void query;
    selectedResult = undefined;
    if (searching && navScroll) navScroll.scrollTop = 0;
  });

  async function goToSetting(entry: SettingEntry) {
    let target = entry.target;
    if (!target.isConnected) return;
    const group = target.closest('.sub-group-card');
    const view = group?.closest<HTMLElement>('[data-view-hotkeys]')?.dataset.viewHotkeys;
    if (view === 'pianoRollHotkeys' || view === 'sheetHotkeys') {
      if (settingsStore.settings.inAppHotkeysEnabled) {
        expandedShortcuts[view] = true;
        await tick();
      } else {
        target = target.closest('.hotkey-group')?.querySelector<HTMLElement>('.hotkey-header') ?? target;
      }
    } else if (group && !target.matches('.sub-group-header')) {
      if (entry.sectionId === 'section-system') settingsStore.isSystemInfoExpanded = true;
      if (entry.sectionId === 'section-locations') settingsStore.isGameLocationsExpanded = true;
      await tick();
    } else if (target.closest('.card-accordion:not(.expanded)')) {
      // Searching must never activate hotkeys or unlock debug controls.
      target = target.closest('.hotkey-group')?.querySelector<HTMLElement>('.hotkey-header')
        ?? document.getElementById(entry.sectionId)?.querySelector<HTMLElement>('.locked-hint-box') ?? target;
    }
    selectedResult = entry.target;
    scrollToSection(entry.sectionId, target);
  }

  function handleSearchKey(event: KeyboardEvent) {
    if (event.isComposing || !searching) return;
    const input = searchHost.querySelector('input');
    if (event.key === 'Escape') {
      query = '';
      input?.focus({ preventScroll: true });
    } else if (event.key === 'Enter' && event.target === input && results.length) {
      void goToSetting(results[0]);
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      const buttons = Array.from(navScroll?.querySelectorAll<HTMLButtonElement>('.toc-nav-item') ?? []);
      const current = buttons.indexOf(event.target as HTMLButtonElement);
      const next = current + (event.key === 'ArrowDown' ? 1 : -1);
      if (next < 0) input?.focus();
      else buttons[next]?.focus();
    } else return;
    event.preventDefault();
    event.stopPropagation();
  }

  let synthModeOptions = $derived([
    { value: 'adapted', label: t('settings.synthModeGamePreview') },
    { value: 'raw', label: t('settings.synthModeFullChromatic') }
  ]);

  let isResettingSoundFont = $state(false);

  async function handleResetSoundFont() {
    if (isResettingSoundFont) return;
    isResettingSoundFont = true;
    try {
      await playbackStore.resetSoundFont();
    } catch (e) {
      console.error('Failed to reset SoundFont:', e);
    } finally {
      setTimeout(() => {
        isResettingSoundFont = false;
      }, 600);
    }
  }

  let prevVolume = $state(1);
  function handleToggleVolumeMute() {
    if (playbackStore.volume > 0) {
      prevVolume = playbackStore.volume;
      playbackStore.setVolume(0);
    } else {
      playbackStore.setVolume(prevVolume > 0 ? prevVolume : 1);
    }
  }

  let isResettingConfigs = $state(false);
  const storageBusy = $derived(settingsStore.isClearingCache || converterStore.deletingModels);
  const deleteModelsHint = $derived.by(() => {
    if (storageBusy) return t('settings.storageClearing');
    if (!converterStore.canDeleteModels) return t('settings.modelsInUse');
    if (settingsStore.storageLoading) return t('settings.storageMeasuring');
    if (!settingsStore.storageUsage) return t('settings.storageReadError');
    return settingsStore.storageUsage.modelsBytes ? '' : t('settings.noModelsToDelete');
  });

  async function handleResetConfigs() {
    if (isResettingConfigs) return;
    const outcome = await uiStore.showActionDialog({
      title: t('settings.resetConfigsTitle'),
      body: t('settings.resetConfigsWarning'),
      icon: 'Warning',
      iconColor: 'var(--status-error)',
      confirmButton: { text: t('settings.resetConfigs'), variant: 'danger' },
      cancelButton: { text: t('dialogs.cancel'), variant: 'secondary' },
    });
    if (outcome !== 'Confirmed' || isResettingConfigs) return;
    isResettingConfigs = true;
    try {
      if (!await gameStore.resetConfigs()) return;
      await settingsStore.refreshAutoCorrectLayouts(settingsStore.settings.autoCorrectThreshold);
      notificationCenter.success(t('settings.resetConfigsTitle'), t('settings.resetConfigsSuccess'));
    } catch (e) {
      notificationCenter.error(t('common.error'), String(e));
    } finally {
      setTimeout(() => {
        isResettingConfigs = false;
      }, 600);
    }
  }

  // Pitch bend options (hidden for now)
  // let pitchBendOptions = $derived([
  //   { value: 'Semitone Step', label: t('settings.pitchBendSemitone') },
  //   { value: 'Continuous Quantize', label: t('settings.pitchBendContinuous') },
  //   { value: 'Ignore', label: t('settings.pitchBendIgnore') }
  // ]);

  let mouseClickOptions = $derived([
    { value: 'Disabled', label: t('settings.mouseClickDisabled') },
    { value: 'LeftClick', label: t('settings.mouseClickLeft') },
    { value: 'RightClick', label: t('settings.mouseClickRight') },
    { value: 'AnyClick', label: t('settings.mouseClickAny') }
  ]);

  let autoCleanOptions = $derived([
    { value: 'daily', label: t('settings.cleanDaily') },
    { value: 'weekly', label: t('settings.cleanWeekly') },
    { value: 'monthly', label: t('settings.cleanMonthly') },
    { value: 'never', label: t('settings.cleanNever') }
  ]);

  let maxCacheSizeOptions = $derived([
    { value: 0, label: t('settings.cacheUnlimited') },
    { value: 50, label: '50 MB' },
    { value: 100, label: '100 MB' },
    { value: 250, label: '250 MB' },
    { value: 500, label: '500 MB' },
    { value: 1000, label: '1.0 GB' },
    { value: 2000, label: '2.0 GB' },
    { value: 5000, label: '5.0 GB' }
  ]);

  let languageOptions = $derived(
    AVAILABLE_LOCALES.map(loc => ({ value: loc.code, label: loc.name }))
  );

  let themeOptions = $derived([
    { value: 'dark', label: t('settings.themeDark') },
    { value: 'light', label: t('settings.themeLight') },
    { value: 'system', label: t('settings.themeSystem') }
  ]);

  let animationTimingOptions = $derived(
    ANIMATION_PRESETS.map(p => ({
      value: p.value,
      label: p.labelKey.startsWith('settings.') ? t(p.labelKey as any) : p.labelKey
    }))
  );

  let defaultSpeedOptions = $derived(PLAYBACK_SPEED_OPTIONS.map(option =>
    option.value === 1 ? { ...option, label: t('settings.speedStandard') } : option
  ));

  let defaultTransposeOptions = $derived([
    { value: 'Smart', label: t('settings.transposeSmartDesc') },
    { value: 'Ignore', label: t('settings.transposeIgnoreDesc') },
    { value: 'Up', label: t('settings.transposeUpDesc') },
    { value: 'Down', label: t('settings.transposeDownDesc') }
  ]);

  let updateCheckFrequencyOptions = $derived(getUpdateCheckFrequencyOptions(t));

  let hotkeysListWidth = $state(0);
  let hotkeyChipsWidths = $state<Record<string, number>>({});
  const hotkeyGroups = $derived([
    { key: 'inAppHotkeys', enabled: 'inAppHotkeysEnabled', title: t('settings.inAppHotkeys'), description: t('settings.inAppHotkeysHint') },
    { key: 'hotkeys', enabled: 'hotkeysEnabled', title: t('settings.globalHotkeys'), description: t('settings.globalHotkeysHint') },
  ] as const);

  const viewHotkeys = $derived([
    { key: 'pianoRollHotkeys', title: t('settings.pianoRollHotkeys'), description: t('settings.pianoRollHotkeysHint') },
    { key: 'sheetHotkeys', title: t('settings.sheetHotkeys'), description: t('settings.sheetHotkeysHint') },
  ] as const);
  let expandedShortcuts = $state({ pianoRollHotkeys: false, sheetHotkeys: false });

  function assignHotkey(key: HotkeyGroup, updated: HotkeyBinding | ViewHotkeyBinding) {
    for (const group of [...hotkeyGroups, ...viewHotkeys]) {
      if (!hotkeyGroupsOverlap(key, group.key)) continue;
      const conflict = settingsStore.settings[group.key].find(binding =>
        (group.key !== key || binding.action !== updated.action) && sameHotkey(binding, updated));
      if (conflict) {
        notificationCenter.error(t('settings.hotkeys'), t('settings.hotkeyConflict', {
          action: t('settings.hotkey' + conflict.action), group: group.title,
        }));
        return;
      }
    }
    settingsStore.updateHotkey(key, updated);
  }

  function handleMeasureChips(action: string, width: number) {
    if (hotkeyChipsWidths[action] !== width) {
      hotkeyChipsWidths[action] = width;
    }
  }

  let maxChipsWidth = $derived.by(() => {
    const values = Object.values(hotkeyChipsWidths);
    return values.length > 0 ? Math.max(158, ...values) : 158;
  });

  let hotkeyLabelWidth = $derived.by(() => {
    if (hotkeysListWidth <= 0) return 164;
    const gap = 16;
    const columns = Math.max(1, Math.floor((hotkeysListWidth + gap) / (440 + gap)));
    const itemWidth = (hotkeysListWidth - (columns - 1) * gap) / columns;
    const overhead = 106;
    const availableForLabel = itemWidth - overhead - maxChipsWidth;
    return Math.max(0, Math.min(164, Math.floor(availableForLabel)));
  });

  let programmaticTargetSectionId: string | null = null;
  let programmaticControl: HTMLElement | undefined;
  let searchRing: HTMLDivElement;
  let highlight: { animation: Animation; control: HTMLElement } | undefined;
  let scrollReleaseTimer: ReturnType<typeof setTimeout> | null = null;
  let resizeAnchor: { card: HTMLElement; offset: number } | 'end' | undefined;
  let resizing = false;
  const sectionScrollBehavior = $derived(
    settingsStore.settings.smoothScrolling && !animationStore.isOff && !prefersReducedMotion.current ? 'smooth' : 'instant'
  );

  function releaseSectionScroll() {
    if (resizing) resizeAnchor = undefined;
    programmaticTargetSectionId = null;
    programmaticControl = undefined;
    if (scrollReleaseTimer) clearTimeout(scrollReleaseTimer);
    scrollReleaseTimer = null;
  }

  // Tracking manual input should never block native wheel scrolling.
  $effect(() => {
    const container = rightContainerRef;
    if (!container) return;
    function finishScroll() {
      if (!programmaticTargetSectionId) return;
      releaseSectionScroll();
      if (container) rememberPosition(container);
    }
    container.addEventListener('wheel', releaseSectionScroll, { passive: true });
    container.addEventListener('keydown', releaseSectionScroll);
    container.addEventListener('scrollend', finishScroll);
    return () => {
      container.removeEventListener('wheel', releaseSectionScroll);
      container.removeEventListener('keydown', releaseSectionScroll);
      container.removeEventListener('scrollend', finishScroll);
      releaseSectionScroll();
    };
  });

  function sectionTop(card: HTMLElement, container: HTMLElement) {
    const top = Math.max(0, card.offsetTop - 16);
    if (!programmaticControl?.isConnected) return top;
    const rect = programmaticControl.getBoundingClientRect();
    const y = rect.top - container.getBoundingClientRect().top + container.scrollTop;
    // Keep the section heading visible whenever the matched row fits below it.
    return y + rect.height - top <= container.clientHeight - 36 ? top : Math.max(top, y - 72);
  }

  function positionSearchRing(control: HTMLElement, container: HTMLElement) {
    const box = control.getBoundingClientRect();
    const viewport = container.getBoundingClientRect();
    const width = box.width + 12, height = box.height + 12;
    Object.assign(searchRing.style, {
      left: box.left - viewport.left + container.scrollLeft - 6 + 'px',
      top: box.top - viewport.top + container.scrollTop - 6 + 'px',
      width: width + 'px', height: height + 'px',
    });
    return `scale(${1 + 12 / width}, ${1 + 12 / height})`;
  }

  function clearSearchRing() {
    if (!highlight) return;
    highlight.animation.cancel();
    highlight = undefined;
    searchRing.hidden = true;
  }

  // Keep the selected section highlighted while scrolling past intermediate cards.
  function scrollToSection(id: string, control?: HTMLElement) {
    activeSectionId = id;
    const el = document.getElementById(id);
    if (!el || !rightContainerRef) return;

    resizeAnchor = undefined;
    programmaticTargetSectionId = id;
    programmaticControl = control;
    if (scrollReleaseTimer) clearTimeout(scrollReleaseTimer);

    const targetTop = sectionTop(el, rightContainerRef);

    rightContainerRef.scrollTo({ top: targetTop, behavior: sectionScrollBehavior });
    clearSearchRing();
    if (control) {
      // Paint the border once. Only the overlay scales, leaving the control and text untouched.
      searchRing.hidden = false;
      const end = positionSearchRing(control, rightContainerRef);
      const motion = !animationStore.isOff && !prefersReducedMotion.current;
      const fade = motion ? Math.max(300, animationStore.durationMs * 2) : 0;
      const duration = 1100 + fade;
      const animation = searchRing.animate([
        { opacity: 0.68, transform: 'none' },
        { opacity: 0.68, transform: 'none', offset: 1100 / duration, easing: 'ease-out' },
        { opacity: motion ? 0 : 0.68, transform: motion ? end : 'none' },
      ], { duration });
      highlight = { animation, control };
      animation.onfinish = () => {
        if (highlight?.animation !== animation) return;
        searchRing.hidden = true;
        highlight = undefined;
      };
    }

    // A jump to the current position won't fire scrollend.
    const releaseDelay = sectionScrollBehavior === 'smooth' ? Math.max(500, animationStore.durationMs + 250) : 40;
    scrollReleaseTimer = setTimeout(releaseSectionScroll, releaseDelay);
  }

  $effect(() => {
    const container = rightContainerRef;
    const section = uiStore.requestedSettingsSection;
    void uiStore.settingsSectionNonce;
    if (!container || !section) return;
    const frame = requestAnimationFrame(() => {
      if (uiStore.requestedSettingsSection === section) {
        uiStore.requestedSettingsSection = undefined;
      }
      scrollToSection(section);
    });
    return () => cancelAnimationFrame(frame);
  });

  // Section tops are relative to the scroll viewport. Only a layout change
  // invalidates them, so scrolling doesn't have to measure the whole page.
  const sectionTops: number[] = [];

  function rememberPosition(container: HTMLElement, scrollTop = container.scrollTop, maxScroll = container.scrollHeight - container.clientHeight) {
    if (resizing) return;
    if (maxScroll > 0 && maxScroll - scrollTop <= 1) {
      resizeAnchor = 'end';
      return;
    }
    const index = TOC_ITEMS.findIndex(item => item.id === activeSectionId);
    const card = document.getElementById(activeSectionId);
    if (!card) return;
    const top = sectionTops[index] ??= card.offsetTop;
    resizeAnchor = { card, offset: top - scrollTop };
  }

  function handleContainerScroll() {
    if (programmaticTargetSectionId || !rightContainerRef) return;

    const scrollHeight = rightContainerRef.scrollHeight;
    const clientHeight = rightContainerRef.clientHeight;
    const scrollTop = rightContainerRef.scrollTop;
    const maxScroll = scrollHeight - clientHeight;

    // If at or very close to the bottom of the container, the last item is active
    if (maxScroll > 0 && maxScroll - scrollTop < 24) {
      activeSectionId = TOC_ITEMS[TOC_ITEMS.length - 1].id;
      rememberPosition(rightContainerRef, scrollTop, maxScroll);
      return;
    }

    const scrollRatio = maxScroll > 0 ? Math.min(1, Math.max(0, scrollTop / maxScroll)) : 0;
    // Dynamic threshold: starts at 90px near the top, smoothly transitions up to 260px near the bottom
    // so small cards at the bottom properly register as active without needing an excessive empty spacer
    const threshold = scrollTop + 90 + scrollRatio * Math.min(170, clientHeight * 0.35);

    let current = TOC_ITEMS[0].id;
    for (let i = 1; i < TOC_ITEMS.length; i++) {
      const item = TOC_ITEMS[i];
      const top = sectionTops[i] ??= document.getElementById(item.id)!.offsetTop;
      if (top > threshold) break;
      current = item.id;
    }
    activeSectionId = current;
    rememberPosition(rightContainerRef, scrollTop, maxScroll);
  }

  // When controls themselves wrap (e.g. two columns become one), ease
  // the resulting jump in the card and scroll range. Keep measuring the
  // intrinsic body, independent of its animated bottom margin.
  function easeCardRows(column: HTMLElement) {
    $effect(() => {
      const duration = animationStore.durationMs * 1.25;
      if (!duration || prefersReducedMotion.current) return;
      const sizes = new Map<Element, DOMRectReadOnly>();
      const active = new Map<Element, { animation: Animation; offset: number }>();
      const observer = new ResizeObserver(entries => {
        for (const { target, contentRect: size } of entries) {
          const last = sizes.get(target);
          sizes.set(target, size);
          if (!last?.width || !size.width || last.width === size.width) continue;
          const delta = last.height - size.height;
          // Text and aspect-ratio previews already move in small steps.
          if (Math.abs(delta) < 8) continue;
          const current = active.get(target);
          const progress = current?.animation.effect?.getComputedTiming().progress ?? 0;
          const offset = delta + (current?.offset ?? 0) * (1 - progress);
          current?.animation.cancel();
          const animation = target.animate([
            { marginBottom: offset + 'px', clipPath: `inset(-20px -22px ${Math.max(-offset, 0) - 20}px)` },
            { marginBottom: '0px', clipPath: 'inset(-20px -22px)' },
          ], { duration, easing: 'cubic-bezier(0.215, 0.61, 0.355, 1)', fill: 'backwards' });
          active.set(target, { animation, offset });
          animation.onfinish = () => {
            if (active.get(target)?.animation === animation) active.delete(target);
          };
        }
      });
      for (const body of column.querySelectorAll('.settings-card > .card-body')) observer.observe(body);
      return () => {
        observer.disconnect();
        for (const { animation } of active.values()) animation.cancel();
      };
    });
  }

  // Debug samples
  function showSampleMessageBox() {
    notificationCenter.info(t('settings.debugMessageBox'), t('settings.toastDebugSample'));
  }

  function showSampleDialog() {
    uiStore.openDialog('licenses');
  }

  function showSampleSnackbars() {
    notificationCenter.info('Info Notification', 'Standard information message.');
    notificationCenter.success('Success Notification', 'Action completed successfully.');
    notificationCenter.warning('Warning Notification', 'Attention needed for this setting.');
    notificationCenter.error('Error Notification', 'Simulation of a recoverable failure.');
  }

  let isSendingSentryTest = $state(false);

  async function sendSentryTest() {
    if (isSendingSentryTest) return;
    isSendingSentryTest = true;
    try {
      const res = await telemetry.sendTest();
      if (res.success) {
        notificationCenter.success(t('settings.toastTitleSentry'), res.message || t('settings.toastSentrySuccess'));
      } else {
        notificationCenter.warning(t('settings.toastTitleSentry'), res.message);
      }
    } finally {
      isSendingSentryTest = false;
    }
  }

  $effect(() => {
    const column = cardsColumnRef;
    const container = rightContainerRef;
    if (!column || !container) return;

    // Let the browser remember the actual card heights before skipping
    // distant content. A locale or display scale change needs fresh sizes.
    void i18n.currentLocale;
    void devicePixelRatio.current;
    let width = 0;
    let settled: ReturnType<typeof setTimeout> | undefined;
    const rememberSizes = () => {
      clearTimeout(settled);
      settled = setTimeout(() => {
        resizing = false;
        if (!programmaticTargetSectionId) rememberPosition(container);
        column.classList.add('initialized', 'measured');
      }, 100);
    };
    const layoutObserver = new ResizeObserver(entries => {
      sectionTops.length = 0;
      if (highlight?.control.isConnected) positionSearchRing(highlight.control, container);
      else clearSearchRing();
      const size = entries.find(entry => entry.target === column)?.contentRect;
      if (size && width && size.width !== width) resizing = true;
      if (!column.classList.contains('measured')) {
        if (size?.width || width) rememberSizes();
      } else if (size && size.width !== width) {
        // Keep nearby cards live during a drag. Catch up offscreen line
        // breaks once the width settles, then wait for height transitions.
        clearTimeout(settled);
        settled = setTimeout(() => {
          column.classList.remove('measured');
          rememberSizes();
        }, 50);
      }
      if (size) width = size.width;

      // Leave live dragging to native scroll anchoring. Correct the offset
      // when skipped cards above the viewport catch up in the second pass.
      if (resizing && resizeAnchor && (resizeAnchor === 'end' || !column.classList.contains('measured'))) {
        const top = resizeAnchor === 'end' ? container.scrollHeight - container.clientHeight
          : resizeAnchor.card.offsetTop - resizeAnchor.offset;
        if (Math.abs(top - container.scrollTop) > 1) container.scrollTop = top;
      }
      if (!programmaticTargetSectionId) return;
      const targetEl = document.getElementById(programmaticTargetSectionId);
      if (!targetEl) return;
      const targetTop = sectionTop(targetEl, container);
      if (Math.abs(targetTop - container.scrollTop) > 2) {
        container.scrollTo({ top: targetTop, behavior: sectionScrollBehavior });
      }
    });
    layoutObserver.observe(column);
    for (const card of column.querySelectorAll('.settings-card')) layoutObserver.observe(card, { box: 'border-box' });
    return () => {
      layoutObserver.disconnect();
      clearSearchRing();
      resizing = false;
      clearTimeout(settled);
      column.classList.remove('measured');
    };
  });

  onMount(() => {
    logger.pageVisit('Settings', 'view-mount');

    // Sync initial active game locations if games are present
    if (gameStore.games.length > 0) {
      for (const g of gameStore.games) {
        if (g.customExecutablePath && !settingsStore.settings.gameLocations[g.displayName]) {
          settingsStore.settings.gameLocations[g.displayName] = g.customExecutablePath;
        }
      }
    }

    void playbackStore.refreshSoundFonts();
  });
</script>

<div
  class={['settings-page-layout', { 'toc-clipped': isTocClipped }]}
  style:--device-pixel={1 / (devicePixelRatio.current ?? 1) + 'px'}
  bind:clientWidth={pageWidth}
>
  <aside class="settings-toc-sidebar" aria-label={t('settings.tableOfContents')}>
    <div class="toc-header">
      <div class="toc-title-row">
        <FluentIcon name="Settings" size={20} class="toc-title-icon" />
        <h2 class="toc-title">{t('nav.settings')}</h2>
      </div>
      <div role="search" aria-label={t('settings.searchPlaceholder')} bind:this={searchHost}>
        <SearchBox expandable={false} placeholder={t('settings.searchPlaceholder')}
          bind:value={query} onkeydown={handleSearchKey} />
      </div>
    </div>

    <CustomScrollViewer
      persistenceKey="settings:navigation"
      class="toc-scroll-viewer"
      contentClass="toc-scroll-content"
      bind:scrollContainer={navScroll}
      onkeydown={handleSearchKey}
      showScrollbar={false}
      fadeHeight={24}
      fadeRampDistance={20}
    >
      <nav class="toc-nav-list">
        {#each (searching ? results : TOC_ITEMS) as item}
          {const result = $derived('target' in item ? item : null)}
          {const section = $derived('target' in item ? TOC_ITEMS.find(section => section.id === item.sectionId)! : item)}
          {const isActive = $derived(activeSectionId === section.id && (!result || selectedResult === result.target))}
          <button
            type="button"
            class={['toc-nav-item', { active: isActive }]}
            onclick={() => result ? goToSetting(result) : scrollToSection(section.id)}
          >
            <span class="item-icon-wrap">
              <FluentIcon name={section.icon} size={16} />
            </span>
            <span class="item-label">
              <OverflowText text={result?.label ?? t(section.labelKey)} hoverTarget=".toc-nav-item" />
              {#if result && result.label !== result.section}
                <span class="result-section">{result.section}</span>
              {/if}
            </span>
          </button>
        {:else}
          <span class="no-results" role="status">{t('settings.noSearchResults')}</span>
        {/each}
      </nav>
    </CustomScrollViewer>
  </aside>

  <CustomScrollViewer
    persistenceKey="settings:content"
    restoreScroll={restoreInitialScroll}
    class="settings-cards-viewer"
    contentClass="settings-cards-viewport"
    bind:scrollContainer={rightContainerRef}
    onscroll={handleContainerScroll}
    onpointerdown={releaseSectionScroll}
    padding="16px 28px 24px 24px"
    fadeHeight={36}
  >
    <div class="search-ring" bind:this={searchRing} hidden aria-hidden="true"></div>
    <div class="cards-column" bind:this={cardsColumnRef} {@attach fromAction(easeCardRows)}>
      <!-- 1. Player Section -->
      <section id="section-player" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.player')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.playerSubtext')} /></span>
          </div>
        </div>

        <div class="card-body">
          <div class="settings-grid-2col">
            <!-- Auto Enable Listen Mode -->
            <div class="switch-row">
              <ToggleSwitch
                label={t('settings.autoListenMode')}
                title={t('settings.autoListenModeTooltip')}
                checked={settingsStore.settings.autoEnableListenMode}
                onchange={(v) => settingsStore.update('autoEnableListenMode', v)}
              />
            </div>

            <!-- Key-up & Keypress Delay Row -->
            <div class="inline-controls-row">
              <div class="switch-row inline-switch">
                <ToggleSwitch
                  label={t('settings.enableKeyUp')}
                  title={t('settings.enableKeyUpTooltip')}
                  checked={settingsStore.settings.enableKeyUp}
                  onchange={(v) => settingsStore.update('enableKeyUp', v)}
                />
              </div>

              <div class="stepper-row">
                <span class="stepper-label"><WrappingText text={t('settings.keypressDelay')} /></span>
                <div class="keypress-delay-controls">
                  <input
                    type="number"
                    min="0"
                    max="1000"
                    value={settingsStore.settings.keyPressDelayMs}
                    oninput={(e) => settingsStore.update('keyPressDelayMs', parseInt((e.target as HTMLInputElement).value) || 0)}
                    class="fluent-num-input"
                    title={t('settings.keypressDelayTooltip')}
                  />
                  <Button variant="ghost" size="icon" colorMode="danger"
                    title={t('settings.keypressDelayReset', { value: DEFAULT_APP_SETTINGS.keyPressDelayMs })}
                    ariaLabel={t('settings.keypressDelayReset', { value: DEFAULT_APP_SETTINGS.keyPressDelayMs })}
                    disabled={settingsStore.settings.keyPressDelayMs === DEFAULT_APP_SETTINGS.keyPressDelayMs}
                    onclick={() => settingsStore.update('keyPressDelayMs', DEFAULT_APP_SETTINGS.keyPressDelayMs)}>
                    <RefreshIcon size={15} />
                  </Button>
                </div>
              </div>
            </div>

            <!-- Pitch Bend Method Group (hidden for now)
            <div class="setting-group">
              <span class="setting-label">{t('settings.pitchBendMethod')}</span>
              <Dropdown
                variant="ghost"
                width="fit-content"
                value="Semitone Step"
                options={pitchBendOptions}
              />
              <p class="setting-description">
                {t('settings.pitchBendSemitone')}
              </p>
            </div>
            -->

            <div class="setting-group grid-col-full">
              <ToggleSwitch
                label={t('settings.doNotRepeatPlayedSongs')}
                checked={settingsStore.settings.doNotRepeatPlayedSongs}
                onchange={(v) => settingsStore.update('doNotRepeatPlayedSongs', v)}
              />
              <p class="setting-description"><WrappingText text={t('settings.doNotRepeatPlayedSongsDesc')} /></p>
            </div>

            <div class="setting-group grid-col-full">
              <OverlapBehaviorPicker animateLabels value={settingsStore.settings.overlapBehavior}
                onchange={(value) => settingsStore.update('overlapBehavior', value)}
                repressGapMs={settingsStore.settings.repressGapMs}
                onrepressgapchange={(value) => settingsStore.update('repressGapMs', value)} />
            </div>

            <!-- Auto Correct Threshold (Smart Transpose Threshold) - Spans Full Width -->
            <div class="setting-group grid-col-full">
              <div class="group-header-row">
                <span class="setting-label"><WrappingText text={t('settings.autoCorrectThreshold')} /></span>
                <span class="group-subtext"><WrappingText text={t('settings.autoCorrectThresholdSubtext')} /></span>
              </div>

              <!-- Auto Correct Threshold Slider with Custom Ticks -->
              <div style="margin: 10px 0 16px 0;">
                <Slider
                  ticks={settingsStore.autoCorrectThresholdTicks}
                  compactLabels={settingsStore.autoCorrectThresholdTicks.map(k => k === 0 ? t('settings.autoCorrectOff') : String(k))}
                  labels={settingsStore.autoCorrectThresholdTicks.map(k => k === 0 ? t('settings.autoCorrectOff') : t('settings.autoCorrectKeys', { count: k }))}
                  value={settingsStore.settings.autoCorrectThreshold}
                  onchange={(val) => settingsStore.update('autoCorrectThreshold', val)}
                  minTickGap={48}
                  proportionalSpacing
                  staggerLabels
                />
              </div>

              <p class="setting-description">
                <WrappingText text={settingsStore.settings.autoCorrectThreshold === 0
                  ? t('settings.autoCorrectDisabledDesc')
                  : t('settings.autoCorrectEnabledDesc', { count: settingsStore.settings.autoCorrectThreshold })} />
              </p>
            </div>
          </div>

        </div>
      </section>

      <!-- Audio Synthesizer Section -->
      <section id="section-audio" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.audio')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.audioSubtext')} /></span>
          </div>

          {#if playbackStore.soundFontId !== 'default'}
            <Button variant="ghost" size="icon" colorMode="danger"
              onclick={handleResetSoundFont}
              title={t('settings.resetSoundFont')}
            >
              <FluentIcon name="ArrowClockwise" loading={isResettingSoundFont} size={15} />
            </Button>
          {/if}
        </div>

        <div class="card-body">
          <div class="settings-grid-2col">
            <div class="audio-controls-column">
            <!-- Synthesis Mode Group -->
            <div class="setting-group" data-search-options={optionText(synthModeOptions) + ' ' + t('settings.synthModeGamePreviewDesc') + ' ' + t('settings.synthModeFullChromaticDesc')}>
              <div class="setting-header">
                <span class="setting-label"><WrappingText text={t('settings.synthMode')} /></span>
                <p class="setting-description">
                  <WrappingText text={t(playbackStore.synthMode === 'adapted'
                    ? 'settings.synthModeGamePreviewDesc' : 'settings.synthModeFullChromaticDesc')} />
                </p>
              </div>
              <Dropdown
                variant="ghost"
                width="fit-content"
                value={playbackStore.synthMode}
                options={synthModeOptions}
                onchange={(v) => playbackStore.setSynthMode(v as 'adapted' | 'raw')}
              />
              {#if playbackStore.synthMode === 'adapted'}
                <div class="game-preview-timing">
                  <ToggleSwitch
                    label={t('settings.gamePreviewFollowNoteTiming')}
                    checked={settingsStore.settings.gamePreviewFollowNoteTiming}
                    onchange={(value) => settingsStore.update('gamePreviewFollowNoteTiming', value)}
                  />
                  <p class="setting-description"><WrappingText text={t('settings.gamePreviewFollowNoteTimingDesc')} /></p>
                </div>
              {/if}
            </div>

            <!-- Master Volume Group -->
            <div class="setting-group">
              <span class={['setting-label', { 'is-overshoot': playbackStore.volume > 1 }]}>
                <WrappingText text={`${t('settings.masterVolume')} (${Math.round(playbackStore.volume * 100)}%)`} />
              </span>
              <div class="volume-slider-row">
                <button
                  type="button"
                  class="vol-mute-btn theme-ghost-button"
                  onclick={handleToggleVolumeMute}
                  aria-label={playbackStore.volume === 0 ? 'Unmute' : 'Mute'}
                  title={playbackStore.volume === 0 ? 'Unmute' : 'Mute'}
                >
                  <FluentIcon
                    name={playbackStore.volume === 0 ? 'Volume0' : playbackStore.volume < 0.33 ? 'Volume1' : playbackStore.volume < 0.66 ? 'Volume2' : 'Volume3'}
                    volume={playbackStore.volume}
                    size={16}
                  />
                </button>
                <div class="volume-slider-wrap">
                  <Slider
                    min={0}
                    max={2}
                    step={0.01}
                    areas={[
                      { min: 0, max: 1, type: 'sliding', step: 0.01 },
                      { min: 1, max: 2, type: 'sliding', step: 0.01, color: 'var(--warning-color, #F59E0B)' }
                    ]}
                    snapPoints={[1]}
                    snapRadius={0.04}
                    value={playbackStore.volume}
                    oninput={(val) => playbackStore.setVolume(val)}
                    onchange={(val) => playbackStore.setVolume(val)}
                    formatTooltip={(v) => `${Math.round(v * 100)}%`}
                  />
                </div>
              </div>
            </div>
            <div class="setting-group">
              <ToggleSwitch
                label={t('settings.volumeNormalization')}
                checked={settingsStore.settings.volumeNormalization}
                onchange={(value) => settingsStore.update('volumeNormalization', value)}
              />
              <p class="setting-description"><WrappingText text={t('settings.volumeNormalizationDesc')} /></p>
            </div>
            </div>
            <SoundFontStack />
          </div>
        </div>
      </section>

      <!-- 2. Hotkeys Section -->
      <section id="section-hotkeys" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.hotkeys')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.hotkeysSubtext')} /></span>
          </div>

          <Button variant="ghost" size="icon" colorMode="danger"
            onclick={() => settingsStore.resetHotkeys()}
            title={t('settings.resetHotkeys')}
          >
            <FluentIcon name="ArrowClockwise" loading={settingsStore.isResettingHotkeys} size={15} />
          </Button>
        </div>

        {#snippet shortcutList(key: HotkeyGroup, disabled: boolean)}
          {const wheel = $derived(t('settings.mouseWheel'))}
          <div class="hotkeys-list" style:--hotkey-label-width={hotkeyLabelWidth + 'px'}>
            {#if key === 'pianoRollHotkeys'}
              <KeyEditControl label={t('settings.wheelZoomX')} fixedKeys={[['Ctrl', wheel]]} />
              <KeyEditControl label={t('settings.wheelZoomY')} fixedKeys={[['Alt', wheel], ['Ctrl', 'Shift', wheel]]} />
              <KeyEditControl label={t('settings.wheelScrollX')} fixedKeys={[['Shift', wheel]]} />
              <KeyEditControl label={t('settings.wheelScrollY')} fixedKeys={[[wheel]]} />
            {:else if key === 'sheetHotkeys'}
              <KeyEditControl label={t('settings.wheelZoom')} fixedKeys={[['Ctrl/⌘', wheel]]} />
            {/if}
            {#each settingsStore.settings[key] as hotkey (hotkey.action)}
              {const id = $derived(key + hotkey.action)}
              <KeyEditControl
                inApp={key !== 'hotkeys'}
                {disabled}
                label={t('settings.hotkey' + hotkey.action)}
                binding={hotkey}
                displayTrigger={key === 'hotkeys' ? settingsStore.hotkeyTriggers[hotkey.action] : undefined}
                onchange={updated => assignHotkey(key, updated)}
                onclear={() => {
                  delete hotkeyChipsWidths[id];
                  settingsStore.clearHotkey(key, hotkey);
                }}
                onmeasurechips={width => handleMeasureChips(id, width)}
              />
            {/each}
          </div>
        {/snippet}

        <div class="card-body" bind:clientWidth={hotkeysListWidth}>
          {#each hotkeyGroups as group}
            {const inApp = $derived(group.key === 'inAppHotkeys')}
            {const enabled = $derived(settingsStore.settings[group.enabled])}
            <div class="hotkey-group" data-hotkey-group={group.key}>
              <div class="hotkey-header">
                <div class="header-text">
                  <h4 class="subsection-title"><WrappingText text={group.title} /></h4>
                  <span class="card-subtext"><WrappingText text={group.description} /></span>
                </div>
                <ToggleSwitch
                  title={t(inApp ? 'settings.enableInAppHotkeys' : 'settings.enableHotkeys')}
                  checked={enabled}
                  onchange={value => settingsStore.update(group.enabled, value)}
                />
              </div>
              <div class={['card-accordion', { expanded: enabled }]} inert={!enabled}>
                <div class="card-accordion-inner">
                  <div class="card-accordion-content hotkeys-expand-flow">
                    {#if !inApp}
                      {#if settingsStore.isWayland}
                        <span class="input-hint"><WrappingText text={t('settings.globalHotkeysWayland')} /></span>
                      {/if}
                      <div class="setting-group" data-search-options={optionText(mouseClickOptions)}>
                        <span class="setting-label"><WrappingText text={t('settings.stopPlaybackMouseClick')} /></span>
                        <Dropdown
                          variant="ghost"
                          width="fit-content"
                          value={settingsStore.settings.mouseStopClick}
                          options={mouseClickOptions}
                          onchange={value => settingsStore.update('mouseStopClick', value as MouseStopClickOption)}
                        />
                      </div>
                    {/if}
                    {@render shortcutList(group.key, !enabled)}
                    {#if inApp}
                      {#each viewHotkeys as view}
                        <div data-view-hotkeys={view.key}>
                          <SettingsGroup title={view.title} description={view.description}
                            bind:expanded={expandedShortcuts[view.key]}>
                            {@render shortcutList(view.key, !enabled || !expandedShortcuts[view.key])}
                          </SettingsGroup>
                        </div>
                      {/each}
                    {/if}
                  </div>
                </div>
              </div>
            </div>
          {/each}
        </div>
      </section>

      <!-- 3. New Song Defaults Section -->
      <section id="section-song-defaults" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.newSongDefaults')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.newSongDefaultsSubtext')} /></span>
          </div>

          <Button variant="ghost" size="icon" colorMode="danger"
            onclick={() => settingsStore.resetSongDefaults()}
            title={t('settings.resetSongDefaultsTooltip')}
          >
            <FluentIcon name="ArrowClockwise" loading={settingsStore.isResettingSongDefaults} size={15} />
          </Button>
        </div>

        <div class="card-body">
          <div class="settings-subsection">
            <h4 class="subsection-title"><WrappingText text={t('dialogs.songDetailsSection')} /></h4>
            <div class="settings-grid-2col subsection-controls">
              <ToggleSwitch
                label={t('settings.fetchSongDetailsFromSources')}
                title={t('settings.fetchSongDetailsHint')}
                checked={settingsStore.settings.fetchSongDetailsFromSources}
                onchange={(value) => settingsStore.update('fetchSongDetailsFromSources', value)}
              />
              <ToggleSwitch
                label={t('settings.resolveSongDetailsFromFilename')}
                title={t('settings.resolveSongDetailsHint')}
                checked={settingsStore.settings.resolveSongDetailsFromFilename}
                onchange={(value) => settingsStore.update('resolveSongDetailsFromFilename', value)}
              />
            </div>
          </div>

          <div class="settings-subsection key-transpositions-subsection">
            <h4 class="subsection-title"><WrappingText text="Key & Transpositions" /></h4>

            <div class="key-transpositions-layout">
              <div class="key-transpositions-left">
                <div class="key-offsets-grid">
                  <div class="sub-setting">
                    <span class="sub-label"><WrappingText text={t('settings.baseKeyOffset')} /></span>
                    <KeyPicker
                      variant="ghost"
                      value={settingsStore.settings.defaultBaseKeyOffset}
                      min={-12}
                      max={12}
                      onchange={(v) => settingsStore.update('defaultBaseKeyOffset', v)}
                    />
                  </div>

                  <div class="sub-setting">
                    <span class="sub-label"><WrappingText text={t('settings.keyOffset')} /></span>
                    <KeyPicker
                      variant="ghost"
                      value={settingsStore.settings.defaultKeyOffset}
                      min={-24}
                      max={24}
                      onchange={(v) => settingsStore.update('defaultKeyOffset', v)}
                    />
                  </div>
                </div>

                <div class="switch-row">
                  <ToggleSwitch
                    label={t('settings.autoDetectBaseKey')}
                    title={t('settings.autoDetectBaseKeyTooltip')}
                    checked={settingsStore.settings.autoDetectBaseKey}
                    onchange={(v) => settingsStore.update('autoDetectBaseKey', v)}
                  />
                </div>
              </div>

              <div class="key-transpositions-right">
                <div class="setting-group" data-search-options={optionText(defaultTransposeOptions)}>
                  <span class="setting-label"><WrappingText text={t('settings.defaultTranspose')} /></span>
                  <Dropdown
                    variant="ghost"
                    width="fit-content"
                    value={settingsStore.settings.defaultTranspose}
                    options={defaultTransposeOptions}
                    onchange={(v) => settingsStore.update('defaultTranspose', v as TransposeMode)}
                  />
                </div>

                <div class="switch-row">
                  <ToggleSwitch
                    label="Key Change Markers"
                    checked={settingsStore.settings.defaultEnableKeyChangeMarkers}
                    onchange={(v) => settingsStore.update('defaultEnableKeyChangeMarkers', v)}
                  />
                </div>
              </div>
            </div>
          </div>

          <div class="settings-subsection">
            <h4 class="subsection-title"><WrappingText text="Song Timings" /></h4>
            <div class="setting-group" data-search-options={optionText(defaultSpeedOptions)}>
              <span class="setting-label"><WrappingText text={t('settings.defaultSpeed')} /></span>
              <Dropdown
                variant="ghost"
                width="fit-content"
                value={settingsStore.settings.defaultSpeed ?? 1.0}
                options={defaultSpeedOptions}
                onchange={(v) => settingsStore.update('defaultSpeed', v as number)}
              />
            </div>
          </div>

          <div class="settings-subsection">
            <h4 class="subsection-title"><WrappingText text="Note Playback" /></h4>

            <div class="settings-grid-2col subsection-controls note-settings-grid">
              <div class="switch-row">
                <HoldNotesControl animateThresholdLabel
                  checked={settingsStore.settings.defaultHoldNotes}
                  thresholdMs={settingsStore.settings.defaultTapThresholdMs}
                  disableThresholdWhenUnchecked={false}
                  onchange={(v) => settingsStore.update('defaultHoldNotes', v)}
                  onthresholdchange={(v) => settingsStore.update('defaultTapThresholdMs', v)}
                />
              </div>

              <div class="inline-controls-row merge-settings-control">
                <ToggleSwitch
                  label={t('settings.mergeNotes')}
                  checked={settingsStore.settings.defaultMergeNotes}
                  onchange={(v) => settingsStore.update('defaultMergeNotes', v)}
                />

                <div class="stepper-row tolerance-stepper">
                  <span class="stepper-label">Tolerance</span>
                  <div class="stepper-input-row">
                    <input
                      type="number"
                      min="1"
                      max="1000"
                      value={settingsStore.settings.defaultMergeToleranceMs}
                      oninput={(e) => settingsStore.update('defaultMergeToleranceMs', parseInt((e.target as HTMLInputElement).value) || 25)}
                      class="fluent-num-input"
                    />
                    <span class="stepper-unit">ms</span>
                  </div>
                </div>
              </div>

            </div>
          </div>
        </div>
      </section>

      <section id="section-midi-sources" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.midiSources')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.midiSourcesSubtext')} /></span>
          </div>
        </div>
        <div class="card-body"><MidiSources /></div>
      </section>

      <section id="section-transcription-models" class="settings-card">
        <div class="card-header model-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.transcriptionModels')} /></h3>
            <span class="card-subtext"><WrappingText text={t('converter.arrangeModels')} /></span>
          </div>
          <div class="model-actions">
            <Button variant="ghost" size="sm" colorMode="accent" icon="Add" ariaHaspopup="dialog"
              disabled={converterStore.changingModels || converterStore.deletingModels}
              onclick={() => void addCustom()}>{t('converter.addCustom')}</Button>
            <Button variant="ghost" size="icon" title={t('converter.refresh')}
              disabled={converterStore.refreshing || converterStore.scanning || converterStore.changingModels}
              onclick={() => void converterStore.refresh(true)}>
              <RefreshIcon loading={converterStore.refreshing || converterStore.scanning} size={16} />
            </Button>
          </div>
        </div>
        <div class="card-body"><TranscriptionModels /></div>
      </section>

      <section id="section-midi-transcription" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('converter.settings')} /></h3>
            <span class="card-subtext"><WrappingText text={t('converter.settingsHint')} /></span>
          </div>
        </div>
        <div class="card-body"><TranscriptionSettings /></div>
      </section>

      <!-- 4. Style Section -->
      <section id="section-style" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.style')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.styleSubtext')} /></span>
          </div>
        </div>

        <div class="card-body">
          <div class="settings-grid-2col">
            <!-- Theme Selection -->
            <div class="setting-group" bind:this={themeControlRef} data-search-options={optionText(themeOptions)}>
              <span class="setting-label"><WrappingText text={t('settings.theme')} /></span>
              <Dropdown
                variant="ghost"
                width="fit-content"
                value={themeStore.theme}
                options={themeOptions}
                onchange={(val) => {
                  const mode: ThemeMode = val === 'light' ? 'Light' : val === 'system' ? 'System' : 'Dark';
                  if (mode === themeStore.mode) return;
                  const origin = themeControlRef.querySelector('button') ?? themeControlRef;
                  void revealThemeFrom(origin, () => settingsStore.update('theme', mode));
                }}
              />
            </div>

            <!-- Language Selection -->
            <div class="setting-group" data-search-options={optionText(languageOptions)}>
              <span class="setting-label"><WrappingText text={t('settings.language')} /></span>
              <Dropdown
                variant="ghost"
                width="fit-content"
                value={i18n.currentLocale}
                options={languageOptions}
                onchange={(val) => i18n.setLocale(val as LocaleCode)}
              />
            </div>

            <!-- Accent Color Palette -->
            <div class="setting-group">
              <span class="setting-label"><WrappingText text={t('settings.accentColor')} /></span>
              <AccentPalette ui={settingsStore.settings.ui} onchange={accent => settingsStore.applyAccent(accent)} />
            </div>

            <!-- Animation Timing -->
            <div class="setting-group" data-search-options={optionText(animationTimingOptions)}>
              <span class="setting-label"><WrappingText text={t('settings.animationTiming')} /></span>
              <span class="input-hint"><WrappingText text={t('settings.animationTimingDesc')} /></span>
              <div class="anim-control-wrap">
                <Dropdown
                  variant="ghost"
                  width="fit-content"
                  value={animationStore.selectedPreset}
                  options={animationTimingOptions}
                  onchange={(val) => animationStore.setPreset(val as string)}
                />
                <SettingReveal open={animationStore.selectedPreset === 'custom'}>
                  <div class="stepper-row">
                    <input
                      type="number"
                      min="0.05"
                      max="2.00"
                      step="0.05"
                      value={animationStore.customSeconds}
                      oninput={(e) => animationStore.setTiming(parseFloat((e.target as HTMLInputElement).value) || 0.20, 'custom')}
                      class="fluent-num-input"
                    />
                    <span class="input-hint">{t('settings.animSeconds')}</span>
                  </div>
                </SettingReveal>
              </div>
            </div>

            <div class="switch-row">
              <ToggleSwitch
                label={t('settings.smoothScrolling')}
                description={t('settings.smoothScrollingTooltip')}
                checked={settingsStore.settings.smoothScrolling}
                onchange={(value) => settingsStore.update('smoothScrolling', value)}
              />
            </div>

            <div class="switch-row">
              <ToggleSwitch
                label={t('settings.reducePianoRollEffects')}
                description={t('settings.reducePianoRollEffectsDesc')}
                checked={settingsStore.settings.reducePianoRollEffects}
                onchange={(value) => settingsStore.update('reducePianoRollEffects', value)}
              />
            </div>
          </div>
        </div>
      </section>

      <!-- System Section -->
      <section id="section-system" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.system')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.systemSubtext')} /></span>
          </div>
        </div>

        <div class="card-body">
          <SystemInfo />
          <div class="settings-grid-2col">
            <div class="switch-row">
              <ToggleSwitch
                label={t('settings.minimizeToTray')} checked={settingsStore.settings.minimizeToTray}
                onchange={value => settingsStore.update('minimizeToTray', value)}
              />
            </div>

            <div class="switch-row">
              <ToggleSwitch
                label={t('settings.closeToTray')} checked={settingsStore.settings.closeToTray}
                onchange={value => settingsStore.update('closeToTray', value)}
              />
            </div>
          </div>
        </div>
      </section>

      <!-- 6. Updates Section -->
      <section id="section-updates" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.updates')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.updatesSubtext')} /></span>
          </div>

          {#if settingsStore.updateAvailable}
            <span class="badge-pill update-badge"><WrappingText text={t('settings.newUpdateBadge')} /></span>
          {/if}
        </div>

        <div class="card-body">
          <!-- Version Info Row -->
          <div class="version-display-row">
            <div class="version-info">
              <span class="version-tag"><WrappingText text={t('settings.currentVersion', { version: settingsStore.programVersion })} /></span>
              {#if settingsStore.updateAvailable}
                <FluentIcon name="ChevronRight" size={12} filled class="version-arrow" />
                <span class="target-version">{settingsStore.latestVersion}</span>
              {/if}
            </div>

            <div class="version-actions">
              <Button variant="ghost" size="md" colorMode="default"
                disabled={settingsStore.isCheckingUpdate}
                onclick={() => settingsStore.checkForUpdates()}
              >
                <FluentIcon name="ArrowClockwise" loading={settingsStore.isCheckingUpdate} size={14} />
                <span>{settingsStore.isCheckingUpdate ? t('settings.checkingUpdates') : t('settings.checkForUpdates')}</span>
              </Button>

              {#if settingsStore.updateAvailable}
                <Button variant="ghost" size="md" colorMode="accent"
                  onclick={() => uiStore.openDialog('update')}
                >
                  <FluentIcon name="ArrowCircleUp" size={14} />
                  <span>{t('settings.installUpdate')}</span>
                </Button>
              {/if}
            </div>
          </div>

          <!-- Update Options Grid -->
          <div class="settings-grid-2col">
            <!-- Left: Auto-Check Updates & Frequency -->
            <div class="setting-group">
              <div class="auto-check-row">
                <div class="switch-row inline-switch">
                  <ToggleSwitch
                    label={t('settings.autoCheckUpdatesToggle')}
                    checked={settingsStore.settings.autoCheckUpdates}
                    onchange={(v) => settingsStore.update('autoCheckUpdates', v)}
                  />
                </div>

                <div class={['update-frequency-setting', { disabled: !settingsStore.settings.autoCheckUpdates }]} data-search-options={optionText(updateCheckFrequencyOptions)}>
                  <span class="sub-label">{t('settings.updateFrequency')}</span>
                  <Dropdown
                    variant="ghost"
                    width="fit-content"
                    value={settingsStore.settings.updateCheckFrequency}
                    options={updateCheckFrequencyOptions}
                    disabled={!settingsStore.settings.autoCheckUpdates}
                    onchange={(v) => settingsStore.update('updateCheckFrequency', v as any)}
                  />
                </div>
              </div>
            </div>

            <!-- Right: Auto-Download Updates & Beta Updates -->
            <div class="setting-group">
              <div class="switch-row with-desc">
                <ToggleSwitch
                  label={t('settings.autoDownloadUpdatesToggle')}
                  description={t('settings.autoDownloadUpdatesSubtext')}
                  checked={settingsStore.settings.autoDownloadUpdates}
                  onchange={(v) => settingsStore.update('autoDownloadUpdates', v)}
                />
              </div>

              <div class="switch-row">
                <ToggleSwitch
                  label={t('settings.betaUpdatesToggle')}
                  checked={settingsStore.settings.includeBetaUpdates}
                  onchange={(v) => settingsStore.update('includeBetaUpdates', v)}
                />
              </div>
            </div>
          </div>
        </div>
      </section>

      <!-- 7. Locations Section -->
      <section id="section-locations" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.locations')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.locationsSubtext')} /></span>
          </div>
        </div>

        <div class="card-body">
          <SettingsGroup
            title={t('settings.gameLocations')}
            description={t('settings.gameLocationSubtext')}
            bind:expanded={settingsStore.isGameLocationsExpanded}
          >
            <div class="game-locations-list">
              {#each gameStore.games as game}
                {const customPath = $derived(settingsStore.settings.gameLocations[game.displayName] || '')}
                <div class="game-path-row">
                  <div class="game-meta">
                    <span class="game-name"><WrappingText text={game.displayName} /></span>
                    <span class="game-current-path" title={customPath || t('settings.autoDetectedPath')}>
                      <OverflowText text={customPath || t('settings.autoDetectedPath')} />
                    </span>
                  </div>

                  <div class="game-path-actions">
                    <Button variant="ghost" size="icon" icon="FolderLink28" iconSize={16}
                      onclick={async () => {
                        try {
                          const path = await api.settings.browseGameExecutable();
                          if (path) settingsStore.setGameLocation(game.displayName, path);
                        } catch (error) {
                          notificationCenter.error(t('settings.browseGameLocation'), String(error));
                        }
                      }}
                      title={t('settings.browseGameLocation')}
                    />

                    {#if customPath}
                      <Button variant="ghost" size="icon" icon="Delete" iconSize={16} colorMode="danger"
                        onclick={() => settingsStore.clearGameLocation(game.displayName)}
                        title={t('settings.clearFolder')}
                      />
                    {/if}
                  </div>
                </div>
              {/each}
            </div>
          </SettingsGroup>

          <!-- MIDI Folder Group -->
          <div class="setting-group">
            <span class="setting-label"><WrappingText text={t('settings.midiFolder')} /></span>
            <span class="input-hint"><WrappingText text={t('settings.midiFolderSubtext')} /></span>

            <div class="path-browse-row">
              <div class="fluent-path-input">
                <OverflowText text={settingsStore.settings.midiFolder || t('settings.noFolderSelected')} hoverBehavior="none" showTooltip={false} />
              </div>
              <Button variant="ghost" size="icon" icon="FolderLink28" iconSize={16}
                onclick={() => settingsStore.browseMidiFolder()}
                title={t('settings.browse')}
              />
              <Button variant="ghost" size="icon" icon="Folder" iconSize={16}
                onclick={() => settingsStore.openMidiFolder()}
                title={t('settings.openInExplorer')}
              />
              <Button variant="ghost" size="icon" colorMode="default"
                onclick={() => settingsStore.scanMidiFolder()}
                title={t('settings.scanFolder')}
              >
                <FluentIcon name="ArrowClockwise" loading={settingsStore.isScanningFolder} size={15} />
              </Button>
              {#if settingsStore.settings.midiFolder}
                <Button variant="ghost" size="icon" colorMode="danger" icon="Delete" iconSize={16}
                  onclick={() => settingsStore.clearMidiFolder()}
                  title={t('settings.clearFolder')}
                />
              {/if}
            </div>

            <div class="switch-row">
              <ToggleSwitch
                label={t('settings.autoScanMidiFolder')}
                checked={settingsStore.settings.autoScanMidiFolder}
                onchange={(v) => settingsStore.update('autoScanMidiFolder', v)}
              />
            </div>
            <div class="switch-row">
              <ToggleSwitch
                label={t('settings.downloadToMidiFolder')}
                description={t('settings.downloadToMidiFolderHint')}
                checked={settingsStore.settings.downloadToMidiFolder}
                onchange={(v) => settingsStore.update('downloadToMidiFolder', v)}
              />
            </div>
          </div>

          <!-- Data Location Group -->
          <div class="setting-group">
            <span class="setting-label"><WrappingText text={t('settings.dataLocation')} /></span>
            <span class="input-hint"><WrappingText text={t('settings.dataLocationSubtext')} /></span>

            <div class="path-browse-row">
              <div class="fluent-path-input">
                <OverflowText text={settingsStore.dataLocationPath} hoverBehavior="none" showTooltip={false} />
              </div>
              <Button variant="ghost" size="icon" icon="Folder" iconSize={16}
                onclick={() => settingsStore.openDataFolder()}
                title={t('settings.openDataFolder')}
              />
            </div>
          </div>

          <!-- Game & Layout Configurations Group -->
          <div class="setting-group">
            <span class="setting-label"><WrappingText text={t('settings.gameConfigsTitle')} /></span>
            <span class="input-hint"><WrappingText text={t('settings.gameConfigsSubtext')} /></span>

            <div class="path-browse-row config-actions">
              <Button variant="ghost" size="md" icon="Folder" iconSize={16} onclick={() => gameStore.openGamesFolder()}>
                <span>{t('settings.openGamesFolder')}</span>
              </Button>
              <Button variant="ghost" size="md" icon="Folder" iconSize={16} onclick={() => gameStore.openLayoutsFolder()}>
                <span>{t('settings.openLayoutsFolder')}</span>
              </Button>
              <Button variant="ghost" size="md" colorMode="default" onclick={handleResetConfigs} disabled={isResettingConfigs}>
                <FluentIcon name="ArrowClockwise" loading={isResettingConfigs} size={14} />
                <span>{t('settings.resetConfigs')}</span>
              </Button>
            </div>
          </div>

          <div class="setting-group">
            <span class="setting-label"><WrappingText text={t('settings.transcriptionModels')} /></span>
            <span class="input-hint"><WrappingText text={t('settings.transcriptionModelsSubtext')} /></span>

            <div class="path-browse-row config-actions">
              <Button variant="ghost" size="md" icon="Folder" iconSize={16}
                onclick={() => api.converter.openModelsFolder().catch(error => notificationCenter.error(t('common.error'), String(error)))}>
                <span>{t('converter.openFolder')}</span>
              </Button>
            </div>
          </div>
        </div>
      </section>

      <!-- 8. Storage Section -->
      <section id="section-storage" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.storage')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.storageSubtext')} /></span>
          </div>
          <Button variant="ghost" size="icon" title={t('settings.storageRefresh')}
            disabled={settingsStore.storageLoading || storageBusy}
            onclick={() => settingsStore.refreshStorage()}>
            <RefreshIcon loading={settingsStore.storageLoading} size={16} />
          </Button>
        </div>

        <div class="card-body">
          <StorageUsageChart usage={settingsStore.storageUsage} loading={settingsStore.storageLoading}
            error={settingsStore.storageError} onrefresh={() => settingsStore.refreshStorage()} />

          <!-- Cache Settings Grid -->
          <div class="storage-settings-grid">
            <!-- Auto-clean Interval -->
            <div class="setting-group" data-search-options={optionText(autoCleanOptions) + ' ' + t('settings.autoCleanTooltip')}>
              <span class="setting-label"><WrappingText text={t('settings.autoCleanCache')} /></span>
              <Dropdown
                variant="ghost"
                width="fit-content"
                value={settingsStore.settings.cacheAutoClean}
                options={autoCleanOptions}
                onchange={(v) => settingsStore.update('cacheAutoClean', v as any)}
              />
            </div>

            <!-- Max Cache Size -->
            <div class="setting-group" data-search-options={optionText(maxCacheSizeOptions) + ' ' + t('settings.maxCacheSizeTooltip')}>
              <span class="setting-label"><WrappingText text={t('settings.maxCacheSize')} /></span>
              <Dropdown
                variant="ghost"
                width="fit-content"
                value={settingsStore.settings.cacheMaxSizeMb}
                options={maxCacheSizeOptions}
                onchange={(v) => settingsStore.update('cacheMaxSizeMb', v as number)}
              />
            </div>
          </div>

          <div class="storage-actions">
            <Button variant="ghost" size="md" colorMode="default"
              onclick={() => settingsStore.clearCache()}
              disabled={storageBusy || settingsStore.storageLoading}
              title={t('settings.clearCacheTooltip')}
            >
              <FluentIcon name="Delete" size={14} />
              <span>{t('settings.clearCache')}</span>
            </Button>
            <Button variant="ghost" size="md" colorMode="danger"
              onclick={() => converterStore.deleteModels()}
              disabled={!!deleteModelsHint}
              title={deleteModelsHint}
            >
              <FluentIcon name="Delete" size={14} />
              <span>{t('settings.deleteModels')}</span>
            </Button>
            <Button variant="ghost" size="md" colorMode="danger"
              onclick={() => uiStore.openDialog('resetConfirm')}
              disabled={storageBusy}
              title={t('settings.resetAppDataTooltip')}
            >
              <FluentIcon name="ArrowClockwise" size={14} />
              <span>{t('settings.clearData')}</span>
            </Button>
          </div>
        </div>
      </section>

      <!-- 9. Crash Reporting & Analytics Section -->
      <section id="section-crash-reporting" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.crashReporting')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.crashReportingSubtext')} /></span>
          </div>
        </div>

        <div class="card-body">
          <div class="switch-row">
            <ToggleSwitch
              label={settingsStore.settings.telemetryOptIn ? t('settings.optedIn') : t('settings.optedOut')}
              checked={settingsStore.settings.telemetryOptIn}
              onchange={(v) => settingsStore.update('telemetryOptIn', v)}
            />
          </div>
        </div>
      </section>

      <!-- 10. Alerts Section -->
      <section id="section-alerts" class="settings-card">
        <div class="card-header">
          <div class="header-text">
            <h3 class="card-title"><WrappingText text={t('settings.alerts')} /></h3>
            <span class="card-subtext"><WrappingText text={t('settings.alertsSubtext')} /></span>
          </div>
        </div>
        <div class="card-body">
          <ConversionActions />
          <div class="switch-row">
            <ToggleSwitch
              label={t('settings.transcriptionAlert')}
              checked={settingsStore.settings.alerts.localTranscription}
              onchange={(enabled) => settingsStore.setAlert('localTranscription', enabled)}
            />
          </div>
          {#if settingsStore.isMacOS}
            <div class="switch-row">
              <ToggleSwitch
                label={t('settings.accessibilityAlert')}
                checked={settingsStore.settings.alerts.macosAccessibility}
                onchange={(v) => playbackStore.setPermissionReminder('macosAccessibility', v)}
              />
            </div>
            <div class="switch-row">
              <ToggleSwitch
                label={t('settings.accessibilityLostAlert')}
                checked={settingsStore.settings.alerts.macosAccessibilityLost}
                onchange={(v) => playbackStore.setPermissionReminder('macosAccessibilityLost', v)}
              />
            </div>
            <div class="switch-row">
              <ToggleSwitch
                label={t('settings.screenRecordingAlert')}
                checked={settingsStore.settings.alerts.macosScreenRecording}
                onchange={(v) => playbackStore.setPermissionReminder('macosScreenRecording', v)}
              />
            </div>
          {/if}
        </div>
      </section>

      {#if showDebug}
        <!-- 11. Debug Section -->
        <section id="section-debug" class="settings-card">
          <div class="card-header">
            <div class="header-text">
              <h3 class="card-title"><WrappingText text={t('settings.debug')} /></h3>
              <span class="card-subtext"><WrappingText text={t('settings.debugSubtext')} /></span>
            </div>

            <Button variant="ghost" size="icon" colorMode="default"
              active={settingsStore.settings.debugModeEnabled}
              onclick={() => settingsStore.toggleDebugMode()}
              title={t('settings.debugModeToggleTooltip')}
            >
              <FluentIcon
                name={settingsStore.settings.debugModeEnabled ? 'LockOpen' : 'LockClosed'}
                size={16}
              />
            </Button>
          </div>

          <div class="card-body debug-card-body">
            <!-- Collapsible Locked Hint Box -->
            <div class={['card-accordion', { expanded: !settingsStore.settings.debugModeEnabled }]}>
              <div class="card-accordion-inner">
                <div class="card-accordion-content">
                  <button
                    type="button"
                    class="locked-hint-box"
                    onclick={() => settingsStore.toggleDebugMode()}
                    title={t('settings.debugModeToggleTooltip')}
                  >
                    <FluentIcon name="LockClosed" size={16} class="lock-hint-icon" />
                    <span><WrappingText text={t('settings.debugModeToggleTooltip')} /></span>
                  </button>
                </div>
              </div>
            </div>

            <!-- Collapsible Debug Content -->
            <div class={['card-accordion', { expanded: settingsStore.settings.debugModeEnabled }]}>
              <div class="card-accordion-inner">
                <div class="card-accordion-content debug-content-flow">
                  <!-- Debug Test Buttons -->
                  <div class="debug-buttons-grid">
                    <Button variant="ghost" size="sm" colorMode="default" onclick={showSampleMessageBox}>
                      <FluentIcon name="Info" size={14} />
                      <span>{t('settings.debugMessageBox')}</span>
                    </Button>

                    <Button variant="ghost" size="sm" colorMode="default" onclick={showSampleDialog}>
                      <FluentIcon name="Document" size={14} />
                      <span>{t('settings.debugDialog')}</span>
                    </Button>

                    <Button variant="ghost" size="sm" colorMode="default" onclick={showSampleSnackbars}>
                      <FluentIcon name="Sparkle" size={14} />
                      <span>{t('settings.debugSnackbars')}</span>
                    </Button>

                    <Button variant="ghost" size="sm" colorMode="default" disabled={isSendingSentryTest} onclick={sendSentryTest} title={t('settings.sentryCooldownTooltip')}>
                      <FluentIcon name="Pulse" size={14} />
                      <span>{t('settings.sendSentryTest')}</span>
                    </Button>

                    <Button variant="ghost" size="sm" colorMode="default"
                      onclick={() => uiStore.activeTab = 'icon-debug'}
                      title={t('settings.debugCheckIconsTooltip')}
                    >
                      <FluentIcon name="Eye" size={14} />
                      <span>{t('settings.debugCheckIcons')}</span>
                    </Button>
                  </div>

                  <!-- Crash Log Verbosity -->
                  <div class="setting-group" style="margin-top: 6px;">
                    <span class="setting-label"><WrappingText text={t('settings.crashLogVerbosity')} /></span>

                    <!-- Crash Log Verbosity Slider with Step Icons & Labels -->
                    <div style="margin: 10px 0 16px 0;">
                      <Slider
                        min={0}
                        max={2}
                        step={1}
                        value={settingsStore.settings.crashLogVerbosity}
                        steps={[
                          { value: 0, label: t('settings.verbosityErrors'), icon: 'DismissCircle' },
                          { value: 1, label: t('settings.verbosityWarnings'), icon: 'Warning' },
                          { value: 2, label: t('settings.verbosityAll'), icon: 'Document' }
                        ]}
                        onchange={(val) => settingsStore.update('crashLogVerbosity', val)}
                      />
                    </div>

                    <p class="setting-description">
                      <WrappingText text={t(settingsStore.settings.crashLogVerbosity === 0
                        ? 'settings.verbosityErrorsDesc'
                        : settingsStore.settings.crashLogVerbosity === 1
                          ? 'settings.verbosityWarningsDesc' : 'settings.verbosityAllDesc')} />
                    </p>
                  </div>

                  <!-- Log Played Notes -->
                  <div class="switch-row">
                    <ToggleSwitch
                      label={t('settings.logPlayedNotes')}
                      title={t('settings.logPlayedNotesTooltip')}
                      checked={settingsStore.settings.logPlayedNotes}
                      onchange={(v) => settingsStore.update('logPlayedNotes', v)}
                    />
                  </div>

                  <!-- Bottom Debug Actions -->
                  <div class="log-actions-row">
                    <Button variant="ghost" size="md" colorMode="default"
                      onclick={() => updateStore.testSimulateVersion('7.14.3')}
                      title="Simulate v7.14.3 to test update detection against live GitHub releases"
                    >
                      <FluentIcon name="ArrowCircleUp" size={14} />
                      <span>Test Update Detection (v7.14.3)</span>
                    </Button>

                    <Button variant="ghost" size="md" colorMode="default"
                      onclick={async () => {
                        await logger.openLogsFolder();
                        notificationCenter.info(t('settings.toastTitleLogs'), t('settings.toastLogsOpened'));
                      }}
                    >
                      <FluentIcon name="Document" size={14} />
                      <span>{t('settings.openLogsFolder')}</span>
                    </Button>

                    <Button variant="ghost" size="md" colorMode="default"
                      onclick={async () => {
                        await logger.clearLogs();
                        notificationCenter.success(t('settings.toastTitleLogs'), 'Logs cleared successfully.');
                      }}
                    >
                      <FluentIcon name="DismissCircle" size={14} />
                      <span>Clear Logs</span>
                    </Button>

                    <Button variant="ghost" size="md" colorMode="danger"
                      onclick={resetAllDefaults}
                    >
                      <FluentIcon name="ArrowClockwise" loading={settingsStore.isResettingAll} size={14} />
                      <span>{t('settings.resetAllDefaults')}</span>
                    </Button>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </section>
      {/if}

      <!-- Bottom spacer allows scrolling past the bottom so small bottom sections can align to top and be marked -->
      <div class="scroll-bottom-spacer" aria-hidden="true"></div>
    </div>
  </CustomScrollViewer>
</div>

<style>
  .settings-page-layout {
    --outer-space: max(0px, 100cqw - 1420px);
    --page-gutter: round(nearest, var(--outer-space) / 2, var(--device-pixel));
    --toc-width: 260px;
    container-type: inline-size;
    container-name: settings-page;
    position: relative;
    height: 100%;
    width: 100%;
    overflow: hidden;
    display: flex;
    justify-content: center;
    user-select: none;
    background: transparent;
  }

  /* Keep navigation above the full-width viewport so both margins scroll like the cards. */
  .settings-toc-sidebar {
    position: absolute;
    left: var(--page-gutter);
    z-index: 1;
    width: var(--toc-width);
    height: 100%;
    overflow: hidden;
    border-right: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.08));
    background: transparent;
    padding: 16px 14px 28px 16px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    box-sizing: border-box;
    transition: margin-left var(--transition-normal, 0.22s cubic-bezier(0, 0, 0.2, 1)),
                opacity var(--transition-normal, 0.22s cubic-bezier(0, 0, 0.2, 1)),
                border-color var(--transition-normal, 0.22s cubic-bezier(0, 0, 0.2, 1));
  }

  :global(.toc-scroll-viewer) {
    flex: 1;
    min-height: 0;
    width: 100%;
  }

  /* Slide TOC out of bounds to the left when container space is tight because drawer is extended */
  .settings-page-layout.toc-clipped .settings-toc-sidebar {
    margin-left: calc(-1 * var(--toc-width));
    opacity: 0;
    pointer-events: none;
    border-right-color: transparent;
  }

  :global(.no-animations) .settings-toc-sidebar {
    transition: none !important;
  }

  .toc-header {
    flex-shrink: 0;
    padding: 4px 2px 12px;
    border-bottom: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.06));
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .toc-title-row {
    padding-left: 4px;
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--text-primary);
  }

  .toc-title {
    font-size: 16px;
    font-weight: 700;
    margin: 0;
    line-height: 1.2;
  }

  .result-section {
    display: block;
    margin-top: 3px;
    font-size: 11px;
    color: var(--text-secondary);
    font-weight: 400;
    text-overflow: ellipsis;
    overflow: hidden;
  }

  .no-results { padding: 8px 12px; font-size: 12px; color: var(--text-secondary); }
  .toc-nav-item:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }

  .toc-nav-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .toc-nav-item {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 10px 7px 12px;
    border-radius: 6px;
    background: transparent;
    border: none;
    color: var(--text-secondary);
    font-size: 12.5px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    position: relative;
    transition: background var(--transition-fast, 0.16s), color var(--transition-fast, 0.16s);
    outline: none;
  }

  .toc-nav-item::before {
    content: '';
    position: absolute;
    left: 2px;
    top: 6px;
    bottom: 6px;
    width: 3px;
    border-radius: 2px;
    background: var(--accent, #1DB954);
    opacity: 0;
    transform: scaleY(0.3);
    transition: opacity var(--transition-fast, 0.16s ease), transform var(--transition-fast, 0.16s ease);
  }

  .toc-nav-item:hover {
    background: var(--control-fill-hover, rgba(255, 255, 255, 0.05));
    color: var(--text-primary);
  }

  .toc-nav-item.active {
    background: var(--accent-subtle);
    color: var(--accent, #1DB954);
    font-weight: 600;
  }

  .toc-nav-item.active::before {
    opacity: 1;
    transform: scaleY(1);
  }

  .item-icon-wrap {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    flex-shrink: 0;
  }

  .item-label {
    min-width: 0;
    flex: 1;
    white-space: nowrap;
    overflow: hidden;
  }

  /* --- Right Pane: Scrollable Cards (~2/3) --- */
  :global(.settings-cards-viewer) {
    flex: 1;
    min-width: 0;
    height: 100%;
  }

  /* Collapse the navigation track without interrupting the browser's scroll anchoring. */
  .settings-page-layout :global(.settings-cards-viewport) {
    position: relative;
    display: grid;
    grid-template-columns: var(--toc-width) minmax(0, 1fr);
    transition: grid-template-columns var(--transition-normal);
  }

  .toc-clipped :global(.settings-cards-viewport) {
    grid-template-columns: 0px minmax(0, 1fr);
  }

  .search-ring {
    position: absolute;
    z-index: 1;
    pointer-events: none;
    box-sizing: border-box;
    border: 2px solid var(--accent);
    border-radius: 10px;
    opacity: 0;
  }

  .cards-column {
    grid-column: 2;
    container-type: inline-size;
    container-name: cards;
    display: flex;
    flex-direction: column;
    gap: 16px;
    margin-inline: var(--page-gutter) calc(var(--outer-space) - var(--page-gutter));
  }

  /* Initial slider measurements must not shift the restored scroll offset.
     Once initialized, keep scroll anchoring through subsequent reflows. */
  .cards-column:not(:global(.initialized)) {
    overflow-anchor: none;
  }

  /* Responsive grid: default 1 single column when approaching small widths */
  .settings-grid-2col {
    --column-gap: 24px;
    display: grid;
    grid-template-columns: 1fr;
    gap: 24px var(--column-gap);
  }

  /* Expand to 2 columns only when cards container is wide enough (>= 680px) */
  @container cards (min-width: 680px) {
    .settings-grid-2col {
      grid-template-columns: round(nearest, (100% - var(--column-gap)) / 2, var(--device-pixel)) 1fr;
      align-items: start;
    }

    #section-updates .settings-grid-2col {
      grid-template-columns: minmax(max-content, 1fr) 1fr;
    }
  }

  /* Fallback for engines without container queries */
  @supports not (container-type: inline-size) {
    @media (min-width: 1080px) {
      .settings-grid-2col {
        grid-template-columns: 1fr 1fr;
        align-items: start;
      }
    }
  }

  .grid-col-full {
    grid-column: 1 / -1;
  }

  /* Spacer to allow comfortable scrolling past bottom without excessive empty space */
  .scroll-bottom-spacer {
    height: clamp(140px, 18vh, 180px);
    flex-shrink: 0;
    pointer-events: none;
  }

  /* Match the scroll offset's physical pixel steps as previews and text reflow above it. */
  .settings-card,
  #section-player :global(.overlap-setting .roll) {
    height: calc-size(auto, round(up, size, var(--device-pixel)));
  }

  .settings-card {
    --slider-mask-color: var(--card-bg);
    contain-intrinsic-block-size: auto none;
    border: none;
    border-radius: 8px;
    background: var(--card-bg, rgba(255, 255, 255, 0.04));
    box-shadow: var(--card-shadow, 0 2px 6px rgba(0, 0, 0, 0.12));
    padding: 20px 22px;
    display: flex;
    flex-direction: column;
    gap: 20px;
    transition: background var(--transition-fast, 0.16s);
    scroll-margin-top: 16px;
  }

  /* Open menus can extend past the card's paint boundary. */
  .cards-column:global(.measured) .settings-card:not(:has(:global(.dropdown-menu), :global(.dropdown-popup))) {
    content-visibility: auto;
  }

  /* Avoid reserving a compositor layer for every idle control. */
  .settings-card :global(.switch-thumb),
  .settings-card :global(.switch-thumb)::before,
  .settings-card :global(.chevron-icon) {
    will-change: auto;
  }

  .card-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 24px;
  }

  .model-header { align-items: center; flex-wrap: wrap; gap: 8px 16px; }
  .model-header .header-text { flex: 1 1 220px; }
  .model-actions { display: flex; align-items: center; gap: 4px; }
  .header-text {
    display: flex;
    flex-direction: column;
  }

  .card-title {
    font-size: 15px;
    font-weight: 600;
    color: var(--text-primary);
    line-height: 1.25;
    margin: 0;
  }

  .card-subtext {
    display: block;
    font-size: 12px;
    color: var(--text-secondary);
    opacity: 0.8;
    margin-top: 3px;
    line-height: 1.4;
  }

  .card-body {
    display: flex;
    flex-direction: column;
    gap: 20px;
  }

  .settings-subsection {
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 14px;
    border-radius: 6px;
    background: var(--control-fill, rgba(255, 255, 255, 0.06));
  }

  .subsection-controls {
    --column-gap: 28px;
    align-items: center;
    row-gap: 18px;
  }

  .note-settings-grid {
    grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
    align-items: start;
  }

  .subsection-title {
    margin: 0;
    color: var(--text-primary);
    font-size: 13px;
    font-weight: 600;
    line-height: 1.3;
  }

  /* Setting Groups */
  .setting-group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .group-header-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 6px 12px;
    flex-wrap: wrap;
  }

  .setting-label {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--text-primary);
    user-select: none;
  }

  .group-subtext {
    font-size: 11px;
    color: var(--text-tertiary);
  }

  .setting-description {
    font-size: 11.5px;
    color: var(--text-secondary);
    opacity: 0.8;
    margin: 2px 0 0 0;
    line-height: 1.35;
  }

  /* Switch row */
  .switch-row {
    display: flex;
    align-items: center;
    justify-content: flex-start;
    padding: 6px 0;
    cursor: pointer;
  }

  .switch-row.with-desc {
    align-items: center;
  }

  .inline-controls-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .merge-settings-control {
    flex-direction: column;
    align-items: flex-start;
    justify-content: flex-start;
  }

  .inline-switch {
    gap: 12px;
    padding: 0;
    flex-shrink: 0;
  }

  .stepper-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .keypress-delay-controls {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .tolerance-stepper {
    align-items: flex-start;
    gap: 8px;
  }

  .tolerance-stepper .stepper-label {
    align-self: center;
    font-size: 10.5px;
    line-height: 1;
  }

  .stepper-label {
    font-size: 12px;
    color: var(--text-secondary);
  }

  .stepper-input-row {
    display: flex;
    align-items: center;
    gap: 0;
  }

  .stepper-unit {
    color: var(--text-tertiary);
    font-size: 11px;
    margin-left: 5px;
  }

  .fluent-num-input {
    width: 76px;
    height: 30px;
    border-radius: 6px;
    background: var(--control-fill, rgba(255, 255, 255, 0.06));
    border: 1px solid transparent;
    color: var(--text-primary);
    font-size: 12.5px;
    padding: 0 8px;
    outline: none;
    transition: background var(--transition-fast), border-color var(--transition-fast), box-shadow var(--transition-fast);
  }

  .tolerance-stepper .fluent-num-input {
    width: 76px;
    height: 28px;
    padding: 6px 10px;
    border: none;
    border-radius: var(--radius-sm);
    background: var(--bg-tertiary);
    font-size: 13px;
  }

  .fluent-num-input:hover {
    background: var(--control-fill-hover, rgba(255, 255, 255, 0.09));
    border-color: transparent;
  }

  .fluent-num-input:focus {
    border-color: var(--accent, #1DB954);
    box-shadow: 0 0 0 2px var(--accent-glow, rgba(29, 185, 84, 0.35)), 0 0 8px var(--accent-glow, rgba(29, 185, 84, 0.2));
  }

  .input-hint {
    font-size: 11.5px;
    color: var(--text-tertiary);
  }

  /* Reserve enough room for the label, key combination, and actions in each entry. */
  .hotkeys-list {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 440px), 1fr));
    gap: 8px 16px;
    margin-top: 4px;
  }

  [data-view-hotkeys] .hotkeys-list { margin: 0; padding: 4px 12px 12px; }

  /* Path browse row */
  .path-browse-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .config-actions {
    flex-wrap: wrap;
    min-width: 0;
    margin-left: -14px;
  }

  .fluent-path-input {
    display: flex;
    align-items: center;
    min-width: 0;
    flex: 1;
    height: 32px;
    padding: 0 10px 2px;
    border-radius: 6px;
    background: var(--control-fill, rgba(255, 255, 255, 0.04));
    opacity: 0.75;
    color: var(--text-primary);
    font-size: 12px;
    line-height: 16px;
    overflow: hidden;
    user-select: none;
    pointer-events: none;
  }

  .fluent-path-input :global(.overflow-text) {
    width: 100%;
  }

  /* Game Locations */
  .game-locations-list {
    padding: 8px 14px 12px;
    display: grid;
    grid-template-columns: 1fr;
    gap: 8px 14px;
  }

  @container cards (min-width: 720px) {
    .game-locations-list {
      grid-template-columns: 1fr 1fr;
    }
  }

  @supports not (container-type: inline-size) {
    @media (min-width: 1100px) {
      .game-locations-list {
        grid-template-columns: 1fr 1fr;
      }
    }
  }

  .game-path-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 8px;
    background: var(--card-bg, rgba(255, 255, 255, 0.02));
    border-radius: 4px;
  }

  .game-meta {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }

  .game-name {
    font-size: 12px;
    font-weight: 500;
    color: var(--text-primary);
  }

  .game-current-path {
    font-size: 11px;
    color: var(--text-secondary);
    opacity: 0.75;
    white-space: nowrap;
    overflow: hidden;
  }

  .game-path-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  /* Keep cache preferences together, with cleanup actions in a separate footer. */
  .storage-settings-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 180px), 1fr));
    gap: 20px 24px;
    padding-top: 4px;
  }

  .storage-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    padding-top: 16px;
    border-top: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.06));
  }

  /* Key Offsets Grid */
  .key-offsets-grid {
    display: grid;
    grid-template-columns: repeat(2, max-content);
    gap: 48px;
    justify-content: start;
  }

  .key-transpositions-layout {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(250px, 1fr));
    align-items: start;
    gap: 18px 28px;
  }

  .key-transpositions-left,
  .key-transpositions-right {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }

  .sub-setting {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .sub-label {
    font-size: 11.5px;
    color: var(--text-secondary);
  }

  .auto-check-row {
    display: flex;
    align-items: center;
    gap: 12px 32px;
    padding-block: 6px;
    flex-wrap: wrap;
    min-width: 0;
  }

  .update-frequency-setting {
    display: flex;
    align-items: center;
    gap: 8px;
    white-space: nowrap;
    transition: opacity var(--transition-fast, 0.18s ease);
  }

  .update-frequency-setting.disabled {
    opacity: 0.45;
    pointer-events: none;
  }

  /* Version display */
  .version-display-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--border-subtle, rgba(255, 255, 255, 0.06));
  }

  .version-info {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .version-info :global(.version-arrow) {
    stroke: currentColor;
    stroke-width: 1;
  }

  .version-tag {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--text-primary);
  }

  .target-version {
    font-size: 13px;
    font-weight: 600;
    color: var(--accent, #1DB954);
  }

  .version-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .badge-pill {
    display: inline-flex;
    align-items: center;
    padding: 3px 8px;
    border-radius: 12px;
    font-size: 11px;
    font-weight: 600;
  }

  .update-badge {
    background: var(--accent, #1DB954);
    color: #ffffff;
  }

  .anim-control-wrap {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  /* Debug grid */
  .debug-buttons-grid {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .log-actions-row {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 6px;
  }

  /* Expandable Card Accordions */
  .settings-card :global(.card-accordion) {
    display: grid;
    grid-template-rows: 0fr;
    transition: grid-template-rows var(--transition-slow, 0.25s cubic-bezier(0.1, 0.9, 0.2, 1));
  }

  .settings-card :global(.card-accordion.expanded) {
    grid-template-rows: 1fr;
  }

  .settings-card :global(.card-accordion-inner) {
    min-height: 0;
    overflow: hidden;
    visibility: hidden;
    pointer-events: none;
    transition: visibility var(--transition-slow, 0.25s);
  }

  .settings-card :global(.card-accordion.expanded > .card-accordion-inner) {
    visibility: visible;
    pointer-events: auto;
  }

  .settings-card :global(.card-accordion-content) {
    opacity: 0;
    transform: translateY(-8px);
    transition: opacity var(--transition-normal, 0.2s cubic-bezier(0.1, 0.9, 0.2, 1)),
                transform var(--transition-slow, 0.25s cubic-bezier(0.1, 0.9, 0.2, 1));
  }

  .settings-card :global(.card-accordion.expanded > .card-accordion-inner > .card-accordion-content) {
    opacity: 1;
    transform: translateY(0);
  }

  :global(.no-animations) .settings-card :global(.card-accordion),
  :global(.no-animations) .settings-card :global(.card-accordion-inner),
  :global(.no-animations) .settings-card :global(.card-accordion-content) {
    transition: none !important;
  }

  .debug-card-body {
    gap: 0;
  }

  .debug-content-flow {
    display: flex;
    flex-direction: column;
    gap: 20px;
    padding-top: 4px;
  }

  .hotkey-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .hotkey-group + .hotkey-group {
    border-top: 1px solid var(--border-subtle);
    padding-top: 20px;
  }

  /* Give the edit glow and search outline room outside the grid while it folds. */
  .hotkey-group :global(.card-accordion-inner) {
    overflow: clip;
    overflow-clip-margin: 12px;
  }

  @supports not (overflow-clip-margin: 12px) {
    .hotkey-group :global(.card-accordion.expanded > .card-accordion-inner) {
      overflow: visible;
    }
  }

  .hotkeys-expand-flow {
    display: flex;
    flex-direction: column;
    padding-top: 12px;
    gap: 12px;
  }

  .locked-hint-box {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 9px 12px;
    border-radius: 6px;
    background: var(--control-fill, rgba(255, 255, 255, 0.02));
    border: 1px dashed var(--border-subtle, rgba(255, 255, 255, 0.08));
    font-size: 12px;
    font-family: inherit;
    color: var(--text-tertiary);
    cursor: pointer;
    text-align: left;
    outline: none;
    transition: background var(--transition-fast, 0.16s),
                color var(--transition-fast, 0.16s),
                border-color var(--transition-fast, 0.16s);
  }

  .locked-hint-box:hover {
    background: var(--control-fill-hover, rgba(255, 255, 255, 0.05));
    color: var(--text-secondary);
    border-color: var(--border-medium, rgba(255, 255, 255, 0.16));
  }

  .setting-header {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .setting-header .setting-description {
    margin: 0;
  }

  .audio-controls-column { display: flex; flex-direction: column; gap: 24px; min-width: 0; }
  .game-preview-timing { display: flex; flex-direction: column; gap: 8px; margin-top: 8px; }

  .setting-label.is-overshoot {
    color: var(--warning-color, #F59E0B);
  }

  .volume-slider-row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    margin: 4px 0 2px 0;
  }

  .vol-mute-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 6px;
    border-radius: 4px;
    flex-shrink: 0;
  }

  .volume-slider-wrap {
    flex: 1;
    min-width: 0;
  }
</style>
