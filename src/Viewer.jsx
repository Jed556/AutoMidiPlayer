import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { gif, still, wikiLink } from './catalog'
import Icon from './Icon'
import PlayPauseIcon from './PlayPauseIcon'
import Media from './Media'
import playGifFrom from './playGifFrom'

function PlayLabel({ children }) {
  const text = useRef(null)
  useLayoutEffect(() => {
    // Measure only the intrinsic text. Its wrapper can ease to the new width
    // without stretching the glyphs or restarting when the button resizes.
    const label = text.current
    const size = new ResizeObserver(([entry]) => {
      label.parentElement.style.width = entry.contentRect.width + 'px'
    })
    size.observe(label)
    return () => size.disconnect()
  }, [])
  return <span className="play-label"><span ref={text}>{children}</span></span>
}

function ExternalLink({ href, children }) {
  return (
    <a href={href} target="_blank" rel="noopener noreferrer">
      {children} <Icon name="open" size={15} />
    </a>
  )
}

const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)')
const fps = 50

function usePlayerSize(media, previous) {
  useLayoutEffect(() => {
    const player = media.current
    const from = previous.current
    if (player && from && !reducedMotion.matches) {
      // The grid holds the controls in place while the media resizes around
      // its center. Hand sizing back to the stylesheet at the end.
      const to = player.getBoundingClientRect()
      const size = rect => ({ width: rect.width + 'px', height: rect.height + 'px' })
      if (Math.abs(from.width - to.width) > .5 || Math.abs(from.height - to.height) > .5) {
        player.animate([size(from), size(to)], {
          duration: 340, easing: 'cubic-bezier(.22, .78, .2, 1)',
        })
      }
    }
    return () => {
      // On a quick second switch, start at the current interpolated size.
      previous.current = media.current?.getBoundingClientRect()
    }
  }, [media, previous])
}

function usePlaybackStep(media, demo, watching, fallback, setStep, setMode) {
  useEffect(() => {
    if (!watching) return
    const player = media.current
    if (!player) return
    let last = -1
    function sync(frame) {
      // The closing frame already shows the first caption for a seamless loop.
      const index = frame >= demo.frames - 1 ? 0 : demo.steps.findLastIndex(s => s.start <= frame)
      if (index >= 0 && index !== last) {
        last = index
        setStep(index)
      }
      return index
    }

    if (fallback?.from != null) {
      return playGifFrom(player, demo, fallback.from, fps, sync, () => setMode('before'))
    }

    if (fallback) {
      // The image fallback has no playback clock. Start at load and wake only
      // for the next caption, using elapsed time to avoid cumulative drift.
      let timer
      function start() {
        const origin = performance.now()
        function advance() {
          const elapsed = (performance.now() - origin) * fps / 1000 % demo.frames
          const i = sync(Math.floor(elapsed))
          const next = elapsed >= demo.frames - 1 ? demo.frames : demo.steps[i + 1]?.start ?? demo.frames - 1
          timer = setTimeout(advance, Math.ceil((next - elapsed) * 1000 / fps))
        }
        advance()
      }
      if (player.complete && player.naturalWidth) start()
      else player.addEventListener('load', start, { once: true })
      return () => {
        clearTimeout(timer)
        player.removeEventListener('load', start)
      }
    }

    const atTime = () => sync(Math.floor(player.currentTime * fps + .0001))
    let callback
    function follow(_, frame) {
      if (!player.seeking) sync(Math.round(frame.mediaTime * fps))
      callback = player.requestVideoFrameCallback(follow)
    }
    atTime()
    if (player.requestVideoFrameCallback) callback = player.requestVideoFrameCallback(follow)
    else player.addEventListener('timeupdate', atTime)
    player.addEventListener('seeking', atTime)
    player.addEventListener('seeked', atTime)
    player.addEventListener('pause', atTime)
    return () => {
      if (callback != null) player.cancelVideoFrameCallback(callback)
      player.removeEventListener('timeupdate', atTime)
      player.removeEventListener('seeking', atTime)
      player.removeEventListener('seeked', atTime)
      player.removeEventListener('pause', atTime)
    }
  }, [media, demo, watching, fallback, setStep, setMode])
}

export default function Viewer(props) {
  const previous = useRef(null)
  return <Walkthrough key={props.demo.slug} previous={previous} {...props} />
}

function Walkthrough({ demo, mode, setMode, previous }) {
  const [step, setStep] = useState(0)
  const media = useRef(null)
  const [playing, setPlaying] = useState(false)
  const [ready, setReady] = useState(false)
  const [fallback, setFallback] = useState(null)
  const watching = mode === 'play'
  usePlayerSize(media, previous)
  usePlaybackStep(media, demo, watching, fallback, setStep, setMode)
  const selected = demo.steps[step]
  const canCompare = selected.compare !== false
  const stage = {
    id: 'stage', ref: media, width: demo.width, height: demo.height,
    style: { '--native-height': demo.height + 'px', '--ratio': demo.width / demo.height },
  }
  // For a readout or callout, the annotated frame is the entire step.
  const stillMode = canCompare ? mode : 'after'
  const prefix = !canCompare ? '' : mode === 'before' ? 'Before. ' : 'After. '
  const alt = watching ? demo.description : prefix + selected.text

  function toggle() {
    if (!watching || fallback) {
      setStep(0)
      setReady(false)
      setPlaying(false)
      if (fallback) setFallback({ key: fallback.key + 1 })
      setMode('play')
    } else if (media.current.paused) {
      media.current.play().catch(() => setPlaying(false))
    } else {
      media.current.pause()
    }
  }

  function selectStep(i) {
    setStep(i)
    if (!watching) return
    // Seek the current player in place, preserving play/pause and playback rate.
    const from = demo.steps[i].start
    if (!fallback) media.current.currentTime = from / fps
    else if (window.ImageDecoder) setFallback({ key: fallback.key + 1, from })
    else setMode('before')
  }

  return (
    <>
      <h1 id="name">{demo.title}</h1>
      <p id="copy">{demo.description}</p>
      {watching && !fallback ? (
        <video {...stage} src={'./clips/' + demo.slug + '.mp4'}
          muted loop playsInline autoPlay preload="auto" aria-label={alt} aria-busy={!ready}
          onLoadedData={() => setReady(true)} onPlay={() => setPlaying(true)}
          onPause={() => setPlaying(false)} onError={() => { setPlaying(false); setFallback({ key: 0 }) }} />
      ) : watching && fallback?.from != null ? (
        <canvas {...stage} key={fallback.key} role="img" aria-label={alt} aria-busy="true" />
      ) : (
        <Media {...stage} key={fallback?.key} src={watching ? gif(demo) : still(demo, step, stillMode)}
          alt={alt} fetchPriority="high" />
      )}
      <div className="controls">
        <div className="modes" role="group" aria-label="View demo">
          <button id="play" aria-pressed={watching} onClick={toggle}>
            <PlayPauseIcon playing={watching && playing} />
            <PlayLabel>{watching && fallback ? 'Replay' : watching && playing ? 'Pause' : 'Play GIF'}</PlayLabel>
          </button>
          <div className="comparison" inert={!canCompare} aria-hidden={!canCompare}>
            <button id="still" aria-pressed={canCompare && mode === 'before'} onClick={() => setMode('before')}>Before</button>
            <button id="after" aria-pressed={canCompare && mode === 'after'} onClick={() => setMode('after')}>After</button>
          </div>
        </div>
        <div className="links">
          <ExternalLink href={wikiLink(demo)}>View in wiki</ExternalLink>
        </div>
      </div>
      <section className="inspector" aria-labelledby="step-heading">
        <h2 id="step-heading">Inspect a step</h2>
        <div id="steps">
          {demo.steps.map(({ title }, i) => (
            <button key={i} aria-pressed={i === step} onClick={() => selectStep(i)}>
              <span>{String(i + 1).padStart(2, '0')}</span>{title}
            </button>
          ))}
        </div>
        <div className="step-notes" aria-live={watching ? 'off' : 'polite'}>
          {demo.steps.map(({ text }, i) => (
            <p key={i} id={i === step ? 'stepcopy' : undefined} aria-hidden={i !== step}>{text}</p>
          ))}
        </div>
      </section>
    </>
  )
}
