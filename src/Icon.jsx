import PlayPauseIcon from './PlayPauseIcon'

// Let the whole control trigger one pass, including delayed strokes.
// Leaving or re-entering while the animation runs won't interrupt it.
export function animateOnIntent(svg) {
  const control = svg?.closest('a, button, .search, [role="option"]')
  if (!control) return
  function play(event) {
    if (event.type === 'focusin' && !event.target.matches(':focus-visible')) return
    if (control.matches(':disabled') || svg.hasAttribute('data-motion')) return
    svg.setAttribute('data-motion', '')
    const strokes = svg.getAnimations({ subtree: true }).filter(a => a instanceof CSSAnimation)
    Promise.allSettled(strokes.map(a => a.finished)).then(() => svg.removeAttribute('data-motion'))
  }
  control.addEventListener('pointerenter', play)
  control.addEventListener('focusin', play)
  return () => {
    control.removeEventListener('pointerenter', play)
    control.removeEventListener('focusin', play)
  }
}

// Normalize outline lengths so strokes draw with the same cadence at any size.
function Line({ d }) {
  return <path className="ink" pathLength="1" d={d} />
}

// Sample different parts of two staggered strips of dashes for TV static.
const scanlines = [3, 11, 7, 0, 14, 2, 5, 13, 8, 6, 15, 1, 9, 4]
  .map((offset, i) => `M${-10 - offset} ${i * 2.5 - 4}h64`).join('')

function GuideScreen() {
  return (
    <g className="guide-picture">
      <g className="guide-static" strokeWidth="1.25" strokeLinecap="butt">
        <path d={scanlines} strokeDasharray="1 3 2 1 1 2 3 1 1 2 2 3 1 1" />
        <path d={scanlines} transform="translate(4 1.25)" strokeDasharray="2 1 1 2 1 4 2 1 1 3" opacity=".6" />
      </g>
      <path className="guide-play" d="m10 9 5 3-5 3Z" fill="currentColor" />
    </g>
  )
}

const shapes = {
  home: <path className="house" d="M3 10L12 3L21 10V19A2 2 0 0 1 19 21H15V13H9V21H5A2 2 0 0 1 3 19Z" />,
  guide: <>
    <rect x="3" y="4" width="18" height="16" rx="2" />
    <GuideScreen />
  </>,
  download: <>
    <g className="download-window">
      <g className="download-arrow">
        <path className="download-shaft" pathLength="1" d="M12 15V3" />
        <path className="download-wing" pathLength="1" d="M12 15 7 10" />
        <path className="download-wing" pathLength="1" d="M12 15 17 10" />
      </g>
    </g>
    <path d="M4 16v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3" />
  </>,
  kofi: <>
    <path d="M2 5h15v9a5 5 0 0 1-5 5H7a5 5 0 0 1-5-5ZM17 5h1a4.5 4.5 0 0 1 0 9h-1" />
    <path className="heart" d="M9.5 9C6 5.6 2.1 10 9.5 15.3 16.9 10 13 5.6 9.5 9Z" fill="currentColor" stroke="none" />
  </>,
  book: <>
    <path d="M12 6Q8 3 2 5v14q6-2 10 1 4-3 10-1V5q-6-2-10 1Zm0 0v14" />
    <path className="leaf" d="M12 6Q16 3 22 5V19Q16 17 12 20" />
  </>,
  controller: <>
    <path d="M8 6h8q4 0 5 5l1 6q0 4-4 2l-3-3H9l-3 3q-4 2-4-2l1-6q1-5 5-5Z" />
    <path d="M6 11h4M8 9v4" />
    <circle className="pad" cx="15" cy="12" r=".6" /><circle className="pad" cx="18" cy="9.5" r=".6" />
  </>,
  right: <><Line d="M3 12h17" /><Line d="m13 5 7 7-7 7" /></>,
  help: <><circle cx="12" cy="12" r="9" /><Line d="M9.3 9.3a2.8 2.8 0 1 1 4.2 2.5Q12 12.5 12 14" /><path d="M12 17h.01" /></>,
  windows: <path d="M2 4.3 10.5 3v8.4H2Zm0 8.4h8.5V21L2 19.7ZM11.8 2.8 22 1.4v10H11.8Zm0 9.9H22v10l-10.2-1.5Z" fill="currentColor" stroke="none" />,
  apple: <path d="M17.4 1c0 2.75-2.33 5.1-4.83 5.2C12.45 3.5 14.92 1.16 17.4 1ZM16.88 6.1c2.12 0 3.59 1.14 4.33 2.2-2.51 1.38-3.89 6.36.59 8.45C21 19.2 19 23 16.9 23c-1.61 0-2.26-.99-4.22-.99-1.75 0-2.72.99-4.21.99C6 23 2.62 17.55 2.62 12.7c0-4.19 2.68-6.54 5.65-6.54 1.72 0 3.11 1.11 4.31 1.11 1.21 0 2.6-1.17 4.3-1.17Z" fill="currentColor" stroke="none" />,
  linux: <><rect x="2.5" y="4" width="19" height="16" rx="3"/><path d="m7 9 3 3-3 3m6 0h4"/></>,
  search: <><circle className="ink" pathLength="1" cx="10.5" cy="10.5" r="7" /><path d="m16 16 5 5" /></>,
  filter: <>
    <g className="fader"><path d="M-2 7h8m5 0h10" /><circle cx="8.5" cy="7" r="2.5" /></g>
    <g className="fader"><path d="M3 17h10m5 0h8" /><circle cx="15.5" cy="17" r="2.5" /></g>
  </>,
  down: <Line d="m6 9 6 6 6-6" />,
  previous: <Line d="m15 5-7 7 7 7" />,
  next: <Line d="m9 5 7 7-7 7" />,
  check: <Line d="m4 12 5 5L20 6" />,
  close: <><Line d="M18 6 6 18" /><Line d="M6 6l12 12" /></>,
  menu: <><Line d="M3 6h18" /><Line d="M3 12h18" /><Line d="M3 18h18" /></>,
  open: <><Line d="M6 18 18 6" /><Line d="M7 6h11v11" /></>,
}

export default function Icon({ name, size = 18 }) {
  if (name === 'play') return <PlayPauseIcon ref={animateOnIntent} size={size} playing={false} />
  return (
    <svg ref={animateOnIntent} aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" className={'glyph ' + name + '-icon'}
      fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
      {shapes[name]}
    </svg>
  )
}
