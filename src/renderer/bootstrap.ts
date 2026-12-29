import { mount, tick } from 'svelte';
import './app.css';
import App from './App.svelte';
import { logger } from './lib/infrastructure/logger';

export async function mountApplication() {
  logger.info('Auto MIDI Player frontend initialized', 'main');

  const app = mount(App, {
    target: document.getElementById('app')!,
  });

  // The controls and progress listener take over the existing HTML splash.
  await tick();
  return app;
}
