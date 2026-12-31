import type { RollSource } from './rollSource';
import type { RollTrack } from '../../utils/noteIndex';
import { rollResizeScale } from './rollLayout.ts';

interface RollSize {
  width: number;
  height: number;
  windowWidth: number;
  windowHeight: number;
}

interface RollView {
  key: string;
  size: RollSize;
  zoomX: number;
  zoomY: number;
  locked: boolean;
  fittedVersion?: string;
}

// Navigation unmounts the canvas. Remember only the last view per player, never
// the note indexes. Scroll positions already have their own bounded history.
const views = new WeakMap<RollSource['transport'], RollView>();

export function rememberRollView(source: RollSource, view: RollView) {
  views.set(source.transport, view);
}

export function restoreRollView(source: RollSource, key: string, size: RollSize) {
  const view = views.get(source.transport);
  if (view?.key !== key || (source.kind === 'song' && source.fitPending)) return;

  // The window can resize on another page. A change to the sidebar alone
  // reveals or hides space without rescaling the notes.
  const before = view.size;
  const resized = before.windowWidth !== size.windowWidth || before.windowHeight !== size.windowHeight;
  const scale = resized ? rollResizeScale(before.width, before.height, size.width, size.height) : { x: 1, y: 1 };
  return { ...view, zoomX: view.zoomX * scale.x, zoomY: view.zoomY * scale.y, scale, resized };
}

/** The first snapshot after returning to an already fitted version is a
 * baseline. Only later arrivals may expand the visible pitch range. */
export class PreviewFit {
  private previous?: RollTrack[];
  version?: string;

  constructor(version?: string) {
    this.version = version;
  }

  update(version: string | undefined, tracks: RollTrack[]): 'fit' | RollTrack[] | undefined {
    if (this.version === version && this.previous === tracks) return;
    if (!version || !tracks.some(track => track.notes.length)) {
      this.previous = undefined;
      return;
    }

    const previous = this.previous;
    this.previous = tracks;
    if (this.version !== version || (previous && previous.length > tracks.length)) {
      // A new version or closing Combine needs a full fit.
      this.version = version;
      return 'fit';
    }
    return previous;
  }
}
