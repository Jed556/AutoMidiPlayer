import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync } from 'node:fs'

// Each featured square follows the part of the recording that demonstrates
// the feature. Skip the caption strip and the camera's wide opening shot.
// Values are x, y, side, first frame, end frame (exclusive) and optional final hold in centiseconds.
const featured = {
  import: [12, 122, 258, 96, 209],
  discover: [332, 0, 492, 114, 392],
  transcription: [64, 58, 330, 562, 621, 90],
  listen: [698, 8, 116, 36, 265],
  layouts: [42, 0, 336, 31, 330],
  accent: [244, 14, 372, 90, 270],
}

function thumbnail(slug, [x, y, side, start, end, finalDelay = -1]) {
  const out = 'docs/featured/' + slug
  const filter = [
    'trim=start_frame=' + start + ':end_frame=' + end,
    'setpts=PTS-STARTPTS', 'crop=' + [side, side, x, y].join(':'),
    'scale=152:152:flags=lanczos', 'split[a][b]',
  ].join(',') + ';[a]palettegen=reserve_transparent=0[p];[b][p]paletteuse=dither=none'
  execFileSync('ffmpeg', [
    '-v', 'error', '-xerror', '-y', '-i', 'docs/gifs/' + slug + '.gif',
    '-filter_complex', filter, '-gifflags', '-transdiff', '-loop', '0', '-final_delay', String(finalDelay), out + '.gif'
  ], { stdio: 'inherit', windowsHide: true })
  execFileSync('ffmpeg', [
    '-v', 'error', '-xerror', '-y', '-i', out + '.gif', '-frames:v', '1', out + '.png'
  ], { stdio: 'inherit', windowsHide: true })
}

const demos = JSON.parse(readFileSync('src/demos.json', 'utf8'))
const names = process.argv.slice(2)
const chosen = names.length ? names.map(name => {
  const demo = demos.find(d => d.slug === name)
  if (!demo) throw new Error('Unknown demo ' + name)
  return demo
}) : demos

mkdirSync('docs/steps', { recursive: true })
mkdirSync('docs/clips', { recursive: true })
mkdirSync('docs/featured', { recursive: true })
for (const { slug, steps } of chosen) {
  const indices = steps.flatMap(step => [step.before, step.after])
  const select = indices.map(frame => 'eq(n\\,' + frame + ')').join('+')
  execFileSync('ffmpeg', [
    '-v', 'error', '-xerror', '-y', '-i', 'docs/gifs/' + slug + '.gif',
    '-vf', 'select=' + select, '-fps_mode', 'passthrough',
    '-start_number', '1', 'docs/steps/' + slug + '-%d.png'
  ], { stdio: 'inherit', windowsHide: true })
  // Keep the GIF for embeds. The player needs a timeline to pause on the
  // exact frame and resume, so encode a muted, fast-start copy at source FPS.
  execFileSync('ffmpeg', [
    // Match the dark edge of AMP instead of GIF's default transparent white.
    '-v', 'error', '-xerror', '-y', '-trans_color', '0x121212', '-i', 'docs/gifs/' + slug + '.gif',
    '-an', '-c:v', 'libx264', '-threads', '4', '-preset', 'fast', '-crf', '14',
    '-vf', 'scale=out_color_matrix=bt709:flags=accurate_rnd+full_chroma_int,format=yuv420p',
    '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709',
    '-fps_mode', 'passthrough', '-movflags', '+faststart', 'docs/clips/' + slug + '.mp4'
  ], { stdio: 'inherit', windowsHide: true })
  if (featured[slug]) thumbnail(slug, featured[slug])
  console.log(slug, indices.length, 'frames and clip')
}
