import { Fragment, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { flushSync } from 'react-dom'
import { currentRoute, demos, howToUse, searchDemos } from './catalog'
import Icon from './Icon'
import useScrollMask from './useScrollMask'
import OverlayScrollbar from './OverlayScrollbar'
import SiteHeader from './SiteHeader'
import Home from './Home'
import Downloads from './Downloads'
import Overview from './Overview'
import TopicPicker from './TopicPicker'
import Viewer from './Viewer'

const narrow = matchMedia('(max-width: 815px)')
const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)')

function DemoList({ demo, visible, onSelect }) {
  const rail = useRef(null)
  const list = useScrollMask(32, rail)
  useLayoutEffect(() => { list.current.scrollTop = 0 }, [visible])
  useLayoutEffect(() => {
    const item = list.current.querySelector('[aria-current]')
    if (!item) return
    const box = list.current.getBoundingClientRect()
    const row = item.getBoundingClientRect()
    if (row.top < box.top + 36 || row.bottom > box.bottom - 36) {
      list.current.scrollTop += row.top - box.top - box.height * 0.4
    }
  }, [demo, visible])

  return (
    <div className="demo-list">
      <nav className="scroll-view" id="cliplist" ref={list} aria-label="Demos">
        {visible.map((item, i) => (
          <Fragment key={item.slug}>
            {visible[i - 1]?.category !== item.category && <h2>{item.category}</h2>}
            <a href={'#' + item.slug} data-title={item.title} aria-current={demo === item ? 'page' : undefined}
              onClick={event => {
                if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return
                event.preventDefault()
                onSelect(item)
              }}>
              <span>{item.title}</span>
            </a>
          </Fragment>
        ))}
      </nav>
      <OverlayScrollbar ref={rail} viewport={list} controls="cliplist" label="Scroll walkthroughs" />
    </div>
  )
}

export default function App() {
  const [{ page, demo }, setRoute] = useState(currentRoute)
  const gallery = page === 'walkthroughs'
  const [query, setQuery] = useState('')
  const [topic, setTopic] = useState('')
  const [drawer, setDrawer] = useState(false)
  const [keepSidebar, setKeepSidebar] = useState(gallery)
  const [mode, setMode] = useState(reducedMotion.matches ? 'before' : 'play')
  const [mobile, setMobile] = useState(narrow.matches)
  const search = useRef(null)
  const workspace = useRef(null)
  const mainRail = useRef(null)
  const main = useScrollMask(32, mainRail)
  const view = demo ? 'viewer' : page
  const previousView = useRef(view)
  const menuButton = useRef(null)
  const matches = useMemo(() => searchDemos(query), [query])
  const visible = useMemo(() => topic ? matches.filter(d => d.category === topic) : matches, [matches, topic])
  const index = visible.indexOf(demo)

  useEffect(() => {
    function load() {
      const next = currentRoute()
      if (next.page === 'walkthroughs') setKeepSidebar(true)
      setRoute(next)
      setDrawer(false)
    }
    function resize() {
      // Changing inert drops focus immediately. Remember the destination first.
      const link = document.activeElement?.closest('.site-nav a')
      flushSync(() => {
        setMobile(narrow.matches)
        setDrawer(false)
      })
      if (link) {
        document.querySelector('.site-nav:not([inert]) a[href="' + link.hash + '"]')
          ?.focus({ preventScroll: true })
      }
    }
    function motionChanged() {
      if (reducedMotion.matches) setMode('before')
    }
    load()
    window.addEventListener('hashchange', load)
    narrow.addEventListener('change', resize)
    reducedMotion.addEventListener('change', motionChanged)
    return () => {
      window.removeEventListener('hashchange', load)
      narrow.removeEventListener('change', resize)
      reducedMotion.removeEventListener('change', motionChanged)
    }
  }, [])

  useEffect(() => {
    if (gallery || !keepSidebar) return
    // Leave the filtered list in place until the desktop column finishes closing.
    const slide = workspace.current.getAnimations().find(a => a.transitionProperty === 'grid-template-columns')
    let cancelled = false
    function reset() {
      if (cancelled) return
      setKeepSidebar(false)
      setTopic('')
      setQuery('')
    }
    if (slide) slide.finished.then(reset, reset)
    else reset()
    return () => { cancelled = true }
  }, [gallery, keepSidebar])

  useLayoutEffect(() => {
    main.current.scrollTop = 0
    const title = demo?.title ?? (gallery ? 'Walkthroughs' : 'Downloads')
    document.title = page === 'home' ? 'Auto MIDI Player' : title + ' · Auto MIDI Player'
  }, [page, demo])

  useLayoutEffect(() => {
    if (previousView.current === view) return
    previousView.current = view
    if (reducedMotion.matches) return
    // Match AMP's viewEntrance. Switching clips within the viewer has its own motion.
    const entrance = main.current.animate([
      { opacity: 0, transform: 'translateY(16px)' },
      { opacity: 1, transform: 'translateY(0)' },
    ], { duration: 200, easing: 'cubic-bezier(.333333, 1, .666667, 1)' })
    return () => entrance.cancel()
  }, [main, view])

  useLayoutEffect(() => {
    if (gallery && !demo) main.current.scrollTop = 0
  }, [gallery, demo, visible])

  function closeMenu() {
    setDrawer(false)
    if (mobile) requestAnimationFrame(() => menuButton.current?.focus({ preventScroll: true }))
  }

  function select(item) {
    if (!item) return
    if (drawer) closeMenu()
    if (item === demo) {
      main.current.scrollTop = 0
      return
    }
    // Start the active row transition in this input event. Back and Forward
    // still go through the hashchange handler.
    history.pushState(null, '', '#' + item.slug)
    setRoute({ page: 'walkthroughs', demo: item })
  }

  function move(offset) {
    if (!visible.length) return
    const at = index === -1 ? 0 : (index + offset + visible.length) % visible.length
    select(visible[at])
  }

  function clearFilters() {
    setQuery('')
    setTopic('')
  }

  function find() {
    if (mobile && !drawer) flushSync(() => setDrawer(true))
    search.current.focus()
    search.current.select()
  }

  useEffect(() => {
    function shortcuts(event) {
      if (!gallery || event.metaKey || event.ctrlKey || event.altKey || event.isComposing) return
      if (event.key === 'Escape' && drawer) return closeMenu()
      if (event.target === search.current) {
        if (event.key === 'Escape') {
          setQuery('')
          search.current.blur()
        } else if (event.key === 'Enter' && visible.length) {
          search.current.blur()
          select(visible[0])
        }
        return
      }
      if (event.key === '/') {
        event.preventDefault()
        find()
      }
      if (!demo || drawer || event.target.closest?.('[role=combobox]')) return
      if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') {
        event.preventDefault()
        move(event.key === 'ArrowRight' ? 1 : -1)
      }
    }
    window.addEventListener('keydown', shortcuts)
    return () => window.removeEventListener('keydown', shortcuts)
  })

  return (
    <>
      <SiteHeader page={page} mobile={mobile} drawer={drawer} menuButton={menuButton}
        showList={() => {
          setDrawer(true)
          requestAnimationFrame(() => document.getElementById('close')?.focus())
        }} />

      <div ref={workspace} className={gallery ? 'workspace' : 'workspace single'}>
        {gallery && mobile && <div className="scrim" inert={!drawer} onClick={closeMenu} />}
        {(gallery || (!mobile && keepSidebar)) && (
          <aside key={mobile ? 'drawer' : 'sidebar'} id="sidebar" inert={mobile ? !drawer : !gallery} aria-label="Browse demos"
            role={drawer ? 'dialog' : undefined} aria-modal={drawer || undefined}>
            <div className="filters">
              <div className="sidebar-title">
                <h2><a href="#walkthroughs" onClick={closeMenu}>Walkthroughs</a></h2>
                {mobile && <button id="close" className="icon-button ghost" aria-label="Close list" onClick={closeMenu}>
                  <Icon name="close" size={20} />
                </button>}
              </div>
              <div className="field search">
                <Icon name="search" />
                <input id="find" type="search" autoComplete="off" spellCheck="false" ref={search}
                  aria-label="Search demos" placeholder="Search demos" aria-keyshortcuts="/"
                  value={query} onChange={event => setQuery(event.target.value)} />
                {query ? (
                  <button className="icon-button ghost" aria-label="Clear search"
                    onClick={() => { setQuery(''); search.current.focus() }}>
                    <Icon name="close" size={16} />
                  </button>
                ) : <kbd>/</kbd>}
              </div>
              <TopicPicker key={String(mobile && !drawer)} topic={topic} onChange={setTopic} matches={matches} />
            </div>
            {visible.length > 0 ? (
              <DemoList demo={demo} visible={visible} onSelect={select} />
            ) : (
              <div className="empty">
                <p>No matching demos</p>
                <button onClick={() => { clearFilters(); find() }}>Clear filters</button>
              </div>
            )}
            <footer>
              <a href={howToUse} target="_blank" rel="noopener noreferrer">
                How to Use <Icon name="open" size={15} />
              </a>
              <span role="status">
                {visible.length}{visible.length !== demos.length && ' of ' + demos.length} demos
              </span>
            </footer>
          </aside>
        )}
        <main inert={drawer}>
          <div id="page-content" className="scroll-view reader" ref={main}>
            {page === 'home' && <Home />}
            {page === 'downloads' && <Downloads />}
            {gallery && !demo && <Overview visible={visible} topic={topic}
              onReset={clearFilters} />}
            {demo && (
              <article aria-labelledby="name">
                <div className="navigation">
                  <span className="category">{demo.category}</span>
                  <div className="arrows">
                    {index !== -1 && <span>{index + 1} / {visible.length}</span>}
                    <button className="icon-button" disabled={!visible.length} onClick={() => move(-1)}
                      aria-label="Previous demo" aria-keyshortcuts="ArrowLeft" title="Previous demo (←)">
                      <Icon name="previous" />
                    </button>
                    <button className="icon-button" disabled={!visible.length} onClick={() => move(1)}
                      aria-label="Next demo" aria-keyshortcuts="ArrowRight" title="Next demo (→)">
                      <Icon name="next" />
                    </button>
                  </div>
                </div>
                <Viewer demo={demo} mode={mode} setMode={setMode} />
              </article>
            )}
          </div>
          <OverlayScrollbar ref={mainRail} viewport={main} controls="page-content" label="Scroll page" autoHide />
        </main>
      </div>
    </>
  )
}
