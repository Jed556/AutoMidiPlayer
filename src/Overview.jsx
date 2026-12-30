import { topics } from './catalog'
import Icon from './Icon'

const descriptions = {
  'First launch': 'Choose a language, connect your music folder and set up playback.',
  'Discover': 'Find a song online and compare arrangements before downloading one.',
  'Library and playlists': 'Import files, group songs into playlists and edit their artwork.',
  'Queue and bottom controls': 'Manage the playback order, output, volume, speed and pitch.',
  'Tracks and Studio': 'Choose which parts play and follow the notes in the piano roll.',
  'Transcription': 'Turn a recording into MIDI, compare versions and save the tracks you like.',
  'Piano Sheet': 'Read and copy a song as keys for your current layout.',
  'Instrument and MIDI input': 'Match your instrument to the game or connect a MIDI keyboard.',
  'Guitar': 'Explore chords, strings, strum direction and tone.',
  'Settings · Player and audio': 'Control how AMP handles notes and generates local audio.',
  'Settings · Hotkeys and new songs': 'Assign shortcuts and choose defaults for imported songs.',
  'Settings · MIDI Sources': 'Add a catalog, set its priority and check its connection.',
  'Settings · Style and appearance': 'Switch themes, sample a color or adjust animations.',
  'Settings · System and files': 'Manage updates, music folders, app storage and the system tray.',
  'Reporting and About': 'Review reporting preferences and the app’s license.',
}

export default function Overview({ visible, topic, onReset }) {
  return (
    <div className="overview">
      <h1 id="name">{topic || 'Walkthroughs'}</h1>
      <p className="lede">{descriptions[topic] || 'Select a step to jump to it during playback. When an action changes the screen, use Before and After to compare.'}</p>
      {visible.length === 0 && <button className="cta" onClick={onReset}>Clear filters</button>}
      {topics.map(category => {
        const results = visible.filter(demo => demo.category === category)
        if (!results.length) return null
        return (
          <section key={category} className="chapter">
            {!topic && (
              <div className="chapter-heading">
                <h2>{category}</h2>
                <p>{descriptions[category]}</p>
              </div>
            )}
            <div className="demo-index">
              {results.map(item => (
                <a key={item.slug} href={'#' + item.slug}>
                  <span>
                    <strong>{item.title}</strong>
                    <span className="summary">{item.description}</span>
                  </span>
                  <span className="play-mark"><Icon name="play" size={15} /></span>
                </a>
              ))}
            </div>
          </section>
        )
      })}
    </div>
  )
}
