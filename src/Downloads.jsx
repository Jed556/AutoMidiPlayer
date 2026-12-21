import SelectionIndicator from './SelectionIndicator'
import { useEffect, useState } from 'react'
import { repository, wikiHome } from './catalog'
import bundled from './releases.json'
import Icon from './Icon'

const platforms = [
  ['windows', 'Windows', [
    ['Installer', 'x64 · EXE', '_windows-x64-setup.exe'],
    ['Portable', 'x64 · ZIP', '_windows-x64-portable.zip'],
  ]],
  ['apple', 'macOS', [
    ['Apple silicon', 'ARM64 · DMG', '_macos-arm64.dmg'],
    ['Intel', 'x64 · DMG', '_macos-x64.dmg'],
  ]],
  ['linux', 'Linux', [
    ['AppImage', 'x64', '_linux-x64.AppImage'],
    ['Debian package', 'x64 · DEB', '_linux-x64.deb'],
  ]],
]

const releasesUrl = repository + '/releases'
const api = 'https://api.github.com/repos/Jed556/AutoMidiPlayer/releases'
const session = { ...bundled }
let refreshed = false

function validRelease(release) {
  if (!release || release.draft || !/^v[\d.]+(?:-[\w.-]+)?$/.test(release.tag_name)) return
  const version = release.tag_name
  const notes = releasesUrl + '/tag/' + version
  if (release.html_url !== notes || !Array.isArray(release.assets)) return
  const files = release.assets.map(asset => asset.browser_download_url)
    .filter(link => link?.startsWith(releasesUrl + '/download/' + version + '/'))
  if (files.length) return { version, notes, files }
}

async function refreshReleases(signal) {
  const response = await fetch(api + '?per_page=30', { signal, credentials: 'omit' })
  if (!response.ok) return
  const rows = await response.json()
  if (!Array.isArray(rows)) return
  for (const channel of ['stable', 'beta']) {
    const release = validRelease(rows.find(row => !row.draft && row.prerelease === (channel === 'beta')))
    if (release) session[channel] = release
  }
  refreshed = true
}

export default function Downloads() {
  const [channel, setChannel] = useState('stable')
  const [releases, setReleases] = useState({ ...session })
  const release = releases[channel]
  const checksums = release.files.find(url => url.endsWith('/checksums.txt'))

  // A checked-in copy of the published URLs keeps links visible if GitHub's
  // anonymous API quota has been reached or this page was opened locally.
  useEffect(() => {
    if (refreshed || location.protocol === 'file:') return
    const request = new AbortController()
    refreshReleases(request.signal).then(() => {
      if (!request.signal.aborted) setReleases({ ...session })
    }).catch(() => {})
    return () => request.abort()
  }, [])

  return (
    <div className="downloads content">
      <h1>Download Auto MIDI Player</h1>
      <p className="lede">Choose a release and the package for your computer.</p>
      <div className="release-line">
        <div className="channels" role="group" aria-label="Release channel">
          <SelectionIndicator value={channel} />
          {['stable', 'beta'].map(id => (
            <button key={id} aria-pressed={channel === id} onClick={() => setChannel(id)}>
              {id === 'stable' ? 'Stable' : 'Beta'}
            </button>
          ))}
        </div>
        <span className="version" role="status">{release.version}</span>
        <a href={release.notes}>Release notes <Icon name="open" size={15} /></a>
      </div>
      <div className="beta-reveal" aria-hidden={channel !== 'beta'}>
        <p className="beta-note">
          <span>Beta releases include newer changes that are still being tested.</span>
        </p>
      </div>
      <section className="packages" aria-label="Desktop packages">
        {platforms.map(([icon, name, choices]) => {
          const available = choices.map(([title, format, suffix]) => ({
            title, format, url: release.files.find(url => url.endsWith(suffix)),
          })).filter(item => item.url)
          return (
            <section className="platform" key={icon}>
              <h2><Icon name={icon} size={26} />{name}</h2>
              {available.map(({ title, format, url }) => (
                <a key={title} href={url} className="package" aria-label={'Download ' + name + ' ' + title + ' ' + format}>
                  <span><strong>{title}</strong><span className="summary">{format}</span></span>
                  <Icon name="download" size={20} />
                </a>
              ))}
              {!available.length && <a href={release.notes}>Check release files <Icon name="open" /></a>}
            </section>
          )
        })}
      </section>
      <div className="release-links">
        {checksums && (
          <a className="cta" href={checksums} download="checksums.txt" aria-label="Download checksums">
            <Icon name="download" size={17} />Checksums
          </a>
        )}
        <a href={releasesUrl}>All releases <Icon name="open" size={16} /></a>
      </div>
      <section className="install-help">
        <h2>First launch</h2>
        <p>Open AMP and choose your music folder. Use Listen Mode to hear a song on your computer before sending notes to a game.</p>
        <div className="calls">
          <a className="cta primary" href="#first-run"><Icon name="play" size={15} />Watch setup</a>
          <a href={wikiHome + '/Getting-Started'}>Installation guide <Icon name="open" size={16} /></a>
        </div>
      </section>
    </div>
  )
}
