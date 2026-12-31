import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'

const demos = JSON.parse(readFileSync('src/demos.json', 'utf8'))
const read = name => readFileSync('docs/' + name)

test('the published catalog contains only visible, unique demos', () => {
  const slugs = new Set(demos.map(d => d.slug))
  assert.equal(slugs.size, demos.length)
  assert(slugs.has('discover'))
  for (const hidden of ['alerts', 'debug', 'icons']) assert(!slugs.has(hidden))
  for (const { slug, category, title, description, page, anchor, steps } of demos) {
    assert.match(slug, /^[a-z0-9-]+$/)
    assert.match(anchor, /^[a-z0-9-]+$/)
    assert(['Getting-Started', 'How-to-Use'].includes(page))
    assert(category && title && description && steps.length > 0)
  }
  assert.doesNotMatch(JSON.stringify(demos), /practi[cs](e|ing)\b/i)
  assert.deepEqual(readdirSync('docs/gifs').sort(), demos.map(d => d.slug + '.gif').sort())
})

test('only steps with a visible action offer comparison frames', () => {
  const comparisons = slug => demos.find(d => d.slug === slug).steps.map(s => s.compare !== false)
  assert.deepEqual(comparisons('health'), [true, false, false, true])
  assert.deepEqual(comparisons('track-details'), [true, false, false, true, true])
  assert.deepEqual(comparisons('listen'), [false, true, true])
  assert.deepEqual(comparisons('theme'), [true, true, true, true])
  assert.deepEqual(comparisons('transcription'), [true, true, true, true, true, false, false, false])
  assert.deepEqual(comparisons('transcription-review'), [true, true, true, true, true, true, true])
})

test('README showcases use a consistent wide format and loop independently of the guided demos', () => {
  const files = readdirSync('docs/readme').filter(file => file.endsWith('.gif'))
  assert(files.includes('transcription.gif'))
  for (const file of files) {
    const gif = read('readme/' + file)
    assert.equal(gif.toString('ascii', 0, 6), 'GIF89a', file)
    assert.deepEqual([gif.readUInt16LE(6), gif.readUInt16LE(8)], [864, 456], file)
    assert(gif.includes('NETSCAPE2.0'), file)
    assert.equal(gif.at(-1), 0x3b, file)
  }
})

test('each Before and After is in chronological order and matches its GIF dimensions', () => {
  const images = []
  for (const demo of demos) {
    const { slug, width, height, frames } = demo
    assert(Number.isInteger(frames) && frames > demo.steps.at(-1).after)
    assert.equal(demo.steps[0].start, 0, slug)
    const gif = read('gifs/' + slug + '.gif')
    assert.equal(gif.toString('ascii', 0, 6), 'GIF89a', slug)
    assert.equal(gif.at(-1), 0x3b, slug)
    assert.deepEqual([gif.readUInt16LE(6), gif.readUInt16LE(8)], [width, height], slug)
    let frame = -1
    let index = 0
    for (const { title, text, start, before, after } of demo.steps) {
      assert(title && text)
      assert([start, before, after].every(Number.isInteger))
      assert(frame < start && start < before && before < after, slug + ': ' + title)
      frame = after
      for (let i = 0; i < 2; i++) {
        const name = slug + '-' + (++index) + '.png'
        const png = read('steps/' + name)
        assert.equal(png.toString('ascii', 1, 4), 'PNG', name)
        assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [width, height], name)
        images.push(name)
      }
    }
  }
  assert.deepEqual(readdirSync('docs/steps').sort(), images.sort())
})

test('each walkthrough has a fast-start video and captions describe controls, not sample values', () => {
  assert.deepEqual(readdirSync('docs/clips').sort(), demos.map(d => d.slug + '.mp4').sort())
  for (const demo of demos) {
    const video = read('clips/' + demo.slug + '.mp4')
    assert.equal(video.toString('ascii', 4, 8), 'ftyp')
    assert(video.indexOf('moov') > 0 && video.indexOf('moov') < video.indexOf('mdat'), demo.slug)
    const copy = [demo.title, demo.description, ...demo.steps.flatMap(s => [s.title, s.text])].join(' ')
    assert.doesNotMatch(copy, /waltz|piano level|warmups|moonlight etude|starlight meadow|haru aoki|clara vance|#[0-9a-f]{6}/i)
  }
})

test('featured walkthroughs have matching square GIFs and reduced-motion stills', () => {
  const featured = ['import', 'discover', 'transcription', 'listen', 'layouts', 'accent']
  const files = featured.flatMap(slug => [slug + '.gif', slug + '.png'])
  assert.deepEqual(readdirSync('docs/featured').sort(), files.sort())
  for (const slug of featured) {
    const gif = read('featured/' + slug + '.gif')
    const png = read('featured/' + slug + '.png')
    assert.deepEqual([gif.readUInt16LE(6), gif.readUInt16LE(8)], [152, 152])
    assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [152, 152])
    assert(gif.includes('NETSCAPE2.0'), slug)
  }
})

test('the site works in a subdirectory without the original capture workspace', () => {
  const html = read('index.html').toString()
  assert.match(html, /src="\.\/site\.js\?v=[a-f0-9]+"/)
  assert.match(html, /href="\.\/site\.css\?v=[a-f0-9]+"/)
  for (const file of ['site.js', 'site.css', 'index.html', 'logo.svg']) {
    assert.doesNotMatch(read(file).toString(), /file:\/\/|[A-Z]:[\\/]+Users|Local preview|50 fps|__REVISION__/i)
  }
})

test('each bundled release has all desktop packages and checksums on GitHub', () => {
  const versions = JSON.parse(readFileSync('src/releases.json', 'utf8'))
  for (const channel of ['stable', 'beta']) {
    const { version, notes, files } = versions[channel]
    const root = 'https://github.com/Jed556/AutoMidiPlayer/releases/'
    assert.equal(notes, root + 'tag/' + version)
    assert.equal(new Set(files).size, 7)
    assert(files.every(url => url.startsWith(root + 'download/' + version + '/')))
    assert(files.some(url => url.endsWith('/checksums.txt')))
    for (const extension of ['.exe', '.zip', '.AppImage', '.deb', '_macos-x64.dmg', '_macos-arm64.dmg']) {
      assert(files.some(url => url.endsWith(extension)), channel + ' ' + extension)
    }
  }
})
