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
    await expect(page.getByTestId('wallet-close')).toHaveCount(0); // the dialog closes itself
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
    await expect(page.getByTestId('connect')).toHaveText('Подключить');
});

// The phone header: row 1 logo (with the name from 380 px), language and wallet, all about 40 px
// and centred; row 2 the tabs on one line from the left edge, same height, clear of the line.
for (const width of [360, 390, 430]) {
    for (const wallet of [false, true]) {
        test(`phone header at ${width}px, ${wallet ? 'connected' : 'not connected'}`, async ({ page }) => {
            if (wallet) await connected(page, width);
            else {
                await page.setViewportSize({ width, height: 800 });
                await page.context().route('https://testnet.toncenter.com/**', (r) => r.abort());
                await watchCsp(page);
                await page.goto('/');
            }
            for (const lang of ['en', 'ru'] as const) {
                await pickLang(page, lang);
                const problems = await page.evaluate(() => {
                    const out: string[] = [];
                    const header = document.querySelector('header')!;
                    const h = header.getBoundingClientRect();
                    const r = (q: string) => header.querySelector(q)!.getBoundingClientRect();
                    const logo = r('.wordmark');
                    const name = r('.wordmark span');
                    if (window.innerWidth >= 380 && name.width < 50) out.push('logo name hidden');
                    if (Math.abs(logo.left - 16) > 1) out.push(`logo at ${logo.left}px, not at the 16 px gutter`);
                    const lang = r('[data-testid="lang-menu"]');
                    const w = r('[data-testid="wallet-pill"], [data-testid="connect"]');
                    for (const [n, b] of [
                        ['language', lang],
                        ['wallet', w],
                    ] as const) {
                        if (b.height < 38 || b.height > 44) out.push(`${n} is ${b.height}px high`);
                        const mid = (x: DOMRect) => x.top + x.height / 2;
                        if (Math.abs(mid(b) - mid(logo)) > 3) out.push(`${n} not centred with the logo`);
                        if (b.right > window.innerWidth - 15) out.push(`${n} past the right gutter`);
                    }
                    const tabs = [...header.querySelectorAll('nav.tabs button')].map((b) => b.getBoundingClientRect());
                    const first = tabs[0]!;
                    if (Math.abs(first.left - logo.left) > 1) out.push('first tab not at the logo edge');
                    for (const t of tabs) {
                        if (Math.abs(t.top - first.top) > 0.5 || Math.abs(t.height - first.height) > 0.5)
                            out.push('tabs of different height or line');
                        if (t.height > 40) out.push(`a tab wraps (${t.height}px)`);
                    }
                    for (let i = 1; i < tabs.length; i++)
                        if (tabs[i]!.left - tabs[i - 1]!.right > 12) out.push('large gap between tabs');
                    if (h.bottom - Math.max(...tabs.map((t) => t.bottom)) < 8) out.push('tabs touch the line below');
                    if (first.top < Math.max(logo.bottom, lang.bottom, w.bottom)) out.push('tabs overlap row 1');
                    if (document.documentElement.scrollWidth > window.innerWidth) out.push('page scrolls sideways');
                    return out;
                });
                expect(problems, lang).toEqual([]);
            }
            if (wallet) {
                // "Disconnect" is reachable: in the menu behind the wallet chip.
                await page.getByTestId('wallet-pill').click();
                await expect(page.getByTestId('wallet-disconnect')).toBeVisible();
            }
        });
    }
}

// Screenshot baselines are rendered on macOS (fonts differ elsewhere); there is no dark theme.
for (const width of [375, 1280]) {
    test(`header screenshot at ${width}px`, async ({ page }) => {
        test.skip(process.platform !== 'darwin', 'baselines are rendered on macOS');
        await connected(page, width);
        await expect(page.locator('header')).toHaveScreenshot(`header-${width}.png`, { animations: 'disabled' });
    });
}

// The source-code link: an icon in the header on wider screens, a text link in the footer on
// every width. Both open GitHub in a new tab without a referrer; loading the page requests
// nothing from GitHub.
for (const width of [1280, 390]) {
    test(`source code link at ${width}px`, async ({ page }) => {
        const github: string[] = [];
        page.on('request', (r) => {
            if (new URL(r.url()).hostname.endsWith('github.com')) github.push(r.url());
        });
        await page.setViewportSize({ width, height: 800 });
        await page.context().route('https://testnet.toncenter.com/**', (r) => r.abort());
        await watchCsp(page);
        await page.goto('/');
        const links = [page.getByTestId('source-footer')];
        if (width >= 560) links.push(page.getByTestId('source-link'));
        else await expect(page.getByTestId('source-link')).toBeHidden();
        for (const link of links) {
            await expect(link).toBeVisible();
            await expect(link).toHaveAttribute('href', 'https://github.com/loser-smurf/UroProtocol');
            await expect(link).toHaveAttribute('target', '_blank');
            await expect(link).toHaveAttribute('rel', /noreferrer/);
        }
        expect(github).toEqual([]);
        expect(await cspViolations(page)).toEqual([]);
    });
}
