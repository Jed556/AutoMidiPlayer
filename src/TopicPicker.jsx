import { Fragment, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { topics } from './catalog'
import Icon from './Icon'
import useScrollMask from './useScrollMask'

const choices = ['', ...topics]
const shortName = topic => topic.replace(/^Settings · /, '') || 'All topics'

export default function TopicPicker({ topic, onChange, matches }) {
  const [active, setActive] = useState(null)
  const [keyboard, setKeyboard] = useState(false)
  const root = useRef(null)
  const button = useRef(null)
  const menu = useScrollMask(18)
  const typing = useRef({ prefix: '', time: 0 })
  const selected = choices.indexOf(topic)
  const open = active !== null
  const counts = new Map([['', matches.length]])
  for (const { category } of matches) counts.set(category, (counts.get(category) || 0) + 1)

  function close() {
    setActive(null)
    typing.current.prefix = ''
  }

  function choose(index) {
    onChange(choices[index])
    close()
    button.current.focus({ preventScroll: true })
  }

  useEffect(() => {
    if (!open) return
    function dismiss(event) {
      if (!root.current.contains(event.target)) close()
    }
    document.addEventListener('pointerdown', dismiss)
    document.addEventListener('focusin', dismiss)
    window.addEventListener('blur', close)
    return () => {
      document.removeEventListener('pointerdown', dismiss)
      document.removeEventListener('focusin', dismiss)
      window.removeEventListener('blur', close)
    }
  }, [open])

  useLayoutEffect(() => {
    if (!open) return
    function fit() {
      const bottom = button.current.getBoundingClientRect().bottom
      const height = window.visualViewport?.height ?? innerHeight
      menu.current.style.maxHeight = Math.max(56, height - bottom - 24) + 'px'
    }
    fit()
    window.addEventListener('resize', fit)
    window.visualViewport?.addEventListener('resize', fit)
    return () => {
      window.removeEventListener('resize', fit)
      window.visualViewport?.removeEventListener('resize', fit)
    }
  }, [open])

  useLayoutEffect(() => {
    if (!open || (!keyboard && active !== selected)) return
    const list = menu.current
    const item = document.getElementById('topic-' + active)
    const margin = Math.min(20, (list.clientHeight - item.offsetHeight) / 2)
    if (item.offsetTop < list.scrollTop + margin) list.scrollTop = item.offsetTop - margin
    const bottom = item.offsetTop + item.offsetHeight + margin
    if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight
  }, [active, keyboard, open, selected])

  function typeAhead(key, index) {
    const now = performance.now()
    const previous = typing.current
    const letter = key.toLowerCase()
    let prefix = now - previous.time > 700 || previous.prefix === letter ? letter : previous.prefix + letter
    function find(text) {
      for (let i = 0; i < choices.length; i++) {
        const at = (index + i + (text.length === 1 ? 1 : 0)) % choices.length
        if ([shortName(choices[at]), choices[at]].some(s => s.toLowerCase().startsWith(text))) return at
      }
    }
    let next = find(prefix)
    if (next === undefined) {
      prefix = letter
      next = find(letter)
    }
    typing.current = { prefix, time: now }
    return next ?? index
  }

  function handleKey(event) {
    const { key } = event
    if (event.ctrlKey || event.metaKey || event.nativeEvent.isComposing) return
    if (key === 'Tab' || key === '/') return close()
    if (key === 'Escape' && !open) return
    const index = active ?? selected
    const page = open ? Math.max(1, Math.floor(menu.current.clientHeight / 36) - 1) : 6
    const moves = {
      ArrowUp: index - Number(open), ArrowDown: index + Number(open),
      Home: 0, End: choices.length - 1, PageUp: index - page, PageDown: index + page,
    }
    if (key === 'Escape' || (event.altKey && key === 'ArrowUp')) {
      close()
    } else if (key === 'Enter' || key === ' ') {
      if (!event.repeat) open ? choose(index) : setActive(selected)
    } else if (Object.hasOwn(moves, key)) {
      typing.current.prefix = ''
      setActive(Math.min(choices.length - 1, Math.max(0, moves[key])))
    } else if (key.length === 1 && !event.altKey) {
      setActive(typeAhead(key, index))
    } else return
    setKeyboard(true)
    event.preventDefault()
    event.stopPropagation()
  }

  return (
    <div className="topics" ref={root}>
      <button ref={button} id="groups" className="field" role="combobox"
        aria-label="Filter by topic" aria-expanded={open} aria-controls="topicMenu"
        aria-activedescendant={open ? 'topic-' + active : undefined}
        onKeyDown={handleKey}
        onClick={() => {
          setKeyboard(false)
          if (open) close()
          else setActive(selected)
        }}>
        <Icon name="filter" />
        <span>{topic || 'All topics'}</span>
        <Icon name="down" size={16} />
      </button>
      <div className="topic-popup" hidden={!open}>
        <div ref={menu} id="topicMenu" role="listbox" aria-label="Topics"
          className="scroll-view"
          onMouseDown={event => event.preventDefault()}>
          {choices.map((value, index) => (
            <Fragment key={value}>
              {value.startsWith('Settings · ') && !choices[index - 1].startsWith('Settings · ') &&
                <div className="group-label" aria-hidden="true">Settings</div>}
              <div role="option" id={'topic-' + index} aria-label={value || 'All topics'}
                aria-selected={index === selected} data-active={index === active || undefined}
                onPointerMove={event => {
                  if (event.pointerType !== 'touch') {
                    setKeyboard(false)
                    setActive(index)
                  }
                }}
                onClick={() => choose(index)}>
                <span>{shortName(value)}</span>
                {index === selected ? <Icon name="check" size={16} /> :
                  <span className="quantity">{counts.get(value) ?? 0}</span>}
              </div>
            </Fragment>
          ))}
        </div>
      </div>
    </div>
  )
}
