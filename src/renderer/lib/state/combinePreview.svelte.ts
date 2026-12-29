import type { ConversionVersion, Draft, TrackControls } from '$shared/types/converter';
import type { StudioRenderTrack } from '../components/Studio/studioNotes';
import { api } from '../backend';
import { ConverterRoll } from '../components/Converter/presentation';

interface VersionGroup {
  version: ConversionVersion;
  tracks?: StudioRenderTrack[];
}

/** Keep temporary mixer edits and Save picks separate from each version's review. */
export class CombinePreview {
  private session = 0;
  private versions = $state.raw<ConversionVersion[]>([]);
  private partIds = $state.raw<string[]>([]);
  controls = $state.raw<TrackControls[]>([]);
  groups = $state.raw<VersionGroup[]>([]);
  loading = $state(false);
  readonly expanded = $derived(this.versions.length > 1);
  readonly tracks = $derived(this.groups.flatMap(group => group.tracks ?? []));
  readonly extraVersionIds = $derived(this.groups.filter(group => group.tracks).map(group => group.version.id));

  // The active tracks come first in the mixer. The saved copy follows the draft's version order.
  private readonly selected = $derived.by(() => {
    const saved = new Set(this.partIds.filter((_, i) => this.controls[i].save));
    return this.versions.map(version => version.parts.filter(part => saved.has(part.id))).filter(parts => parts.length);
  });
  readonly ids = $derived(this.selected.flat().map(part => part.id));
  readonly canCreate = $derived(this.selected.length >= 2);

  update(index: number, change: Partial<TrackControls>) {
    if (!this.controls[index]) return;
    this.controls = this.controls.map((control, i) => i === index ? { ...control, ...change } : control);
  }

  close() {
    this.session++;
    this.versions = [];
    this.groups = [];
    this.controls = [];
    this.partIds = [];
    this.loading = false;
  }

  async open(draft: Draft, current: ConversionVersion, controlsFor: (version: ConversionVersion) => TrackControls[]) {
    this.close();
    const session = this.session;
    const versions = draft.versions.filter(v => v.status === 'complete' && v.parts.length);
    if (versions.length < 2 || !versions.some(v => v.id === current.id)) return false;
    this.versions = versions;
    const copy = (version: ConversionVersion) => controlsFor(version).map(c => ({ ...c, save: false }));
    this.controls = copy(current);
    this.partIds = current.parts.map(part => part.id);
    this.loading = true;

    // Append each section with its controls so earlier tracks keep their
    // indices and any edits made while the next version is still loading.
    for (const version of this.versions.slice().reverse()) {
      if (version.id === current.id) continue;
      let tracks: StudioRenderTrack[] | undefined;
      try {
        const result = await api.converter.result(draft.id, version.id);
        if (session !== this.session) return false;
        if (result.durationUs === draft.durationUs && result.tracks.length === version.parts.length) {
          tracks = new ConverterRoll().render(result, undefined, version.id, null, this.controls.length);
        }
      } catch {
        if (session !== this.session) return false;
      }
      if (tracks) {
        this.controls = [...this.controls, ...copy(version)];
        this.partIds = [...this.partIds, ...version.parts.map(part => part.id)];
      }
      this.groups = [...this.groups, { version, tracks }];
    }
    this.loading = false;
    return true;
  }

  matches(draft: Draft) {
    return this.versions.every(version => draft.versions.some(v => v.id === version.id && v.status === 'complete'));
  }
}
