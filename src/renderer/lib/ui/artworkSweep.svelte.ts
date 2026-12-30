import { onDestroy } from 'svelte';

/** Keep the outgoing content just long enough for the two masks to cross. */
export function createArtworkSweep<T>() {
  let previous = $state.raw<T | null>(null);
  let frame: number | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function clear() {
    if (frame !== undefined) cancelAnimationFrame(frame);
    if (timer !== undefined) clearTimeout(timer);
    frame = undefined;
    timer = undefined;
    previous = null;
  }

  onDestroy(clear);
  return {
    get previous() { return previous; },
    start(snapshot: T | null) {
      clear();
      if (snapshot === null) return;
      // Remove the old classes before restarting a rapid sequence of changes.
      frame = requestAnimationFrame(() => {
        frame = undefined;
        previous = snapshot;
        timer = setTimeout(clear, 550);
      });
    },
  };
}
