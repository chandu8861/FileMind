import { defineConfig, devices } from '@playwright/test';

const IS_CI = !!process.env.CI;
const USE_CDP = process.env.TAURI_CDP === 'true';

export default defineConfig({
  testDir: './tests/e2e',
  fullyParallel: true,
  forbidOnly: IS_CI,
  retries: IS_CI ? 2 : 0,
  workers: IS_CI ? 1 : undefined,
  // Cold Vite first-load transform can take ~25s; give each test headroom.
  timeout: 30000,
  reporter: 'html',
  use: {
    baseURL: 'http://127.0.0.1:1420',
    trace: 'on-first-retry',
    // CDP mode for Windows WebView2 (real Tauri app, gate 6).
    ...(USE_CDP ? { connectOptions: { wsEndpoint: 'ws://localhost:9222' } } : {}),
  },
  projects: [
    {
      name: 'chromium',
      use: { ...devices['Desktop Chrome'] },
    },
  ],
  // Mocked E2E runs against a static production build served by `vite preview`
  // (no HMR, no on-demand module transform → fast, deterministic loads). The
  // shared fixture (tests/e2e/fixtures.ts) mocks window.__TAURI_INTERNALS__.invoke.
  webServer: USE_CDP ? undefined : {
    command: 'npx vite build --outDir dist-e2e --emptyOutDir && npx vite preview --outDir dist-e2e --port 1420 --host 127.0.0.1',
    url: 'http://127.0.0.1:1420',
    reuseExistingServer: !IS_CI,
    timeout: 120000,
  },
});