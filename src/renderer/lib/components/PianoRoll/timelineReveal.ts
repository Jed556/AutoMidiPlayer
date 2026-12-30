/** The visible edge is a fraction of the recording so resizing doesn't move it in time. */
export class TimelineReveal {
  private edge = 0;
  private slide?: { from: number; start: number; duration: number; speed: number; first: number };

  reset(edge = 0) {
    this.edge = edge;
    this.slide = undefined;
  }

  finish() {
    this.slide = undefined;
  }

  extend(first: number, end: number, now: number, duration: number) {
    if (duration <= 0) return this.reset(Math.max(this.edge, end));
    // Late notes behind the visible edge must never hide already drawn notes.
    if (end <= this.edge || first >= end) return;
    const moving = this.sample(now);
    const from = moving?.position ?? Math.max(first, this.edge);
    const speed = Math.min(moving?.speed ?? 0, 3 * (end - from) / duration);
    this.slide = { from, start: now, duration, speed, first: this.slide?.first ?? from };
    this.edge = end;
  }

  sample(now: number) {
    const slide = this.slide;
    if (!slide) return;
    const { start, duration, from, speed, first } = slide;
    const t = Math.max(0, (now - start) / duration);
    if (t >= 1) {
      this.slide = undefined;
      return;
    }
    // Cubic Hermite interpolation carries speed across batches and eases to rest.
    const distance = this.edge - from;
    const u = 1 - t;
    return {
      first,
      position: from + distance * t * t * (3 - 2 * t) + speed * duration * t * u * u,
      speed: 6 * distance * t * u / duration + speed * u * (1 - 3 * t),
    };
  }
}
