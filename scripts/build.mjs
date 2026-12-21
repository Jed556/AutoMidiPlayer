import { createHash } from 'node:crypto'
import { readFile, writeFile } from 'node:fs/promises'
import { build, context } from 'esbuild'

const serve = process.argv.includes('--serve')
const options = {
  entryPoints: ['src/main.jsx'],
  outfile: 'docs/site.js',
  bundle: true,
  minify: true,
  format: 'iife',
  target: 'es2022',
  jsx: 'automatic',
  loader: { '.svg': 'dataurl' },
  legalComments: 'eof',
  define: { 'process.env.NODE_ENV': '"production"' },
}

// Keep the media in place. The same relative URLs work at a project subpath
// and in a downloaded copy of the site.
await build(options)
const revision = createHash('sha256')
for (const file of ['site.js', 'site.css']) revision.update(await readFile('docs/' + file))
const template = await readFile('src/index.html', 'utf8')
await writeFile('docs/index.html', template.replaceAll('__REVISION__', revision.digest('hex').slice(0, 12)))
await writeFile('docs/.nojekyll', '')

const licenses = await Promise.all(['react', 'react-dom', 'scheduler'].map(async name =>
  name + '\n\n' + (await readFile('node_modules/' + name + '/LICENSE', 'utf8')).trim()
))
licenses.push('Primer Octicons, mark-github-16\n\n' + (await readFile('src/octicons-license.txt', 'utf8')).trim())
await writeFile('docs/licenses.txt', licenses.join('\n\n') + '\n')

if (serve) {
  const server = await context({ ...options, write: false })
  const { port } = await server.serve({ servedir: 'docs', host: '127.0.0.1', port: 4173 })
  console.log('Demos running at http://127.0.0.1:' + port + '/')
}
