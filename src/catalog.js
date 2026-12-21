import demos from './demos.json'

export { demos }
export const repository = 'https://github.com/Jed556/AutoMidiPlayer'
export const wikiHome = repository + '/wiki'
export const topics = [...new Set(demos.map(demo => demo.category))]

const wiki = {
  'How-to-Use': 'https://github.com/Jed556/AutoMidiPlayer/wiki/How-to-Use',
  'Getting-Started': 'https://github.com/Jed556/AutoMidiPlayer/wiki/Getting-Started',
}
export const howToUse = wiki['How-to-Use']
export const wikiLink = demo => wiki[demo.page] + '#' + demo.anchor
export const gif = demo => './gifs/' + demo.slug + '.gif'
export const still = (demo, step, view) =>
  './steps/' + demo.slug + '-' + (step * 2 + (view === 'after' ? 2 : 1)) + '.png'

const bySlug = new Map(demos.map(demo => [demo.slug, demo]))
export function currentRoute() {
  const route = location.hash.slice(1)
  const demo = bySlug.get(route)
  if (demo || route === 'walkthroughs') return { page: 'walkthroughs', demo }
  return { page: route === 'downloads' ? 'downloads' : 'home' }
}

const normalize = text => text.toLowerCase().replaceAll('×', 'x').replaceAll('’', "'")
const searchIndex = demos.map(demo => normalize([
  demo.slug, demo.title, demo.description, demo.category,
  ...demo.steps.flatMap(step => [step.title, step.text]),
].join(' ')))

export function searchDemos(query) {
  const terms = normalize(query).trim().split(/\s+/)
  return demos.filter((_, i) => terms.every(term => searchIndex[i].includes(term)))
}
