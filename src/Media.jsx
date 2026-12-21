import { useState } from 'react'

// The image reserves its own space from the first paint. Keep the same live
// node across palette changes, and discard late loads from earlier steps.
export default function Media({ src, alt, width, height, ...props }) {
  const [loaded, setLoaded] = useState(null)
  const [failed, setFailed] = useState(null)
  const [attempt, setAttempt] = useState(0)

  if (failed === src) {
    return (
      <div className="media-error" role="alert">
        <span>Couldn’t load this image.</span>
        <button onClick={() => { setFailed(null); setAttempt(n => n + 1) }}>Try again</button>
      </div>
    )
  }
  const busy = loaded !== src
  return (
    <img {...props} key={attempt + src} width={width} height={height}
      src={src} alt={alt} aria-busy={busy}
      onLoad={() => setLoaded(src)}
      onError={() => setFailed(src)}
    />
  )
}
