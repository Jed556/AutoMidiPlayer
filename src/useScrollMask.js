import { useLayoutEffect, useRef } from 'react'

// Match AMP's CustomScrollViewer. The mask only affects the scrolling content.
// The surface behind it and the scrollbar keep their full opacity.
export default function useScrollMask(ramp = 32, rail) {
  const ref = useRef(null)
  useLayoutEffect(() => {
    const view = ref.current
    const alpha = distance => 1 - Math.min(1, Math.max(0, distance / ramp)) ** 0.55

    function update() {
      const { scrollHeight, clientHeight, scrollTop } = view
      const range = scrollHeight - clientHeight
      const overflow = clientHeight > 0 && range > 1
      view.toggleAttribute('data-overflow', overflow)
      const overlay = rail?.current
      if (overlay) overlay.hidden = !overflow
      if (!overflow) return
      const top = Math.max(0, Math.min(scrollTop, range))
      const bar = overlay ? 0 : view.offsetWidth - view.clientWidth
      if (overlay) {
        // The page rail stops short of the rounded corners of the main panel.
        const track = overlay.clientHeight
        const height = Math.min(track, Math.max(24, track * clientHeight / scrollHeight))
        const thumb = overlay.firstElementChild
        thumb.style.height = height + 'px'
        thumb.style.transform = 'translateY(' + top / range * (track - height) + 'px)'
        overlay.setAttribute('aria-valuemax', range)
        overlay.setAttribute('aria-valuenow', Math.round(top))
      }
      view.style.setProperty('--scrollbar', bar + 'px')
      view.style.setProperty('--top-alpha', alpha(top))
      view.style.setProperty('--bottom-alpha', alpha(range - top))
    }

    const sizes = new ResizeObserver(update)
    function observe() {
      sizes.disconnect()
      sizes.observe(view)
      for (const child of view.children) sizes.observe(child)
      update()
    }
    const changes = new MutationObserver(observe)
    changes.observe(view, { childList: true, subtree: true })
    observe()
    view.addEventListener('scroll', update, { passive: true })
    view.addEventListener('load', update, true)
    return () => {
      sizes.disconnect()
      changes.disconnect()
      view.removeEventListener('scroll', update)
      view.removeEventListener('load', update, true)
    }
  }, [ramp, rail])
  return ref
}
