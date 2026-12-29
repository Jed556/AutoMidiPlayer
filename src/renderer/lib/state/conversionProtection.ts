import type { ConversionChoice, ConverterProgress, ProtectedRoutes, TranscriptionSettings } from '$shared/types/converter';
import { api } from '../backend';
import { settingsStore } from './settingsStore.svelte.js';
import { gameStore } from './gameStore.svelte.js';
import { uiStore } from './uiStore.svelte.js';
import { notificationCenter } from '../ui/notificationCenter.svelte';
import { t } from '../i18n';
import { default as ConversionDecision } from '../components/Converter/ConversionDecision.svelte';

type Decision = { action: Exclude<ConversionChoice, 'alwaysAsk'>; remember: boolean };
type Output = ProtectedRoutes & { valid: () => boolean; playing: boolean };
type Session = { attempt: string; game: string };

export function policy(prefs: TranscriptionSettings, canPause: boolean): ConversionChoice {
  if (prefs.playbackProtection === false) return 'keepConverting';
  const choice = canPause ? prefs.whenModelCanPause : prefs.whenModelCannotPause;
  if (choice === 'keepConverting' || choice === 'stopConversion') return choice;
  if (canPause && choice === 'pauseConversion') return choice;
  return 'alwaysAsk';
}

function target() {
  const game = gameStore.activeGame;
  return JSON.stringify([game?.id, game?.pid, game?.isRunning, game?.requiresManualFocus]);
}

function running(run: ConverterProgress | null): run is ConverterProgress & { attempt: string; draftId: string } {
  return !!run?.attempt && !!run.draftId && run.stage !== 'cancelling';
}

async function remember(canPause: boolean, decision: Decision) {
  if (!decision.remember) return;
  if (canPause) await settingsStore.setTranscription('whenModelCanPause', decision.action);
  else if (decision.action !== 'pauseConversion') {
    await settingsStore.setTranscription('whenModelCannotPause', decision.action);
  }
}

/** One decision at the game output boundary. A device connection and a
 * song queue have separate lifetimes. Neither depends on the Converter tab. */
export class ConversionProtection {
  // All desktop starts go through ConverterStore. Keep Windows' synchronous
  // mode switch when no conversion can conflict with the new route.
  active = false;
  private revision = 0;
  private launching?: ProtectedRoutes & { game: string };
  private songSession?: Session;
  private liveSession?: Session;
  private request?: number;
  private approvedGame?: string;
  restoredFocus = false;
  heldSong = false;
  get pending() { return this.request !== undefined; }

  private dismiss(id: number) {
    if (uiStore.activeDialog === 'action' && uiStore.dialogData?.conversionRequest === id) {
      uiStore.closeDialog();
    }
  }

  interrupt() {
    this.revision++;
    if (this.request !== undefined) this.dismiss(this.request);
  }

  endSong() {
    this.songSession = undefined;
    this.approvedGame = undefined;
    if (this.launching) this.launching.song = false;
  }
  sameGame() { return !this.approvedGame || this.approvedGame === target(); }
  endLive() {
    this.liveSession = undefined;
    if (this.launching) this.launching.live = false;
  }

  // A preflight choice was already applied to the native request. Bind it
  // to the first attempt so a queue change won't ask about the same run.
  observe(run: ConverterProgress | null) {
    if (!this.launching || !run?.attempt || !run.draftId) return;
    if (this.launching.game === target()) this.rememberSession(this.launching, run.attempt);
    this.launching = undefined;
  }

  private async present(id: number, dialog: Parameters<typeof uiStore.showActionDialog>[0],
    valid: () => boolean, attempt?: string) {
    if (uiStore.activeDialog || !valid()) return 'Cancelled';
    let expire!: () => void;
    const expired = new Promise<'Cancelled'>(resolve => { expire = () => resolve('Cancelled'); });
    let checking = false;
    const timer = setInterval(async () => {
      if (checking) return;
      checking = true;
      try {
        if (uiStore.activeDialog !== 'action' || uiStore.dialogData?.conversionRequest !== id) {
          expire(); // Another action replaced this dialog without closing it.
        } else if (!valid() || (attempt && (await api.converter.progress())?.attempt !== attempt)) {
          this.dismiss(id);
        }
      } catch { this.dismiss(id); }
      finally { checking = false; }
    }, 450);
    try { return await Promise.race([uiStore.showActionDialog(dialog), expired]); }
    finally { clearInterval(timer); }
  }

  private async ask(id: number, canPause: boolean, song: boolean, starting: boolean, valid: () => boolean,
    attempt?: string, canCancel = true): Promise<Decision | null> {
    if (uiStore.activeDialog || !valid()) return null;
    let choice: Decision | null = null;
    const dialog = {
      conversionRequest: id, canPause, canCancel, song, starting,
      title: t(starting ? 'converter.beforeStart' : song ? 'converter.songConflict' : 'converter.liveConflict'),
      body: t(starting ? 'converter.activeOutput' : !canCancel ? 'converter.cannotStop' : canPause ? 'converter.conflictBody' : 'converter.nonPausingBody'),
      icon: 'Warning', content: ConversionDecision,
      cancelButton: { text: t('dialogs.cancel'), variant: 'ghost' as const },
      conversionChoice: (action: Decision['action'], checked: boolean) => {
        const allowed = action === 'keepConverting' || (canPause && action === 'pauseConversion') ||
          (!starting && canCancel && action === 'stopConversion');
        if (allowed && !choice && valid() && uiStore.dialogData?.conversionRequest === id) {
          choice = { action, remember: checked };
        }
      },
    };
    await this.present(id, dialog, valid, attempt);
    return valid() ? choice : null;
  }

  private report(error: unknown) {
    notificationCenter.error(t('nav.converter'), String(error));
  }

  private rememberSession(routes: ProtectedRoutes, attempt: string) {
    const session = { game: target(), attempt };
    if (routes.song) this.songSession = session;
    if (routes.live) this.liveSession = session;
  }

  async beforeMode(playing: boolean, valid: () => boolean): Promise<boolean> {
    if (this.pending || !valid()) return false;
    this.heldSong = false;
    this.restoredFocus = false;
    try {
      const state = await api.midiInput.getState();
      if (!valid()) return false;
      const live = !!(state.active || state.starting);
      if (!playing && !live) return true;
      const sameInput = async () => {
        const current = await api.midiInput.getState();
        return !!(current.active || current.starting) === live && current.selectedPortId === state.selectedPortId;
      };
      return this.beforeOutput({ song: playing, live, playing, valid }, sameInput);
    } catch (e) {
      if (valid()) this.report(e);
      return false;
    }
  }

  /** Only actual output starts the native idle clock. Arming it here is
   * safe even if the user never presses a key or a song fails to load. */
  async beforeOutput(output: Output, sameInput?: () => Promise<boolean>): Promise<boolean> {
    if (this.pending) return false;
    const id = ++this.revision;
    this.request = id;
    const game = target();
    const valid = () => id === this.revision && output.valid() && target() === game;
    const routes = { song: output.song, live: output.live };
    let held = false;
    this.restoredFocus = false;
    this.heldSong = false;
    if (output.song) this.approvedGame = game;
    try {
      const run = await api.converter.progress();
      if (!valid() || run?.stage === 'cancelling' && run.draftId) return false;
      if (!running(run)) return true;
      this.observe(run);
      const attempt = run.attempt;
      const canPause = !!run.canPause;
      const matches = (session?: Session) => session?.attempt === attempt && session.game === game;
      const prefs = settingsStore.settings.midiTranscription;
      if (prefs.playbackProtection && (!output.song || matches(this.songSession)) &&
          (!output.live || matches(this.liveSession))) return true;

      const action = policy(prefs, canPause);
      const canCancel = run.canCancel !== false;
      const ask = action === 'alwaysAsk' || (action === 'stopConversion' && !canCancel);
      const active = async () => {
        const current = await api.converter.progress();
        return valid() && current?.attempt === attempt && !!current.canPause === canPause &&
          (current.canCancel !== false) === canCancel && running(current);
      };
      if (ask || action === 'stopConversion') {
        if (output.playing) {
          await api.playback.pause();
          this.heldSong = true;
        }
        if (!valid()) return false;
        held = true;
        await api.converter.hold(true, ask);
        if (!await active()) return false;
      }
      const decision = ask ? await this.ask(id, canPause, output.song, false, valid, attempt, canCancel)
        : { action, remember: false };
      if (!decision || !valid() || (ask && !await active())) return false;
      if (sameInput && (!await sameInput() || !valid())) return false;
      const stop = decision.action === 'stopConversion';
      const pause = decision.action === 'pauseConversion';
      if (pause && !canPause) return false;
      await api.converter.control(attempt, stop ? { kind: 'stop' } : { kind: 'protect', routes, pause });
      if (!valid()) return false;
      const current = await api.converter.progress();
      if (!valid() || (stop ? !!current : current?.attempt !== attempt || !running(current))) return false;
      if (ask && gameStore.activeGame?.isRunning && !gameStore.activeGame.requiresManualFocus) {
        // The dialog stole focus even if the last process poll still says
        // the game is foreground. Check the actual process before restoring.
        const statuses = await api.games.getGameStatuses();
        const currentGame = statuses.find(s => s.id === gameStore.activeGame?.id);
        if (!valid() || !currentGame?.isRunning || currentGame.pid !== gameStore.activeGame?.pid) return false;
        if (!currentGame.isFocused && !await gameStore.focusActiveGame()) throw Error(t('converter.focusFailed'));
        this.restoredFocus = true;
      }
      if (!valid()) return false;
      if (sameInput && (ask || stop) && (!await sameInput() || !valid())) return false;
      // Focus restoration and device revalidation may outlast the job.
      // Never write the preference for a replacement attempt.
      if (ask && (stop ? await api.converter.progress() !== null : !await active())) return false;
      if (!valid()) return false;
      await remember(canPause, decision);
      if (held) {
        await api.converter.hold(false, false);
        held = false;
      }
      if (!valid()) return false;
      if (!stop && prefs.playbackProtection) this.rememberSession(routes, attempt);
      return true;
    } catch (e) {
      if (valid()) this.report(e);
      return false;
    } finally {
      if (held) await api.converter.hold(false, false).catch(e => this.report(e));
      if (this.request === id) this.request = undefined;
    }
  }

  async beforeConversion(canPause: boolean, song: boolean, validRequest: () => boolean, canCancel = true): Promise<ProtectedRoutes | null> {
    if (this.pending) return null;
    const id = ++this.revision;
    this.request = id;
    const game = target();
    const valid = () => this.revision === id && game === target() && validRequest();
    this.launching = undefined;
    const none = { song: false, live: false };
    try {
      const state = await api.midiInput.getState();
      if (!valid()) return null;
      const live = !!(state.active || state.starting) && !state.listenMode;
      const action = policy(settingsStore.settings.midiTranscription, canPause);
      if (!song && !live) {
        if (!canPause && action === 'alwaysAsk' || !canCancel && action === 'stopConversion') {
          const dialog = {
            conversionRequest: id, title: t(canCancel ? 'converter.noPauseStart' : 'converter.noStopStart'),
            body: t(canCancel ? 'converter.noPauseHint' : 'converter.cannotStop'),
            icon: 'Warning', confirmButton: { text: t('converter.convert') }, cancelButton: { text: t('dialogs.cancel') },
          };
          if (await this.present(id, dialog, valid) !== 'Confirmed' || !valid()) return null;
          const now = await api.midiInput.getState();
          if (!valid() || (!now.listenMode && (now.active || now.starting))) return null;
        }
        return none;
      }
      if (action === 'stopConversion' && canCancel) {
        notificationCenter.warning(t('nav.converter'), t('converter.blockedStart'));
        return null;
      }
      const decision = action === 'alwaysAsk' || action === 'stopConversion'
        ? await this.ask(id, canPause, song, true, valid, undefined, canCancel)
        : { action, remember: false };
      if (!decision || !valid() || decision.action === 'stopConversion') return null;
      const now = await api.midiInput.getState();
      if (!valid() || (!!(now.active || now.starting) && !now.listenMode) !== live ||
          (live && state.selectedPortId !== now.selectedPortId)) return null;
      await remember(canPause, decision);
      if (!valid()) return null;
      if (settingsStore.settings.midiTranscription.playbackProtection) this.launching = { song, live, game };
      return decision.action === 'pauseConversion' ? { song, live } : none;
    } catch (e) {
      if (valid()) this.report(e);
      return null;
    } finally {
      if (this.request === id) this.request = undefined;
    }
  }
}

export const conversionProtection = new ConversionProtection();
