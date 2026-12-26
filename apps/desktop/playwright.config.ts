import { defineConfig } from '@playwright/test';

const isCI = Boolean((globalThis as { process?: { env?: Record<string, string> } }).process?.env?.CI);

export default defineConfig({
  testDir: './tests/e2e',
  timeout: 30_000,
  use: {
    baseURL: 'http://127.0.0.1:4173',
    headless: true,
  },
  webServer: {
    command: 'npx vite preview --host 127.0.0.1 --outDir dist-mock --port 4173 --strictPort',
    url: 'http://127.0.0.1:4173',
    reuseExistingServer: !isCI,
  },
});
