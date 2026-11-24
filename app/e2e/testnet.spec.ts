// Full cycle on testnet (12.8), only with E2E_TESTNET=1: deposit 1 TON through the page, wait
// for the insertion, withdraw through the page, see the note spent. The page talks to the real
// toncenter. "The wallet" is a test-only TON Connect JS bridge injected by Playwright: it hands
// each transaction to Acton, which signs and sends it from relayer-testnet-v2 (the key never enters
// the browser; scripts/send_to_pool.tolk accepts only a canonical pool and at most its
// denomination plus 0.5 TON).
import { expect, test, type Page } from '@playwright/test';
import { execFile } from 'node:child_process';
import { chmod, copyFile, mkdir, readFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { injectWallet } from './wallet-mock';
import { cspViolations, expectClean, noteSecret, record, storageDump, watchCsp } from './guard';

const run = promisify(execFile);
const REPO = new URL('../..', import.meta.url).pathname;
/** The pool the testnet cycle uses (the 1 TON pool, spec §30). */
const POOL_DENOMINATION = '1000000000';
/** Raw address of the Acton wallet relayer-testnet-v2 (spec §1b): sends both messages; it is also
 * the recipient, to exercise FE13. Never the exposed deployer-v5. */
const WALLET_RAW = process.env.E2E_WALLET_RAW ?? '';

test.skip(
    !process.env.E2E_TESTNET || !WALLET_RAW,
    'set E2E_TESTNET=1 and E2E_WALLET_RAW=<relayer-testnet-v2 raw address> to run on testnet (spends about 0.17 TON)',
);

/** Sends what the page asked the wallet to send, through Acton. */
async function sendWithActon(message: { address: string; amount: string; payload: string }): Promise<void> {
    const hex = Buffer.from(message.payload, 'base64').toString('hex');
    const env = { ...process.env, PATH: `${process.env.HOME}/.acton/bin:${process.env.PATH}` };
    try {
        const { stdout } = await run(
            'acton',
            ['script', 'scripts/send_to_pool.tolk', '--net', 'testnet', POOL_DENOMINATION, message.amount, hex],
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
        // "sending" is printed before the send; only this line proves the network took it.
        if (!out.split('\n').some((l) => l.trim() === 'message accepted by the network')) throw e;
        console.log('sent; the trace was not confirmed by the script');
    }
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
    await injectWallet(page, WALLET_RAW, sendWithActon);
    // Developer mode: the "Check a note" tab and the raw errors.
    await page.addInitScript(() => localStorage.setItem('uroprotocol-dev', '1'));
    const seen = record(page.context());
    await page.goto('/');

    await page.getByTestId('connect').click();
    await page.getByTestId('wallet-uroe2e').click();
    await expect(page.getByTestId('wallet-address')).toBeVisible();

    // Deposit.
    await expect(page.getByTestId('anonymity-set')).toBeVisible({ timeout: 120_000 });
    const [download] = await Promise.all([page.waitForEvent('download'), page.getByTestId('download-note').click()]);
    // Keep the note outside the repository (mode 0600): if the run stops half-way, the deposit can
    // still be withdrawn with the CLI. Playwright deletes its own download folder.
    const dir = process.env.E2E_NOTE_DIR ?? join(tmpdir(), 'uroprotocol-e2e');
    await mkdir(dir, { recursive: true, mode: 0o700 });
    const file = join(dir, `${new Date().toISOString().replace(/[:.]/g, '-')}.note`);
    await copyFile((await download.path())!, file);
    await chmod(file, 0o600);
    console.log(`note saved to ${file}`);
    const note = (await readFile(file, 'utf8')).trim();
    await expect(page.getByTestId('confirm-saved')).toBeChecked();
    await page.getByTestId('deposit').click();
    await expect(page.getByTestId('deposit-sent')).toBeVisible({ timeout: 600_000 });
    // The page follows the deposit itself (question 58: an insertion once took 34 minutes).
    await expect(page.getByTestId('deposit-ready')).toBeVisible({ timeout: 45 * 60_000 });
    console.log((await page.getByTestId('deposit-ready').textContent())?.trim());
    await expect(page.getByTestId('anonymity-set')).toBeVisible();

    // Withdraw to the depositor itself: every warning must show and be ticked (FE13).
    await page.getByTestId('withdraw-deposit').click();
    await expect(page.getByTestId('withdraw-status')).toContainText('can be withdrawn', { timeout: 120_000 });
    // The connected wallet as recipient (the test's only wallet): the page adds a fifth warning.
    await page.getByTestId('recipient').fill(WALLET_RAW);
    await expect(page.getByTestId('recipient')).toHaveValue(WALLET_RAW);
    const codes = ['own-wallet', 'recipient-is-depositor', 'recent-deposit', 'small-set', 'recipient-is-sender'];
    for (const code of codes) await expect(page.getByTestId(`warning-${code}`)).toBeVisible();
    await expect(page.getByTestId('withdraw')).toBeDisabled();
    await page.getByTestId('acknowledge').check();
    await page.getByTestId('withdraw').click();
    await expect(page.getByTestId('withdraw-sent')).toBeVisible({ timeout: 600_000 });
    await expect(page.getByTestId('withdraw-paid')).toBeVisible({ timeout: 20 * 60_000 });
    console.log((await page.getByTestId('withdraw-paid').textContent())?.trim());

    await waitForStatus(page, file, (t) => t.includes('Spent: already withdrawn'), 20);

    const problems = expectClean(seen, [noteSecret(note), noteSecret(note).slice(0, 62)]);
    expect(problems).toEqual([]);
    console.log('hosts contacted:', [...new Set(seen.map((r) => r.host))].sort().join(', '));
    expect(await storageDump(page)).not.toContain(noteSecret(note).slice(0, 16));
    expect(await cspViolations(page)).toEqual([]);
});
