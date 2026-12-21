import { defineConfig } from '@playwright/test'

export default defineConfig({
  testDir: 'tests',
  testMatch: '**/*.spec.mjs',
  use: {
    browserName: 'chromium',
    channel: process.env.BROWSER_CHANNEL,
    viewport: { width: 1366, height: 768 },
    colorScheme: 'dark',
    reducedMotion: 'no-preference',
    actionTimeout: 5000,
  },
  reporter: 'list',
})
