import Showcase from './Showcase'
import Icon from './Icon'
import Media from './Media'
import { wikiHome } from './catalog'

const picks = [
  ['import', 'Add a song', 'Import a MIDI file into your library.'],
  ['discover', 'Discover songs', 'Compare two versions of the same song.'],
  ['transcription', 'Transcribe audio', 'Turn a recording into MIDI tracks.'],
  ['listen', 'Listen Mode', 'Switch between local and game output.'],
  ['layouts', 'Keyboard layouts', 'Match your keys to the game.'],
  ['accent', 'Make it yours', 'Pick a custom color for AMP.'],
]

const resources = [
  ['Getting-Started', 'book', 'Getting started', 'Installation and first launch'],
  ['Support', 'controller', 'Supported games', 'Instruments and keyboard layouts'],
  ['FAQ-General', 'help', 'Common questions', 'Playback and setup help'],
]

export default function Home() {
  return (
    <div className="home content">
      <section className="welcome">
        <div className="intro">
          <h1>Auto MIDI Player</h1>
          <p>Play MIDI and Guitar Pro songs on in-game instruments, or turn a recording into MIDI. Pick tracks, adjust the key and tempo, and listen before you play.</p>
          <div className="calls">
            <a className="cta primary" href="#downloads"><Icon name="download" />Download AMP</a>
            <a className="cta" href="#walkthroughs"><Icon name="play" size={15} />Walkthroughs</a>
          </div>
          <span className="platforms">Windows, macOS and Linux</span>
        </div>
        <Showcase />
      </section>

      <section className="picks" aria-labelledby="picks-heading">
        <div className="section-head">
          <h2 id="picks-heading">Featured walkthroughs</h2>
          <a href="#walkthroughs">View all <Icon name="right" size={16} /></a>
        </div>
        <div className="picks-grid">
          {picks.map(([slug, title, summary]) => (
            <a key={slug} className="pick" href={'#' + slug}>
              <picture>
                <source media="(prefers-reduced-motion: reduce)" srcSet={'./featured/' + slug + '.png'} />
                <Media width={76} height={76} src={'./featured/' + slug + '.gif'} loading="lazy" alt="" />
              </picture>
              <span><strong>{title}</strong><span className="summary">{summary}</span></span>
              <span className="play-mark"><Icon name="play" size={15} /></span>
            </a>
          ))}
        </div>
      </section>
      <section className="resource-list" aria-labelledby="resources-heading">
        <div className="section-head">
          <h2 id="resources-heading">Help and support</h2>
          <a href={wikiHome}>Wiki <Icon name="open" size={16} /></a>
        </div>
        <div className="resources">
          {resources.map(([page, icon, title, summary]) => (
            <a className="resource" key={page} href={wikiHome + '/' + page}>
              <Icon name={icon} size={24} />
              <span><strong>{title}</strong><span className="summary">{summary}</span></span>
              <Icon name="open" size={16} />
            </a>
          ))}
        </div>
      </section>
    </div>
  )
}
