import test from 'node:test';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { build } from 'vite';

const entry = fileURLToPath(new URL('../src/renderer/lib/views/SettingsView.svelte', import.meta.url));

test('the Debug navigation entry and controls are only included in development', async () => {
  for (const dev of [false, true]) {
    const result = await build({
      configFile: false,
      logLevel: 'error',
      plugins: [svelte({ configFile: false })],
      define: { 'import.meta.env.DEV': String(dev) },
      build: {
        write: false,
        lib: { entry, formats: ['es'] },
        // Compile only Settings so translations and other views cannot match the checks.
        rolldownOptions: { external: (_id, importer) => Boolean(importer) },
      },
    });
    const { code } = [result].flat()[0].output.find(chunk => chunk.isEntry);
    assert.match(code, /labelKey:\s*['"]settings\.alerts['"]/);
    assert.equal(/labelKey:\s*['"]settings\.debug['"]/.test(code), dev);
    assert.equal(code.includes('settings.debugModeToggleTooltip'), dev);
  }
});
