import { useEffect, useRef, useState } from 'react'
import Media from './Media'
import SelectionIndicator from './SelectionIndicator'

const previews = [
  ['studio', 'Studio', 'Studio piano roll with the melody, harmony, bass and other tracks in different colors.'],
  ['transcribe', 'Transcribe', 'MIDI notes appearing below the audio waveform, with separate piano, guitar, bass and drum tracks.'],
  ['library', 'Library', 'After Hours playlist with song covers and the current track highlighted.'],
  ['instrument', 'Instrument', 'Ukulele chord pads and a piano strip showing the keys assigned to each note.'],
  ['guitar', 'Guitar', 'Guitar chord wheel with strum direction controls.'],
]

const count = previews.length
const slides = [previews.at(-1), ...previews, previews[0]]
const motion = matchMedia('(prefers-reduced-motion: reduce)')
const idleDelay = 7000

export default function Showcase() {
  const root = useRef(null)
  const touch = useRef(null)
  const [{ position, snap }, setSlide] = useState({ position: 0, snap: true })
  const index = (position + count) % count

  function show(next) {
    setSlide({ position: motion.matches ? (next + count) % count : next, snap: false })
  }

  useEffect(() => {
    let visible = false
    let timer
    const panel = root.current
    function schedule() {
      clearTimeout(timer)
      if (!visible || document.hidden || motion.matches || panel.querySelector(':focus-visible')) return
      timer = setTimeout(() => show(index + 1), idleDelay)
    }
    const observer = new IntersectionObserver(([entry]) => {
      visible = entry.intersectionRatio >= .35
      schedule()
    }, { threshold: .35 })
    observer.observe(panel)
    motion.addEventListener('change', schedule)

    const events = ['pointerdown', 'pointermove', 'keydown', 'scroll', 'focusin', 'focusout', 'visibilitychange']
    for (const name of events) document.addEventListener(name, schedule, { capture: true, passive: true })
    return () => {
      clearTimeout(timer)
      observer.disconnect()
      motion.removeEventListener('change', schedule)
      for (const name of events) document.removeEventListener(name, schedule, true)
    }
  }, [index])

  function onKeyDown(event) {
    const targets = { ArrowLeft: index - 1, ArrowRight: index + 1, Home: 0, End: count - 1 }
    if (!Object.hasOwn(targets, event.key) || event.altKey || event.ctrlKey || event.metaKey) return
    event.preventDefault()
    const next = targets[event.key]
    show(next)
    event.currentTarget.querySelectorAll('button')[(next + count) % count].focus()
  }

  function swipe(event) {
    const start = touch.current
    touch.current = null
    if (!start || event.touches.length) return
    const dx = event.changedTouches[0].clientX - start.clientX
    const dy = event.changedTouches[0].clientY - start.clientY
    if (Math.abs(dx) > Math.max(36, Math.abs(dy) * 1.5)) show(index + (dx < 0 ? 1 : -1))
  }

  return (
    <section ref={root} className="showcase" aria-label="App previews" aria-roledescription="carousel">
      <div className="preview-window"
        onTouchStart={event => { touch.current = event.touches.length === 1 ? event.touches[0] : null }}
        onTouchEnd={swipe} onTouchCancel={() => { touch.current = null }}>
        <div className="preview-track"
          style={{ transform: 'translateX(' + (position + 1) * -100 + '%)', transition: snap ? 'none' : undefined }}
          onTransitionEnd={event => {
            // The extra slide at either edge lets a wrap travel just one width.
            if (event.target === event.currentTarget && position !== index) setSlide({ position: index, snap: true })
          }}>
          {slides.map(([slug, name, alt], i) => {
            const active = i === index + 1
            return (
              <div key={i} className="preview-slide" inert={!active} aria-hidden={!active}>
                <Media draggable="false" className={active ? 'screenshot' : undefined} width={1300} height={820}
                  fetchPriority={active ? 'high' : 'low'} src={'./previews/' + slug + '.png'} alt={alt} />
              </div>
            )
          })}
        </div>
      </div>
      <div className="preview-choices" role="group" aria-label="Choose an app preview" onKeyDown={onKeyDown}>
        <SelectionIndicator value={index} />
        {previews.map(([id, name], i) =>
          <button key={id} aria-pressed={i === index} onClick={() => show(i)}>{name}</button>
        )}
      </div>
    </section>
  )
}
