/** Interpolate only a change of side. Ordinary pointer travel stays immediate. */
export class PillAxis {
  private start = 0;
  private from = 0;
  private target = 0;
  moving = false;

  offset(room: number, now: number, duration: number) {
    // Require a little more clearance to return, avoiding jitter at the boundary.
    const next = room < (this.target ? 20 : 8) ? 1 : 0;
    if (!duration) {
      this.from = this.target = next;
      this.moving = false;
      return next;
    }
    const remaining = Math.max(0, 1 - (now - this.start) / duration);
    const current = this.target + (this.from - this.target) * remaining ** 3;
    if (next !== this.target) {
      this.start = now;
      this.from = current;
      this.target = next;
    }
    this.moving = current !== next;
    return current;
  }
}

// CSS percentages resolve against the live pill size, even as RGB/HSL values
// change length. Clamp every intermediate position, including fast corner jumps.
export function pillPosition(point: number, viewport: number, side: number, gap: number, oppositeGap: number) {
  const anchor = point + gap - side * (gap + oppositeGap);
  return `clamp(6px, ${anchor}px - ${side * 100}%, ${viewport - 6}px - 100%)`;
}
