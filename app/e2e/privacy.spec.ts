// Local tests (no testnet): the chain is mocked, so they run anywhere. Every screen is used;
// every request is recorded and must go to an allowed host and carry no secret (12.8, FE1-FE6,
// FE10, FE13).
import { expect, test, type Page, type Route } from '@playwright/test';
import { readFile } from 'node:fs/promises';
import { cspViolations, expectClean, noteSecret, record, storageDump, watchCsp } from './guard';

/** An empty canonical pool: 1 TON, fee 0.3 TON, no deposits (the real testnet getters). */
const GETTERS: Record<string, string> = {
    getDenomination: '0x3b9aca00',
    getDepositFee: '0x11e1a300',
    getNextIndex: '0x0',
    getRoot: '0x20d28a5b7104db7da640ad27394f71cb2731e524d3a316e45cdddd5d50beae74',
    getWithdrawMinValue: '0x2925db0',
};

async function mockToncenter(route: Route) {
    const url = new URL(route.request().url());
    if (url.pathname.endsWith('/getTransactions')) {
        return route.fulfill({ json: { ok: true, result: [] }, headers: { 'access-control-allow-origin': '*' } });
    }
    if (url.pathname.endsWith('/runGetMethod')) {
        if (route.request().method() === 'OPTIONS') {
            return route.fulfill({
                status: 204,
                headers: {
                    'access-control-allow-origin': '*',
                    'access-control-allow-methods': 'POST',
                    'access-control-allow-headers': 'Content-Type',
                },
            });
        }
        const { method } = route.request().postDataJSON() as { method: string };
        const value = GETTERS[method];
        return route.fulfill({
            json: { ok: true, result: { exit_code: value ? 0 : 11, stack: value ? [['num', value]] : [] } },
            headers: { 'access-control-allow-origin': '*' },
        });
    }
    return route.fulfill({ status: 404, json: { ok: false, error: 'mock', code: 404 } });
}

async function setup(page: Page) {
    await page.context().route('https://testnet.toncenter.com/**', mockToncenter);
    // Bridges are allowed hosts, but this test never really connects: abort.
    for (const b of ['bridge.tonapi.io', 'tonconnectbridge.mytonwallet.org', 'connect.tonhubapi.com']) {
        await page.context().route(`https://${b}/**`, (r) => r.abort());
    }
    await watchCsp(page);
}

test('the CSP is strict and enforced', async ({ page }) => {
    await setup(page);
    const resp = await page.goto('/');
    const header = resp!.headers()['content-security-policy']!;
    expect(header).toContain("frame-ancestors 'none'");
    expect(header).toContain("script-src 'self' 'wasm-unsafe-eval'");
    expect(header).not.toContain('unsafe-inline');
    expect(resp!.headers()['x-content-type-options']).toBe('nosniff');
    const meta = await page.locator('meta[http-equiv="Content-Security-Policy"]').getAttribute('content');
    expect(meta).toContain("default-src 'none'");
    // A foreign fetch and an inline script are blocked.
    const fetched = await page.evaluate(() =>
        fetch('https://example.com/x').then(
            () => 'loaded',
            () => 'blocked',
        ),
    );
    expect(fetched).toBe('blocked');
    await page.evaluate(() => {
        const s = document.createElement('script');
        s.textContent = 'window.__inline = 1';
        document.body.appendChild(s);
    });
    expect(await page.evaluate(() => (window as unknown as { __inline?: number }).__inline)).toBeUndefined();
    const v = await cspViolations(page);
    expect(v.some((x) => x.startsWith('connect-src'))).toBe(true);
    expect(v.some((x) => x.startsWith('script-src'))).toBe(true);
});

test('deposit, check and withdraw screens talk only to allowed hosts and never leak the note', async ({ page }) => {
    await setup(page);
    const seen = record(page.context());
    await page.goto('/');

    // 12.3: anonymity set, then the note must be saved before anything can be sent.
    await expect(page.getByTestId('anonymity-set')).toContainText('0');
    await expect(page.getByTestId('small-set')).toBeVisible();
    await expect(page.getByTestId('deposit-amount')).toHaveText('1.3 TON');
    await page.getByTestId('generate').click();
    await expect(page.getByTestId('confirm-saved')).toBeDisabled();
    await expect(page.getByTestId('deposit')).toBeDisabled();
    await expect(page.getByTestId('show-link')).toBeDisabled();
    const [download] = await Promise.all([page.waitForEvent('download'), page.getByTestId('download').click()]);
    expect(download.suggestedFilename()).toBe('uroprotocol-testnet-1TON.note');
    const file = await download.path();
    const note = (await readFile(file, 'utf8')).trim();
    expect(note).toMatch(/^tonpool-v1-testnet-0:[0-9a-f]{64}-1000000000-[0-9a-f]+$/);
    // The note is not on the page.
    expect(await page.content()).not.toContain(noteSecret(note));
    await page.getByTestId('confirm-saved').check();
    await expect(page.getByTestId('deposit')).toBeDisabled(); // no wallet connected
    await page.getByTestId('show-link').click();
    await expect(page.getByTestId('ton-link')).toContainText(
        'ton://transfer/kQCd6Nadh4nfnspAwGFLHvCKVWq1wFe__Oo_aNh52LWeO4i_?amount=1300000000&bin=',
    );

    // 12.2: the wallets come from our own list; picking one only opens its bridge.
    await page.getByTestId('connect').click();
    await expect(page.getByTestId('wallet-tonkeeper')).toBeVisible();
    await expect(page.getByTestId('wallet-mytonwallet')).toBeVisible();
    await page.getByTestId('wallet-tonkeeper').click();
    await page.waitForTimeout(1500);

    // 12.5 and 12.4 with a note that is not deposited (the mocked pool is empty).
    await page.getByTestId('tab-check').click();
    await page.getByTestId('check-file').setInputFiles(file);
    await expect(page.getByTestId('status-deposited')).toContainText('Not deposited');
    await expect(page.getByTestId('status-spent')).toContainText('Not spent');
    await page.getByTestId('tab-withdraw').click();
    await page.getByTestId('withdraw-file').setInputFiles(file);
    await expect(page.getByTestId('withdraw-status')).toContainText('not deposited');

    // A damaged note file is refused without echoing it.
    await page.getByTestId('tab-check').click();
    const damaged = note.slice(0, -1) + (note.endsWith('0') ? '1' : '0');
    await page
        .getByTestId('check-file')
        .setInputFiles({ name: 'x.note', mimeType: 'text/plain', buffer: Buffer.from(damaged) });
    await expect(page.getByTestId('check-error')).toBeVisible();
    expect(await page.getByTestId('check-error').textContent()).not.toContain(noteSecret(note).slice(0, 16));

    // FE1, FE4, FE6.
    const problems = expectClean(seen, [noteSecret(note), noteSecret(note).slice(0, 62)]);
    expect(problems).toEqual([]);
    const hosts = [...new Set(seen.map((r) => r.host))].sort();
    console.log('hosts contacted:', hosts.join(', '));
    expect(hosts).not.toContain('analytics.ton.org');
    expect(hosts).not.toContain('config.ton.org');
    expect(await storageDump(page)).not.toContain(noteSecret(note).slice(0, 16));
    expect(await cspViolations(page)).toEqual([]);
});
