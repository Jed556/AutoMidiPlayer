// Coordinates in the 24-unit icon. The paper enters from the left, clears
// the raised lid, then accelerates down through the mouth of the bin.
export function paperPosition(t: number) {
  return {
    x: -0.5 + 12.5 * t,
    y: 0.5 + 11.5 * t - 40 * t * (1 - t),
    angle: 240 * t,
  };
}

export const paperFlight = Array.from({ length: 17 }, (_, i) => {
  const t = i / 16;
  const { x, y, angle } = paperPosition(t);
  return {
    offset: t,
    opacity: Math.min(1, t * 8),
    transform: `translate(${x}px, ${y}px) rotate(${angle}deg) scale(${Math.min(1, 0.4 + 3 * t)})`,
  };
});
