import type { DeepLink } from '../../../shared/types/ipc.js';
import { DEFAULT_UI_PREFERENCES } from '../../../shared/defaults/settings.js';
import { loadUiPreferences, saveUiPreferences } from '../backend/preferences.js';
import { notificationCenter, type ToastPositionOffset } from '../ui/notificationCenter.svelte';
import { logger } from '../infrastructure/logger.js';
import type { UiPreferences } from '../../../shared/types/settings.js';
import { normalizePage, normalizeStudio, boundedNumber } from '../utils/sessionPreferences.js';

export interface DialogActionButton {
  text: string;
  variant?: 'primary' | 'secondary' | 'accent' | 'danger' | 'ghost';
  appearance?: string;
  action?: () => boolean | void | Promise<boolean | void>;
}

export type DialogActionOutcome = 'Confirmed' | 'Cancelled' | 'Custom' | 'None' | string;

export interface DialogActionRequest {
  title?: string;
  subtitle?: string;
  icon?: string;
  iconColor?: string;
  body?: string;
  content?: any;
  dialogMaxWidth?: number;
  hideFooter?: boolean;
  showCloseButton?: boolean;
  confirmButton?: DialogActionButton | null;
  cancelButton?: DialogActionButton | null;
  customButton?: DialogActionButton | null;
  buttons?: DialogActionButton[];
  onClose?: () => void;
  size?: 'normal' | 'large';
  _resolve?: (outcome: DialogActionOutcome) => void;
}

function sameDeepLink(a: DeepLink, b: DeepLink) {
  switch (a.kind) {
    case 'addSource': return b.kind === a.kind && a.url === b.url;
    case 'addModel': return b.kind === a.kind && a.url === b.url && a.model === b.model;
    case 'selectModel': return b.kind === a.kind && a.model === b.model;
  }
}

class UiStore {
  // Navigation & Tabs
  static readonly MAIN_TABS = ['tracks', 'studio', 'converter', 'sheet', 'instrument', 'queue', 'songs', 'discover', 'settings'] as const;

  private _activeTab = $state<string>(DEFAULT_UI_PREFERENCES.lastViewedPage);
  tabHistory = $state<string[]>([DEFAULT_UI_PREFERENCES.lastViewedPage]);
  tabHistoryIndex = $state<number>(0);
  private _isNavigatingHistory = false;
  preSettingsDrawerWidth: number | null = null;
  preRightSidebarNavWidth: number | null = null;

  // Window & Screen Responsiveness
  windowWidth = $state<number>(typeof window !== 'undefined' ? window.innerWidth : 1200);
  isSmallScreen = $derived(this.windowWidth < 1100);

  updateWindowWidth(w: number) {
    this.windowWidth = w;
    if (this.isSmallScreen && this.libraryWidth > 85) {
      this.makeRoomForLibrary();
    }
    if (this.isSmallScreen && this.libraryWidth > 280) {
      this.setLibraryWidth(260, false);
    }
    if (this.isSmallScreen && this.preRightSidebarNavWidth && this.preRightSidebarNavWidth > 280) {
      this.preRightSidebarNavWidth = 260;
    }
    if (this.isSmallScreen && this.preSettingsDrawerWidth && this.preSettingsDrawerWidth > 280) {
      this.preSettingsDrawerWidth = 260;
    }
  }

  // Bottom Controls Dropdown / Picker State
  isBottomPickerActive = $state<boolean>(false);

  // Tracks and Studio share this filter for the current session.
  showEmptyTracks = $state(false);
  studioSidebarCollapsed = $state<boolean>(DEFAULT_UI_PREFERENCES.studioSidebarCollapsed);
  converterSidebarCollapsed = $state(false);
  private transcriptionSpeeds = new Map<string, number>();

  transcriptionSpeed(draftId: string, versionId?: string) {
    return this.transcriptionSpeeds.get(versionId ? `${draftId}/${versionId}` : draftId)
      ?? this.transcriptionSpeeds.get(draftId) ?? 1;
  }

  rememberTranscriptionSpeed(draftId: string, versionId: string | undefined, speed: number) {
    const key = versionId ? `${draftId}/${versionId}` : draftId;
    this.transcriptionSpeeds.delete(key);
    this.transcriptionSpeeds.set(key, speed);
    if (this.transcriptionSpeeds.size > 256) this.transcriptionSpeeds.delete(this.transcriptionSpeeds.keys().next().value!);
    saveUiPreferences({ transcriptionSpeeds: [...this.transcriptionSpeeds] });
  }

  private converterSidebarAvailable = false;
  discoverySidebarCollapsed = $state(true);
  studio = $state(normalizeStudio());
  // A song can change while Studio is unmounted. The first ready canvas consumes this request.
  studioFitSongId: string | null = null;
  songsSortMode = $state<NonNullable<UiPreferences['songsSortMode']>>(DEFAULT_UI_PREFERENCES.songsSortMode);
  songsSortDirection = $state<'asc' | 'desc'>(DEFAULT_UI_PREFERENCES.songsSortDirection);

  // Instrument View Stage State
  instrumentStage = $state<'game' | 'piano'>('game');
  instrumentGameSelected = $state<boolean>(true);
  instrumentPianoSelected = $state<boolean>(true);
  instrumentCompactStage = $state<boolean>(
    typeof window !== 'undefined' ? window.innerHeight < 800 : false
  );

  setInstrumentStage(stage: 'game' | 'piano', isUserAction = true) {
    this.instrumentStage = stage;
    if (isUserAction) {
      saveUiPreferences({ instrumentStage: stage });
    }
  }

  setInstrumentToggles(game: boolean, piano: boolean, isUserAction = true) {
    this.instrumentGameSelected = game;
    this.instrumentPianoSelected = piano;
    if (isUserAction) {
      saveUiPreferences({
        instrumentGameSelected: game,
        instrumentPianoSelected: piano,
      });
    }
  }

  private lastPreferencesSnapshot = '';

  persistPreferences(selectedPlaylistId: string) {
    const preferences: UiPreferences = {
      lastViewedPage: normalizePage(this.activeTab),
      selectedPlaylistId,
      songsSortMode: this.songsSortMode,
      songsSortDirection: this.songsSortDirection,
      studioSidebarCollapsed: this.studioSidebarCollapsed,
      studio: { ...this.studio },
      instrumentStage: this.instrumentStage,
      instrumentGameSelected: this.instrumentGameSelected,
      instrumentPianoSelected: this.instrumentPianoSelected,
    };
    const snapshot = JSON.stringify(preferences);
    if (snapshot === this.lastPreferencesSnapshot) return;
    this.lastPreferencesSnapshot = snapshot;
    saveUiPreferences(preferences);
  }

  setStudioSidebarCollapsed = (collapsed: boolean) => {
    if (this.studioSidebarCollapsed === collapsed) return;
    this.studioSidebarCollapsed = collapsed;

    if (this.activeTab === 'studio') this.coordinateRightSidebar(collapsed);
  };

  setConverterSidebarAvailable(available: boolean) {
    if (this.converterSidebarAvailable === available) return;
    this.converterSidebarAvailable = available;
    if (this.activeTab === 'converter' && !this.converterSidebarCollapsed) this.coordinateRightSidebar(!available);
  }

  setConverterSidebarCollapsed(collapsed: boolean) {
    if (this.converterSidebarCollapsed === collapsed) return;
    this.converterSidebarCollapsed = collapsed;
    if (this.activeTab === 'converter' && this.converterSidebarAvailable) this.coordinateRightSidebar(collapsed);
  }

  private makeRoomForLibrary() {
    if (this.activeTab === 'studio') this.studioSidebarCollapsed = true;
    if (this.activeTab === 'converter' && this.converterSidebarAvailable) this.converterSidebarCollapsed = true;
    if (this.activeTab === 'discover') this.discoverySidebarCollapsed = true;
  }

  private rollSidebarOpen(tab: string) {
    return tab === 'studio' ? !this.studioSidebarCollapsed
      : tab === 'converter' && this.converterSidebarAvailable && !this.converterSidebarCollapsed;
  }

  setDiscoverySidebarCollapsed(collapsed: boolean) {
    if (this.discoverySidebarCollapsed === collapsed) return;
    this.discoverySidebarCollapsed = collapsed;
    if (this.activeTab === 'discover') this.coordinateRightSidebar(collapsed);
  }

  private coordinateRightSidebar(collapsed: boolean) {
    if (!collapsed && this.isSmallScreen) {
      this.preRightSidebarNavWidth = this.libraryWidth > 85 ? this.libraryWidth : null;
      this.setLibraryWidth(80, false);
    } else if (collapsed && this.preRightSidebarNavWidth !== null) {
      this.setLibraryWidth(this.preRightSidebarNavWidth, false);
      this.preRightSidebarNavWidth = null;
    }
  }

  toggleStudioSidebar = () => {
    this.setStudioSidebarCollapsed(!this.studioSidebarCollapsed);
  };

  requestedSettingsSection = $state<string | undefined>(undefined);
  requestedSongId = $state<string | undefined>(undefined);
  settingsSectionNonce = $state<number>(0);
  private deepLinks = $state.raw<DeepLink[]>([]);
  private handlingDeepLink = $state(false);
  pendingDeepLink = $state.raw<DeepLink | undefined>(undefined);
  readonly nextDeepLink = $derived(this.handlingDeepLink || this.pendingDeepLink ? undefined : this.deepLinks[0]);

  openMidiSourceSettings() {
    this.requestedSettingsSection = 'section-midi-sources';
    this.settingsSectionNonce += 1;
    this.activeTab = 'settings';
  }

  // Keep the current request in the queue until its dialog or source
  // installation finishes. A mixed batch must not switch views mid-request.
  enqueueDeepLinks(links: DeepLink[]) {
    const queue = [...this.deepLinks];
    for (const link of links) {
      if (queue.length >= 16) break;
      if (!queue.some(item => sameDeepLink(item, link))) queue.push(link);
    }
    this.deepLinks = queue;
    // A user may have left the first-visit notice for Settings. A new
    // activation should bring the waiting view back without losing its link.
    const waiting = this.pendingDeepLink;
    if (waiting && this.activeTab !== (waiting.kind === 'addSource' ? 'settings' : 'converter')) {
      this.pendingDeepLink = undefined;
    }
  }

  openNextDeepLink() {
    const link = this.nextDeepLink;
    if (!link || this.activeDialog) return;
    this.gameSelectorOpen = false;
    if (link.kind === 'addSource') this.openMidiSourceSettings();
    else this.activeTab = 'converter';
    this.pendingDeepLink = link;
  }

  async handleDeepLink(link: DeepLink, action: () => Promise<void>) {
    if (link !== this.pendingDeepLink || this.activeDialog) return;
    this.handlingDeepLink = true;
    this.pendingDeepLink = undefined;
    try {
      await action();
    } finally {
      this.deepLinks = this.deepLinks.slice(1);
      this.handlingDeepLink = false;
    }
  }

  private handleTabTransition(fromTab: string, toTab: string) {
    if (fromTab === 'settings') this.requestedSettingsSection = undefined;
    if (fromTab === 'discover') this.setDiscoverySidebarCollapsed(true);

    // Settings and the two piano roll pages can temporarily compress navigation.
    if (fromTab !== 'settings' && toTab === 'settings') {
      const currentWidth = this.libraryWidth > 85 ? this.libraryWidth : this.preRightSidebarNavWidth;
      if (currentWidth && currentWidth > 85) {
        this.preSettingsDrawerWidth = currentWidth;
        this.preRightSidebarNavWidth = null;
        this.setLibraryWidth(80, false);
      } else {
        this.preSettingsDrawerWidth = null;
      }
      return;
    }

    if (fromTab === 'settings') {
      if (this.preSettingsDrawerWidth !== null) this.setLibraryWidth(this.preSettingsDrawerWidth, false);
      this.preSettingsDrawerWidth = null;
    } else if (fromTab === 'studio' || fromTab === 'converter') {
      this.coordinateRightSidebar(true);
    }
    if (this.rollSidebarOpen(toTab)) this.coordinateRightSidebar(false);
  }

  get activeTab(): string {
    return this._activeTab;
  }

  set activeTab(val: string) {
    const normalized = (val || DEFAULT_UI_PREFERENCES.lastViewedPage).toLowerCase();
    if (this._activeTab === normalized) return;
    const prevTab = this._activeTab;
    this.handleTabTransition(prevTab, normalized);
    this._activeTab = normalized;
    logger.pageVisit(normalized, `tab-change-from-${prevTab}`);

    if (!this._isNavigatingHistory) {
      const newHist = this.tabHistory.slice(0, this.tabHistoryIndex + 1);
      newHist.push(normalized);
      this.tabHistory = newHist;
      this.tabHistoryIndex = newHist.length - 1;
    }
  }

  // Dialogs & Modals
  gameSelectorOpen = $state<boolean>(false);
  gameSelectorAnchor = $state<HTMLElement | null>(null);
  activeDialog = $state<string | null>(null);
  dialogData = $state<any>(null);
  private accessibilityPending: { screenRecording: boolean; lost: boolean } | null = null;

  get permissionPrompt() {
    return this.activeDialog === 'accessibility' ? this.dialogData : this.accessibilityPending;
  }

  requestAccessibility(data = { screenRecording: false, lost: false }) {
    // Background MIDI errors must not replace an unsaved edit or confirmation.
    if (this.activeDialog && this.activeDialog !== 'accessibility') this.accessibilityPending = data;
    else this.openDialog('accessibility', data);
  }

  clearPermissionDialog() {
    this.accessibilityPending = null;
    if (this.activeDialog === 'accessibility') this.closeDialog();
  }

  openDialog(name: string, data?: any) {
    this.activeDialog = name;
    this.dialogData = data ?? null;
  }

  showActionDialog(request: DialogActionRequest): Promise<DialogActionOutcome> {
    return new Promise((resolve) => {
      this.openDialog('action', {
        ...request,
        _resolve: resolve
      });
    });
  }

  closeDialog() {
    if (this.dialogData && typeof this.dialogData === 'object' && this.dialogData._resolve) {
      this.dialogData._resolve('Cancelled');
    }
    this.activeDialog = null;
    this.dialogData = null;
    if (this.accessibilityPending) {
      this.openDialog('accessibility', this.accessibilityPending);
      this.accessibilityPending = null;
    }
  }

  // Library Sidebar Layout (Compressed: 80px, 2-Column: 260px, 3-Column: 340px)
  libraryWidth = $state<number>(DEFAULT_UI_PREFERENCES.libraryWidth);
  lastExpandedWidth = $state<number>(DEFAULT_UI_PREFERENCES.libraryExpandedWidth);
  libraryMode = $derived<'compressed' | 'two-column' | 'three-column'>(
    this.libraryWidth <= 85
      ? 'compressed'
      : (this.isSmallScreen || this.libraryWidth < 315)
        ? 'two-column'
        : 'three-column'
  );

  setLibraryWidth(width: number, isUserAction = true) {
    const maxW = this.isSmallScreen ? 280 : 385;
    const clamped = width <= 85 ? 80 : Math.min(Math.max(width, 220), maxW);
    this.libraryWidth = clamped;
    if (isUserAction) {
      if (this.isSmallScreen && clamped > 85) this.makeRoomForLibrary();
      if (this.activeTab === 'discover') {
        this.preRightSidebarNavWidth = null;
      } else if (this.activeTab === 'studio' || this.activeTab === 'converter') {
        this.preRightSidebarNavWidth = clamped > 85 ? clamped : null;
      } else if (this.activeTab === 'settings') {
        if (clamped > 85) {
          this.preSettingsDrawerWidth = clamped;
        } else {
          this.preSettingsDrawerWidth = null;
        }
      }
    }

    if (clamped > 85) this.lastExpandedWidth = clamped;
    if (isUserAction) saveUiPreferences({
      libraryWidth: clamped,
      libraryExpandedWidth: this.lastExpandedWidth,
    });
  }

  setLibraryMode(mode: 'compressed' | 'two-column' | 'three-column', isUserAction = true) {
    if (mode === 'compressed') {
      this.setLibraryWidth(80, isUserAction);
    } else if (mode === 'two-column') {
      this.setLibraryWidth(260, isUserAction);
    } else if (mode === 'three-column') {
      this.setLibraryWidth(this.isSmallScreen ? 260 : 340, isUserAction);
    }
  }

  toggleLibraryExpanded(isUserAction = true) {
    if (this.libraryWidth <= 85) {
      let target = this.lastExpandedWidth || 340;
      if (this.isSmallScreen) {
        target = Math.min(target, 280);
        if (target < 220) target = 260;
      }
      this.setLibraryWidth(target, isUserAction);
    } else {
      this.setLibraryWidth(80, isUserAction);
    }
  }

  goBack() {
    // If a modal dialog is open, dismiss it first
    if (this.activeDialog) {
      this.closeDialog();
      return;
    }
    // If the game selector flyout is open, dismiss it first
    if (this.gameSelectorOpen) {
      this.gameSelectorOpen = false;
      return;
    }

    if (this.tabHistoryIndex > 0) {
      this._isNavigatingHistory = true;
      this.tabHistoryIndex--;
      const target = this.tabHistory[this.tabHistoryIndex];
      const prev = this._activeTab;
      this.handleTabTransition(prev, target);
      this._activeTab = target;
      this._isNavigatingHistory = false;
      return;
    }

    // Fallback: move to previous page in drawer tab order
    const tabs = UiStore.MAIN_TABS;
    const curr = this._activeTab.toLowerCase();
    const idx = tabs.indexOf(curr as any);
    const prevIdx = idx > 0 ? idx - 1 : tabs.length - 1;
    this.activeTab = tabs[prevIdx];
  }

  goForward() {
    if (this.tabHistoryIndex < this.tabHistory.length - 1) {
      this._isNavigatingHistory = true;
      this.tabHistoryIndex++;
      const target = this.tabHistory[this.tabHistoryIndex];
      const prev = this._activeTab;
      this.handleTabTransition(prev, target);
      this._activeTab = target;
      this._isNavigatingHistory = false;
      return;
    }

    // Fallback: move to next page in drawer tab order
    const tabs = UiStore.MAIN_TABS;
    const curr = this._activeTab.toLowerCase();
    const idx = tabs.indexOf(curr as any);
    const nextIdx = (idx >= 0 && idx < tabs.length - 1) ? idx + 1 : 0;
    this.activeTab = tabs[nextIdx];
  }

  async init() {
    if (typeof window !== 'undefined') this.windowWidth = window.innerWidth;
    try {
      const preferences = await loadUiPreferences();
      this.transcriptionSpeeds.clear();
      if (Array.isArray(preferences.transcriptionSpeeds)) {
        for (const pair of preferences.transcriptionSpeeds.slice(-256)) {
          if (!Array.isArray(pair)) continue;
          const [id, speed] = pair;
          if (typeof id === 'string' && Number.isFinite(speed) && speed >= 0.1 && speed <= 4) {
            this.transcriptionSpeeds.set(id, speed);
          }
        }
      }
      this.studio = normalizeStudio(preferences.studio ?? {});
      this.studioSidebarCollapsed = typeof preferences.studioSidebarCollapsed === 'boolean' ? preferences.studioSidebarCollapsed : DEFAULT_UI_PREFERENCES.studioSidebarCollapsed;
      this.songsSortMode = ['custom', 'title', 'artist', 'dateAdded', 'duration'].includes(preferences.songsSortMode ?? '')
        ? preferences.songsSortMode! : DEFAULT_UI_PREFERENCES.songsSortMode;
      this.songsSortDirection = preferences.songsSortDirection === 'desc' ? 'desc' : 'asc';
      this.setLibraryWidth(boundedNumber(preferences.libraryWidth, DEFAULT_UI_PREFERENCES.libraryWidth, 80, 385), false);
      this.lastExpandedWidth = boundedNumber(preferences.libraryExpandedWidth, DEFAULT_UI_PREFERENCES.libraryExpandedWidth, 220, 385);
      const tab = normalizePage(preferences.lastViewedPage);
      this.handleTabTransition('songs', tab);
      this._activeTab = tab;
      this.tabHistory = [tab];
      this.tabHistoryIndex = 0;
      if (preferences.instrumentStage === 'game' || preferences.instrumentStage === 'piano') {
        this.instrumentStage = preferences.instrumentStage;
      }
      if (typeof preferences.instrumentGameSelected === 'boolean') {
        this.instrumentGameSelected = preferences.instrumentGameSelected;
      }
      if (typeof preferences.instrumentPianoSelected === 'boolean') {
        this.instrumentPianoSelected = preferences.instrumentPianoSelected;
      }
    } catch (error) {
      console.warn('[UiStore] Could not load preferences:', error);
    }
  }

  setToastOffset(offset: ToastPositionOffset, id?: string) {
    return notificationCenter.setToastOffset(offset, id);
  }

  resetToastOffset(id?: string) {
    notificationCenter.resetToastOffset(id);
  }
}

export const uiStore = new UiStore();

if (typeof window !== 'undefined') {
  (window as any).uiStore = uiStore;
}
