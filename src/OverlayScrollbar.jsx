import { useEffect, useRef } from 'react'

// Keep the scrollable content and its edge mask independent from AMP's overlay rail.
export default function OverlayScrollbar({ ref, viewport, controls, label, autoHide }) {
  const grab = useRef(0)

  function drag(event) {
    const rail = event.currentTarget
    if (!rail.hasPointerCapture(event.pointerId)) return
    const view = viewport.current
    const travel = rail.clientHeight - rail.firstElementChild.getBoundingClientRect().height
    const y = event.clientY - rail.getBoundingClientRect().top - grab.current
    if (travel > 0) view.scrollTop = y / travel * (view.scrollHeight - view.clientHeight)
  }

  function start(event) {
    if (event.button !== 0 || !event.isPrimary) return
    event.preventDefault()
    const rail = event.currentTarget
    const thumb = rail.firstElementChild.getBoundingClientRect()
    grab.current = event.target === rail ? thumb.height / 2 : event.clientY - thumb.top
    rail.setPointerCapture(event.pointerId)
    drag(event)
  }

  function keyDown(event) {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    const view = viewport.current
    const { scrollTop, clientHeight, scrollHeight } = view
    const targets = {
      ArrowUp: scrollTop - 40, ArrowDown: scrollTop + 40,
      PageUp: scrollTop - clientHeight, PageDown: scrollTop + clientHeight,
      Home: 0, End: scrollHeight - clientHeight,
    }
    if (!Object.hasOwn(targets, event.key)) return
    event.preventDefault()
    event.stopPropagation()
    view.scrollTop = targets[event.key]
  }

  useEffect(() => {
    const rail = ref.current
    function wheel(event) {
      if (event.ctrlKey || !event.deltaY) return
      const view = viewport.current
      const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? view.clientHeight : 1
      event.preventDefault()
      view.scrollTop += event.deltaY * unit
    }
    rail.addEventListener('wheel', wheel, { passive: false })
    return () => rail.removeEventListener('wheel', wheel)
  }, [ref, viewport])

  useEffect(() => {
    if (!autoHide) return
    const rail = ref.current
    const view = viewport.current
    let idleTimer
    function reveal() {
      rail.toggleAttribute('data-scrolling', true)
      clearTimeout(idleTimer)
      idleTimer = setTimeout(() => rail.removeAttribute('data-scrolling'), 800)
    }
    view.addEventListener('scroll', reveal, { passive: true })
    return () => {
      view.removeEventListener('scroll', reveal)
      clearTimeout(idleTimer)
      rail.removeAttribute('data-scrolling')
    }
  }, [autoHide, ref, viewport])

  return (
    <div ref={ref} className="overlay-scrollbar" data-auto-hide={autoHide} role="scrollbar" tabIndex={0}
      aria-label={label} aria-controls={controls} aria-orientation="vertical"
      aria-valuemin={0} aria-valuemax={0} aria-valuenow={0}
      onPointerDown={start} onPointerMove={drag} onKeyDown={keyDown}>
      <div />
    </div>
  )
}
