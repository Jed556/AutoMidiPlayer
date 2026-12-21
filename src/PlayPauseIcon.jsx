// Same two cubic paths as AMP's PlayPauseIcon.svelte. The d attributes also
// show the correct state on browsers without CSS path interpolation.
const play = [
  'M 3 1.713 C 3 1.3264 3.715 0.913 4.05 1.106 C 5.4 1.886 6.75 2.665 8.1 3.445 C 8.1 3.445 8.1 3.445 8.1 3.445 C 8.1 6.48 8.1 9.52 8.1 12.555 C 8.1 12.555 8.1 12.555 8.1 12.555 C 6.75 13.335 5.4 14.114 4.05 14.894 C 3.715 15.087 3 14.6736 3 14.288 C 3 10.096 3 5.904 3 1.713 Z',
  'M 7.9 3.33 C 7.9 3.33 7.9 3.33 7.9 3.33 C 10.247 4.685 12.593 6.039 14.94 7.394 C 15.15 7.515 15.25 7.75 15.25 8 C 15.25 8.25 15.15 8.485 14.94 8.606 C 12.593 9.961 10.247 11.315 7.9 12.67 C 7.9 12.67 7.9 12.67 7.9 12.67 C 7.9 11.113 7.9 9.557 7.9 8 C 7.9 6.443 7.9 4.887 7.9 3.33 Z',
]
const pause = [
  'M 2 1.7 C 2 1.3134 2.3134 1 2.7 1 C 3.5667 1 4.4333 1 5.3 1 C 5.6866 1 6 1.3134 6 1.7 C 6 5.9 6 10.1 6 14.3 C 6 14.6866 5.6866 15 5.3 15 C 4.4333 15 3.5667 15 2.7 15 C 2.3134 15 2 14.6866 2 14.3 C 2 10.1 2 5.9 2 1.7 Z',
  'M 10 1.7 C 10 1.3134 10.3134 1 10.7 1 C 11.5667 1 12.4333 1 13.3 1 C 13.6866 1 14 1.3134 14 1.7 C 14 5.9 14 10.1 14 14.3 C 14 14.6866 13.6866 15 13.3 15 C 12.4333 15 11.5667 15 10.7 15 C 10.3134 15 10 14.6866 10 14.3 C 10 10.1 10 5.9 10 1.7 Z',
]

export default function PlayPauseIcon({ playing, size = 16, ref }) {
  const [left, right] = playing ? pause : play
  return (
    <svg ref={ref} aria-hidden="true" className="play-pause" data-playing={playing}
      viewBox="0 0 16 16" width={size} height={size} fill="currentColor">
      <g>
        <path d={left} />
        <path d={right} />
      </g>
    </svg>
  )
}
