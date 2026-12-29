// The tab and the hinge belong to the stationary back of the folder.
export const folderBack = 'M3.5 13.5A2 2 0 0 1 1.5 11.5V4.5A2 2 0 0 1 3.5 2.5H5.59Q6 2.5 6.3 2.8L8 4.5H12.5A2 2 0 0 1 14.5 6.5V11.5A2 2 0 0 1 12.5 13.5Z';

// Complete the round trip in one cover animation. A click partway through
// starts from the visible separation, so replaying never snaps the link shut.
export function folderLinkPulse(from: number) {
  return (progress: number) => {
    const pulse = (1 - Math.cos(2 * Math.PI * progress)) / 2;
    return progress < .5 ? from + (1 - from) * pulse : pulse;
  };
}

// In FolderLink28 coordinates, move each half by one pixel at the 16px button size.
// The connector doubles as the mask centerline so its caps follow both curves.
export function folderLink(spread: number) {
  const left = 17.75 - 1.75 * spread;
  const right = 23.25 + 1.75 * spread;
  const bar = `M${left} 21.25H${right}`;
  return {
    bar,
    badge: `M${left + .5} 18.25h-.5a3 3 0 0 0 0 6h.5 M${right - .5} 18.25h.5a3 3 0 0 1 0 6h-.5 ${bar}`
  };
}

// Preserve the closed tab's notch, then reveal the back at a slower rate
// than the cover drops. The exposed strip stays above the gap at the right.
export function folderBackMaskHeight(progress: number) {
  return Math.min(3 + 10 * progress, 4 + 1.4 * progress, 5);
}

export function folderCover(progress: number) {
  // Project every point, including the corner tangents, around the same
  // horizontal hinge. Points on the bottom edge never move.
  function point(x: number, y: number) {
    const lift = (13.5 - y) * progress;
    return `${x + 0.3 * lift} ${y + 0.28 * lift}`;
  }

  const radius = 2 * progress;
  return `M12.5 13.5H3.5
    C2.4 13.5 ${point(1.5, 12.6)} ${point(1.5, 11.5)}
    L${point(1.5, 6.5 + radius)} Q${point(1.5, 6.5)} ${point(1.5 + radius, 6.5)}
    L${point(5.59, 6.5)} Q${point(6, 6.5)} ${point(6.3, 6.2)} L${point(8, 4.5)}
    L${point(12.5, 4.5)} C${point(13.6, 4.5)} ${point(14.5, 5.4)} ${point(14.5, 6.5)}
    L${point(14.5, 11.5)} C${point(14.5, 12.6)} 13.6 13.5 12.5 13.5Z`;
}
