import { readFileSync } from 'node:fs';
import { compile, parse } from 'svelte/compiler';
import * as server from 'svelte/internal/server';

// Match a static class in either a plain attribute or a Svelte class array.
export function elementByClass(source, name) {
  function find(node) {
    if (!node || typeof node !== 'object') return;
    if (node.type === 'RegularElement') {
      const value = node.attributes.find(a => a.type === 'Attribute' && a.name === 'class')?.value;
      const parts = Array.isArray(value) ? value : value?.expression?.elements ?? [];
      if (parts.some(part => {
        const text = part?.type === 'Text' ? part.data : part?.value;
        return typeof text === 'string' && text.split(/\s+/).includes(name);
      })) {
        return source.slice(node.start, node.end);
      }
    }
    for (const child of Object.values(node)) {
      const match = find(child);
      if (match) return match;
    }
  }
  const match = find(parse(source, { modern: true }).fragment);
  if (!match) throw new Error(`No element with class "${name}"`);
  return match;
}

// Compile the actual component and provide just the dependencies needed for this render.
export function loadControl(filename, imports = {}) {
  const source = readFileSync(new URL(`../src/renderer/lib/components/${filename}`, import.meta.url), 'utf8');
  const { js } = compile(source, { filename, generate: 'server' });
  const code = js.code.replace(/^import [^;]+;$/gm, '')
    .replace(/^export const /gm, 'const ') // Module exports such as animated icon metadata.
    .replace('export default function', 'return function');
  return new Function('$', ...Object.keys(imports), code)(server, ...Object.values(imports));
}

// Render the same Settings row, including its slot contents, on both screens.
export function sourceControls(imports) {
  const SourceTag = loadControl('Common/Sources/SourceTag.svelte', imports);
  const SourceIcon = imports.SourceIcon ?? loadControl('Common/Sources/SourceIcon.svelte', imports);
  return {
    SourceLink: loadControl('Common/Sources/SourceLink.svelte', { onDestroy() {}, Button() {}, OverflowText() {}, ...imports }),
    OrderedSources: loadControl('Common/Sources/OrderedSources.svelte', { onDestroy() {} }),
    SourceRow: loadControl('Common/Sources/SourceRow.svelte', { ...imports, SourceTag, SourceIcon }),
    SourceTag,
    SourceIcon,
  };
}
