import { useLayoutEffect, useRef } from 'react'

// The items have different widths, and the header changes layout on small screens.
export default function SelectionIndicator({ value }) {
  const ref = useRef(null)

  useLayoutEffect(() => {
    const marker = ref.current
    const group = marker.parentElement
    const selected = group.querySelector('[aria-current="page"], [aria-pressed="true"]')

    function align(animate) {
      const target = selected.getBoundingClientRect()
      const x = target.left - group.getBoundingClientRect().left + 'px'
      const w = target.width + 'px'
      const { style } = marker
      if (style.getPropertyValue('--x') === x && style.getPropertyValue('--w') === w) return
      // Snap on first paint and reflow. CSS can retarget an in-flight selection.
      marker.toggleAttribute('data-slide', animate && !!style.getPropertyValue('--w'))
      style.setProperty('--x', x)
      style.setProperty('--w', w)
    }

    align(true)
    const resize = new ResizeObserver(() => align(false))
    resize.observe(group)
    for (const item of group.children) {
      if (item !== marker) resize.observe(item)
    }
    return () => resize.disconnect()
  }, [value])

  return <span ref={ref} className="selection-indicator" aria-hidden="true" />
}
