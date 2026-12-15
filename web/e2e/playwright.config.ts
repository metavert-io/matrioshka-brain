// Playwright checks for the web app. Playwright isn't a dependency of the
// app: install it anywhere and link it into node_modules (ES modules ignore
// NODE_PATH), then run from web/ after `npm run build`:
//   npm i --prefix /tmp/pw @playwright/test
//   for p in @playwright playwright playwright-core; do ln -sfn /tmp/pw/node_modules/$p node_modules/$p; done
//   /tmp/pw/node_modules/.bin/playwright test -c e2e
// The built app is served by `vite preview`; the API is mocked per test
// (fixtures in src/*Fixtures.ts; e2e/mockApi.ts serves every view's endpoints
// with data, empty, unreachable or loading for views.spec.ts, landing.spec.ts
// and attribution.spec.ts), except the Lab's live check, which reads a brain
// on 127.0.0.1:4361 when one with the Lab endpoints is running.
// E2E_PORT picks the preview port (default 4371); E2E_SHOTS=<dir> keeps a
// full-page screenshot of each view and state from views.spec.ts.
import { defineConfig, devices } from '@playwright/test'

const port = Number(process.env.E2E_PORT ?? 4371)

export default defineConfig({
  testDir: '.',
  outputDir: '../node_modules/.e2e-results',
  reporter: 'list',
  use: { baseURL: `http://127.0.0.1:${port}`, screenshot: 'only-on-failure' },
  projects: [
    { name: 'desktop', use: { ...devices['Desktop Chrome'], viewport: { width: 1360, height: 900 } } },
    { name: 'phone', use: { ...devices['Desktop Chrome'], viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, deviceScaleFactor: 3 } },
  ],
  webServer: {
    command: `npx vite preview --port ${port} --strictPort`,
    cwd: '..',
    url: `http://127.0.0.1:${port}`,
    reuseExistingServer: true,
  },
})
