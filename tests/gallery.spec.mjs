import { test, expect } from '@playwright/test'
import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

const catalog = JSON.parse(readFileSync('src/demos.json', 'utf8'))
const url = process.env.DEMOS_URL || pathToFileURL('docs/index.html').href
const accent = 'rgb(29, 185, 84)'

async function open(page, slug) {
  await page.goto(url + '#' + slug)
  await expect(page.locator('h1')).toHaveText(catalog.find(d => d.slug === slug).title)
  await expect(page.locator('#stage')).toHaveAttribute('aria-busy', 'false')
}

test('direct links and Before / After use the selected step', async ({ page }) => {
  await open(page, 'speed')
  await expect(page.locator('#cliplist a')).toHaveCount(catalog.length)
  await expect(page.locator('time, select, figure')).toHaveCount(0)
  await expect(page.locator('body')).not.toContainText(/practice|local preview|\d+ fps|\d+ MB/i)
  await expect(page.locator('#play')).toHaveCSS('background-color', accent)
  await expect(page.getByText('Open GIF', { exact: true })).toHaveCount(0)
  await expect(page.getByText('View in wiki', { exact: true })).toHaveCSS('color', accent)
  await expect(page.locator('#stage')).toHaveAttribute('src', './clips/speed.mp4')
  await page.getByRole('button', { name: 'Before', exact: true }).click()
  await page.getByRole('button', { name: /Slow down/ }).click()
  await expect(page.locator('#stage')).toHaveAttribute('src', './steps/speed-3.png')
  await expect(page.locator('#still')).toHaveCSS('background-color', accent)
  await page.getByRole('button', { name: 'After' }).click()
  await expect(page.locator('#stage')).toHaveAttribute('src', './steps/speed-4.png')
  await expect(page.locator('#after')).toHaveCSS('transition-duration', /0\.2s/)
  await page.locator('h1').hover()
  await expect(page.locator('#after')).toHaveCSS('background-color', accent)
  await page.locator('#stage').evaluate(img => img.decode())
  await expect(page.locator('#stepcopy')).toContainText('slows playback')
  await page.getByRole('button', { name: 'Play GIF' }).click()
  await expect(page.locator('#stage')).toHaveAttribute('src', './clips/speed.mp4')
  await page.keyboard.press('ArrowRight')
  await expect(page).toHaveURL(/#offset$/)
  await page.goBack()
  await expect(page.locator('h1')).toHaveText('Adjust playback speed')
})

test('walkthroughs center the player and leave room around the title and below the last step', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' })
  for (const [width, height, slug] of [
    [1600, 1080, 'health'], [1600, 1080, 'next-track'], [1280, 720, 'health'],
    [900, 680, 'tune-key'], [390, 844, 'health'], [375, 812, 'first-run'],
  ]) {
    await page.setViewportSize({ width, height })
    await open(page, slug)
    const space = await page.locator('article').evaluate(article => {
      const box = selector => article.querySelector(selector).getBoundingClientRect()
      const reader = article.parentElement
      reader.scrollTop = reader.scrollHeight
      const media = box('#stage')
      const title = box('#name')
      const copy = box('#copy')
      const left = article.getBoundingClientRect().left
      const end = Math.max(box('#steps').bottom, box('.step-notes').bottom)
      return {
        aboveTitle: title.top - box('.navigation').bottom,
        belowTitle: copy.top - title.bottom,
        horizontal: media.left - left - (article.clientWidth - media.width) / 2,
        above: media.top - copy.bottom,
        below: box('.controls').top - media.bottom,
        bottom: reader.getBoundingClientRect().bottom - end,
      }
    })
    expect(space.aboveTitle).toBeGreaterThanOrEqual(height >= 1000 ? 24 : 16)
    expect(space.belowTitle).toBeGreaterThanOrEqual(12)
    expect(Math.abs(space.horizontal)).toBeLessThan(.5)
    expect(space.above).toBeCloseTo(space.below, 1)
    expect(space.below).toBeGreaterThan(15)
    expect(space.bottom).toBeGreaterThan(height >= 1000 ? 52 : 29)
    expect(space.bottom).toBeLessThan(height * .1)
  }
})

test('the playback row stays put when titles and step lists wrap', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' })
  for (const [width, height] of [[1366, 768], [900, 680], [390, 844]]) {
    await page.setViewportSize({ width, height })
    await open(page, 'next-track')
    const row = page.locator('.controls')
    const anchor = await row.boundingBox()
    for (const slug of ['finish-setup', 'health', 'tune-speed']) {
      await open(page, slug)
      const actual = await row.boundingBox()
      expect(actual.y, slug + ' at ' + width).toBeCloseTo(anchor.y, 1)
      expect(actual.x).toBeCloseTo(anchor.x, 1)
    }
  }
})

test('selecting a step seeks the playing clip, including backwards and repeated jumps', async ({ page }) => {
  await open(page, 'health')
  const video = page.locator('video#stage')
  const steps = page.locator('#steps button')
  const demo = catalog.find(d => d.slug === 'health')
  const play = page.locator('#play')
  await expect(play).toHaveText('Pause')
  await video.evaluate(el => { el.playbackRate = .75 })
  for (const i of [2, 1, 1, 3, 0]) {
    const cue = demo.steps[i].start / 50
    await steps.nth(i).click()
    await expect(steps.nth(i)).toHaveAttribute('aria-pressed', 'true')
    await expect(page.locator('#stepcopy')).toHaveText(demo.steps[i].text)
    await expect.poll(() => video.evaluate(el => el.seeking)).toBe(false)
    const current = await video.evaluate(el => el.currentTime)
    expect(current).toBeGreaterThanOrEqual(cue - .001)
    expect(current).toBeLessThan(cue + 1)
    await expect.poll(() => video.evaluate(el => el.currentTime)).toBeGreaterThan(current + .05)
    await expect(play).toHaveText('Pause')
    await expect(video).toHaveJSProperty('playbackRate', .75)
  }
  await play.click()
  await steps.nth(2).press('Enter')
  const point = demo.steps[2].start / 50
  await expect(video).toHaveJSProperty('paused', true)
  await expect(video).toHaveJSProperty('currentTime', point)
  await expect(steps.nth(2)).toHaveAttribute('aria-pressed', 'true')
  await play.click()
  await expect.poll(() => video.evaluate(el => el.currentTime)).toBeGreaterThan(point)
  await steps.nth(3).click()
  await page.locator('#after').click()
  await expect(page.locator('#stage')).toHaveAttribute('src', './steps/health-8.png')
})

test('the inspector follows the clip, holds when paused and keeps the inspected step for stills', async ({ page }) => {
  await open(page, 'discover')
  await expect(page.getByRole('link', { name: 'All demos', exact: true })).toHaveCount(0)
  const video = page.locator('video#stage')
  const demo = catalog.find(d => d.slug === 'discover')
  const current = page.locator('#steps [aria-pressed="true"]')
  async function check(i) {
    await expect(current).toHaveCount(1)
    await expect(current).toContainText(demo.steps[i].title)
    await expect(page.locator('#stepcopy')).toHaveText(demo.steps[i].text)
  }
  await video.evaluate(el => { el.pause(); el.currentTime = 0 })
  await check(0)
  await expect(current).toHaveCSS('color', accent)
  const initial = await video.boundingBox()
  for (const [i, step] of demo.steps.entries()) {
    if (i) {
      await video.evaluate((el, start) => { el.currentTime = (start - 1) / 50 }, step.start)
      await expect.poll(() => video.evaluate(el => el.seeking)).toBe(false)
      await check(i - 1)
      await video.evaluate((el, start) => { el.currentTime = start / 50 }, step.start)
      await check(i)
    }
    expect(await video.boundingBox()).toEqual(initial)
  }
  await video.evaluate(el => { el.currentTime = el.duration - .25 })
  await page.locator('#play').click()
  await check(0)
  await check(1)
  await page.locator('#play').click()
  await expect(video).toHaveJSProperty('paused', true)
  await check(1)
  await expect(page.getByRole('button', { name: 'After', exact: true })).toHaveCount(0)
  await page.locator('#steps button').nth(2).click()
  await check(2)
  await page.locator('#after').click()
  await expect(page.locator('#stage')).toHaveAttribute('src', './steps/discover-6.png')
  await page.locator('#steps button').nth(3).click()
  await check(3)
  await expect(page.locator('#stage')).toHaveAttribute('src', './steps/discover-8.png')
  await expect(page.getByRole('button', { name: 'Before', exact: true })).toHaveCount(0)
  await page.locator('#steps button').nth(4).click()
  await page.locator('#still').click()
  await expect(page.locator('#stage')).toHaveAttribute('src', './steps/discover-9.png')
  await page.locator('#play').click()
  await check(0)
})

test('the GIF fallback advances its own captions and starts again on replay', async ({ page }) => {
  await page.route('**/clips/speed.mp4', route => route.abort())
  await page.goto(url + '#speed')
  await expect(page.locator('img#stage')).toHaveAttribute('src', './gifs/speed.gif')
  await expect(page.locator('img#stage')).toHaveAttribute('aria-busy', 'false')
  const active = page.locator('#steps [aria-pressed="true"]')
  await expect(active).toContainText('Slow down')
  await page.getByRole('button', { name: 'Replay' }).click()
  await expect(page.locator('#steps button').first()).toHaveAttribute('aria-pressed', 'true')
})

test('a step jump plays from the selected frame even when only the GIF loads', async ({ page }) => {
  await page.route('https://site.test/AutoMidiPlayer/**', route => {
    const file = new URL(route.request().url()).pathname.slice('/AutoMidiPlayer/'.length) || 'index.html'
    if (file.endsWith('.mp4')) return route.abort()
    return route.fulfill({ path: 'docs/' + file })
  })
  await page.goto('https://site.test/AutoMidiPlayer/#health')
  await expect(page.locator('img#stage')).toHaveAttribute('aria-busy', 'false')
  const steps = page.locator('#steps button')
  await steps.nth(2).click()
  const player = page.locator('canvas#stage')
  await expect(player).toHaveAttribute('aria-busy', 'false')
  await expect(steps.nth(2)).toHaveAttribute('aria-pressed', 'true')
  await expect(page.locator('.comparison')).toBeHidden()
  await expect(steps.nth(3)).toHaveAttribute('aria-pressed', 'true')
  await expect(page.locator('.comparison')).toBeVisible()
  await steps.nth(1).click()
  await expect(player).toHaveAttribute('aria-busy', 'false')
  await expect(steps.nth(1)).toHaveAttribute('aria-pressed', 'true')
  await page.getByRole('button', { name: 'Replay' }).click()
  await expect(page.locator('img#stage')).toHaveAttribute('src', './gifs/health.gif')
  await expect(steps.first()).toHaveAttribute('aria-pressed', 'true')
})

test('the sidebar scrollbar follows scrolling, dragging, keyboard input and filtering', async ({ page }) => {
  await open(page, 'discover')
  const list = page.locator('#cliplist')
  const rail = page.getByRole('scrollbar', { name: 'Scroll walkthroughs' })
  const thumb = rail.locator('div')
  await expect(rail).toHaveAttribute('aria-controls', 'cliplist')
  await expect(rail).toHaveCSS('width', '8px')
  await expect(list).toHaveCSS('scrollbar-width', 'none')
  await expect(list).toHaveCSS('mask-image', /linear-gradient/)
  await expect(rail).toHaveCSS('mask-image', 'none')
  const max = await list.evaluate(el => el.scrollHeight - el.clientHeight)
  await expect(rail).toHaveAttribute('aria-valuemax', String(max))
  const box = await rail.boundingBox()
  await rail.click({ position: { x: 4, y: box.height / 2 } })
  const scroll = () => list.evaluate(el => el.scrollTop)
  expect(Math.abs(await scroll() - max / 2)).toBeLessThan(10)
  const grab = await thumb.boundingBox()
  await page.mouse.move(grab.x + 4, grab.y + grab.height / 2)
  await page.mouse.down()
  await page.mouse.move(grab.x - 30, box.y + box.height, { steps: 5 })
  await page.mouse.up()
  await expect(rail).toHaveAttribute('aria-valuenow', String(max))
  await rail.press('ArrowUp')
  expect(await scroll()).toBe(max - 40)
  await rail.press('Home')
  await expect(rail).toHaveAttribute('aria-valuenow', '0')
  await rail.hover()
  await page.mouse.wheel(0, 150)
  await expect.poll(scroll).toBeGreaterThan(0)
  await page.locator('#find').fill('eyedropper')
  await expect(rail).toBeHidden()
  await page.locator('#find').clear()
  await expect(rail).toBeVisible()
})

test('the page scrollbar follows overflowing routes independently of the walkthrough list', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 640 })
  await page.goto(url + '#home')
  const reader = page.locator('#page-content')
  const rail = page.getByRole('scrollbar', { name: 'Scroll page' })
  const thumb = rail.locator('div')
  const scroll = () => reader.evaluate(el => el.scrollTop)
  await expect(reader).toHaveCSS('scrollbar-width', 'none')
  await expect(rail).toHaveAttribute('aria-controls', 'page-content')
  await expect(rail).toHaveCSS('width', '8px')
  await expect(rail).toHaveCSS('mask-image', 'none')
  const box = await rail.boundingBox()
  const grab = await thumb.boundingBox()
  expect(grab.y).toBeCloseTo(box.y, 0)
  expect(grab.height).toBeLessThan(box.height)
  await page.mouse.move(grab.x + 4, grab.y + grab.height / 2)
  await page.mouse.down()
  await page.mouse.move(grab.x - 28, box.y + box.height, { steps: 5 })
  await page.mouse.up()
  await expect.poll(async () => {
    const last = await thumb.boundingBox()
    return Math.abs(box.y + box.height - last.y - last.height)
  }).toBeLessThan(1)
  await expect.poll(() => reader.evaluate(el => el.scrollHeight - el.clientHeight - el.scrollTop)).toBe(0)

  for (const slug of ['downloads', 'walkthroughs']) {
    await page.goto(url + '#' + slug)
    await expect(page.getByRole('navigation', { name: 'Main' }).locator('[aria-current]')).toHaveAttribute('href', '#' + slug)
    await expect(rail).toBeVisible()
    await expect.poll(scroll).toBe(0)
    await rail.hover()
    await page.mouse.wheel(0, 125)
    await expect.poll(scroll).toBeGreaterThan(0)
  }
  const list = page.locator('#cliplist')
  const sidebar = page.getByRole('scrollbar', { name: 'Scroll walkthroughs' })
  const pageTop = await scroll()
  await sidebar.press('End')
  expect(await scroll()).toBe(pageTop)
  const listTop = await list.evaluate(el => el.scrollTop)
  expect(listTop).toBeGreaterThan(0)
  await rail.press('Home')
  await expect.poll(scroll).toBe(0)
  expect(await list.evaluate(el => el.scrollTop)).toBe(listTop)

  await page.setViewportSize({ width: 1440, height: 1000 })
  await open(page, 'health')
  await expect(page.locator('main [role="scrollbar"]')).toBeHidden()
  await expect(sidebar).toBeVisible()
  await page.setViewportSize({ width: 375, height: 510 })
  // The desktop tabs can still be active while the reader starts resizing.
  const navigation = page.getByRole('navigation', { name: 'Main' })
  await expect(navigation).toHaveAttribute('data-edge', 'bottom')
  await expect(navigation).toHaveCSS('transform', 'none')
  await expect(rail).toBeVisible()
  await rail.press('End')
  await expect.poll(() => reader.evaluate(el => el.scrollHeight - el.clientHeight - el.scrollTop)).toBe(0)
})

test('the custom picker supports keyboard, filtering, clearing and pointer selection', async ({ page }) => {
  await open(page, 'discover')
  const picker = page.getByRole('combobox')
  await picker.focus()
  await page.keyboard.press('ArrowDown')
  await expect(page.getByRole('option')).toHaveCount(1 + new Set(catalog.map(d => d.category)).size)
  await page.keyboard.press('End')
  await expect(page.getByRole('option').last()).toBeInViewport()
  await page.keyboard.press('Home')
  await page.keyboard.type('disc')
  await page.keyboard.press('Enter')
  await expect(picker).toHaveText('Discover')
  await expect(page.locator('#cliplist a')).toHaveCount(4)
  await page.keyboard.press('/')
  await page.keyboard.type('arranger')
  await expect(page.locator('#find')).toHaveValue('arranger')
  await expect(page.locator('#cliplist a')).toHaveCount(1)
  await page.keyboard.press('Escape')
  await picker.click()
  await page.getByRole('option', { name: 'First launch' }).click()
  await expect(page.locator('#cliplist a')).toHaveCount(2)
  await page.locator('#find').fill('no such demo exists')
  await expect(page.getByRole('button', { name: 'Next demo' })).toBeDisabled()
  await page.getByText('Clear filters').click()
  await expect(page.locator('#cliplist a')).toHaveCount(catalog.length)
  await picker.click()
  await page.locator('h1').click()
  await expect(picker).toHaveAttribute('aria-expanded', 'false')
})

test('the title bar changes theme without losing the view and remembers the choice', async ({ page }) => {
  await open(page, 'discover')
  const root = page.locator('html')
  const glyph = page.locator('.theme-toggle svg')
  const disk = glyph.locator('g').first()
  await expect(glyph).toHaveCSS('width', '14px')
  await expect(page.locator('.theme-toggle')).toHaveCSS('opacity', '0.4')
  await expect(disk).toHaveAttribute('transform', 'rotate(-18.00 12 12)')
  await expect(root).toHaveCSS('background-color', 'rgb(0, 0, 0)')
  await expect(page.locator('main')).toHaveCSS('background-color', 'rgb(18, 18, 18)')
  await expect(page.locator('#groups')).toHaveCSS('background-color', 'rgb(31, 31, 31)')
  await page.getByRole('button', { name: /Switch source/ }).click()
  await page.locator('#after').click()
  await page.getByRole('button', { name: 'Switch to light mode' }).click()
  await expect(root).toHaveAttribute('data-theme', 'light')
  await expect(disk).toHaveAttribute('transform', 'rotate(-198.00 12 12)')
  await expect(glyph.locator('line')).toHaveCount(8)
  await expect(page.locator('#stage')).toHaveAttribute('src', './steps/discover-6.png')
  await expect(root).toHaveCSS('background-color', 'rgb(255, 255, 255)')
  await expect(page.locator('main')).toHaveCSS('background-color', 'rgb(237, 237, 237)')
  await page.reload()
  await expect(root).toHaveAttribute('data-theme', 'light')
  await page.getByRole('button', { name: 'Switch to dark mode' }).click()
  await expect(root).toHaveAttribute('data-theme', 'dark')
  await expect(disk).toHaveAttribute('transform', 'rotate(-18.00 12 12)')
})

test('mobile navigation dismisses the topic menu before the drawer', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 640 })
  await open(page, 'theme')
  await page.getByRole('button', { name: 'Browse demos' }).click()
  const picker = page.getByRole('combobox')
  await picker.click()
  await page.keyboard.press('End')
  await expect(page.getByRole('option').last()).toBeInViewport()
  await page.keyboard.press('Escape')
  await expect(picker).toHaveAttribute('aria-expanded', 'false')
  await page.keyboard.press('Escape')
  await expect(page.locator('#sidebar')).toBeHidden()
  await page.keyboard.press('/')
  await page.getByRole('searchbox').fill('eyedropper')
  await page.keyboard.press('Enter')
  await expect(page).toHaveURL(/#eyedropper$/)
  await expect(page.locator('#sidebar')).toBeHidden()
  await expect(page.locator('#stage')).toBeInViewport()
  expect(await page.locator('.reader').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true)
})

test('reduced motion opens on a still and playback remains available', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await open(page, 'theme')
  await expect(page.locator('#stage')).toHaveAttribute('src', './steps/theme-1.png')
  await expect(page.locator('#groups')).toHaveCSS('transition-duration', '0s')
  await page.locator('#play').click()
  await expect(page.locator('#stage')).toHaveAttribute('src', './clips/theme.mp4')
})

test('the active entry uses accent text and scroll fades follow the remaining content', async ({ page }) => {
  await open(page, 'discover')
  const active = page.locator('#cliplist [aria-current]')
  await expect(active).toHaveCSS('color', accent)
  await expect(active.locator('svg')).toHaveCount(0)

  async function checkMask(selector, height) {
    const viewport = page.locator(selector)
    await expect(viewport).toHaveAttribute('data-overflow', '')
    const mask = () => viewport.evaluate(element => {
      const css = getComputedStyle(element)
      return [css.getPropertyValue('--top-alpha'), css.getPropertyValue('--bottom-alpha')].map(Number)
    })
    await viewport.evaluate(element => { element.scrollTop = 0 })
    await expect.poll(mask).toEqual([1, 0])
    const gradient = await viewport.evaluate(element => getComputedStyle(element).maskImage)
    expect(gradient).toContain('linear-gradient')
    expect(gradient).toContain(height + 'px')
    await viewport.evaluate(element => { element.scrollTop = 6 })
    await expect.poll(async () => (await mask())[0]).toBeLessThan(1)
    expect((await mask())[0]).toBeGreaterThan(0)
    await viewport.evaluate(element => { element.scrollTop = element.scrollHeight })
    await expect.poll(mask).toEqual([0, 1])
  }

  await checkMask('#cliplist', 36)
  await page.getByRole('combobox').click()
  await checkMask('#topicMenu', 20)
  await page.keyboard.press('Escape')
  await page.locator('#find').fill('arranger')
  await expect(page.locator('#cliplist')).toHaveCSS('mask-image', 'none')
  await page.setViewportSize({ width: 375, height: 510 })
  await open(page, 'first-run')
  // The player grows and the bottom bar slides in at the same time. Both
  // change the reader's scroll range until their layout animations finish.
  await page.locator('.workspace, #stage').evaluateAll(async elements => {
    await Promise.all(elements.flatMap(el => el.getAnimations().map(animation => animation.finished)))
  })
  await checkMask('.reader', 36)
  await page.setViewportSize({ width: 1440, height: 1000 })
  await expect(page.locator('.reader')).toHaveCSS('mask-image', 'none')
})

test('home previews, download channels and walkthrough descriptions are reachable', async ({ page }) => {
  await page.goto(url)
  await expect(page.locator('h1')).toHaveText('Auto MIDI Player')
  await expect(page.locator('.brand img')).toHaveAttribute('src', /logo\.svg/)
  await expect(page.locator('.actions .github')).toHaveAttribute('href', 'https://github.com/Jed556/AutoMidiPlayer')
  await expect(page.locator('.actions .kofi')).toHaveAttribute('href', 'https://ko-fi.com/Jed556')
  await expect(page.locator('.pick img')).toHaveCount(6)
  for (const card of await page.locator('.pick').all()) {
    const slug = (await card.getAttribute('href')).slice(1)
    await expect(card.locator('img')).toHaveAttribute('src', './featured/' + slug + '.gif')
  }
  for (const name of ['Transcribe', 'Library', 'Instrument', 'Guitar', 'Studio']) {
    await page.getByRole('button', { name, exact: true }).click()
    await expect(page.locator('.screenshot')).toHaveAttribute('src', './previews/' + name.toLowerCase() + '.png')
    await page.locator('.screenshot').evaluate(img => img.decode())
  }
  await page.getByRole('link', { name: 'Download AMP' }).click()
  await expect(page.locator('h1')).toHaveText('Download Auto MIDI Player')
  const stable = await page.locator('.version').innerText()
  for (const channel of ['Beta', 'Stable']) {
    await page.getByRole('button', { name: channel, exact: true }).click()
    const version = await page.locator('.version').innerText()
    expect(version === stable).toBe(channel === 'Stable')
    const checksums = page.getByRole('link', { name: 'Download checksums' })
    await expect(page.locator('.release-links a')).toHaveText(['Checksums', 'All releases'])
    await expect(checksums).toHaveAttribute('download', 'checksums.txt')
    await expect(checksums).toHaveAttribute('href',
      'https://github.com/Jed556/AutoMidiPlayer/releases/download/' + version + '/checksums.txt')
    await expect(checksums.locator('.download-icon')).toBeVisible()
    const urls = await page.locator('.package').evaluateAll(links => links.map(l => l.href))
    expect(urls.length).toBeGreaterThan(0)
    for (const href of urls) {
      expect(href.startsWith('https://github.com/Jed556/AutoMidiPlayer/releases/download/' + version + '/')).toBe(true)
      expect(href).toMatch(/\.(exe|zip|deb|AppImage|dmg)$/)
    }
  }
  await page.getByRole('navigation', { name: 'Main' }).locator('a[href="#walkthroughs"]').click()
  await expect(page.locator('.demo-index a')).toHaveCount(catalog.length)
  await expect(page.locator('.overview img')).toHaveCount(0)
  await expect(page.locator('.chapter-heading p')).toHaveCount(new Set(catalog.map(d => d.category)).size)
  await expect(page.locator('.chapter-heading p:empty')).toHaveCount(0)
  await page.locator('#find').fill('arranger')
  await expect(page.locator('.demo-index a')).toHaveCount(1)
  await page.locator('.demo-index a').click()
  await expect(page.locator('h1')).toHaveText('Compare versions of a song')
  await expect(page.locator('#copy')).toContainText('credits')
  await expect(page.locator('.links a[href$=".gif"]')).toHaveCount(0)
  await page.locator('.brand').click()
  await expect(page.locator('h1')).toHaveText('Auto MIDI Player')
})

test('the featured Transcribe card opens the recording walkthrough', async ({ page }) => {
  await page.goto(url)
  const card = page.getByRole('link', { name: /Transcribe audio/ })
  await expect(card).toHaveAttribute('href', '#transcription')
  await expect(page.locator('.pick[href="#studio"]')).toHaveCount(0)
  await card.scrollIntoViewIfNeeded()
  await expect.poll(() => card.locator('img').evaluate(img => img.currentSrc)).toContain('/featured/transcription.gif')
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect.poll(() => card.locator('img').evaluate(img => img.currentSrc)).toContain('/featured/transcription.png')
  await card.click()
  await expect(page.locator('h1')).toHaveText('Transcribe a recording to MIDI')
  await expect(page.locator('#cliplist a[href="#studio"]')).toHaveCount(1)
})

test('a delayed walkthrough has a stable shimmer, then stays live through a theme switch', async ({ page }) => {
  let release
  const wait = new Promise(resolve => { release = resolve })
  await page.route('**/clips/discover.mp4', async route => {
    await wait
    await route.continue()
  })
  await page.goto(url + '#discover', { waitUntil: 'domcontentloaded' })
  const stage = page.locator('#stage')
  await expect(stage).toHaveAttribute('aria-busy', 'true')
  await expect(stage).toHaveCSS('animation-name', 'shimmer')
  const box = await stage.boundingBox()
  expect(box.height).toBeGreaterThan(80)
  release()
  await expect(stage).toHaveAttribute('aria-busy', 'false')
  await expect(stage).toHaveCSS('animation-name', 'none')
  expect(await stage.boundingBox()).toEqual(box)
  const original = await stage.elementHandle()
  const time = await stage.evaluate(player => player.currentTime)
  await page.locator('.theme-toggle').click()
  await expect.poll(() => stage.evaluate(player => player.currentTime)).toBeGreaterThan(time)
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
  expect(await original.evaluate(img => img.isConnected && img === document.querySelector('#stage'))).toBe(true)
  await expect(stage).toHaveCSS('view-transition-name', 'player')
})

test('downloads use the published package manifest and recover if the API is unavailable', async ({ page }) => {
  const api = '**/repos/Jed556/AutoMidiPlayer/releases*'
  const origin = 'https://github.com/Jed556/AutoMidiPlayer/releases'
  const file = origin + '/download/v9.0.0/AutoMidiPlayer_v9.0.0_windows-x64-setup.exe'
  // Exercise the HTTP-only update path and GitHub Pages subdirectory locally.
  await page.route('https://site.test/AutoMidiPlayer/**', route => {
    const path = new URL(route.request().url()).pathname.split('/').pop() || 'index.html'
    return route.fulfill({ path: 'docs/' + path })
  })
  await page.route(api, route => route.fulfill({
    headers: { 'access-control-allow-origin': '*' },
    json: [{
      tag_name: 'v9.0.0', draft: false, prerelease: false, html_url: origin + '/tag/v9.0.0',
      assets: [
        { browser_download_url: file },
        { browser_download_url: 'https://other.test/unrelated_linux-x64.deb' },
      ],
    }],
  }))
  await page.goto('https://site.test/AutoMidiPlayer/#downloads')
  await expect(page.locator('.version')).toHaveText('v9.0.0')
  await expect(page.locator('.package')).toHaveCount(1)
  await expect(page.locator('.package')).toHaveAttribute('href', file)
  await expect(page.getByRole('link', { name: 'Download checksums' })).toHaveCount(0)
  await page.unroute(api)
  await page.route(api, route => route.fulfill({ status: 403, headers: { 'access-control-allow-origin': '*' } }))
  await page.reload()
  await expect(page.locator('.package')).toHaveCount(6)
  await expect(page.locator('.version')).not.toHaveText('v9.0.0')
})

test('main pages fit narrow screens and tablet widths', async ({ page }) => {
  for (const [width, height] of [[280, 600], [320, 600], [390, 844], [667, 375], [815, 740], [816, 640], [1280, 720]]) {
    await page.setViewportSize({ width, height })
    for (const slug of ['home', 'walkthroughs', 'downloads']) {
      await page.goto(url + '#' + slug)
      await expect(page.getByRole('navigation', { name: 'Main' }).locator('[aria-current]')).toHaveAttribute('href', '#' + slug)
      const sizes = await page.evaluate(() => {
        const view = document.querySelector('.reader')
        return [document.documentElement.scrollWidth - innerWidth, view.scrollWidth - view.clientWidth]
      })
      expect(sizes, slug + ' at ' + width).toEqual([0, 0])
      if (slug === 'home') {
        await expect.poll(() => page.locator('.showcase').evaluate(el => {
          const preview = el.querySelector('.preview-window').getBoundingClientRect()
          const tabs = el.querySelector('.preview-choices').getBoundingClientRect()
          const left = tabs.left - preview.left
          const right = preview.right - tabs.right
          return left >= -0.5 && right >= -0.5 && Math.abs(left - right) < 1
        }), { message: 'Preview tabs fit and stay centered at ' + width }).toBe(true)
      }
      if (slug === 'home' && width <= 1140) {
        const links = page.locator('.resource')
        await expect(links).toHaveCount(3)
        for (const link of await links.all()) {
          await link.hover()
          await expect(link).toHaveCSS('padding', '13px')
        }
      }
      if (slug === 'walkthroughs') {
        const card = page.locator('.demo-index a').first()
        await card.hover()
        if (width <= 815) {
          await expect(page.locator('.demo-index .play-mark:visible')).toHaveCount(0)
        } else {
          await expect(card.locator('.play-mark')).toBeVisible()
          await expect(card.locator('.play-mark')).toHaveCSS('opacity', '1')
        }
        const name = await page.locator('.wordmark').boundingBox()
        const actions = await page.locator('.actions').boundingBox()
        expect(name.x + name.width).toBeLessThan(actions.x)
      }
    }
  }
})
