import type { DeepLink, DeepLinkApi } from '../../../shared/types/ipc.js';

// Listen before reading launch arguments. If a second instance signals while
// the IPC request is in flight, drain again after delivering that batch.
export function connectDeepLinks(
  api: DeepLinkApi,
  receive: (links: DeepLink[]) => void,
  onError: (error: unknown) => void,
) {
  let disposed = false;
  let reading = false;
  let again = false;

  async function drain() {
    if (disposed) return;
    if (reading) {
      again = true;
      return;
    }
    reading = true;
    try {
      do {
        again = false;
        try {
          const links = await api.takePending();
          if (!disposed && links.length) receive(links);
        } catch (error) {
          if (!disposed) onError(error);
        }
      } while (again && !disposed);
    } finally {
      reading = false;
    }
  }

  const stop = api.onPending(() => void drain());
  return () => { disposed = true; stop(); };
}
