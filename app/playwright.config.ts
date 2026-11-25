// Playwright (12.8). `npm run test:app` runs the local tests (mocked chain); with
// E2E_TESTNET=1 it also runs the full cycle on testnet (real toncenter, the canonical pool,
// transactions sent by Acton from relayer-testnet-v2).
import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
    testDir: './e2e',
    timeout: 20 * 60_000,
    expect: { timeout: 30_000 },
    fullyParallel: false,
    workers: 1,
    reporter: [['list']],
    use: {
        baseURL: 'http://127.0.0.1:4173',
        acceptDownloads: true,
        trace: 'off',
        screenshot: 'off',
        video: 'off',
        // The mocked chain is testnet's: every test starts on testnet unless it clears this
        // (network.spec.ts checks the mainnet default and the switch).
        storageState: {
            cookies: [],
            origins: [
                { origin: 'http://127.0.0.1:4173', localStorage: [{ name: 'uroprotocol-network', value: 'testnet' }] },
            ],
        },
    },
    webServer: {
        command: 'node scripts/serve.mjs 4173',
        url: 'http://127.0.0.1:4173',
        reuseExistingServer: !process.env.CI,
    },
    projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
});
