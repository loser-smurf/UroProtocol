// The header with a connected wallet: the address is one line in its short form at every width,
// the full address is in the title, the aria-label and the clipboard (on a click only), and on a
// phone (< 480 px) the language and "Disconnect" fold into menus.
import { expect, test, type Page } from '@playwright/test';
import { shortAddress } from '../src/lib/address';
import { watchCsp, cspViolations } from './guard';
import { pickLang } from './lang';
import { injectWallet } from './wallet-mock';

// Fake address for layout only; the test wallet sends nothing.
const RAW = `0:${'ab'.repeat(32)}`;

async function connected(page: Page, width: number): Promise<string> {
    await page.setViewportSize({ width, height: 800 });
    await page.context().route('https://testnet.toncenter.com/**', (r) => r.abort());
    for (const b of ['bridge.tonapi.io', 'tonconnectbridge.mytonwallet.org', 'connect.tonhubapi.com']) {
        await page.context().route(`https://${b}/**`, (r) => r.abort());
    }
    await watchCsp(page);
    await injectWallet(page, RAW);
    await page.goto('/');
    await page.getByTestId('connect').click();
    await page.getByTestId('wallet-uroe2e').click();
    const pill = page.getByTestId('wallet-pill');
    await expect(pill).toHaveAttribute('title', /^0Q/);
    return (await pill.getAttribute('title'))!;
}

test('shortAddress keeps the first and the last 4 characters', () => {
    expect(shortAddress('0QAn6hashDlFNWD3rgnSx0WS8VSwgbmyVhyvObze2F1NqkK2')).toBe('0QAn…qkK2');
    expect(shortAddress('  0QAn6hashDlFNWD3rgnSx0WS8VSwgbmyVhyvObze2F1NqkK2 ')).toBe('0QAn…qkK2');
    expect(shortAddress('123456789')).toBe('123456789');
    expect(shortAddress('1234567890')).toBe('1234…7890');
    expect(shortAddress('')).toBe('');
});

for (const width of [320, 360, 375, 400, 414, 480, 520, 560, 768, 1280]) {
    test(`the connected address is one short line at ${width}px, the full one in title and aria-label`, async ({
        page,
    }) => {
        const full = await connected(page, width);
        expect(full).toHaveLength(48);
        const pill = page.getByTestId('wallet-pill');
        await expect(pill).toHaveAttribute('aria-label', `Connected wallet: ${full}`);
        await expect(page.getByTestId('wallet-address')).toHaveText(shortAddress(full));
        for (const lang of ['en', 'ru'] as const) {
            await pickLang(page, lang);
            const problems = await page.evaluate(() => {
                const out: string[] = [];
                const a = document.querySelector('[data-testid="wallet-address"]') as HTMLElement;
                const line = parseFloat(getComputedStyle(a).lineHeight);
                const r = a.getBoundingClientRect();
                if (r.height > line * 1.2) out.push(`address is ${r.height}px high, one line is ${line}px`);
                if (a.scrollWidth > a.clientWidth + 1) out.push('address cut');
                const dot = document.querySelector('[data-testid="wallet-pill"] i')!.getBoundingClientRect();
                if (Math.abs(dot.top + dot.height / 2 - (r.top + r.height / 2)) > 1.5) out.push('dot not centred');
                if (dot.width !== 8) out.push(`dot is ${dot.width}px wide`);
                if (document.documentElement.scrollWidth > window.innerWidth) out.push('page scrolls sideways');
                // Logo, language and wallet stay on one row; the tabs are below it.
                const header = document.querySelector('header')!;
                const row = ['.wordmark img', '[data-testid="lang-switch"]', '[data-testid="wallet-bar"]'].map((q) =>
                    header.querySelector(q)!.getBoundingClientRect(),
                );
                const mid = (b: DOMRect) => b.top + b.height / 2;
                if (row.some((b) => Math.abs(mid(b) - mid(row[0]!)) > 4)) out.push('header controls not on one row');
                if (row.some((b) => b.right > window.innerWidth || b.left < 0)) out.push('header control off screen');
                const tabs = header.querySelector('nav.tabs')!.getBoundingClientRect();
                if (window.innerWidth < 1180 && tabs.top < Math.max(...row.map((b) => b.bottom)))
                    out.push('tabs overlap the header row');
                return out;
            });
            expect(problems, lang).toEqual([]);
        }
        // Wide screens: "Disconnect" next to the address; phones: in the wallet menu.
        await expect(page.getByTestId('wallet-disconnect')).toBeVisible({ visible: width >= 480 });
        expect(await cspViolations(page)).toEqual([]);
    });
}

test('a click copies the full address and shows "Copied" for a moment', async ({ page }) => {
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
    const full = await connected(page, 1280);
    expect(await page.evaluate(() => navigator.clipboard.readText().catch(() => ''))).not.toBe(full);
    await page.getByTestId('wallet-pill').click();
    await expect(page.getByTestId('wallet-copied')).toHaveText('Copied');
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(full);
    await expect(page.getByTestId('wallet-copied')).toHaveCount(0, { timeout: 3000 });
});

test('on a phone the address opens a menu: copy, and a disconnect that really disconnects', async ({ page }) => {
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
    const full = await connected(page, 375);
    await expect(page.getByTestId('lang-menu')).toHaveText(/EN/);
    await expect(page.getByTestId('wallet-disconnect')).toHaveCount(0);

    const pill = page.getByTestId('wallet-pill');
    await pill.click();
    await expect(pill).toHaveAttribute('aria-expanded', 'true');
    await expect(page.getByTestId('wallet-menu')).toContainText(full);
    await page.getByTestId('wallet-copy').click();
    await expect(page.getByTestId('wallet-copied')).toBeVisible();
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(full);
    await expect(page.getByTestId('wallet-menu')).toHaveCount(0);

    await pill.click();
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('wallet-menu')).toHaveCount(0);

    await pill.click();
    await page.getByTestId('wallet-disconnect').click();
    await expect(page.getByTestId('connect')).toBeVisible();
    await expect(page.getByTestId('wallet-pill')).toHaveCount(0);

    // The language menu: "EN ▾" opens EN and RU.
    await pickLang(page, 'ru');
    await expect(page.getByTestId('lang-menu')).toHaveText(/RU/);
    await expect(page.getByTestId('connect')).toHaveText('Подключить кошелёк');
});

// Screenshot baselines are rendered on macOS (fonts differ elsewhere); there is no dark theme.
for (const width of [375, 1280]) {
    test(`header screenshot at ${width}px`, async ({ page }) => {
        test.skip(process.platform !== 'darwin', 'baselines are rendered on macOS');
        await connected(page, width);
        await expect(page.locator('header')).toHaveScreenshot(`header-${width}.png`, { animations: 'disabled' });
    });
}
