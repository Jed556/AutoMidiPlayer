import type { ConversionVersion, Draft, SaveDestination, SaveOutcome, SaveRequest, TrackControls } from '$shared/types/converter';
import { api } from '../backend';
import { t } from '../i18n';
import { notificationCenter } from '../ui/notificationCenter.svelte';
import { settingsStore } from './settingsStore.svelte';
import { uiStore } from './uiStore.svelte';

export function levelsFor(controls: TrackControls[]) {
  const anySolo = controls.some(c => c.solo);
  return controls.map(c => c.muted || (anySolo && !c.solo) ? 0 : c.volume);
}

interface Changes {
  draftId: string;
  versionId: string;
  controls: TrackControls[];
}

/** Per-version choices. Raw note arrays stay immutable even during fader drags. */
export class ConverterReview {
  controls = $state.raw<TrackControls[]>([]);
  count = $derived(this.controls.filter(c => c.save).length);
  saving = $state(false);
  private edited = new Map<string, Changes>();
  private live = new Map<string, TrackControls[]>();
  private dirty = new Map<string, Changes>();
  private writes = Promise.resolve();
  private timer?: ReturnType<typeof setTimeout>;

  controlsFor(version: ConversionVersion) {
    return this.edited.get(version.id)?.controls ?? version.parts.map(part => part.controls);
  }

  select(version: ConversionVersion | null, draftId?: string) {
    const listening = version && this.live.get(version.id);
    if (version?.status === 'pending' || version?.status === 'interrupted' || version?.status === 'paused') {
      this.controls = listening ?? [];
      return;
    }
    this.controls = version ? this.controlsFor(version) : [];
    if (version && listening) {
      this.live.delete(version.id);
      if (draftId && version.status === 'complete') {
        this.controls = this.controls.map((c, i) => listening[i] ? { ...listening[i], save: true } : c);
        this.commit(draftId, version.id, false);
      }
    }
  }

  extend(versionId: string, count: number) {
    const previous = this.live.get(versionId) ?? this.controls;
    this.controls = Array.from({ length: count }, (_, i) =>
      previous[i] ?? { save: true, volume: 1, muted: false, solo: false });
  }

  audition(versionId: string, index: number, update: Partial<TrackControls>) {
    if (!this.controls[index] || update.save !== undefined) return;
    this.controls = this.controls.map((item, i) => i === index ? { ...item, ...update } : item);
    this.live.set(versionId, this.controls);
  }

  forget(drafts: Draft[]) {
    const ids = new Set(drafts.flatMap(d => d.versions.map(v => v.id)));
    for (const id of this.live.keys()) if (!ids.has(id)) this.live.delete(id);
    for (const id of this.edited.keys()) {
      if (!ids.has(id)) {
        this.edited.delete(id);
        this.dirty.delete(id);
      }
    }
  }

  update(draftId: string, versionId: string, index: number, update: Partial<TrackControls>, dragging: boolean) {
    if (!this.controls[index]) return;
    this.controls = this.controls.map((item, i) => i === index ? { ...item, ...update } : item);
    this.commit(draftId, versionId, dragging);
  }

  private commit(draftId: string, versionId: string, dragging: boolean) {
    const changes = { draftId, versionId, controls: this.controls };
    this.edited.set(versionId, changes);
    this.dirty.set(versionId, changes);
    clearTimeout(this.timer);
    if (dragging) this.timer = setTimeout(() => void this.persist(), 180);
    else void this.persist();
  }

  // Fence writes before saving or removing a result. A slow response must
  // never clear a more recent edit or apply an edit to another version.
  flush() {
    clearTimeout(this.timer);
    const next = this.writes.then(async () => {
      for (const [id, changes] of [...this.dirty]) {
        await api.converter.review(changes.draftId, id, changes.controls);
        if (this.dirty.get(id) === changes) this.dirty.delete(id);
      }
    });
    this.writes = next.catch(() => {});
    return next;
  }

  async persist() {
    try { await this.flush(); }
    catch (e) { notificationCenter.error(t('converter.reviewError'), String(e)); }
  }

  async save(draft: Draft, version: ConversionVersion, destination: SaveDestination) {
    if (this.saving || version.status !== 'complete' || !this.count) return;
    const request: SaveRequest = {
      action: 'save', draftId: draft.id, versionId: version.id, destination,
      partIds: version.parts.filter((_, i) => this.controls[i]?.save).map(p => p.id),
      allowSharing: false, title: t('converter.exportMidi'),
    };
    this.saving = true;
    try {
      await this.flush();
      let answer = await api.converter.save(request);
      if (answer.kind === 'channelWarning') {
        const choice = await uiStore.showActionDialog({
          title: t('converter.shareTitle'), body: t('converter.shareBody'),
          icon: 'Warning', iconColor: 'var(--warning-color)',
          confirmButton: { variant: 'accent', text: t('converter.shareConfirm') },
          cancelButton: { variant: 'secondary', text: t('converter.reviewTracks') },
        });
        if (choice !== 'Confirmed') return;
        answer = await api.converter.save({ ...request, allowSharing: true });
      }
      if (answer.kind === 'conflict') {
        const choice = await uiStore.showActionDialog({
          title: t('converter.collisionTitle'),
          body: t('converter.collisionBody', { path: answer.path }), icon: 'Folder',
          confirmButton: { variant: 'accent', text: t('converter.keepBoth') },
          cancelButton: { variant: 'secondary', text: t('dialogs.cancel') },
        });
        answer = await api.converter.save({ action: 'resolve', token: answer.token, keepBoth: choice === 'Confirmed' });
      }
      this.notify(answer);
    } catch (e) {
      notificationCenter.error(t('converter.saveError'), String(e));
    } finally {
      this.saving = false;
    }
  }

  private notify(answer: SaveOutcome) {
    if (answer.kind !== 'duplicate' && answer.kind !== 'saved') return;
    const id = answer.songId;
    const duplicate = answer.kind === 'duplicate';
    if (!duplicate && id) void settingsStore.refreshStorage();
    notificationCenter.show({
      type: duplicate ? 'info' : 'success',
      title: t(duplicate ? 'converter.alreadyAdded' : id ? 'converter.added' : 'converter.exported'),
      message: duplicate ? answer.title : answer.path,
      action: id ? {
        label: t('converter.showSong'),
        onClick: () => {
          uiStore.requestedSongId = id;
          uiStore.activeTab = 'songs';
        },
      } : undefined,
    });
  }
}
