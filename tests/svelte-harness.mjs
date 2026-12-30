import { readFileSync } from 'node:fs';
import { compile } from 'svelte/compiler';
import * as server from 'svelte/internal/server';

// Compile the actual component and provide just the dependencies needed for this render.
export function loadControl(filename, imports = {}) {
  const source = readFileSync(new URL(`../src/renderer/lib/components/${filename}`, import.meta.url), 'utf8');
  const { js } = compile(source, { filename, generate: 'server' });
  const code = js.code.replace(/^import [^;]+;$/gm, '').replace('export default function', 'return function');
  return new Function('$', ...Object.keys(imports), code)(server, ...Object.values(imports));
}
