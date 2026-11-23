// Full cycle on testnet (12.8), only with E2E_TESTNET=1: deposit 1 TON through the page, wait
// for the insertion, withdraw through the page, see the note spent. The page talks to the real
// toncenter. "The wallet" is a test-only TON Connect JS bridge injected by Playwright: it hands
// each transaction to Acton, which signs and sends it from deployer-v5 (the key never enters
// the browser; scripts/send_to_pool.tolk accepts only the canonical pool and at most 1.5 TON).
import { expect, test, type Page } from '@playwright/test';
import { execFile } from 'node:child_process';
import { chmod, copyFile, mkdir, readFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { cspViolations, expectClean, noteSecret, record, storageDump, watchCsp } from './guard';

const run = promisify(execFile);
const REPO = new URL('../..', import.meta.url).pathname;
/** deployer-v5 (spec §22): sends both messages; it is also the recipient, to exercise FE13. */
const DEPLOYER = 'kQAn6hashDlFNWD3rgnSx0WS8VSwgbmyVhyvObze2F1Nqh9z';
const DEPLOYER_RAW = '0:27ea16ac843950d460f7ae04c6c745a64ad5b2564b21cae4dcde76c17635aa1f';

test.skip(!process.env.E2E_TESTNET, 'set E2E_TESTNET=1 to run on testnet (spends about 0.17 TON)');

/** Sends what the page asked the wallet to send, through Acton. */
async function sendWithActon(message: { address: string; amount: string; payload: string }): Promise<void> {
    const hex = Buffer.from(message.payload, 'base64').toString('hex');
    const env = { ...process.env, PATH: `${process.env.HOME}/.acton/bin:${process.env.PATH}` };
    try {
        const { stdout } = await run(
            'acton',
            ['script', 'scripts/send_to_pool.tolk', '--net', 'testnet', message.amount, hex],
            {
                cwd: REPO,
                env,
                timeout: 600_000,
            },
        );
        console.log(
            stdout
                .split('\n')
                .filter((l) => !l.includes('Awaiting'))
                .slice(-4)
                .join('\n'),
        );
    } catch (e) {
        // The script waits for the trace from TON Center, which is sometimes not indexed in
        // time; the page then sees the result on chain anyway.
        const out = String((e as { stdout?: string }).stdout ?? '');
        if (!out.includes('sending')) throw e;
        console.log('sent; the trace was not confirmed by the script');
    }
}

async function injectWallet(page: Page) {
    await page.exposeBinding('__e2eSend', async (_src, msg: { address: string; amount: string; payload: string }) => {
        await sendWithActon(msg);
    });
    // Test-only entry: added to the wallets list by the test, never shipped in public/wallets.json.
    await page.route('**/wallets.json', async (route) => {
        const list = await (await route.fetch()).json();
        list.push({
            app_name: 'uroe2e',
            name: 'E2E test wallet',
            image: './icon.png',
            about_url: 'http://127.0.0.1:4173',
            bridge: [{ type: 'js', key: 'uroe2e' }],
            platforms: ['chrome'],
            features: [{ name: 'SendTransaction', maxMessages: 4 }],
        });
        await route.fulfill({ json: list });
    });
    await page.addInitScript(
        ({ raw }) => {
            const device = {
                platform: 'browser',
                appName: 'uroe2e',
                appVersion: '1',
                maxProtocolVersion: 2,
                features: ['SendTransaction', { name: 'SendTransaction', maxMessages: 4 }],
            };
            const connectEvent = {
                event: 'connect',
                id: 1,
                payload: {
                    items: [{ name: 'ton_addr', address: raw, network: '-3', publicKey: '', walletStateInit: '' }],
                    device,
                },
            };
            let connected = false;
            (window as unknown as Record<string, unknown>).uroe2e = {
                tonconnect: {
                    deviceInfo: device,
                    walletInfo: {
                        name: 'E2E test wallet',
                        app_name: 'uroe2e',
                        image: './icon.png',
                        about_url: '',
                        platforms: ['chrome'],
                    },
                    protocolVersion: 2,
                    isWalletBrowser: false,
                    connect: async () => {
                        connected = true;
                        return connectEvent;
                    },
                    restoreConnection: async () =>
                        connected
                            ? connectEvent
                            : { event: 'connect_error', id: 1, payload: { code: 0, message: 'no' } },
                    send: async (req: { method: string; params: string[]; id: string }) => {
                        if (req.method === 'sendTransaction') {
                            const tx = JSON.parse(req.params[0]!) as {
                                messages: { address: string; amount: string; payload: string }[];
                            };
                            for (const m of tx.messages)
                                await (window as unknown as { __e2eSend: (m: unknown) => Promise<void> }).__e2eSend(m);
                            return { id: req.id, result: 'te6cckEBAQEAAgAAAEysuc0=' };
                        }
                        return { id: req.id, result: {} };
                    },
                    listen: () => () => {},
                    disconnect: async () => {
                        connected = false;
                    },
                },
            };
        },
        { raw: DEPLOYER_RAW },
    );
}

/** Polls the "Check a note" tab until `done` holds (testnet insertions can take a while). */
async function waitForStatus(page: Page, file: string, done: (text: string) => boolean, minutes: number) {
    const deadline = Date.now() + minutes * 60_000;
    await page.getByTestId('tab-check').click();
    for (;;) {
        await page.getByTestId('check-file').setInputFiles(file);
        const result = page.getByTestId('check-result').or(page.getByTestId('check-error'));
        await expect(result).toBeVisible({ timeout: 120_000 });
        const text = (await result.textContent()) ?? '';
        if (done(text)) return text;
        if (Date.now() > deadline) throw new Error(`timed out; last status: ${text}`);
        await page.waitForTimeout(20_000);
    }
}

test('deposit and withdraw through the page on testnet', async ({ page }) => {
    await watchCsp(page);
    await injectWallet(page);
    const seen = record(page.context());
    await page.goto('/');

    await page.getByTestId('connect').click();
    await page.getByTestId('wallet-uroe2e').click();
    await expect(page.getByTestId('wallet-address')).toBeVisible();

    // Deposit.
    await expect(page.getByTestId('anonymity-set')).toBeVisible({ timeout: 120_000 });
    await page.getByTestId('generate').click();
    const [download] = await Promise.all([page.waitForEvent('download'), page.getByTestId('download').click()]);
    // Keep the note outside the repository (mode 0600): if the run stops half-way, the deposit can
    // still be withdrawn with the CLI. Playwright deletes its own download folder.
    const dir = process.env.E2E_NOTE_DIR ?? join(tmpdir(), 'uroprotocol-e2e');
    await mkdir(dir, { recursive: true, mode: 0o700 });
    const file = join(dir, `${new Date().toISOString().replace(/[:.]/g, '-')}.note`);
    await copyFile((await download.path())!, file);
    await chmod(file, 0o600);
    console.log(`note saved to ${file}`);
    const note = (await readFile(file, 'utf8')).trim();
    await page.getByTestId('confirm-saved').check();
    await page.getByTestId('deposit').click();
    await expect(page.getByTestId('deposit-sent')).toBeVisible({ timeout: 600_000 });

    // Wait for the insertion (question 58: it once took 34 minutes on testnet).
    await waitForStatus(page, file, (t) => t.includes('Deposited as leaf') && !t.includes('still running'), 45);

    // Withdraw to the depositor itself: every warning must show and be ticked (FE13).
    await page.getByTestId('tab-withdraw').click();
    await page.getByTestId('withdraw-file').setInputFiles(file);
    await expect(page.getByTestId('withdraw-status')).toContainText('can be withdrawn', { timeout: 120_000 });
    await page.getByTestId('recipient').fill(DEPLOYER);
    await page.getByTestId('recipient').dispatchEvent('change');
    for (const code of ['own-wallet', 'recipient-is-depositor', 'recent-deposit', 'small-set']) {
        await expect(page.getByTestId(`warning-${code}`)).toBeVisible();
    }
    await expect(page.getByTestId('prove')).toBeDisabled();
    for (const code of ['own-wallet', 'recipient-is-depositor', 'recent-deposit', 'small-set']) {
        await page.getByTestId(`warning-${code}`).locator('input').check();
    }
    const started = Date.now();
    await page.getByTestId('prove').click();
    await expect(page.getByTestId('progress')).toBeVisible();
    await expect(page.getByTestId('proof-ready')).toBeVisible({ timeout: 300_000 });
    console.log(`proof in the browser (with key download and sync): ${((Date.now() - started) / 1000).toFixed(1)} s`);
    await page.getByTestId('send-withdraw').click();
    await expect(page.getByTestId('withdraw-sent')).toBeVisible({ timeout: 600_000 });

    await waitForStatus(page, file, (t) => t.includes('Spent: already withdrawn'), 20);

    const problems = expectClean(seen, [noteSecret(note), noteSecret(note).slice(0, 62)]);
    expect(problems).toEqual([]);
    console.log('hosts contacted:', [...new Set(seen.map((r) => r.host))].sort().join(', '));
    expect(await storageDump(page)).not.toContain(noteSecret(note).slice(0, 16));
    expect(await cspViolations(page)).toEqual([]);
});
