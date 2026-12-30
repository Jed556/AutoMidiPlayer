/** Elapsed minutes and seconds. Minutes keep counting past the first hour. */
export function formatTime(seconds = 0): string {
  const time = Number.isFinite(seconds) ? Math.max(0, seconds) : 0;
  return Math.floor(time / 60) + ':' + String(Math.floor(time % 60)).padStart(2, '0');
}
