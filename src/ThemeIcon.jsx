import { useLayoutEffect, useRef, useState } from 'react'

// Port of AMP's ThemeToggleIcon.svelte. The two paths share eight cubic
// segments so the crescent can turn into a disk while rotating and shrinking.
const MOON_P0 = [3.3382, 17.0014]
const MOON_B = [
  [ 6.1001, 21.7851, 12.2169, 23.4241, 17.0006, 20.6622 ],
  [ 18.3033, 19.9101, 19.4000, 18.8926, 20.2353, 17.6797 ],
  [ 20.5145, 17.2741, 20.3339, 16.7141, 19.8703, 16.5482 ],
  [ 16.1029, 15.1997, 14.0851, 13.6372, 12.9142, 11.4021 ],
  [ 11.6815, 9.0491, 11.3630, 6.4716, 12.2253, 2.9386 ],
  [ 12.3445, 2.4501, 11.9587, 1.9849, 11.4565, 2.0119 ],
  [ 9.8995, 2.0954, 8.3784, 2.5426, 6.9991, 3.3390 ],
  [ 2.2154, 6.1009, 0.5764, 12.2177, 3.3382, 17.0014 ]
]

const CIRCLE_B = [
  [ 6.1001, 21.7851, 12.2169, 23.4241, 17.0006, 20.6622 ],
  [ 18.3033, 19.9101, 19.4000, 18.8926, 20.2353, 17.6797 ],
  [ 20.2353, 17.6797, 20.2353, 17.6797, 20.2353, 17.6797 ],
  [ 22.3975, 14.5377, 22.5883, 10.4396, 20.7240, 7.1121 ],
  [ 18.8598, 3.7847, 15.2651, 1.8075, 11.4565, 2.0119 ],
  [ 11.4565, 2.0119, 11.4565, 2.0119, 11.4565, 2.0119 ],
  [ 9.8995, 2.0954, 8.3784, 2.5426, 6.9991, 3.3390 ],
  [ 2.2154, 6.1009, 0.5764, 12.2177, 3.3382, 17.0014 ]
]

const rays = Array.from({ length: 8 }, (_, i) => {
  const angle = i * Math.PI / 4
  const position = (r, component) => (12 + r * component(angle)).toFixed(3)
  return {
    x1: position(7.2, Math.cos), y1: position(7.2, Math.sin),
    x2: position(9.6, Math.cos), y2: position(9.6, Math.sin),
  }
})

const clamp = x => Math.max(0, Math.min(1, x))
const ease = t => t < .5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2
const lerp = (a, b, t) => a + (b - a) * t

function pathAt(progress, toLight) {
  const morph = ease(clamp(progress / (toLight ? .70 : .80)))
  const scale = 1 - .5 * ease(clamp((progress - .08) / .77))
  const center = value => (12 + (value - 12) * scale).toFixed(3)
  const path = ['M ' + MOON_P0.map(center).join(' ')]
  MOON_B.forEach((curve, i) => {
    const [a, b, c, d, x, y] = curve.map((v, j) => center(lerp(v, CIRCLE_B[i][j], morph)))
    path.push(`C ${a} ${b}, ${c} ${d}, ${x} ${y}`)
  })
  return path.join(' ') + ' Z'
}

function rest(light) {
  return { progress: Number(light), rotation: light ? -198 : -18 }
}

export default function ThemeIcon({ light }) {
  const [frame, setFrame] = useState(() => rest(light))
  const current = useRef(frame)

  useLayoutEffect(() => {
    const from = current.current
    const to = rest(light)
    if (from.progress === to.progress && from.rotation === to.rotation) return
    function paint(value) {
      current.current = value
      setFrame(value)
    }
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) {
      paint(to)
      return
    }
    // Always continue counterclockwise, even if another click interrupts the turn.
    const target = Math.floor((from.rotation - 1 - to.rotation) / 360) * 360 + to.rotation
    let last = performance.now()
    let elapsed = 0
    let request
    function tick(time) {
      elapsed += Math.min(50, Math.max(0, time - last))
      last = time
      if (elapsed >= 560) return paint(to)
      const amount = ease(elapsed / 560)
      paint({
        progress: lerp(from.progress, to.progress, amount),
        rotation: lerp(from.rotation, target, amount),
      })
      request = requestAnimationFrame(tick)
    }
    request = requestAnimationFrame(tick)
    return () => cancelAnimationFrame(request)
  }, [light])

  const t = light ? clamp((frame.progress - .6) / .4) : clamp((frame.progress - .7) / .3)
  const fraction = light ? t * (2 - t) : t * t
  return (
    <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true" focusable="false">
      <g transform={`rotate(${frame.rotation.toFixed(2)} 12 12)`}>
        <path d={pathAt(frame.progress, light)} fill="currentColor" />
      </g>
      <g stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeDasharray="2.4 2.4"
        strokeDashoffset={(-2.4 * (1 - fraction)).toFixed(2)} opacity={fraction > .02 ? fraction.toFixed(3) : 0}>
        {rays.map((ray, index) => <line key={index} {...ray} />)}
      </g>
    </svg>
  )
}
