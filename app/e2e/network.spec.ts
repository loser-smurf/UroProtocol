// Networks (spec §1b): mainnet by default with its own pools, toncenter and warning; testnet one
// switch away in the Mode tab. Nothing of one network is used on the other. The chain is mocked.
import { expect, test, type Route } from '@playwright/test';
import { readFile } from 'node:fs/promises';
import { cspViolations, expectClean, noteSecret, record, watchCsp } from './guard';

/** An empty pool of 1 TON at today's prices (same getters on both networks). */
const GETTERS: Record<string, string> = {
    getDenomination: '0x3b9aca00',
    getDepositValue: '0x49259b4c',
    getNextIndex: '0x0',
    getRoot: '0x20d28a5b7104db7da640ad27394f71cb2731e524d3a316e45cdddd5d50beae74',
    getWithdrawMinValue: '0x2925db0',
};
/** The canonical 1 TON pools (`tonpool-deployment <network> manifest`). */
const MAINNET_POOL_1 = 'EQD-Ayhzq99f-hdGWeydWU0FHBzgnyge2fuW0uJhWZRrdYpr';
const TESTNET_POOL_1 = 'kQCUgC-USYNgOZ_FDvkU4V-r0gbqNvh81kSr_4Hma50fCEY2';

async function mockToncenter(route: Route) {
    const url = new URL(route.request().url());
    const cors = { 'access-control-allow-origin': '*' };
    if (url.pathname.endsWith('/getTransactions'))
        return route.fulfill({ json: { ok: true, result: [] }, headers: cors });
    if (url.pathname.endsWith('/runGetMethod')) {
        if (route.request().method() === 'OPTIONS') {
            return route.fulfill({
                status: 204,
                headers: {
                    ...cors,
                    'access-control-allow-methods': 'POST',
                    'access-control-allow-headers': 'Content-Type',
                },
            });
        }
        const { method } = route.request().postDataJSON() as { method: string };
        const value = GETTERS[method];
        return route.fulfill({
            json: { ok: true, result: { exit_code: value ? 0 : 11, stack: value ? [['num', value]] : [] } },
            headers: cors,
        });
    }
    return route.fulfill({ status: 404, json: { ok: false, error: 'mock', code: 404 } });
}

// A first visit: nothing stored, so the page starts on mainnet.
test.use({ storageState: { cookies: [], origins: [] } });

test('mainnet by default with its own pool, toncenter and warning; the Mode tab switches to testnet and back', async ({
    page,
}) => {
    for (const host of ['toncenter.com', 'testnet.toncenter.com']) {
        await page.context().route(`https://${host}/**`, mockToncenter);
    }
    for (const b of ['bridge.tonapi.io', 'tonconnectbridge.mytonwallet.org', 'connect.tonhubapi.com']) {
        await page.context().route(`https://${b}/**`, (r) => r.abort());
    }
    await watchCsp(page);
    await page.addInitScript(() => localStorage.setItem('uroprotocol-dev', '1'));
    const seen = record(page.context());
    await page.goto('/');

    await expect(page.getByTestId('net-chip')).toHaveText('Mainnet');
    await expect(page.getByTestId('mainnet-banner')).toContainText('real TON');
    await expect(page.getByTestId('insecure')).toHaveCount(0);
    // A mainnet note for the mainnet pool, and a link to the mainnet pool's address.
    const [download] = await Promise.all([page.waitForEvent('download'), page.getByTestId('download-note').click()]);
    expect(download.suggestedFilename()).toBe('uroprotocol-mainnet-1TON.note');
    const note = (await readFile(await download.path(), 'utf8')).trim();
    expect(note).toMatch(
        /^tonpool-v1-mainnet-0:fe032873abdf5ffa174659ec9d594d051c1ce09f281ed9fb96d2e26159946b75-1000000000-/,
    );
    await page.getByTestId('show-link').click();
    await expect(page.getByTestId('ton-link')).toContainText(`ton://transfer/${MAINNET_POOL_1}?amount=1227201356&bin=`);
    // Only mainnet's toncenter was asked; nothing leaked.
    expect(seen.some((r) => r.host === 'toncenter.com')).toBe(true);
    expect(seen.filter((r) => r.host === 'testnet.toncenter.com')).toEqual([]);
    expect(expectClean(seen, [noteSecret(note)])).toEqual([]);

    // Switch to testnet: the page reloads on it.
    await page.getByTestId('tab-dev').click();
    await expect(page.getByTestId('net-mainnet')).toHaveAttribute('aria-pressed', 'true');
    await page.getByTestId('net-testnet').click();
    await expect(page.getByTestId('net-chip')).toHaveText('Testnet');
    await expect(page.getByTestId('mainnet-banner')).toHaveCount(0);
    await expect(page.getByTestId('insecure')).toBeVisible();
    const before = seen.length;
    await page.getByTestId('tab-deposit').click();
    await page.getByTestId('download-note').click();
    await page.getByTestId('show-link').click();
    await expect(page.getByTestId('ton-link')).toContainText(`ton://transfer/${TESTNET_POOL_1}?amount=1227201356&bin=`);
    expect(seen.slice(before).filter((r) => r.host === 'toncenter.com')).toEqual([]);

    // Remembered across a reload, and back to mainnet.
    await page.reload();
    await expect(page.getByTestId('net-chip')).toHaveText('Testnet');
    await page.getByTestId('tab-dev').click();
    await page.getByTestId('net-mainnet').click();
    await expect(page.getByTestId('net-chip')).toHaveText('Mainnet');
    expect(await cspViolations(page)).toEqual([]);
});

test('without browser storage the network follows the URL fragment, never a query sent to the server', async ({
    page,
}) => {
    await page.context().route('https://testnet.toncenter.com/**', mockToncenter);
    await page.context().route('https://toncenter.com/**', mockToncenter);
    await page.addInitScript(() => {
        Object.defineProperty(window, 'localStorage', {
            get() {
                throw new Error('no storage');
            },
            configurable: true,
        });
    });
    const seen = record(page.context());
    await page.goto('/#network=testnet');
    await expect(page.getByTestId('net-chip')).toHaveText('Testnet');
    // The fragment never reaches the server.
    expect(seen.filter((r) => r.url.includes('network='))).toEqual([]);
});
