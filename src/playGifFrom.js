import { gif } from './catalog'

// Native animated images have no currentTime. Only decode frames ourselves if
// the video failed and someone actually requested a jump in the GIF.
export default function playGifFrom(canvas, demo, start, fps, sync, onError) {
  const request = new AbortController()
  const { signal } = request
  const context = canvas.getContext('2d')
  let decoder, origin, animation
  let previous = -1

  async function draw(now) {
    try {
      const elapsed = origin == null ? 0 : Math.max(0, now - origin)
      const index = (start + Math.floor(elapsed * fps / 1000)) % demo.frames
      if (index !== previous) {
        // Keep at most one decode in flight. A slow device can skip a frame
        // without a backlog of pending draws or drifting step highlights.
        const { image } = await decoder.decode({ frameIndex: index })
        try {
          if (signal.aborted) return
          context.drawImage(image, 0, 0)
        } finally {
          image.close()
        }
        if (origin == null) {
          canvas.setAttribute('aria-busy', 'false')
          origin = performance.now()
        }
        previous = index
        sync(index)
      }
      animation = requestAnimationFrame(draw)
    } catch {
      if (!signal.aborted) onError()
    }
  }

  async function load() {
    const response = await fetch(gif(demo), { signal })
    if (!response.ok) throw new Error('GIF unavailable')
    const data = await response.arrayBuffer()
    if (signal.aborted) return
    decoder = new ImageDecoder({ data, type: 'image/gif' })
    await draw()
  }

  load().catch(() => { if (!signal.aborted) onError() })
  return () => {
    request.abort()
    cancelAnimationFrame(animation)
    decoder?.close()
  }
}
