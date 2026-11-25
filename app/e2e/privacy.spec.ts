// Local tests (no testnet): the chain is mocked, so they run anywhere. Every screen is used;
// every request is recorded and must go to an allowed host and carry no secret (12.8, FE1-FE6,
// FE10, FE13).
import { expect, test, type Page, type Route } from '@playwright/test';
import { readFile } from 'node:fs/promises';
import { pickLang } from './lang';
import { injectWallet } from './wallet-mock';
import { cspViolations, expectClean, noteSecret, record, storageDump, vaultDump, watchCsp } from './guard';

/** An empty canonical pool v2.1: 1 TON, deposit value 1.227201356 TON at today's prices, no deposits. */
const GETTERS: Record<string, string> = {
    getDenomination: '0x3b9aca00',
    getDepositValue: '0x49259b4c',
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
    // Developer mode: the ton:// link (no TON Connect) is checked too.
    await page.addInitScript(() => localStorage.setItem('uroprotocol-dev', '1'));
    const seen = record(page.context());
    await page.goto('/');

    // 12.3: anonymity set, then the note must be saved before anything can be sent.
    await expect(page.getByTestId('anonymity-set')).toContainText('0');
    await expect(page.getByTestId('small-set')).toBeVisible();
    await expect(page.getByTestId('deposit-amount')).toHaveText('1.227201356 Gram');
    await expect(page.getByTestId('deposit')).toBeDisabled();
    await expect(page.getByTestId('deposit')).toHaveAttribute('title', 'Save the note first');
    await expect(page.getByTestId('show-link')).toHaveCount(0); // no note yet
    // The download makes the note, keeps it encrypted in the browser and ticks "I saved".
    const [download] = await Promise.all([page.waitForEvent('download'), page.getByTestId('download-note').click()]);
    expect(download.suggestedFilename()).toBe('uroprotocol-testnet-1TON.note');
    await expect(page.getByTestId('note-saved')).toContainText('Also kept in this browser');
    await expect(page.getByTestId('confirm-saved')).toBeChecked();
    const file = await download.path();
    const note = (await readFile(file, 'utf8')).trim();
    expect(note).toMatch(/^tonpool-v1-testnet-0:[0-9a-f]{64}-1000000000-[0-9a-f]+$/);
    // The note is not on the page; developer mode shows its commitment only, never its nullifier hash.
    expect(await page.content()).not.toContain(noteSecret(note));
    await expect(page.getByTestId('dev-commitment')).toHaveText(/^0x[0-9a-f]{64}$/);
    await expect(page.getByTestId('deposit')).toBeDisabled(); // no wallet connected
    await page.getByTestId('show-link').click();
    await expect(page.getByTestId('ton-link')).toContainText(
        'ton://transfer/kQCUgC-USYNgOZ_FDvkU4V-r0gbqNvh81kSr_4Hma50fCEY2?amount=1227201356&bin=',
    );

    // 12.2: the wallets come from our own list. No wallet extension here: a QR code with one
    // tc:// link for any wallet, answered through the bridges of our list only.
    await page.getByTestId('connect').click();
    await expect(page.getByTestId('wallet-qr')).toBeVisible();
    await expect(page.getByTestId('wallet-link')).toHaveAttribute(
        'href',
        /^tc:\/\/\?v=2&id=[0-9a-f]{64}&.*&r=%7B%22manifestUrl/,
    );
    await expect(page.getByTestId('wallet-tonkeeper')).toHaveCount(0);
    await page.waitForTimeout(1500);
    // The wallet dialog stays open with the link; Escape and the close button both dismiss it.
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('wallet-close')).toHaveCount(0);
    await page.getByTestId('connect').click();
    await page.getByTestId('wallet-close').click();
    await expect(page.getByTestId('wallet-close')).toHaveCount(0);

    // 12.5 and 12.4 with a note that is not deposited (the mocked pool is empty).
    await page.getByTestId('tab-check').click();
    await page.getByTestId('check-file').setInputFiles(file);
    await expect(page.getByTestId('status-deposited')).toContainText('Not deposited');
    await expect(page.getByTestId('status-spent')).toContainText('Not spent');
    await page.getByTestId('tab-withdraw').click();
    await page.getByTestId('withdraw-file').setInputFiles(file);
    await expect(page.getByTestId('withdraw-status')).toContainText('not deposited');
    await expect(page.getByTestId('recipient')).toHaveCount(0);
    await expect(page.getByTestId('withdraw')).toHaveCount(0);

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

test('the browser keeps the note only encrypted, restores it after a reload and deletes it on request', async ({
    page,
}) => {
    // FE4, FE14-FE17 (owner's decision 2026-11-24): an encrypted copy besides the file.
    await setup(page);
    // Developer mode: "Delete all notes" lives there.
    await page.addInitScript(() => localStorage.setItem('uroprotocol-dev', '1'));
    await page.goto('/');
    const [download] = await Promise.all([page.waitForEvent('download'), page.getByTestId('download-note').click()]);
    const note = (await readFile((await download.path())!, 'utf8')).trim();
    const secret = noteSecret(note);
    const toHex = (t: string) => Buffer.from(t, 'utf8').toString('hex');

    await expect.poll(async () => (await vaultDump(page)).records.length).toBe(1);
    const v = await vaultDump(page);
    // Only id, iv and ciphertext; neither the note, its secret nor the pool in the clear.
    expect(JSON.parse(v.records[0]!).keys).toEqual(['data', 'id', 'iv']);
    for (const plain of [note, secret, secret.slice(0, 16), '1000000000', 'tonpool-v1']) {
        expect(v.records[0]).not.toContain(plain);
        expect(v.records[0]).not.toContain(toHex(plain));
    }
    // The key cannot be read by page scripts.
    expect(v.keyExtractable).toBe(false);
    expect(v.exportRefused).toBe(true);
    expect(await storageDump(page)).not.toContain(secret.slice(0, 16));

    // A reload restores it; it is marked as not sent.
    await page.reload();
    await page.getByTestId('tab-withdraw').click();
    // Not sent: folded away under "Unfinished deposits".
    await page.getByTestId('unfinished-toggle').click();
    await expect(page.getByTestId('note-badge-0')).toHaveText('Not sent');
    await expect(page.getByTestId('session-note-1')).toHaveCount(0);

    // A corrupted record is not shown and does not break the page.
    await page.evaluate(async () => {
        const db: IDBDatabase = await new Promise((res) => {
            const r = indexedDB.open('uroprotocol-vault');
            r.onsuccess = () => res(r.result);
        });
        const tx = db.transaction('notes', 'readwrite');
        tx.objectStore('notes').put({ id: 'forged', iv: new Uint8Array(12), data: new Uint8Array(40).buffer });
        await new Promise((res) => (tx.oncomplete = res));
        db.close();
    });
    await page.reload();
    await page.getByTestId('tab-withdraw').click();
    await page.getByTestId('unfinished-toggle').click();
    await expect(page.getByTestId('session-note-0')).toBeVisible();
    await expect(page.getByTestId('session-note-1')).toHaveCount(0);
    await expect(page.getByTestId('unreadable-notes')).toContainText('1 stored note');
    expect(await page.content()).not.toContain(secret);

    // Delete asks first, on the page (no browser dialog, which a browser may block); cancelling
    // keeps it, confirming removes it from the page and the storage at once, without errors.
    const errors: string[] = [];
    page.on('pageerror', (e) => errors.push(e.message));
    page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
    page.on('dialog', (d) => errors.push(`unexpected dialog: ${d.message()}`));
    await page.getByTestId('forget-note-0').click();
    await page.getByTestId('cancel-delete-0').click();
    await expect(page.getByTestId('session-note-0')).toBeVisible();
    await page.getByTestId('forget-note-0').click();
    await page.getByTestId('confirm-delete-0').click();
    await expect(page.getByTestId('session-note-0')).toHaveCount(0);
    expect((await vaultDump(page)).records.map((r) => JSON.parse(r).id)).toEqual(['forged']);
    expect(errors).toEqual([]);

    // "Delete all" clears what is left, including the unreadable record.
    await page.reload();
    await page.getByTestId('tab-withdraw').click();
    await expect(page.getByTestId('unreadable-notes')).toBeVisible();
    await page.getByTestId('tab-deposit').click();
    // Ticking "I saved the note" without a download keeps it in this browser only (FE16).
    await page.getByTestId('confirm-saved').check();
    await expect(page.getByTestId('note-saved')).toContainText('Also kept in this browser');
    await page.getByTestId('tab-withdraw').click();
    await page.getByTestId('forget-all').click();
    await expect(page.getByTestId('confirm-delete-all')).toBeDisabled();
    await page.getByTestId('delete-word').fill('delete');
    await page.getByTestId('confirm-delete-all').click();
    await expect(page.getByTestId('session-note-0')).toHaveCount(0);
    await expect.poll(async () => (await vaultDump(page)).records.length).toBe(0);
});

test('a note can be deleted while the pool is still syncing, and it does not come back after a reload', async ({
    page,
}) => {
    // The bug: the delete button was disabled for the whole sync that opens Withdraw.
    await setup(page);
    await page.goto('/');
    const [download] = await Promise.all([page.waitForEvent('download'), page.getByTestId('download-note').click()]);
    await expect(page.getByTestId('note-saved')).toBeVisible();
    // From now on toncenter never answers: Withdraw stays busy with its sync.
    await page.route('https://testnet.toncenter.com/**', () => {});
    await page.getByTestId('tab-withdraw').click();
    await page.getByTestId('withdraw-file').setInputFiles((await download.path())!); // a sync starts and hangs
    await expect(page.getByTestId('withdraw-sync')).toBeVisible();
    // Not sent: under "Unfinished deposits".
    await page.getByTestId('unfinished-toggle').click();
    await page.getByTestId('forget-note-0').click();
    await page.getByTestId('confirm-delete-0').click();
    await expect(page.getByTestId('session-note-0')).toHaveCount(0);
    await expect.poll(async () => (await vaultDump(page)).records.length).toBe(0);
    await page.unroute('https://testnet.toncenter.com/**');
    await page.reload();
    await page.getByTestId('tab-withdraw').click();
    await expect(page.getByTestId('withdraw-file')).toBeVisible();
    await expect(page.getByTestId('session-note-0')).toHaveCount(0);
});

test('without browser storage the note file is saved at once and required', async ({ page }) => {
    // FE16: a private window or blocked storage must never leave the note only in memory.
    await setup(page);
    await page.addInitScript(() => {
        Object.defineProperty(window, 'indexedDB', { value: undefined, configurable: true });
    });
    await page.goto('/');
    await expect(page.getByTestId('note-card')).toBeVisible();
    // Even "I saved the note" without a download saves the file: there is no other copy.
    const [download] = await Promise.all([page.waitForEvent('download'), page.getByTestId('confirm-saved').check()]);
    expect(download.suggestedFilename()).toBe('uroprotocol-testnet-1TON.note');
    await expect(page.getByTestId('no-browser-copy')).toBeVisible();
    await expect(page.getByTestId('note-saved')).toHaveCount(0);
    await expect(page.getByTestId('confirm-saved')).toBeChecked();
});

test('the Docs tab is static: ten modules with fixed diagrams, no requests, no CSP violations', async ({ page }) => {
    await setup(page);
    await page.goto('/');
    await expect(page.getByTestId('anonymity-set')).toBeVisible();
    await pickLang(page, 'ru');
    // The Pool tab syncs the other pools in the background; leaving it stops them.
    await page.getByTestId('tab-docs').click();
    const seen = record(page.context());
    await expect(page.getByTestId('docs-modules').locator('button')).toHaveCount(10);
    // Boxes in each module's diagrams (fixed HTML, nothing to drag or zoom).
    const boxes = [3, 3, 5, 5, 9, 5, 5, 8, 5, 3];
    for (const [i, n] of boxes.entries()) {
        await page.getByTestId(`docs-module-${i}`).click();
        await expect(page.getByTestId('docs-diagram').getByTestId('docs-box')).toHaveCount(n);
    }
    await expect(page.getByTestId('docs').locator('svg, canvas')).toHaveCount(0);
    await page.getByTestId('docs-module-0').click();
    await page.getByTestId('docs-next').click();
    await expect(page.getByTestId('docs')).toContainText('Идея: общая копилка');
    await page.getByTestId('docs-prev').click();
    await expect(page.getByTestId('docs')).toContainText('Введение');
    await page.waitForTimeout(500);
    expect(seen.filter((r) => r.host !== '127.0.0.1:4173')).toEqual([]);
    expect(await cspViolations(page)).toEqual([]);
});

test('on a phone Docs opens on the module list, and a module opens its diagram with a way back', async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 800 });
    await setup(page);
    await page.goto('/');
    await pickLang(page, 'ru');
    await page.getByTestId('tab-docs').click();
    await expect(page.getByTestId('docs-modules').locator('button')).toHaveCount(10);
    await expect(page.getByTestId('docs')).toHaveCount(0);
    await expect(page.getByTestId('docs-diagram')).toHaveCount(0);
    await page.getByTestId('docs-module-4').click();
    await expect(page.getByTestId('docs-modules')).toHaveCount(0);
    await expect(page.getByTestId('docs')).toContainText('Почему не видно');
    await expect(page.getByTestId('docs-diagram').getByTestId('docs-box')).toHaveCount(9);
    await page.getByTestId('docs-next').click();
    await expect(page.getByTestId('docs')).toContainText('Правила');
    await page.getByTestId('docs-back').click();
    await expect(page.getByTestId('docs-modules').locator('button')).toHaveCount(10);
    await expect(page.getByTestId('docs')).toHaveCount(0);
    // A wide screen keeps the list and the module side by side, without a back button.
    await page.setViewportSize({ width: 1280, height: 800 });
    await expect(page.getByTestId('docs-modules')).toBeVisible();
    await expect(page.getByTestId('docs')).toBeVisible();
    await expect(page.getByTestId('docs-back')).toHaveCount(0);
});

for (const width of [320, 390, 1024, 1400]) {
    test(`Docs text stays inside its boxes and the page never scrolls sideways at ${width}px`, async ({ page }) => {
        await page.setViewportSize({ width, height: 800 });
        await setup(page);
        await page.goto('/');
        await page.getByTestId('tab-docs').click();
        // Both languages: English and Russian texts differ in length.
        for (const [lang, i] of (['en', 'ru'] as const).flatMap((l) =>
            [...Array(10).keys()].map((k) => [l, k] as const),
        )) {
            if (i === 0) await pickLang(page, lang);
            await page.getByTestId(`docs-module-${i}`).click();
            const problems = await page.evaluate(() => {
                const out: string[] = [];
                if (document.documentElement.scrollWidth > window.innerWidth) out.push('page scrolls sideways');
                for (const f of document.querySelectorAll('figure.diagram'))
                    if (f.scrollWidth > f.clientWidth + 1) out.push('diagram wider than its frame');
                for (const el of document.querySelectorAll('.box *, .card-item p, .card-item h3, .tag')) {
                    const box = el.closest('.box, .card-item');
                    if (!box) continue;
                    const r = el.getBoundingClientRect();
                    const b = box.getBoundingClientRect();
                    if (r.right > b.right + 1 || r.left < b.left - 1 || el.scrollWidth > el.clientWidth + 1)
                        out.push(`outside its box: ${(el.textContent ?? '').slice(0, 30)}`);
                }
                return out;
            });
            expect(problems, `${lang} module ${i}`).toEqual([]);
            // On a phone a module opens on its own page; go back to the list.
            if (await page.getByTestId('docs-back').isVisible()) await page.getByTestId('docs-back').click();
        }
    });
}

test('EN/RU switch: English by default, Russian on request, remembered, the open Docs module kept', async ({
    page,
}) => {
    await setup(page);
    await page.goto('/');
    await expect(page.locator('html')).toHaveAttribute('lang', 'en');
    await expect(page.getByTestId('tab-deposit')).toContainText('Deposit');
    await expect(page.getByTestId('insecure')).toContainText('Testnet — do not send real money');
    await expect(page.getByTestId('lang-en')).toHaveAttribute('aria-pressed', 'true');

    await pickLang(page, 'ru');
    await expect(page.locator('html')).toHaveAttribute('lang', 'ru');
    await expect(page.getByTestId('tab-deposit')).toContainText('Депозит');
    await expect(page.getByTestId('insecure')).toContainText('Тестовая сеть — не отправляйте настоящие деньги');
    await expect(page.getByTestId('anonymity-set')).toContainText('В пуле 0 депозитов');
    await expect(page.getByTestId('deposit-amount')).toHaveText('1.227201356 Gram');

    // Docs: the same module stays open across a switch.
    await page.getByTestId('tab-docs').click();
    await page.getByTestId('docs-module-6').click();
    await expect(page.getByTestId('docs')).toContainText('Кто что видит');
    await pickLang(page, 'en');
    await expect(page.getByTestId('docs')).toContainText('Who sees what');
    await expect(page.getByTestId('docs-diagram').getByTestId('docs-box')).toHaveCount(5);

    // Remembered after a reload; nothing but the language is stored, and no request was made for it.
    await pickLang(page, 'ru');
    await page.reload();
    await expect(page.getByTestId('tab-withdraw')).toContainText('Вывод');
    // Only the language and the network (set by the test config): nothing about the user.
    expect((await page.evaluate(() => Object.keys(localStorage))).sort()).toEqual([
        'uroprotocol-lang',
        'uroprotocol-network',
    ]);
    expect(await cspViolations(page)).toEqual([]);
});

test('the Mode tab switches between the user view and developer mode, which shows every detail and is remembered', async ({
    page,
}) => {
    await setup(page);
    await page.goto('/');
    await expect(page.getByTestId('anonymity-set')).toBeVisible();
    // User view: no pool table and no refresh button; the small set said once, with its size;
    // what is sent and what comes back on separate lines.
    await expect(page.getByTestId('pool-info')).toHaveCount(0);
    await expect(page.getByTestId('refresh')).toHaveCount(0);
    await expect(page.getByTestId('anonymity-set')).toHaveText(
        /^\s*Low privacy\s*0 deposits in the pool — a withdrawal is easy to link to you\s*$/,
    );
    await expect(page.getByTestId('deposit-cost')).toHaveText(/^\s*You pay\s*≈ 1\.15 Gram\s*$/);
    await expect(page.getByTestId('deposit-asks')).toHaveText(
        '1 Gram into the pool + ≈ 0.15 fee. The wallet asks for 1.23; the rest comes back.',
    );
    await expect(page.getByTestId('deposit-details')).not.toHaveAttribute('open');
    await expect(page.getByTestId('deposit-dev')).toHaveCount(0);
    await expect(page.getByTestId('insecure')).toHaveText('Testnet — do not send real money');
    await expect(page.getByTestId('tab-check')).toHaveCount(0);
    await expect(page.locator('footer')).toHaveText(
        'Notes and proofs are made in your browser and never sent anywhere.',
    );

    await page.getByTestId('tab-dev').click();
    await expect(page.getByTestId('dev-off')).toHaveText('User');
    await expect(page.getByTestId('dev-on')).toHaveText('Developer');
    await expect(page.getByTestId('dev-off')).toHaveAttribute('aria-pressed', 'true');
    await page.getByTestId('dev-on').click();
    await page.getByTestId('tab-pool').click();
    await expect(page.getByTestId('pool-info')).toContainText('kQCUgC-USYNgOZ_FDvkU4V-r0gbqNvh81kSr_4Hma50fCEY2');
    await expect(page.getByTestId('pool-info')).toContainText('full history (toncenter)');
    await expect(page.getByTestId('pool-deposits')).toHaveText('0');
    await expect(page.getByTestId('deposit-dev')).toContainText('1227201356');
    await expect(page.getByTestId('deposit-details')).toHaveAttribute('open');
    await expect(page.getByTestId('insecure')).toContainText('generated by the project owner alone');
    await expect(page.getByTestId('tab-check')).toBeVisible();

    await page.reload();
    await expect(page.getByTestId('pool-deposits')).toHaveText('0');
    expect(await page.evaluate(() => localStorage.getItem('uroprotocol-dev'))).toBe('1');

    await page.getByTestId('tab-dev').click();
    await page.getByTestId('dev-off').click();
    expect(await page.evaluate(() => localStorage.getItem('uroprotocol-dev'))).toBeNull();
    await page.getByTestId('tab-pool').click();
    await expect(page.getByTestId('pool-info')).toHaveCount(0);
    expect(await cspViolations(page)).toEqual([]);
});

test('one deposit screen: the button opens the wallet at once, plain words for a declined transfer', async ({
    page,
}) => {
    await setup(page);
    await injectWallet(page, `0:${'ab'.repeat(32)}`); // fake; this test wallet sends nothing
    await page.goto('/');
    await page.getByTestId('connect').click();
    await page.getByTestId('wallet-uroe2e').click();
    await expect(page.getByTestId('wallet-pill')).toBeVisible();
    await expect(page.getByTestId('anonymity-set')).toBeVisible();
    await expect(page.getByTestId('deposit')).toBeDisabled();
    await page.getByTestId('confirm-saved').check();
    await expect(page.getByTestId('deposit')).toBeEnabled();
    await expect(page.getByTestId('deposit')).not.toHaveAttribute('title');
    await page.getByTestId('deposit').click();
    // No summary in between: the wallet is asked; this test wallet refuses, said in plain words.
    await expect(page.getByTestId('deposit-send-error')).toHaveText(
        'You declined the transfer in the wallet. Nothing was sent.',
    );
    await expect(page.getByTestId('deposit-sent')).toHaveCount(0);
    // The details stay inside their box on any width.
    await page.getByTestId('deposit-details').locator('summary').click();
    for (const width of [1280, 430, 390, 360]) {
        await page.setViewportSize({ width, height: 900 });
        // The header switches layout on the media query's change event, a frame later.
        await expect(page.getByTestId(width < 480 ? 'lang-menu' : 'lang-en')).toBeVisible();
        const out = await page.evaluate(() => {
            const box = document.querySelector('[data-testid="deposit-details"]')!.getBoundingClientRect();
            const off = [...document.querySelectorAll('[data-testid="deposit-details"] dd')]
                .map((d) => d.getBoundingClientRect())
                .filter((r) => r.right > box.right + 1 || r.left < box.left - 1).length;
            return off + (document.documentElement.scrollWidth > window.innerWidth ? 100 : 0);
        });
        expect(out, `${width}px`).toBe(0);
    }
    expect(await cspViolations(page)).toEqual([]);
});

test('Deposit on a phone: 3-column amounts, note card on the first screen, sticky Deposit button', async ({ page }) => {
    await setup(page);
    for (const [width, height] of [
        [360, 780],
        [390, 844],
        [430, 932],
    ]) {
        for (const lang of ['en', 'ru'] as const) {
            await page.setViewportSize({ width, height });
            await page.goto('/');
            await pickLang(page, lang);
            await expect(page.getByTestId('note-card')).toBeVisible();
            const problems = await page.evaluate(() => {
                const out: string[] = [];
                const r = (q: string) => document.querySelector(q)!.getBoundingClientRect();
                const pools = [...document.querySelectorAll('.pools button')].map((b) => b.getBoundingClientRect());
                const cols = [pools[0]!.left, pools[1]!.left, pools[2]!.left];
                if (Math.abs(pools[3]!.left - cols[0]!) > 1 || Math.abs(pools[4]!.left - cols[1]!) > 1)
                    out.push('bottom amounts not in the top columns');
                for (const p of pools) if (p.height < 42 || p.height > 48) out.push(`amount ${p.height}px high`);
                for (const b of document.querySelectorAll('.pools button'))
                    if (b.scrollWidth > b.clientWidth) out.push(`"${b.textContent}" cut`);
                if (r('[data-testid="net-chip"]').height > 0) out.push('network chip shown');
                if (document.querySelector('.deposit h2, .withdraw h2')) out.push('card title shown');
                if (r('[data-testid="note-card"]').top > window.innerHeight)
                    out.push('note card below the first screen');
                const go = r('.go');
                // Sticky: on the first screen, at the bottom while the card runs past it.
                if (go.bottom > window.innerHeight + 1) out.push(`Deposit below the screen (${go.bottom})`);
                const cost = r('[data-testid="deposit-cost"] strong');
                const label = r('[data-testid="deposit-cost"] span');
                if (Math.abs(cost.top - label.top) > 4) out.push('cost row wraps');
                if (getComputedStyle(document.querySelector('[data-testid="anonymity-set"]')!).textAlign !== 'left')
                    out.push('privacy not left-aligned');
                const card = r('[data-testid="note-card"]');
                const priv = r('[data-testid="anonymity-set"]');
                if (Math.abs(card.left - priv.left) > 1 || Math.abs(card.right - priv.right) > 1)
                    out.push('note card not as wide as the privacy block');
                if (getComputedStyle(document.querySelector('[data-testid="note-card"]')!).textAlign !== 'left')
                    out.push('note card not left-aligned');
                const btn = r('[data-testid="deposit"]');
                if (btn.height < 50 || btn.height > 56) out.push(`Deposit is ${btn.height}px high`);
                if (Math.abs(btn.left - card.left) > 1 || Math.abs(btn.right - card.right) > 1)
                    out.push('Deposit not as wide as the content');
                if (document.documentElement.scrollWidth > window.innerWidth) out.push('page scrolls sideways');
                return out;
            });
            expect(problems, `${width}px ${lang}`).toEqual([]);
        }
    }
    await expect(page.getByTestId('deposit')).toHaveAttribute('title', 'Сначала сохраните ноту');
    await expect(page.getByTestId('deposit-hint')).toHaveText('Сначала сохраните ноту');
    await expect(page.getByTestId('note-saved-ok')).toHaveCount(0);
    await page.getByTestId('confirm-saved').check();
    await expect(page.getByTestId('note-saved-ok')).toHaveText('✓ Нота сохранена');
    await expect(page.getByTestId('deposit-hint')).not.toHaveText('Сначала сохраните ноту');
    // Copy also saves: the button says so for 2 s, with a word about the clipboard.
    await page.getByTestId('tab-withdraw').click();
    await page.getByTestId('tab-deposit').click();
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
    await page.getByTestId('copy-note').click();
    await expect(page.getByTestId('copy-note')).toHaveText('✓ Скопировано');
    await expect(page.getByTestId('confirm-saved')).toBeChecked();
    await expect(page.getByTestId('copy-warning')).toBeVisible();
    expect(await page.evaluate(() => navigator.clipboard.readText())).toMatch(/^tonpool-v1-testnet-/);
    await expect(page.getByTestId('copy-note')).toHaveText('Копировать', { timeout: 4000 });
});

test('every English key has a Russian translation and the other way round', async () => {
    const { en } = await import('../src/i18n/en');
    const { ru } = await import('../src/i18n/ru');
    expect(Object.keys(ru).sort()).toEqual(Object.keys(en).sort());
    for (const [k, v] of Object.entries(ru)) {
        expect(v.trim(), k).not.toBe('');
        // Same placeholders in both languages.
        const ph = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
        expect(ph(v), k).toEqual(ph(en[k as keyof typeof en]));
    }
    const docs = await import('../src/features/docs/content');
    expect(docs.MODULES.ru.length).toBe(docs.MODULES.en.length);
    docs.MODULES.ru.forEach((m, i) => {
        const e = docs.MODULES.en[i]!;
        expect(
            m.diagrams.map((d) => d.kind),
            `module ${i}`,
        ).toEqual(e.diagrams.map((d) => d.kind));
        expect(m.cards.length, `module ${i}`).toBe(e.cards.length);
    });
});

test('an unavailable archive falls back immediately and a stalled response can be retried', async ({ page }) => {
    await setup(page);
    await page.addInitScript(() => {
        const timeout = AbortSignal.timeout.bind(AbortSignal);
        AbortSignal.timeout = () => timeout(750);
    });

    let archiveCalls = 0;
    let stall = true;
    await page.route('https://testnet.toncenter.com/api/v2/getTransactions?**', async (route) => {
        if (new URL(route.request().url()).searchParams.get('archival') === 'true') {
            archiveCalls++;
            await route.fulfill({
                status: 542,
                json: { ok: false, code: 542, error: 'no workers available' },
                headers: { 'access-control-allow-origin': '*' },
            });
        } else if (!stall) {
            await mockToncenter(route);
        }
    });

    await page.goto('/');
    await expect(page.getByTestId('deposit-error')).toHaveText(
        'The pool could not be loaded. Check the connection and try again.',
    );
    // The raw error is for developer mode only.
    await expect(page.getByTestId('deposit-error-raw')).toHaveCount(0);
    expect(archiveCalls).toBe(1);
    await expect(page.getByTestId('deposit')).toHaveCount(0);

    stall = false;
    await page.getByTestId('retry-sync').click();
    await expect(page.getByTestId('anonymity-set')).toBeVisible();
    expect(archiveCalls).toBe(2);

    const [download] = await Promise.all([page.waitForEvent('download'), page.getByTestId('download-note').click()]);
    stall = true;
    await page.getByTestId('tab-withdraw').click();
    await page.getByTestId('withdraw-file').setInputFiles(await download.path());
    await expect(page.getByTestId('withdraw-sync')).toContainText('Checking pool history');
    await expect(page.getByTestId('withdraw-error')).toHaveText('The network did not answer in time. Try again.');
    await expect(page.getByTestId('recipient')).toHaveCount(0);

    stall = false;
    await page.getByTestId('retry-withdraw-sync').click();
    await expect(page.getByTestId('withdraw-status')).toContainText('not deposited');
});

test('a slow sync shows its step, the history page and a countdown when toncenter asks to wait', async ({ page }) => {
    await setup(page);
    let limited = 0;
    let release: () => void = () => {};
    const held = new Promise<void>((r) => (release = r));
    await page.route('https://testnet.toncenter.com/api/v2/getTransactions?**', async (route) => {
        if (new URL(route.request().url()).searchParams.get('archival') === 'true') {
            return route.fulfill({
                status: 542,
                json: { ok: false, code: 542, error: 'no workers available' },
                headers: { 'access-control-allow-origin': '*' },
            });
        }
        if (limited++ === 0) {
            return route.fulfill({
                status: 429,
                json: { ok: false, code: 429, error: 'Ratelimit exceed' },
                headers: { 'access-control-allow-origin': '*' },
            });
        }
        await held;
        await mockToncenter(route);
    });

    await page.goto('/');
    await expect(page.getByTestId('sync-wait')).toContainText('toncenter asked to slow down');
    await expect(page.getByTestId('sync-step')).toHaveText('Step 2 of 5');
    await expect(page.getByTestId('sync-progress')).toContainText('downloading the pool history');
    await pickLang(page, 'ru');
    await expect(page.getByTestId('sync-step')).toHaveText('Шаг 2 из 5');
    await expect(page.getByTestId('sync-wait')).toHaveCount(0);

    release();
    await expect(page.getByTestId('anonymity-set')).toBeVisible();
    await expect(page.getByTestId('sync-progress')).toHaveCount(0);
    expect(await cspViolations(page)).toEqual([]);
});

/** Raw `0:…` form of a user-friendly address (base64url: flags, workchain, 32-byte hash, crc). */
function rawOf(friendly: string): string {
    const b = Buffer.from(friendly.replace(/-/g, '+').replace(/_/g, '/'), 'base64');
    return `${b.readInt8(1)}:${b.subarray(2, 34).toString('hex')}`;
}

/** The canonical testnet v2 pools (spec §1b; `tonpool-deployment manifest`) by raw address, as the mocked
 * chain serves them; the 1000 one is left out (not deployed). */
const DEPLOYED: Record<string, bigint> = {
    [rawOf('kQCUgC-USYNgOZ_FDvkU4V-r0gbqNvh81kSr_4Hma50fCEY2')]: 1_000_000_000n,
    [rawOf('kQDS2hP3R4PynESJ1-jmaiMiiRDrWaJMFusemyem3tmFUTPo')]: 10_000_000_000n,
    [rawOf('kQB0zBCODoIizerr2RsgotbkUUnGkhJuAqJNUoz2FOzLzKqR')]: 50_000_000_000n,
    [rawOf('kQBeNkiJiUNlSnz6-oKZHJw2fT4shgtLd9GX5kct8p9sHmUa')]: 100_000_000_000n,
};

/** Empty canonical pools answered by address; every request is logged as "<pool>/<method>". */
async function mockPools(page: Page, calls: string[]) {
    await page.route('https://testnet.toncenter.com/api/v2/**', async (route) => {
        const url = new URL(route.request().url());
        if (route.request().method() === 'OPTIONS') return mockToncenter(route);
        const headers = { 'access-control-allow-origin': '*' };
        if (url.pathname.endsWith('/getTransactions')) {
            const den = DEPLOYED[url.searchParams.get('address') ?? ''];
            calls.push(`${den ?? '?'}/tx archival=${url.searchParams.get('archival')}`);
            return route.fulfill({ json: { ok: true, result: [] }, headers });
        }
        const { address, method } = route.request().postDataJSON() as { address: string; method: string };
        const den = DEPLOYED[address];
        calls.push(`${den ?? '?'}/${method}`);
        const value =
            den === undefined
                ? undefined
                : method === 'getDenomination'
                  ? `0x${den.toString(16)}`
                  : method === 'getDepositValue'
                    ? `0x${(den + 227_201_356n).toString(16)}`
                    : GETTERS[method];
        return route.fulfill({
            json: { ok: true, result: { exit_code: value ? 0 : -13, stack: value ? [['num', value]] : [] } },
            headers,
        });
    });
}

test('other pools sync in the background; a pool seen in this tab shows at once; a re-sync fetches only the newest transactions', async ({
    page,
}) => {
    await setup(page);
    // Developer mode: its refresh button is used below.
    await page.addInitScript(() => localStorage.setItem('uroprotocol-dev', '1'));
    const calls: string[] = [];
    await mockPools(page, calls);

    await page.goto('/');
    await expect(page.getByTestId('anonymity-set')).toBeVisible();
    // The pool on screen first: its whole sync comes before any request for another pool.
    const firstOther = calls.findIndex((c) => !c.startsWith('1000000000/'));
    expect(calls.slice(0, firstOther).filter((c) => c === '1000000000/getRoot')).toHaveLength(1);
    // Then the other deployed pools in the background, without progress on screen.
    for (const den of ['10000000000', '50000000000', '100000000000'])
        await expect.poll(() => calls.includes(`${den}/getWithdrawMinValue`), { timeout: 90_000 }).toBe(true);
    await expect(page.getByTestId('sync-progress')).toHaveCount(0);

    // A pool synced in the background shows at once, nothing is asked.
    calls.length = 0;
    await page.getByTestId('pool-10000000000').click();
    await expect(page.getByTestId('deposit-amount')).toContainText('10.2272');
    await page.getByTestId('pool-1000000000').click();
    await expect(page.getByTestId('deposit-amount')).toContainText('1.2272');
    await page.waitForTimeout(500);
    expect(calls).toEqual([]);

    // A manual refresh: no denomination check again, and only the newest page of history from
    // a regular node (the earlier history is known).
    await page.getByTestId('refresh').click();
    await expect(page.getByTestId('refresh')).toBeEnabled();
    await expect(page.getByTestId('sync-progress')).toHaveCount(0);
    expect(calls).not.toContain('1000000000/getDenomination');
    expect(calls.filter((c) => c.includes('/tx'))).toEqual(['1000000000/tx archival=false']);
});
