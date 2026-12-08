import { defineConfig, devices } from '@playwright/test';

const isCI = Boolean(process.env.CI);
const BUILDER_URL = 'http://localhost:15175';

// E2E tests against a real plugin dev server (e2e/start-servers.mjs) with Plugin Builder in front.
// The tests share the served plugin, so they run one at a time.
export default defineConfig({
  testDir: './e2e',
  fullyParallel: false,
  workers: 1,
  forbidOnly: isCI,
  retries: isCI ? 1 : 0,
  reporter: isCI ? [['github'], ['html', { open: 'never' }]] : 'list',
  use: {
    baseURL: `${BUILDER_URL}/`,
    locale: 'en-US',
    trace: 'on-first-retry',
  },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
  webServer: {
    command: 'node e2e/start-servers.mjs',
    // The page is only useful once the dev server answers through the proxy
    url: `${BUILDER_URL}/__dev/api/plugin`,
    // The first run compiles the server
    timeout: 15 * 60 * 1000,
    reuseExistingServer: !isCI,
    stdout: 'pipe',
  },
});
