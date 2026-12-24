// The Community page against a REAL brain on devnet, run by hand (not part of
// the mocked suite: its file ends in .devnet.ts, which the default config's
// testMatch leaves out). No webServer: the brain serves the built app.
//   E2E_BRAIN=http://localhost:4362   the brain (localhost, not 127.0.0.1: its
//                                     session cookie is Secure, which Chrome
//                                     accepts on http://localhost only)
//   E2E_HOLDER_KEY=<keypair.json>     a devnet holder's keypair (Solana CLI
//                                     format); the mock wallet signs with it
//   E2E_SHOTS=<dir>                   where the screenshots go
//   <pw>/node_modules/.bin/playwright test -c e2e/devnet.config.ts --grep "<stage>"
import { defineConfig, devices } from '@playwright/test'

export default defineConfig({
  testDir: '.',
  testMatch: 'community.devnet.ts',
  outputDir: '../node_modules/.e2e-devnet-results',
  reporter: 'list',
  workers: 1,
  timeout: 120_000,
  expect: { timeout: 20_000 },
  use: { baseURL: process.env.E2E_BRAIN ?? 'http://localhost:4362', screenshot: 'only-on-failure' },
  projects: [
    { name: 'desktop', use: { ...devices['Desktop Chrome'], viewport: { width: 1360, height: 900 } } },
    { name: 'phone', use: { ...devices['Desktop Chrome'], viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, deviceScaleFactor: 3 } },
  ],
})
