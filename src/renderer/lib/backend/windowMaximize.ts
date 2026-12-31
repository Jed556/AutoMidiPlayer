import type { WindowControlApi } from '../../../shared/types/ipc.js';

/** The splash, configuration review and player share one maximize/restore policy. */
export function createMaximizeControl(
  window: Pick<WindowControlApi, 'isMaximized' | 'maximize' | 'onMaximizedChanged'>,
  display: (maximized: boolean) => void,
) {
  let revision = 0;
  async function sync(toggle: boolean) {
    const request = ++revision;
    const value = await (toggle ? window.maximize() : window.isMaximized());
    if (request === revision) display(value);
  }
  return {
    mount() {
      // A newer system action (e.g. Win+Up) wins over a pending command.
      const stop = window.onMaximizedChanged(value => {
        revision++;
        display(value);
      });
      void sync(false).catch(console.warn);
      return () => {
        revision++;
        stop();
      };
    },
    toggle: () => sync(true).catch(console.warn),
  };
}
