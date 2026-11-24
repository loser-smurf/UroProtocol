// Picking a wallet: inside a wallet's browser only that wallet; a wallet extension is offered
// first, with a QR code on request; a computer without one gets the QR code at once (privacy
// spec); a phone gets one link that opens the installed wallet app, a list of apps, and the
// site address to paste into a wallet's browser.
import { expect, test, type Page } from '@playwright/test';
import { cspViolations, watchCsp } from './guard';
import { injectWallet } from './wallet-mock';

const RAW = `0:${'ab'.repeat(32)}`; // fake, layout and flow only
const IPHONE =
    'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1';

async function offline(page: Page) {
    await page.context().route('https://testnet.toncenter.com/**', (r) => r.abort());
    for (const b of ['bridge.tonapi.io', 'tonconnectbridge.mytonwallet.org', 'connect.tonhubapi.com']) {
        await page.context().route(`https://${b}/**`, (r) => r.abort());
    }
    await watchCsp(page);
}

test('inside a wallet browser the page connects to that wallet only, without a list', async ({ page }) => {
    await offline(page);
    await injectWallet(page, RAW, undefined, true);
    await page.goto('/');
    await page.getByTestId('connect').click();
    await expect(page.getByTestId('wallet-pill')).toBeVisible();
    await expect(page.getByTestId('wallet-qr')).toHaveCount(0);
    await expect(page.getByTestId('wallet-close')).toHaveCount(0);
    expect(await cspViolations(page)).toEqual([]);
});

test('a wallet extension in this browser is offered first, the QR code only on request', async ({ page }) => {
    await offline(page);
    await injectWallet(page, RAW);
    await page.goto('/');
    await page.getByTestId('connect').click();
    await expect(page.getByTestId('wallet-uroe2e')).toBeVisible();
    // Wallets that are not in this browser are not listed; no bridge is contacted yet.
    await expect(page.getByTestId('wallet-tonkeeper')).toHaveCount(0);
    await expect(page.getByTestId('wallet-qr')).toHaveCount(0);
    await page.getByTestId('wallet-show-qr').click();
    await expect(page.getByTestId('wallet-qr')).toBeVisible();
    await expect(page.getByTestId('wallet-link')).toHaveAttribute('href', /^tc:\/\/\?v=2&id=[0-9a-f]{64}&/);
    await page.getByTestId('wallet-uroe2e').click();
    await expect(page.getByTestId('wallet-pill')).toBeVisible();
    expect(await cspViolations(page)).toEqual([]);
});

test.describe('on a phone', () => {
    test.use({ userAgent: IPHONE, viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });

    test('one link opens the installed wallet app; an app can be chosen; the site address can be copied', async ({
        page,
    }) => {
        await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
        await offline(page);
        await page.goto('/');
        await page.getByTestId('connect').click();
        await expect(page.getByTestId('wallet-open-any')).toHaveAttribute('href', /^tc:\/\/\?v=2&id=[0-9a-f]{64}&/);
        await expect(page.getByTestId('wallet-qr')).toHaveCount(0);

        await page.getByTestId('wallet-copy-site').click();
        await expect(page.getByTestId('wallet-copy-site')).toHaveText('Copied');
        expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('http://127.0.0.1:4173/');

        await page.getByText('Or choose the app').click();
        await page.getByTestId('wallet-app-tonkeeper').click();
        await expect(page.getByRole('link', { name: /^Open / })).toHaveAttribute(
            'href',
            /^https:\/\/app\.tonkeeper\.com\/ton-connect\?v=2&id=[0-9a-f]{64}&/,
        );
        await expect(page.getByTestId('wallet-open-any')).toHaveCount(0);
        // Back to the link for any installed wallet.
        await page.getByTestId('wallet-show-link').click();
        await expect(page.getByTestId('wallet-open-any')).toBeVisible();
        expect(await cspViolations(page)).toEqual([]);
    });
});
