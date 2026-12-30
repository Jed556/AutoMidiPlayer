// 16 × 16 viewBox. Every shape has the same eight cubic curves so both CSS
// and the SVG fallback can interpolate the points without changing direction.
export function shapePath([x, y, ...curves]: number[]) {
  return `M ${x} ${y} C ${curves.join(' ')} Z`;
}

function morph(play: number[], pause: number[]) {
  const triangle = shapePath(play);
  const bar = shapePath(pause);
  return (progress: number) => {
    if (progress <= 0) return triangle;
    if (progress >= 1) return bar;
    return shapePath(play.map((v, i) => v + (pause[i] - v) * progress));
  };
}

// A straight edge still needs two control points to match the rounded shapes.
function line(x: number, y: number, endX: number, endY: number) {
  return [(2 * x + endX) / 3, (2 * y + endY) / 3,
    (x + 2 * endX) / 3, (y + 2 * endY) / 3, endX, endY];
}

function leftSlice(x: number, y: number) {
  return [
    3, 1.713,
    3, 1.3264, 3.715, 0.913, 4.05, 1.106,
    ...line(4.05, 1.106, x, y),
    x, y, x, y, x, y,
    ...line(x, y, x, 16 - y),
    x, 16 - y, x, 16 - y, x, 16 - y,
    ...line(x, 16 - y, 4.05, 14.894),
    3.715, 15.087, 3, 14.6736, 3, 14.288,
    ...line(3, 14.288, 3, 1.713)
  ];
}

function rightSlice(x: number, y: number) {
  return [
    x, y,
    x, y, x, y, x, y,
    ...line(x, y, 14.94, 7.394),
    15.15, 7.515, 15.25, 7.75, 15.25, 8,
    15.25, 8.25, 15.15, 8.485, 14.94, 8.606,
    ...line(14.94, 8.606, x, 16 - y),
    x, 16 - y, x, 16 - y, x, 16 - y,
    ...line(x, 16 - y, x, 8),
    ...line(x, 8, x, y)
  ];
}

// A vertical slice of the triangle or a bar, centered on y = 8.
function strip(left: number, right: number, topLeft: number, topRight: number, radius: number) {
  const r = radius;
  const k = r * 0.447715;
  const bottomLeft = 16 - topLeft, bottomRight = 16 - topRight;
  return [
    left, topLeft + r,
    left, topLeft + k, left + k, topLeft, left + r, topLeft,
    ...line(left + r, topLeft, right - r, topRight),
    right - k, topRight, right, topRight + k, right, topRight + r,
    ...line(right, topRight + r, right, bottomRight - r),
    right, bottomRight - k, right - k, bottomRight, right - r, bottomRight,
    ...line(right - r, bottomRight, left + r, bottomLeft),
    left + k, bottomLeft, left, bottomLeft - k, left, bottomLeft - r,
    ...line(left, bottomLeft - r, left, topLeft + r)
  ];
}

const pauseLeft = strip(2, 6, 1, 1, 0.7);
const pauseRight = strip(10, 14, 1, 1, 0.7);
export const leftPath = morph(leftSlice(8.1, 3.445), pauseLeft);
export const rightPath = morph(rightSlice(7.9, 3.33), pauseRight);

// Slight overlap along the cuts prevents hairline gaps in the resting triangle.
// Pause contributes two intact bars and a point that grows from the center.
export const playSlices = [
  leftSlice(7.1, 2.867),
  strip(6.9, 11.1, 2.752, 5.177, 0),
  rightSlice(10.9, 5.061)
];
export const pauseSlices = [pauseLeft, strip(8, 8, 8, 8, 0), pauseRight];

export function waitingBar(index: number, height: number) {
  const center = 3 + index * 5;
  const top = 8 - height / 2;
  return strip(center - 1.5, center + 1.5, top, top, 0.7);
}
