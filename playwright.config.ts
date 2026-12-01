import { defineConfig, devices } from '@playwright/test';

const IS_CI = !!process.env.CI;
const USE_CDP = process.env.TAURI_CDP === 'true';

export default defineConfig({
  testDir: './tests/e2e',
  fullyParallel: true,
  forbidOnly: IS_CI,
  retries: IS_CI ? 2 : 0,
  workers: IS_CI ? 1 : undefined,
  reporter: 'html',
  use: {
    baseURL: 'http://localhost:1420',
    trace: 'on-first-retry',
    // CDP mode for Windows WebView2
    ...(USE_CDP ? { connectOptions: { wsEndpoint: 'ws://localhost:9222' } } : {}),
  },
  projects: [
    {
      name: 'chromium',
      use: { ...devices['Desktop Chrome'] },
    },
    {
      name: 'tauri-cdp',
      use: { 
        ...devices['Desktop Chrome'],
        connectOptions: { wsEndpoint: 'ws://localhost:9222' },
      },
    },
  ],
  webServer: USE_CDP ? undefined : {
    command: 'npx tauri dev',
    url: 'http://localhost:1420',
    reuseExistingServer: !IS_CI,
    timeout: 180000,
    cwd: './src-tauri',
  },
});