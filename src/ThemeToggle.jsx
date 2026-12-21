import { useState } from 'react'
import { flushSync } from 'react-dom'
import ThemeIcon from './ThemeIcon'

function applyTheme(theme) {
  document.documentElement.dataset.theme = theme
  try {
    localStorage.setItem('amp-demos-theme', theme)
  } catch {
    // A private window can still toggle the current page.
  }
}

export default function ThemeToggle() {
  const [theme, setTheme] = useState(document.documentElement.dataset.theme)
  const label = theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'

  function toggle(event) {
    const change = () => {
      const next = document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark'
      applyTheme(next)
      flushSync(() => setTheme(next))
    }
    if (!document.startViewTransition || matchMedia('(prefers-reduced-motion: reduce)').matches) {
      change()
      return
    }

    // Mirror AMP's title bar reveal. Keep the gallery mounted so the GIF
    // continues playing and neither scroll position changes.
    const bounds = event.currentTarget.getBoundingClientRect()
    const x = bounds.left + bounds.width / 2
    const y = bounds.top + bounds.height / 2
    const radius = Math.ceil(Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y)))
    const style = document.documentElement.style
    style.setProperty('--origin', x + 'px ' + y + 'px')
    style.setProperty('--radius', radius + 'px')
    document.startViewTransition(change)
  }

  return (
    <button className="theme-toggle ghost" onClick={toggle} title={label} aria-label={label}>
      <ThemeIcon light={theme === 'light'} />
    </button>
  )
}
