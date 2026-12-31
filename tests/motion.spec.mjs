import { test, expect } from '@playwright/test'
import { pathToFileURL } from 'node:url'

const url = process.env.DEMOS_URL || pathToFileURL('docs/index.html').href

async function aligned(group) {
  await expect.poll(() => group.evaluate(el => {
    const pill = el.querySelector('.selection-indicator').getBoundingClientRect()
    const item = el.querySelector('[aria-current], [aria-pressed="true"]').getBoundingClientRect()
    return Math.max(...['top', 'left', 'bottom', 'right'].map(key => Math.abs(pill[key] - item[key])))
  })).toBeLessThan(.6)
}

async function watchMotion(page) {
  await page.evaluate(() => {
    window.transitions = []
    document.addEventListener('transitionrun', ({ target, propertyName }) => {
      window.transitions.push([target, propertyName])
    })
  })
}

async function transitioned(page, selector, property) {
  await expect.poll(() => page.evaluate(([sel, prop]) =>
    window.transitions.some(([target, p]) => target.matches(sel) && p === prop),
  [selector, property])).toBe(true)
}

test('the page scrollbar fades after scrolling and returns on hover or keyboard focus', async ({ page }) => {
  await page.goto(url + '#walkthroughs')
  const rail = page.getByRole('scrollbar', { name: 'Scroll page' })
  await expect(rail).toHaveCSS('opacity', '0')
  await expect(page.getByRole('scrollbar', { name: 'Scroll walkthroughs' })).toHaveCSS('opacity', '1')

  await page.locator('#page-content').hover()
  await page.mouse.wheel(0, 200)
  await expect(rail).toHaveCSS('opacity', '1')
  await watchMotion(page)
  await transitioned(page, 'main .overlay-scrollbar', 'opacity')
  await expect(rail).toHaveCSS('opacity', '0')

  await rail.hover()
  await expect(rail).toHaveCSS('opacity', '1')
  await page.mouse.move(0, 0)
  await expect(rail).toHaveCSS('opacity', '0')
  await rail.focus()
  await expect(rail).toHaveCSS('opacity', '1')
})

test('page content rises and fades while the desktop walkthrough sidebar slides both ways', async ({ page }) => {
  await page.goto(url + '#downloads')
  const nav = page.getByRole('navigation', { name: 'Main' })
  const sidebar = page.locator('#sidebar')
  const reader = page.locator('#page-content')
  const full = await page.locator('main').boundingBox()
  // Pause on mount to sample the same frames even on a slow first paint.
  await reader.evaluate(el => {
    new MutationObserver(() => {
      for (const motion of [...el.getAnimations(), ...el.closest('.workspace').getAnimations()]) {
        motion.pause()
      }
    }).observe(el, { childList: true })
  })

  for (const slug of ['walkthroughs', 'downloads']) {
    const opening = slug === 'walkthroughs'
    await nav.locator('[href="#' + slug + '"]').click()
    await expect(reader.locator('.' + (opening ? 'overview' : 'downloads'))).toBeAttached()
    await expect(sidebar).toHaveJSProperty('inert', !opening)
    if (!opening) await expect(page.locator('#find')).toHaveValue('arranger')
    const [start, middle, end] = await reader.evaluate(el => {
      const entrance = el.getAnimations()[0]
      const slide = el.closest('.workspace').getAnimations().find(a => a.transitionProperty === 'grid-template-columns')
      const samples = [0, .5, 1].map(fraction => {
        for (const motion of [entrance, slide]) motion.currentTime = fraction * motion.effect.getTiming().duration
        const box = document.querySelector('#sidebar').getBoundingClientRect()
        const main = el.parentElement.getBoundingClientRect()
        const style = getComputedStyle(el)
        return { x: box.x, width: box.width, gap: main.x - box.right, right: main.right,
          y: new DOMMatrixReadOnly(style.transform).m42, opacity: +style.opacity }
      })
      entrance.finish()
      slide.finish()
      return samples
    })
    expect(start.y).toBe(16)
    expect(start.opacity).toBe(0)
    expect(middle.y).toBeCloseTo(2, 1)
    expect(middle.opacity).toBeCloseTo(.875, 2)
    expect(end.y).toBe(0)
    expect(end.opacity).toBe(1)
    const [closed, open] = opening ? [start, end] : [end, start]
    expect(closed.x + closed.width).toBeCloseTo(0, 1)
    expect(open.x).toBeCloseTo(full.x, 1)
    expect(middle.x).toBeGreaterThan(closed.x)
    expect(middle.x).toBeLessThan(open.x)
    for (const frame of [start, middle, end]) {
      expect(frame.width).toBeCloseTo(open.width, 1)
      expect(frame.gap).toBeCloseTo(full.x, 1)
      expect(frame.right).toBeCloseTo(full.x + full.width, 1)
    }
    if (opening) await page.locator('#find').fill('arranger')
  }
  await expect(sidebar).toHaveCount(0)
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.goBack()
  await expect(page.locator('#find')).toHaveValue('')
  expect(await reader.evaluate(el => el.getAnimations().length)).toBe(0)
  await expect(page.locator('.workspace')).toHaveCSS('transition-duration', '0s')
})

test('selection slides, follows history and reflows to the mobile bottom bar', async ({ page }) => {
  await page.goto(url)
  const nav = page.getByRole('navigation', { name: 'Main' })
  await aligned(nav)
  await watchMotion(page)
  await nav.getByText('Downloads').click()
  await transitioned(page, '.site-nav .selection-indicator', 'transform')
  await transitioned(page, '.site-nav .selection-indicator', 'width')
  await aligned(nav)
  await page.getByRole('button', { name: 'Beta', exact: true }).click()
  await aligned(page.locator('.channels'))
  await page.goBack()
  await expect(nav.locator('[aria-current]')).toHaveText('Home')
  await aligned(nav)

  for (const [width, height] of [[390, 844], [320, 568], [667, 375], [815, 800], [816, 700]]) {
    await page.setViewportSize({ width, height })
    const mobile = width < 816
    await expect(page.locator('.wordmark')).toHaveText('Auto MIDI Player')
    expect(await page.locator('.wordmark').evaluate(el =>
      [...el.children].every(s => s.getBoundingClientRect().width > 1))).toBe(true)
    await expect(nav).toHaveAttribute('data-edge', mobile ? 'bottom' : 'top')
    await expect(nav).toHaveCSS('transform', 'none')
    await aligned(nav)
    const bar = await nav.boundingBox()
    const screen = await page.locator('main').boundingBox()
    if (mobile) {
      expect(bar.y).toBeGreaterThanOrEqual(screen.y + screen.height)
      expect(bar.height).toBeGreaterThanOrEqual(44)
      expect(bar.y + bar.height).toBeLessThanOrEqual(height)
    } else expect(bar.y + bar.height).toBeLessThanOrEqual(screen.y)
  }
  // The optional AMP mask still works if a header explicitly requests it.
  await page.setViewportSize({ width: 390, height: 844 })
  const wordmark = page.locator('.wordmark')
  await wordmark.evaluate(el => el.setAttribute('data-compact', ''))
  await expect.poll(() => wordmark.evaluate(el =>
    [...el.children].every(s => s.getBoundingClientRect().width < 1))).toBe(true)
  expect(await page.evaluate(() => window.transitions.some(([target, property]) =>
    target.matches('.wordmark > span') && /mask-position(-x)?$/.test(property)))).toBe(true)
  await transitioned(page, '.wordmark > span', 'grid-template-columns')
})

test('top and bottom bars slide off their own edges and pass focus to the same link', async ({ page }) => {
  await page.goto(url)
  const nav = page.getByRole('navigation', { name: 'Main' })
  const link = nav.getByRole('link', { name: 'Downloads' })
  await link.focus()
  await watchMotion(page)
  for (const width of [815, 816, 390, 1366]) {
    await page.evaluate(() => { window.transitions = [] })
    await page.setViewportSize({ width, height: 800 })
    const edge = width <= 815 ? 'bottom' : 'top'
    await expect(nav).toHaveCount(1)
    await expect(nav).toHaveAttribute('data-edge', edge)
    await expect(link).toBeFocused()
    for (const side of ['top', 'bottom']) {
      await transitioned(page, '.site-nav[data-edge="' + side + '"]', 'transform')
    }
    await transitioned(page, '.workspace', 'padding-bottom')
    await expect(nav).toHaveCSS('transform', 'none')
    const hidden = page.locator('.site-nav[inert]')
    await expect(hidden).toBeHidden()
    expect(await hidden.evaluate(el => {
      const rect = el.getBoundingClientRect()
      return el.dataset.edge === 'top' ? rect.bottom <= 0 : rect.top >= innerHeight
    })).toBe(true)
    await aligned(nav)
  }
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.setViewportSize({ width: 390, height: 800 })
  await expect(nav).toHaveAttribute('data-edge', 'bottom')
  await expect(nav).toHaveCSS('transition-duration', '0s')
  await expect(page.locator('.site-nav[inert]')).toBeHidden()
})

test('the player resizes around its center, keeps the controls steady and honors reduced motion', async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 890 })
  await page.goto(url + '#search-catalog')
  await expect(page.locator('#stage')).toHaveAttribute('aria-busy', 'false')
  const link = page.locator('#cliplist [href="#first-run"]')
  const frames = await link.evaluate(async item => {
    function measure() {
      const box = document.querySelector('#stage').getBoundingClientRect()
      const top = document.querySelector('#copy').getBoundingClientRect().bottom
      const bottom = document.querySelector('.controls').getBoundingClientRect().top
      return [box.width, box.height, bottom, box.top - top, bottom - box.bottom]
    }
    const previous = measure()
    item.click()
    await new Promise(requestAnimationFrame)
    const player = document.querySelector('#stage')
    const motion = player.getAnimations().find(a => a.effect.getKeyframes().some(k => k.width && k.height))
    motion.pause()
    const samples = [0, .25, .6, 1].map(fraction => {
      motion.currentTime = motion.effect.getTiming().duration * fraction
      return measure()
    })
    motion.finish()
    return [previous, ...samples, measure()]
  })
  const [previous, start, early, late, end, settled] = frames
  for (const axis of [0, 1]) {
    expect(start[axis]).toBeCloseTo(previous[axis], 1)
    expect(end[axis]).toBeCloseTo(settled[axis], 1)
    const progress = size => (size[axis] - start[axis]) / (end[axis] - start[axis])
    expect(progress(early)).toBeGreaterThan(0)
    expect(progress(early)).toBeLessThan(progress(late))
    expect(progress(late)).toBeLessThan(1)
  }
  for (const [, , controls, above, below] of frames) {
    expect(controls).toBeCloseTo(previous[2], 1)
    expect(above).toBeCloseTo(below, 1)
    expect(below).toBeGreaterThan(15)
  }
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.locator('#cliplist [href="#search-catalog"]').click()
  await expect(page.locator('#stage')).toHaveAttribute('src', './steps/search-catalog-1.png')
  expect(await page.locator('#stage').evaluate(el => el.getAnimations().length)).toBe(0)
})

test('comparison buttons scale from the left only when the step changes capability', async ({ page }) => {
  await page.goto(url + '#health')
  const play = page.locator('#play')
  await expect(play).toHaveText('Pause')
  await play.click()
  await expect(play).toHaveText('Play GIF')
  await play.evaluate(el => Promise.all(el.getAnimations({ subtree: true }).map(a => a.finished)))
  const compare = page.locator('.comparison')
  const steps = page.locator('#steps button')
  const sample = index => steps.nth(index).evaluate(async button => {
    const article = button.closest('article')
    const group = article.querySelector('.comparison')
    const play = article.querySelector('#play')
    button.click()
    await new Promise(requestAnimationFrame)
    const motion = article.getAnimations().find(a => a.transitionProperty === '--comparison-scale')
    if (!motion) return []
    motion.pause()
    const samples = [0, .2, 1].map(fraction => {
      motion.currentTime = motion.effect.getTiming().duration * fraction
      const box = group.getBoundingClientRect()
      const anchor = play.getBoundingClientRect()
      return { x: box.x, width: box.width, play: [anchor.x, anchor.y, anchor.width] }
    })
    motion.finish()
    return samples
  })
  const closing = await sample(1)
  await expect(compare).toBeHidden()
  await expect(compare).toHaveAttribute('inert', '')
  expect(await sample(2)).toEqual([])
  await expect(page.getByRole('button', { name: 'Before', exact: true })).toHaveCount(0)
  const opening = await sample(3)
  await expect(compare).toBeVisible()
  for (const frames of [closing.reverse(), opening]) {
    expect(frames).toHaveLength(3)
    expect(frames[0].width).toBe(0)
    expect(frames[1].width).toBeGreaterThan(0)
    expect(frames[1].width).toBeLessThan(frames[2].width)
    for (const frame of frames) {
      expect(frame.x).toBeCloseTo(frames[0].x, 1)
      expect(frame.play).toEqual(frames[0].play)
    }
  }
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(page.locator('img#stage')).toBeVisible()
  expect(await sample(1)).toEqual([])
  await expect(compare).toBeHidden()
  await expect(page.locator('#stage')).toHaveAttribute('src', './steps/health-4.png')
  await steps.first().click()
  await expect(compare).toBeVisible()
})

test('the Beta note slides through a mask without moving Release notes', async ({ page }) => {
  await page.goto(url + '#downloads')
  const beta = page.getByRole('button', { name: 'Beta', exact: true })
  const stable = page.getByRole('button', { name: 'Stable', exact: true })
  const reveal = page.locator('.beta-reveal')
  const note = page.locator('.beta-note span')
  const packages = page.locator('.packages')
  const link = page.getByRole('link', { name: 'Release notes' })
  await watchMotion(page)
  for (const width of [1280, 390, 320]) {
    await page.setViewportSize({ width, height: 844 })
    await expect(reveal).toBeHidden()
    const start = await packages.boundingBox()
    const position = await link.boundingBox()
    expect(position.x + position.width).toBeCloseTo(start.x + start.width, 1)
    await page.evaluate(() => { window.transitions = [] })
    await beta.click()
    await transitioned(page, '.beta-reveal', 'grid-template-rows')
    await transitioned(page, '.beta-note span', 'transform')
    await expect(reveal).toHaveCSS('mask-image', /linear-gradient/)
    await expect(note).toHaveCSS('transform', 'matrix(1, 0, 0, 1, 0, 0)')
    const height = (await note.boundingBox()).height
    expect(height).toBeGreaterThan(0)
    expect((await packages.boundingBox()).y - start.y).toBeCloseTo(height, 1)
    expect(await link.boundingBox()).toEqual(position)
    await stable.click()
    await expect(reveal).toBeHidden()
    await expect.poll(async () => (await packages.boundingBox()).y).toBeCloseTo(start.y, 1)
  }
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await beta.click()
  await expect(note).toBeVisible()
  await expect(note).toHaveCSS('transition-duration', '0s')
  await expect(reveal).toHaveCSS('transition-duration', '0s')
})

test('the mobile browse button and full brand slide together in both directions', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 640 })
  await page.goto(url)
  const menu = page.locator('#listbtn')
  const brand = page.locator('.brand')
  const actions = page.locator('.actions')
  const original = await brand.boundingBox()
  await expect(menu).toBeHidden()
  await watchMotion(page)
  await page.getByRole('navigation', { name: 'Main' }).locator('[href="#walkthroughs"]').click()
  await transitioned(page, '.identity', 'transform')
  await expect(menu).toBeVisible()
  await expect(menu).toHaveCSS('opacity', '0.4')
  // A transformed bounding box may differ by a fraction of a CSS pixel.
  await expect.poll(async () => (await brand.boundingBox()).x)
    .toBeCloseTo(original.x + (await menu.boundingBox()).width, 2)
  const moved = await brand.boundingBox()
  expect(moved.width).toBeCloseTo(original.width, 2)
  expect(moved.x + moved.width).toBeLessThan((await actions.boundingBox()).x)
  await menu.click()
  await expect(page.getByRole('dialog')).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(menu).toBeFocused()
  await page.evaluate(() => { window.transitions = [] })
  await page.getByRole('navigation', { name: 'Main' }).locator('[href="#downloads"]').click()
  await transitioned(page, '.identity', 'transform')
  await expect(menu).toBeHidden()
  await expect(page.getByRole('button', { name: 'Browse demos' })).toHaveCount(0)
  await expect.poll(async () => (await brand.boundingBox()).x).toBeCloseTo(original.x, 2)
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.goBack()
  await expect(page.locator('.identity')).toHaveCSS('transition-duration', '0s')
  await expect(menu).toBeVisible()
})

test('the mobile walkthrough drawer slides from the left and back with its backdrop', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto(url + '#walkthroughs')
  const menu = page.locator('#listbtn')
  const drawer = page.locator('#sidebar')
  const backdrop = page.locator('.scrim')
  const rightEdge = () => drawer.evaluate(el => el.getBoundingClientRect().right)
  await expect(drawer).toBeHidden()
  expect(await rightEdge()).toBeLessThanOrEqual(0)

  await watchMotion(page)
  await menu.click()
  await transitioned(page, '#sidebar', 'transform')
  await transitioned(page, '.scrim', 'opacity')
  await expect(drawer).toHaveCSS('transform', 'none')
  await expect(backdrop).toHaveCSS('opacity', '1')
  await expect(page.locator('#close')).toBeFocused()
  const list = page.locator('#cliplist')
  await list.evaluate(el => { el.scrollTop = 200 })

  await page.evaluate(() => { window.transitions = [] })
  await page.locator('#close').click()
  await transitioned(page, '#sidebar', 'transform')
  await transitioned(page, '.scrim', 'opacity')
  await expect(drawer).toBeHidden()
  expect(await rightEdge()).toBeLessThanOrEqual(0)
  await expect(backdrop).toHaveCSS('opacity', '0')
  await expect(menu).toBeFocused()
  await expect(list).toHaveJSProperty('scrollTop', 200)

  await page.emulateMedia({ reducedMotion: 'reduce' })
  await menu.click()
  await expect(drawer).toHaveCSS('transition-duration', '0s')
  await expect(backdrop).toHaveCSS('transition-duration', '0s')
  await backdrop.click({ position: { x: 380, y: 400 } })
  await expect(drawer).toBeHidden()
})

test('centered preview tabs slide, wrap, advance after idle and respect reduced motion', async ({ page }) => {
  await page.clock.install()
  await page.goto(url)
  const group = page.locator('.preview-choices')
  const current = group.locator('[aria-pressed="true"]')
  const guitar = group.getByText('Guitar')
  await guitar.hover()
  await expect(guitar).toHaveCSS('color', await page.locator('.intro h1').evaluate(el => getComputedStyle(el).color))
  await expect(guitar).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
  await expect(current).toHaveText('Studio')
  await aligned(group)
  await watchMotion(page)
  await guitar.click()
  await transitioned(page, '.preview-track', 'transform')
  await transitioned(page, '.preview-choices .selection-indicator', 'transform')
  await aligned(group)
  await page.clock.fastForward(5000)
  await page.mouse.move(110, 120)
  await page.clock.fastForward(5000)
  await expect(current).toHaveText('Guitar')
  await page.clock.fastForward(2100)
  await expect(current).toHaveText('Studio')
  await expect(group.locator('button')).toHaveText(['Studio', 'Transcribe', 'Library', 'Instrument', 'Guitar'])
  await expect(page.locator('.showcase .play-pause')).toHaveCount(0)
  const preview = await page.locator('.preview-window').boundingBox()
  const tabs = await group.boundingBox()
  expect(Math.abs(preview.x + preview.width / 2 - tabs.x - tabs.width / 2)).toBeLessThan(1)
  await group.getByText('Studio').focus()
  await page.keyboard.press('ArrowLeft')
  await expect(current).toHaveText('Guitar')
  await page.keyboard.press('ArrowRight')
  await expect(current).toHaveText('Studio')
  await page.clock.fastForward(8000)
  await expect(current).toHaveText('Studio')
  await page.keyboard.press('ArrowRight')
  await expect(current).toHaveText('Transcribe')
  await expect(group.getByText('Transcribe')).toBeFocused()
  await page.keyboard.press('Home')
  await expect(current).toHaveText('Studio')
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(page.locator('.preview-track')).toHaveCSS('transition-duration', '0s')
  await page.locator('.intro h1').click()
  await page.clock.fastForward(8000)
  await expect(current).toHaveText('Studio')
  await expect.poll(() => page.locator('.pick img').first().evaluate(img => img.currentSrc)).toContain('/featured/import.png')
})

test('hover animates the glyph without moving or scaling the control', async ({ page }) => {
  await page.goto(url)
  const download = page.locator('.welcome .primary')
  const box = await download.boundingBox()
  const svg = await download.locator('svg').boundingBox()
  await download.hover()
  await expect(download.locator('.download-arrow')).toHaveCSS('animation-name', 'download-arrow')
  await expect(download).toHaveCSS('transform', 'none')
  await expect(download.locator('svg')).toHaveCSS('transform', 'none')
  expect(await download.boundingBox()).toEqual(box)
  expect(await download.locator('svg').boundingBox()).toEqual(svg)
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(download.locator('.download-arrow')).toHaveCSS('animation-name', 'none')
})

async function hoverAndFreeze(link) {
  await link.hover()
  return link.evaluateHandle(el => {
    const effects = el.getAnimations({ subtree: true }).filter(a => a instanceof CSSAnimation)
    effects.forEach(a => a.pause())
    return effects
  })
}

test('icon passes survive leaving and re-entering, finish once and can be replayed', async ({ page }) => {
  await page.goto(url)
  for (const selector of ['.site-nav:not([inert]) [href="#downloads"]', '.site-nav:not([inert]) [href="#walkthroughs"]',
    '.site-nav:not([inert]) [href="#home"]', '.welcome [href="#walkthroughs"]']) {
    const link = page.locator(selector)
    const svg = link.locator('svg')
    const pass = await hoverAndFreeze(link)
    expect(await pass.evaluate(effects => effects.length)).toBeGreaterThan(0)
    await page.mouse.move(1, 1)
    await link.hover()
    await page.mouse.move(1, 1)
    expect(await link.evaluate((el, effects) => {
      const current = el.getAnimations({ subtree: true })
      return effects.every(a => current.includes(a) && a.playState === 'paused')
    }, pass)).toBe(true)
    await pass.evaluate(effects => Promise.all(effects.map(a => {
      a.play()
      return a.finished
    })))
    await expect(svg).not.toHaveAttribute('data-motion', '')
    await link.hover()
    await expect(svg).toHaveAttribute('data-motion', '')
    await page.mouse.move(1, 1)
  }
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(page.getByRole('navigation', { name: 'Main' }).locator('[data-motion]')).toHaveCount(0)
  await page.locator('.welcome [href="#walkthroughs"]').hover()
  await expect(page.locator('.welcome .calls .play-pause g')).toHaveCSS('animation-name', 'none')
  await page.getByRole('navigation', { name: 'Main' }).locator('[href="#home"]').hover()
  await expect(page.getByRole('navigation', { name: 'Main' }).locator('.house')).toHaveCSS('animation-name', 'none')
})

test('the download strokes are opaque and the complete icon dims once', async ({ page }) => {
  await page.goto(url)
  const icon = page.getByRole('navigation', { name: 'Main' }).locator('.download-icon')
  for (const [theme, ink] of [['dark', 'rgb(255, 255, 255)'], ['light', 'rgb(0, 0, 0)']]) {
    if (theme === 'light') await page.locator('.theme-toggle').click()
    await expect(icon).toHaveCSS('opacity', '0.7')
    for (const path of await icon.locator('path').all()) {
      await expect(path).toHaveCSS('stroke', ink)
      await expect(path).toHaveCSS('opacity', '1')
    }
  }
  await page.getByRole('navigation', { name: 'Main' }).locator('[href="#downloads"]').hover()
  await expect(icon).toHaveCSS('opacity', '1')
})

test('ghost buttons and secondary glyphs dim once in either theme', async ({ page }) => {
  await page.goto(url)
  const clear = page.getByRole('button', { name: 'Clear search' })
  for (const [theme, ink] of [['dark', 'rgb(255, 255, 255)'], ['light', 'rgb(0, 0, 0)']]) {
    if (theme === 'light') {
      await page.locator('.brand').click()
      await page.locator('.theme-toggle').click()
      await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
      await page.mouse.move(1, 1)
    }
    for (const selector of ['.kofi', '.github', '.theme-toggle']) {
      const button = page.locator(selector)
      await expect(button).toHaveCSS('opacity', '0.4')
      await expect(button.locator('svg')).toHaveCSS('opacity', '1')
      await expect(button.locator('svg')).toHaveCSS('color', ink)
    }
    await expect(page.locator('.resource .book-icon')).toHaveCSS('opacity', '0.7')
    await expect(page.locator('.resource .leaf')).toHaveCSS('stroke', ink)
    await page.getByRole('navigation', { name: 'Main' }).locator('[href="#walkthroughs"]').click()
    for (const selector of ['.search-icon', '.filter-icon', '.down-icon']) {
      const icon = page.locator(selector)
      await expect(icon).toHaveCSS('opacity', '0.7')
      await expect(icon.locator('path').first()).toHaveCSS('stroke', ink)
    }
    await page.locator('#find').fill('song')
    await expect(page.locator('.search-icon')).toHaveCSS('opacity', '1')
    await expect(clear).toHaveCSS('opacity', '0.4')
    await expect(clear.locator('svg')).toHaveCSS('opacity', '1')
    for (const stroke of await clear.locator('path').all()) await expect(stroke).toHaveCSS('stroke', ink)
    await clear.hover()
    await expect(clear).toHaveCSS('opacity', '1')
    await expect(clear).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
    await page.mouse.down()
    await expect(clear).toHaveCSS('opacity', '0.75')
    await page.mouse.up()
    await expect(page.locator('#find')).toHaveValue('')
  }
})

test('Home squashes at a fixed baseline and standalone triangles pull back, push and settle', async ({ page }) => {
  await page.goto(url)
  const home = page.getByRole('navigation', { name: 'Main' }).locator('[href="#home"]')
  const house = await hoverAndFreeze(home)
  const [idle, tall, wide, rest] = await home.evaluate((el, [animation]) =>
    [0, .27, .51, 1].map(position => {
      animation.currentTime = animation.effect.getTiming().duration * position
      const box = el.querySelector('.house').getBBox()
      return { width: box.width, height: box.height, baseline: box.y + box.height }
    }), house)
  expect(tall.width).toBeLessThan(idle.width)
  expect(tall.height).toBeGreaterThan(idle.height)
  expect(wide.width).toBeGreaterThan(idle.width)
  expect(wide.height).toBeLessThan(idle.height)
  expect(tall.baseline).toBeCloseTo(idle.baseline)
  expect(wide.baseline).toBeCloseTo(idle.baseline)
  expect(rest).toEqual(idle)

  const link = page.locator('.welcome [href="#walkthroughs"]')
  const triangle = await hoverAndFreeze(link)
  await expect(link.locator('.guide-static')).toHaveCount(0)
  const [back, forward, returning, end] = await triangle.evaluate(([animation]) =>
    [.19, .41, .6, 1].map(position => {
      animation.currentTime = animation.effect.getTiming().duration * position
      return new DOMMatrix(getComputedStyle(animation.effect.target).transform).e
    }))
  expect(back).toBeLessThan(0)
  expect(forward).toBeGreaterThan(0)
  expect(returning).toBeGreaterThan(0)
  expect(returning).toBeLessThan(forward)
  expect(end).toBe(0)
})

test('the download shaft draws down from a fixed top and the wings unfold from its tip', async ({ page }) => {
  await page.goto(url)
  const link = page.locator('.welcome .primary')
  const pass = await hoverAndFreeze(link)
  const frames = await link.evaluate((el, effects) => {
    const arrow = el.querySelector('.download-arrow')
    const [shaft, left, right] = arrow.children
    const offset = path => parseFloat(getComputedStyle(path).strokeDashoffset)
    return [.24, .4, .56, .72, .99].map(time => {
      for (const a of effects) a.currentTime = time * a.effect.getTiming().duration
      const tip = 15 + new DOMMatrix(getComputedStyle(arrow).transform).f
      const length = (1 - offset(shaft)) * 12
      return { tip, length, top: tip - length, left: offset(left), right: offset(right) }
    })
  }, pass)
  const [squashed, hidden, stem, opening, idle] = frames
  expect(squashed.tip).toBeGreaterThan(15)
  expect(squashed.length).toBeLessThan(8)
  expect(hidden.top).toBeGreaterThan(21)
  expect(stem.left).toBe(1)
  expect(stem.length).toBeGreaterThan(0)
  expect(stem.length).toBeLessThan(opening.length)
  for (const frame of [stem, opening, idle]) {
    expect(frame.top).toBeCloseTo(3, 2)
    expect(frame.left).toBe(frame.right)
  }
  expect(opening.left).toBeGreaterThan(0)
  expect(opening.left).toBeLessThan(1)
  expect(idle.left).toBe(0)
  expect(idle.tip).toBeCloseTo(15, 1)
})

test('Walkthroughs rolls out below the frame, shows moving static and returns from above', async ({ page }) => {
  await page.goto(url)
  const link = page.getByRole('navigation', { name: 'Main' }).locator('[href="#walkthroughs"]')
  const pass = await hoverAndFreeze(link)
  const [exit, snow, entry, idle] = await link.evaluate((el, effects) => {
    const picture = el.querySelector('.guide-play')
    const noise = el.querySelector('.guide-static')
    return [.3, .46, .56, 1].map(time => {
      for (const a of effects) a.currentTime = time * a.effect.getTiming().duration
      return {
        y: new DOMMatrix(getComputedStyle(picture).transform).f,
        opacity: +getComputedStyle(noise).opacity,
        grain: getComputedStyle(noise).transform,
      }
    })
  }, pass)
  expect(exit.y).toBeGreaterThan(11)
  expect(snow.opacity).toBeGreaterThan(0)
  expect(exit.grain).not.toBe(snow.grain)
  expect(entry.y).toBeLessThan(-11)
  expect(idle.y).toBe(0)
  expect(idle.opacity).toBe(0)
})

test('playback controls morph without a flash and ease to the label width on desktop and mobile', async ({ page }) => {
  await page.goto(url + '#discover')
  const button = page.locator('#play')
  const label = button.locator('.play-label')
  const width = async () => {
    await expect.poll(() => label.evaluate(el =>
      Math.abs(parseFloat(getComputedStyle(el).width) - el.firstElementChild.getBoundingClientRect().width)
    )).toBeLessThan(.1)
    return (await button.boundingBox()).width
  }
  await expect(button).toHaveText('Pause')
  await button.hover()
  for (const path of await button.locator('path').all()) {
    await expect(path).toHaveCSS('animation-name', 'none')
    await expect(path).toHaveCSS('opacity', '1')
  }
  // A wider fallback font at the sidebar breakpoint used to wrap the links
  // onto a second line only while the longer label was visible.
  await page.addStyleTag({ content: '@media (width: 816px) { :root { font-family: Arial, sans-serif } }' })
  const links = page.locator('.controls .links')
  for (const viewport of [1366, 816, 320]) {
    await page.setViewportSize({ width: viewport, height: 830 })
    const short = await width()
    const row = (await links.boundingBox()).y
    await watchMotion(page)
    await button.click()
    await expect(button).toHaveText('Play GIF')
    await transitioned(page, '#play .play-label', 'width')
    expect(await width()).toBeGreaterThan(short + 2)
    expect((await links.boundingBox()).y).toBeCloseTo(row, 0)
    await watchMotion(page)
    await button.click()
    await expect(button).toHaveText('Pause')
    await transitioned(page, '#play .play-label', 'width')
    expect(await width()).toBeCloseTo(short, 0)
  }
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(label).toHaveCSS('transition-duration', '0s')
  await expect(button).toHaveText('Play GIF')
})

test('pause holds the current frame, resume continues it and sidebar weight eases both ways', async ({ page }) => {
  await page.goto(url + '#discover')
  const player = page.locator('video#stage')
  const button = page.locator('#play')
  await expect.poll(() => player.evaluate(video => video.currentTime)).toBeGreaterThan(.15)
  await watchMotion(page)
  await button.click()
  await expect(button).toHaveText('Play GIF')
  await transitioned(page, '#play path', 'd')
  const where = await player.evaluate(video => video.currentTime)
  await player.evaluate(() => new Promise(resolve => setTimeout(resolve, 300)))
  expect(await player.evaluate(video => video.currentTime)).toBe(where)
  await button.click()
  await expect(button).toHaveText('Pause')
  await expect.poll(() => player.evaluate(video => video.currentTime)).toBeGreaterThan(where)
  const previous = page.locator('#cliplist [href="#discover"]')
  const next = page.locator('#cliplist [href="#search-catalog"]')
  const before = await next.boundingBox()
  await next.click()
  await transitioned(page, '#cliplist [href="#discover"]', 'font-weight')
  await transitioned(page, '#cliplist [href="#search-catalog"]', 'font-weight')
  await expect(previous).toHaveCSS('font-weight', '460')
  await expect(next).toHaveCSS('font-weight', '680')
  const duration = await next.evaluate(el => {
    const style = getComputedStyle(el)
    const index = style.transitionProperty.split(', ').indexOf('font-weight')
    return parseFloat(style.transitionDuration.split(', ')[index])
  })
  expect(duration).toBeLessThanOrEqual(.15)
  expect(await next.boundingBox()).toEqual(before)
  await expect(page.locator('h1')).toHaveText('Search and sort songs')
  await expect(page.locator('article')).not.toContainText(/waltz/i)
  await page.goBack()
  await expect(previous).toHaveAttribute('aria-current', 'page')
  await page.goForward()
  await expect(next).toHaveAttribute('aria-current', 'page')
})
