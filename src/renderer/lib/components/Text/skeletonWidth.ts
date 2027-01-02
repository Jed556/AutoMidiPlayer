/** Pick once per placeholder, leaving its full layout space available for the reveal. */
export function randomSkeletonWidth(max = 1) {
  return Math.round(max * (0.65 + Math.random() * 0.35) * 1000) / 1000;
}
